//! The end-to-end program's flows as transactions: create a tree, verify a Groth16 proof and append
//! two leaves. And the steps both kinds of run share: deploy, activate.
use crate::{
    circuit::{TestCircuit, N_PUBLIC, PUB_LEAF0, PUB_LEAF1},
    cluster::{read_key, write_key, Cluster, Kind},
    kit::{prove, setup, test_scalar, verify_host, Fr, Kit},
    refhash::hex,
    rpc::*,
    tree::RefTree,
    Run,
};
use solana_instruction::{AccountMeta, Instruction};
use solana_keypair::Keypair;
use solana_pubkey::Pubkey;
use solana_signer::Signer;
use std::{
    fs,
    path::Path,
    process::Command,
    sync::Arc,
    time::{Duration, Instant},
};

pub const CU_MAX: u32 = 1_400_000;
pub const ACCOUNT_LEN: usize = 1400;
const O_ROOT: usize = 16;

/// Deploy a program with `solana program deploy`, as a developer does.
pub fn deploy(run: &Run, c: &Cluster, so: &Path) -> Result<Pubkey, String> {
    let k = Keypair::new();
    let kp = c.dir.join(format!("program-{}.json", k.pubkey()));
    write_key(&kp, &k);
    let cfg = run.work.join("home/cli.yml");
    fs::write(&cfg, format!("json_rpc_url: http://127.0.0.1:{0}\nwebsocket_url: ''\nkeypair_path: {1}\naddress_labels: {{}}\ncommitment: confirmed\n", c.nodes[0].rpc.port, c.dir.join("payer.json").display())).unwrap();
    let t = Instant::now();
    let o = Command::new(run.work.join("bin").join(Kind::P.dir()).join("solana"))
        .env("HOME", run.work.join("home"))
        .args(["program", "deploy", "--use-rpc", "--commitment", "confirmed", "-C"])
        .arg(&cfg)
        .args(["--url", &format!("http://127.0.0.1:{}", c.nodes[0].rpc.port), "--keypair"])
        .arg(c.dir.join("payer.json"))
        .arg("--program-id")
        .arg(&kp)
        .arg(so)
        .output()
        .map_err(|e| e.to_string())?;
    if !o.status.success() {
        return Err(format!("deploy {}: {}{}", so.display(), String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)));
    }
    let bytes = fs::read(so).unwrap();
    use sha2::{Digest, Sha256};
    run.say(&format!("deployed {} ({} bytes, sha256 {}..., sBPF v{}) as {} by transactions in {:.1} s", so.display(), bytes.len(), &hex(&Sha256::digest(&bytes))[..16], bytes[48], k.pubkey(), t.elapsed().as_secs_f32()));
    Ok(k.pubkey())
}

/// One proof and its nine public inputs, and the reference root after it.
pub struct Job<K: Kit> {
    pub proof: Vec<u8>,
    pub publics: Vec<u8>,
    pub root_after: Fr<K>,
}

/// `n` proofs, each made against the root the one before leaves.
pub fn jobs<K: Kit>(run: &Run, n: u64) -> Vec<Job<K>> {
    let (pk, vk) = setup::<K>();
    let file = fs::read(run.top.join(format!("simd-poseidon-bls-e2e/artifacts/vk_{}.bin", K::STEM))).unwrap();
    assert_eq!(K::vk_bytes(&vk), file, "{}: the proving key made here is not the one of the program", K::NAME);
    let p = Arc::new(K::params());
    let mut tree = RefTree::new(K::params());
    (0..n)
        .map(|j| {
            let s = |name: &str| -> Fr<K> { test_scalar(&format!("{} job {j} {name}", K::NAME), 0) };
            let c = TestCircuit::honest(p.clone(), tree.root(), s("k0"), s("k1"), s("ext0"), s("ext1"), s("ext2"));
            let publics = c.publics;
            let proof = prove::<K>(&pk, c, 1000 + j);
            assert!(verify_host::<K>(&vk, &publics, &proof) && publics.len() == N_PUBLIC);
            tree.push(publics[PUB_LEAF0]);
            tree.push(publics[PUB_LEAF1]);
            Job { proof: K::proof_bytes(&proof, false), publics: publics.iter().flat_map(|x| K::fr_bytes(x)).collect(), root_after: tree.root() }
        })
        .collect()
}

