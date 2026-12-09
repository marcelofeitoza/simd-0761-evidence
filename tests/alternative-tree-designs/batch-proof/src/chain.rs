//! The batch design on a real Agave validator (one node, loopback), WITHOUT the proposal's patch.
//!   1. what it costs on chain, for 2, 8, 32 and 128 leaves
//!   2. that bad proofs fail
//!   3. how long a new leaf waits until it is under the root of the tree
//! BT_BIN  the folder `bin` of the work folder of ../agave-validators: u/agave-validator (Agave 5426d0ee as it
//!         is), u/solana-genesis, p/solana-keygen
//! BT_WORK a folder for keys and the ledger
use crate::{circuit::*, proof_bytes, rpc::*, SIZES};
use ark_bls12_381::{Bls12_381, Fr};
use ark_ff::{One, PrimeField};
use ark_groth16::{Groth16, ProvingKey};
use ark_snark::SNARK;
use ark_std::rand::{rngs::StdRng, SeedableRng};
use serde_json::json;
use solana_instruction::{AccountMeta, Instruction};
use solana_keypair::Keypair;
use solana_pubkey::Pubkey;
use solana_signer::Signer;
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

const PORT: u16 = 27899;
const CAP: u64 = 1024;
const LEN: usize = 48 + 32 * CAP as usize;
/// SIMD-0500 is left out of genesis, as in simd-poseidon-bls-validator: the program is sBPF v0.
const SIMD_0500: &str = "B8JJXCy5amZyWG9r7EnUYLwzXSXTxG7GZ1qZ1qggo83g";

struct Node {
    child: Child,
    rpc: Rpc,
    payer: Keypair,
    program: Pubkey,
    tree: Pubkey,
}
impl Drop for Node {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn command(work: &PathBuf, bin: &str) -> Command {
    let mut c = Command::new(PathBuf::from(std::env::var("BT_BIN").expect("BT_BIN")).join(bin));
    // no configuration or key of the user is read, and no metrics are reported
    c.env("HOME", work).env_remove("SOLANA_METRICS_CONFIG").stdin(Stdio::null());
    c
}
fn output(c: &mut Command) -> String {
    let o = c.output().unwrap();
    assert!(o.status.success(), "{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

fn start() -> Node {
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let work = PathBuf::from(std::env::var("BT_WORK").expect("BT_WORK")).join(format!("run-{stamp}"));
    fs::create_dir_all(&work).unwrap();
    let keys: Vec<Keypair> = (0..3).map(|_| Keypair::new()).collect();
    let (payer, program, tree) = (Keypair::new(), Keypair::new().pubkey(), Keypair::new());
    let id = work.join("id.json");
    fs::write(&id, format!("{:?}", keys[0].to_bytes().to_vec())).unwrap();
    let bls = output(command(&work, "p/solana-keygen").arg("bls-pubkey").arg(&id));
    let ledger = work.join("ledger");
    let so = fs::canonicalize("sbf-out/batch_tree_program.so").unwrap();
    let mut g = command(&work, "u/solana-genesis");
    g.arg("--bootstrap-validator").args(keys.iter().map(|k| k.pubkey().to_string()));
    g.args(["--bootstrap-validator-bls-pubkey", &bls, "--cluster-type", "development", "--hashes-per-tick", "sleep"]);
    g.args(["--slots-per-epoch", "8192", "--faucet-lamports", "1000000000000000", "--bootstrap-validator-stake-lamports", "1000000000000"]);
    g.args(["--deactivate-feature", SIMD_0500, "--faucet-pubkey", &payer.pubkey().to_string()]);
    g.args(["--upgradeable-program", &program.to_string(), "BPFLoaderUpgradeab1e11111111111111111111111"]).arg(&so).arg("none");
    g.arg("--ledger").arg(&ledger);
    output(&mut g);
    let mut v = command(&work, "u/agave-validator");
    v.arg("--identity").arg(&id).args(["--vote-account", &keys[1].pubkey().to_string(), "--ledger"]).arg(&ledger);
    v.args(["--bind-address", "127.0.0.1", "--rpc-bind-address", "127.0.0.1", "--gossip-port", "27001", "--dynamic-port-range", "27100-27190"]);
    v.args(["--rpc-port", &PORT.to_string(), "--log"]).arg(work.join("validator.log"));
    for f in "--full-rpc-api --private-rpc --enable-rpc-transaction-history --enable-extended-tx-metadata-storage --allow-private-addr --no-os-network-limits-test --no-os-network-stats-reporting --no-os-memory-stats-reporting --no-os-cpu-stats-reporting --no-os-disk-stats-reporting --no-snapshots --no-xdp --no-genesis-fetch --no-snapshot-fetch".split(' ') {
        v.arg(f);
    }
    let out = fs::File::create(work.join("validator.out")).unwrap();
    let child = v.env("RUST_LOG", "warn").current_dir(&work).stdout(out.try_clone().unwrap()).stderr(out).spawn().unwrap();
    let version = output(command(&work, "u/agave-validator").arg("--version"));
    let node = Node { child, rpc: Rpc::new(PORT), payer, program, tree: tree.pubkey() };
    let t = Instant::now();
    while node.rpc.slot("finalized").unwrap_or(0) < 8 {
        assert!(t.elapsed() < Duration::from_secs(90), "the validator does not finalize, see {}", work.display());
        std::thread::sleep(Duration::from_millis(300));
    }
    println!("{version}, unpatched, one node on loopback");
    node.new_tree(&tree);
    node
}

impl Node {
    fn ix(&self, data: Vec<u8>) -> Instruction {
        Instruction { program_id: self.program, accounts: vec![AccountMeta::new(self.tree, false)], data }
    }
    fn new_tree(&self, tree: &Keypair) {
        let make = ix_create_account(&self.payer.pubkey(), &tree.pubkey(), 1_000_000_000, LEN as u64, &self.program);
        let l = send(&self.rpc, &self.payer, &[make, self.ix(vec![0])], &[tree]).unwrap();
        assert!(l.err.is_none(), "{l:?}");
    }
    fn queue_ix(&self, leaves: &[Fr]) -> Instruction {
        let mut d = vec![1u8];
        leaves.iter().for_each(|x| d.extend(le(x)));
        self.ix(d)
    }
    fn append_ixs(&self, b: &Batch, proof: &[u8]) -> Vec<Instruction> {
        let k = b.leaves.len().trailing_zeros() as u8;
        let mut d = vec![if b.bind == Bind::Public { 2 } else { 3 }, k];
        d.extend(le(&b.new_root));
        if b.bind == Bind::Point {
            d.extend(le(&b.extra[0]));
        }
        d.extend(proof);
        vec![ix_cu_limit(1_400_000), self.ix(d)]
    }
    /// leaves in the tree, leaves in the tree or queue, root, account
    fn state(&self) -> (u64, u64, Vec<u8>, Vec<u8>) {
        let (d, _) = self.rpc.account(&self.tree).unwrap();
        let n = |o: usize| u64::from_le_bytes(d[o..o + 8].try_into().unwrap());
        (n(0), n(8), d[16..48].to_vec(), d)
    }
    /// The state once it shows `done` leaves in the tree: an account can be read from a bank a moment
    /// older than the confirmation of the last transaction. Gives up after 5 s.
    fn settled(&self, done: u64) -> (u64, u64, Vec<u8>, Vec<u8>) {
        let t = Instant::now();
        loop {
            let s = self.state();
            if s.0 == done || t.elapsed() > Duration::from_secs(5) {
                return s;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

struct Prover {
    p: std::sync::Arc<P>,
    tree: Tree,
    keys: HashMap<(bool, usize), ProvingKey<Bls12_381>>,
    rng: StdRng,
}
impl Prover {
    fn new(p: &std::sync::Arc<P>) -> Self {
        let mut keys = HashMap::new();
        for bind in [Bind::Public, Bind::Point] {
            for k in SIZES {
                // the keys in the program came from the same seed
                keys.insert((bind == Bind::Point, k), setup(Tree::new(p).append(&vec![Fr::one(); 1 << k], bind)));
            }
        }
        Prover { p: p.clone(), tree: Tree::new(p), keys, rng: StdRng::seed_from_u64(5) }
    }
    fn prove(&mut self, b: &Batch) -> (Vec<u8>, f64) {
        let k = b.leaves.len().trailing_zeros() as usize;
        let t = Instant::now();
        let proof = Groth16::<Bls12_381>::prove(&self.keys[&(b.bind == Bind::Point, k)], b.clone(), &mut self.rng).unwrap();
        (proof_bytes(&proof), t.elapsed().as_secs_f64() * 1e3)
    }
    fn leaf(&self, a: u64, i: u64) -> Fr {
        hash2(&self.p, &Fr::from(a), &Fr::from(i))
    }
}

fn check(ok: bool, what: &str) {
    println!("{} {what}", if ok { "PASS" } else { "FAIL" });
}

pub fn run() {
    let p = params();
    let mut prover = Prover::new(&p);
    let mut node = start();
    costs(&node, &mut prover);
    for rate in [1.0, 5.0, 20.0] {
        // a fresh tree for each rate
        let tree = Keypair::new();
        node.tree = tree.pubkey();
        node.new_tree(&tree);
        prover.tree = Tree::new(&p);
        waiting(&node, &mut prover, rate, 40.0);
    }
}

// ---------------------------------------------------------------- 1 and 2
fn costs(node: &Node, pr: &mut Prover) {
    println!("\n#### cost on chain, and bad proofs");
    let go = |ixs: &[Instruction]| send(&node.rpc, &node.payer, ixs, &[]).unwrap();
    let mut first = true;
    for bind in [Bind::Public, Bind::Point] {
        for k in SIZES.iter().rev() {
            let n = 1u64 << k;
            let leaves: Vec<Fr> = (0..n).map(|i| pr.leaf(pr.tree.len + 1, i)).collect();
            let queued: Vec<Landed> = leaves.chunks(16).map(|c| go(&[node.queue_ix(c)])).collect();
            assert!(queued.iter().all(|l| l.err.is_none()), "{queued:?}");
            if pr.tree.len % n != 0 {
                panic!("sizes must go down");
            }
            if first {
                negatives(node, pr, &leaves);
                first = false;
            }
            let b = pr.tree.append(&leaves, bind);
            let (proof, ms) = pr.prove(&b);
            let l = go(&node.append_ixs(&b, &proof));
            let (done, _, root, _) = node.settled(pr.tree.len);
            let ok = l.err.is_none() && root == le(&b.new_root) && done == pr.tree.len;
            check(ok, &format!("append {n} leaves, tied by {bind:?}: {} CU, {:.0} per leaf, {} bytes, proved in {ms:.0} ms, root equal to the reference", l.cu, l.cu as f64 / n as f64, l.size));
            // the same instruction once more, in a transaction with another signature
            let mut ixs = node.append_ixs(&b, &proof);
            ixs[0] = ix_cu_limit(1_399_999);
            let again = go(&ixs);
            if again.err.is_none() || node.settled(pr.tree.len).2 != le(&b.new_root) {
                check(false, "the same proof again was accepted");
            }
        }
        // back to a multiple of 128 for the next way
        while pr.tree.len % 128 != 0 {
            let k = SIZES.iter().rev().find(|k| pr.tree.len % (1 << **k) == 0 && pr.tree.len % 128 + (1 << **k) <= 128).unwrap();
            let leaves: Vec<Fr> = (0..1u64 << k).map(|i| pr.leaf(pr.tree.len + 1, i)).collect();
            leaves.chunks(16).for_each(|c| assert!(go(&[node.queue_ix(c)]).err.is_none()));
            let b = pr.tree.append(&leaves, Bind::Public);
            let (proof, _) = pr.prove(&b);
            let l = go(&node.append_ixs(&b, &proof));
            assert!(l.err.is_none(), "{l:?}");
        }
    }
    let two = go(&[node.queue_ix(&[pr.leaf(9, 1), pr.leaf(9, 2)])]);
    check(two.err.is_none(), &format!("queue two leaves: {} CU, {} bytes", two.cu, two.size));
}
/// 128 leaves are in the queue of an empty tree. None of these may be accepted.
fn negatives(node: &Node, pr: &mut Prover, leaves: &[Fr]) {
    let before = node.state();
    let mut scratch = Tree::new(&pr.p);
    let good = scratch.append(leaves, Bind::Public);
    let (proof, _) = pr.prove(&good);
    let mut other = leaves.to_vec();
    other[5] += Fr::one();
    let forged = Tree::new(&pr.p).append(&other, Bind::Public);
    let (forged_proof, _) = pr.prove(&forged);
    let mut root = good.clone();
    root.new_root += Fr::one();
    let late = Tree::new(&pr.p).append(&leaves[8..16], Bind::Public);
    let (late_proof, _) = pr.prove(&late);
    let mut bit = proof.clone();
    bit[200] ^= 1;
    let point = Tree::new(&pr.p).append(&other, Bind::Point);
    let (point_proof, _) = pr.prove(&point);
    let cases = [
        ("a valid proof for a leaf that nobody queued", node.append_ixs(&forged, &forged_proof)),
        ("the same, tied at a random point", node.append_ixs(&point, &point_proof)),
        ("a good proof with another new root", node.append_ixs(&root, &proof)),
        ("a valid proof that skips the first leaves of the queue", node.append_ixs(&late, &late_proof)),
        ("a good proof with one bit changed", node.append_ixs(&good, &bit)),
    ];
    for (name, ixs) in cases {
        let l = send(&node.rpc, &node.payer, &ixs, &[]).unwrap();
        check(l.err.is_some() && node.state() == before, &format!("refused: {name} ({})", l.err.unwrap_or_default()));
    }
}

// ---------------------------------------------------------------- 3
/// Payments arrive at a steady rate, two leaves each. The prover takes the largest batch that fits
/// the queue and the position, proves it, sends it, waits until it is confirmed, and starts again.
fn waiting(node: &Node, pr: &mut Prover, rate: f64, seconds: f64) {
    println!("\n#### waiting time, {rate} payments a second for {seconds} s");
    let total = (rate * seconds) as u64;
    let leaf = |i: u64, j: u64| hash2(&pr.p, &Fr::from(1_000_000 + i), &Fr::from(j));
    let pairs: Vec<[Fr; 2]> = (0..total).map(|i| [leaf(i, 0), leaf(i, 1)]).collect();
    let (t0, slot0) = (Instant::now(), node.rpc.slot("confirmed").unwrap());
    let stop = AtomicBool::new(false);
    let mut batches: Vec<(u64, u64, u64)> = vec![]; // first leaf, leaves, slot
    let mut order: Vec<Fr> = vec![];
    let mut times: Vec<f64> = vec![];
    let mut lands: Vec<f64> = vec![];
    let load = Command::new("sysctl").args(["-n", "vm.loadavg"]).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    println!("load average of this machine at the start: {load}");
    let sigs: Vec<String> = std::thread::scope(|s| {
        let payments = s.spawn(|| {
            let rpc = Rpc::new(PORT);
            let mut sigs = vec![];
            for (i, pair) in pairs.iter().enumerate() {
                let due = Duration::from_secs_f64(i as f64 / rate);
                std::thread::sleep(due.saturating_sub(t0.elapsed()));
                let (w, sig) = wire(&[node.queue_ix(pair)], &node.payer, &[], &rpc.blockhash().unwrap());
                rpc.send_wire(&w).unwrap();
                sigs.push(sig);
            }
            std::thread::sleep(Duration::from_secs(2));
            stop.store(true, Ordering::SeqCst);
            sigs
        });
        loop {
            let last = stop.load(Ordering::SeqCst);
            let (done, queued, _, acc) = node.state();
            // the account can be read from a bank a moment older than the last confirmation
            if done < pr.tree.len {
                std::thread::sleep(Duration::from_millis(10));
                continue;
            }
            assert_eq!(done, pr.tree.len);
            let Some(k) = SIZES.iter().rev().find(|k| done % (1 << **k) == 0 && queued - done >= 1 << **k) else {
                if last {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
                continue;
            };
            let leaves: Vec<Fr> = (done..done + (1 << k)).map(|i| Fr::from_le_bytes_mod_order(&acc[48 + 32 * (i % CAP) as usize..][..32])).collect();
            order.extend(&leaves);
            let b = pr.tree.append(&leaves, Bind::Public);
            let (proof, ms) = pr.prove(&b);
            times.push(ms);
            let t = Instant::now();
            let l = send(&node.rpc, &node.payer, &node.append_ixs(&b, &proof), &[]).unwrap();
            lands.push(t.elapsed().as_secs_f64() * 1e3);
            assert!(l.err.is_none(), "{l:?}");
            batches.push((done, 1 << k, l.slot));
        }
        payments.join().unwrap()
    });
    let per_slot = t0.elapsed().as_secs_f64() / (node.rpc.slot("confirmed").unwrap() - slot0) as f64;
    let index: HashMap<Vec<u8>, u64> = order.iter().enumerate().map(|(i, x)| (le(x).to_vec(), i as u64)).collect();
    let mut waits: Vec<u64> = vec![];
    for (pair, sig) in pairs.iter().zip(&sigs) {
        let l = node.rpc.transaction(sig).unwrap_or_else(|| panic!("{sig} did not land"));
        assert!(l.err.is_none());
        let i = index[&le(&pair[1]).to_vec()];
        let b = batches.iter().find(|b| b.0 <= i && i < b.0 + b.1).unwrap();
        waits.push(b.2 - l.slot);
    }
    waits.sort();
    times.sort_by(|a, b| a.total_cmp(b));
    lands.sort_by(|a, b| a.total_cmp(b));
    let mut sizes: BTreeMap<u64, u32> = BTreeMap::new();
    batches.iter().for_each(|b| *sizes.entry(b.1).or_default() += 1);
    let at = |q: f64| waits[((waits.len() - 1) as f64 * q) as usize];
    let s = |x: u64| x as f64 * per_slot;
    check(waits.len() as u64 == total, &format!("{total} payments, all under the root"));
    println!("slots of {:.0} ms. From the slot of the payment to the slot of the root: median {} slots ({:.1} s), 95 percent within {} ({:.1} s), longest {} ({:.1} s)", per_slot * 1e3, at(0.5), s(at(0.5)), at(0.95), s(at(0.95)), at(1.0), s(at(1.0)));
    println!(
        "batches by size: {sizes:?}; proving, median {:.0} ms, longest {:.0} ms; from sending to confirmed, median {:.0} ms, longest {:.0} ms",
        times[times.len() / 2],
        times[times.len() - 1],
        lands[lands.len() / 2],
        lands[lands.len() - 1]
    );
    let v = node.rpc.call("getEpochInfo", json!([])).unwrap();
    println!("(slot {})", v["absoluteSlot"]);
}