pub fn ix_tree(program: &Pubkey, tree: &Pubkey, data: Vec<u8>) -> Instruction {
    Instruction { program_id: *program, accounts: vec![AccountMeta::new(*tree, false)], data }
}
pub fn ix_probe(program: &Pubkey, data: Vec<u8>) -> Instruction {
    Instruction { program_id: *program, accounts: vec![], data }
}
/// Transact (tag 1) or SplitStart (tag 2, with the number of hashes)
pub fn proof_data<K: Kit>(job: &Job<K>, split: Option<u8>) -> Vec<u8> {
    let mut d = match split {
        None => vec![1, 0],
        Some(n) => vec![2, 0, n],
    };
    d.extend_from_slice(&job.proof);
    d.extend_from_slice(&job.publics);
    d
}

pub fn new_tree<K: Kit>(rpc: &Rpc, payer: &Keypair, program: &Pubkey) -> Result<Pubkey, String> {
    let tree = Keypair::new();
    let l = send(
        rpc,
        payer,
        &[ix_create_account(&payer.pubkey(), &tree.pubkey(), 20_000_000, ACCOUNT_LEN as u64, program), ix_tree(program, &tree.pubkey(), vec![0, K::CURVE])],
        &[&tree],
    )?;
    match l.err {
        None => Ok(tree.pubkey()),
        Some(e) => Err(format!("tree init: {e} {:?}", l.logs)),
    }
}

/// The root in a tree account and whether it is the reference root.
pub fn root_of<K: Kit>(rpc: &Rpc, tree: &Pubkey, want: &Fr<K>) -> (String, bool) {
    let data = rpc.account(tree).map(|a| a.0).unwrap_or_default();
    if data.len() != ACCOUNT_LEN {
        return ("no tree account".into(), false);
    }
    let root = &data[O_ROOT..O_ROOT + 32];
    (hex(root), root == K::fr_bytes(want))
}

/// The limit a client asks for: what a simulation would say is close to `cu`, plus 10 percent.
pub fn transact<K: Kit>(rpc: &Rpc, payer: &Keypair, program: &Pubkey, tree: &Pubkey, job: &Job<K>, limit: u32) -> Result<Landed, String> {
    send(rpc, payer, &[ix_cu_limit(limit), ix_tree(program, tree, proof_data::<K>(job, None))], &[])
}

pub fn feature_key(run: &Run) -> Result<Keypair, String> {
    read_key(&run.work.join("keys/feature.json")).ok_or("no keys/feature.json in the work folder".into())
}

/// Some(None): the feature account exists, not active yet. Some(Some(slot)): active since slot.
pub fn feature_state(rpc: &Rpc, feature: &Pubkey) -> Option<Option<u64>> {
    let (d, owner) = rpc.account(feature)?;
    if owner != "Feature111111111111111111111111111111111111" || d.len() != 9 {
        return None;
    }
    Some((d[0] == 1).then(|| u64::from_le_bytes(d[1..9].try_into().unwrap())))
}

pub fn activate(run: &Run, c: &Cluster) -> Result<(Landed, u64), String> {
    let rpc = &c.nodes[0].rpc;
    let feature = feature_key(run)?;
    let l = send(rpc, &c.payer, &ixs_activate(&c.payer.pubkey(), &feature.pubkey(), 1_000_000), &[&feature])?;
    if let Some(e) = &l.err {
        return Err(format!("activation: {e}"));
    }
    let e = rpc.epoch_info()?;
    let (abs, idx, n) = (e["absoluteSlot"].as_u64().unwrap(), e["slotIndex"].as_u64().unwrap(), e["slotsInEpoch"].as_u64().unwrap());
    let boundary = abs - idx + n;
    run.say(&format!("activation transaction {} signed by the feature's key landed in slot {}; epoch {} ends before slot {boundary}", l.sig, l.slot, e["epoch"]));
    Ok((l, boundary))
}

pub fn wait_for_slot(rpc: &Rpc, slot: u64, timeout: Duration) -> Result<u64, String> {
    let t = Instant::now();
    loop {
        if let Ok(s) = rpc.slot("confirmed") {
            if s >= slot {
                return Ok(s);
            }
        }
        if t.elapsed() > timeout {
            return Err(format!("slot {slot} not reached on port {}", rpc.port));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
