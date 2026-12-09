//! The two-client test of `sol_poseidon` with `parameters = 1`: traffic for a private cluster of Agave and Firedancer
//! validators made by ../cluster.sh, and the comparisons of what each node did.
//!   ct traffic <run dir> <rpc,rpc,...> [rounds before] [rounds after] [activate: yes|no]
//!       deploys the probe and the end-to-end program, sends the same list of calls again and again before and after the
//!       activation of the feature, and judges every landed transaction against the proposal (traffic.log, txs.tsv)
//!   ct banks <run dir>       every node's bank hash of every slot, compared (banks.log, banks.tsv)
//!   ct results <run dir>     every transaction's result in Agave (RPC) and in each Firedancer node (its events), compared
//!   ct replay <run dir> <log> <agave|firedancer> <build>   bank hashes of a replay against the cluster's, and where a control must leave
//!   ct gate <run dir>        correct calls with parameters = 1 in the slot before activation and in the activation slot (gate.log)
#![allow(dead_code)]
mod flow;
mod probe;
mod refhash;
mod rpc;

#[path = "../../../agave-validators/payment-program/harness/src/circuit.rs"]
mod circuit;
#[path = "../../../agave-validators/payment-program/harness/src/kit.rs"]
mod kit;
#[path = "../../../agave-validators/payment-program/harness/src/poseidon.rs"]
mod poseidon;
#[path = "../../../agave-validators/payment-program/harness/src/tree.rs"]
mod tree;

use probe::*;
use refhash::{fr_bytes, hex, unhex, Reference};
use rpc::*;
use serde_json::{json, Value};
use solana_instruction::{AccountMeta, Instruction};
use solana_keypair::Keypair;
use solana_pubkey::Pubkey;
use solana_signer::Signer;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    fs,
    io::Write as _,
    path::{Path, PathBuf},
    process::Command,
    sync::Mutex,
    time::{Duration, Instant},
};

pub struct Run {
    /// the folder that holds simd-poseidon-bls-coverage and its siblings
    pub top: PathBuf,
    pub dir: PathBuf,
    log: Mutex<fs::File>,
    score: Mutex<(u32, u32)>,
    start: Instant,
}
impl Run {
    fn new(dir: &Path, name: &str) -> Run {
        let here = fs::canonicalize(env!("CARGO_MANIFEST_DIR")).unwrap();
        let top = here.ancestors().nth(3).unwrap().to_path_buf();
        fs::create_dir_all(dir).unwrap();
        Run { top, dir: dir.to_path_buf(), log: Mutex::new(fs::File::create(dir.join(format!("{name}.log"))).unwrap()), score: Mutex::new((0, 0)), start: Instant::now() }
    }
    pub fn say(&self, s: &str) {
        let mut s = s.to_string();
        if let Ok(home) = std::env::var("HOME") {
            s = s.replace(&home, "~");
        }
        println!("{s}");
        writeln!(self.log.lock().unwrap(), "{s}").unwrap();
    }
    pub fn head(&self, s: &str) {
        self.say(&format!("\n#### {s} ({} s)", self.start.elapsed().as_secs()));
    }
    pub fn check(&self, name: &str, ok: bool, detail: &str) -> bool {
        self.say(&format!("{} {name} | {detail}", if ok { "PASS" } else { "FAIL" }));
        let mut g = self.score.lock().unwrap();
        if ok {
            g.0 += 1
        } else {
            g.1 += 1
        }
        ok
    }
    fn end(&self) -> bool {
        let (p, f) = *self.score.lock().unwrap();
        self.say(&format!("\nRESULT: {p} PASS, {f} FAIL, {} s", self.start.elapsed().as_secs()));
        f == 0
    }
}

fn read_key(path: &Path) -> Keypair {
    let bytes: Vec<u8> = serde_json::from_str(&fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))).unwrap();
    Keypair::try_from(&bytes[..]).unwrap()
}
fn write_key(path: &Path, k: &Keypair) {
    fs::write(path, format!("{:?}", k.to_bytes().to_vec())).unwrap();
}
fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap())
}
fn feature_keypair() -> Keypair {
    read_key(&home().join("shared/agave/P/feature-keypair.json"))
}

/// node index -> (name like "n0 FP", identity)
fn nodes(dir: &Path) -> Vec<(String, String, Pubkey)> {
    let kinds: Vec<String> = fs::read_to_string(dir.join("nodes")).unwrap().split_whitespace().map(|s| s.to_string()).collect();
    // the packed logs hold no keys: there the identities are not needed
    let id = |i: usize| {
        let p = dir.join(format!("n{i}/id.json"));
        if p.exists() {
            read_key(&p).pubkey()
        } else {
            Pubkey::default()
        }
    };
    kinds.iter().enumerate().map(|(i, k)| (format!("n{i}"), k.clone(), id(i))).collect()
}

// ------------------------------------------------------------------------------------------------ programs

#[derive(Clone, Copy, PartialEq, Debug)]
enum Loader {
    /// upgradeable loader, sBPF v0
    V0,
    /// upgradeable loader, sBPF v3
    V3,
    /// loader v2, at genesis
    L2,
    /// the deprecated loader v1, at genesis
    L1,
}
struct Prog {
    loader: Loader,
    id: Pubkey,
    rec: Vec<Pubkey>,
    ro: Pubkey,
}

const LANES: usize = 4;

fn deploy(run: &Run, rpc: &Rpc, payer: &Path, so: &Path) -> Result<Pubkey, String> {
    let k = Keypair::new();
    let kp = run.dir.join(format!("program-{}.json", k.pubkey()));
    write_key(&kp, &k);
    let h = run.dir.join("cli-home");
    fs::create_dir_all(&h).unwrap();
    let cfg = h.join("cli.yml");
    let url = format!("http://{}", rpc.addr);
    fs::write(&cfg, format!("json_rpc_url: {url}\nwebsocket_url: ''\nkeypair_path: {}\naddress_labels: {{}}\ncommitment: confirmed\n", payer.display())).unwrap();
    let t = Instant::now();
    let o = Command::new(home().join("shared/agave/P/bin/solana"))
        .env("HOME", &h)
        .args(["program", "deploy", "--use-rpc", "--commitment", "confirmed", "-C"])
        .arg(&cfg)
        .args(["--url", &url, "--keypair"])
        .arg(payer)
        .arg("--program-id")
        .arg(&kp)
        .arg(so)
        .output()
        .map_err(|e| e.to_string())?;
    if !o.status.success() {
        return Err(format!("deploy {}: {}{}", so.display(), String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)));
    }
    use sha2::{Digest, Sha256};
    let bytes = fs::read(so).unwrap();
    run.say(&format!("deployed {} ({} bytes, sha256 {}..., sBPF v{}) as {} by transactions in {:.1} s", so.display(), bytes.len(), &hex(&Sha256::digest(&bytes))[..16], bytes[48], k.pubkey(), t.elapsed().as_secs_f32()));
    Ok(k.pubkey())
}

pub fn ix_heap(bytes: u32) -> Instruction {
    let mut data = vec![1u8];
    data.extend_from_slice(&bytes.to_le_bytes());
    Instruction { program_id: "ComputeBudget111111111111111111111111111111".parse().unwrap(), accounts: vec![], data }
}

// ------------------------------------------------------------------------------------------------ the list of calls

#[derive(Clone)]
enum Body {
    Call(Call, Kind),
    Chain { p: u64, e: u64, first: u8, last: u8, count: u16, x: [u8; 32], y: [u8; 32] },
    /// a call of n inputs with exactly the units the whole transaction needs (below = false) or one unit less (below = true);
    /// `limit` is the transaction's limit, the one unit already taken off
    Exact { call: Call, below: bool, limit: u32 },
    /// Step 4 of "Order of Checks" inside the syscall: a transaction limit of `pre + left`, where `pre` is what the transaction
    /// spends up to and including the call instruction (measured with a step-1 abort, which charges nothing). So `left` units
    /// remain when the syscall starts; -1 means the VM stops one instruction before the call.
    Budget { call: Call, pre: u64, left: i64 },
}
#[derive(Clone)]
struct Vector {
    name: String,
    prog: usize,
    cpi: bool,
    body: Body,
}
impl Vector {
    fn parameters(&self) -> u64 {
        match &self.body {
            Body::Call(c, _) | Body::Exact { call: c, .. } | Body::Budget { call: c, .. } => c.parameters,
            Body::Chain { p, .. } => *p,
        }
    }
    /// the transaction's compute unit limit
    fn limit(&self) -> u32 {
        match &self.body {
            Body::Exact { limit, .. } => *limit,
            Body::Budget { pre, left, .. } => (*pre as i64 + *left) as u32,
            Body::Chain { .. } => 1_400_000,
            Body::Call(..) => 400_000,
        }
    }
    fn data(&self, nonce: u64) -> Vec<u8> {
        let inner = match &self.body {
            Body::Call(c, _) | Body::Exact { call: c, .. } | Body::Budget { call: c, .. } => c.data(nonce),
            Body::Chain { p, e, first, last, count, x, y } => chain_data(nonce, *p, *e, *first, *last, *count, x, y),
        };
        if self.cpi {
            [vec![2u8], inner].concat()
        } else {
            inner
        }
    }
    /// What the proposal says this gives, with the feature active or not.
    fn want(&self, active: bool, progs: &[Prog], reference: &Reference) -> Want {
        let p = self.parameters();
        let limit = self.limit() as u64;
        // the transaction runs out at an instruction of the program: the VM's error, the whole limit consumed
        let out_at_instruction = Want::Spent { err: "ProgramFailedToComplete", log: "exceeded CUs meter", cu: limit };
        if let Body::Budget { call, pre, left } = &self.body {
            if *left < 0 {
                return out_at_instruction;
            }
            // steps 1 to 3 abort and charge nothing: the transaction spends exactly `pre`, whatever is left
            let fault = if p > 1 || (p == 1 && !active) {
                Some("Invalid parameters")
            } else if call.endianness > 1 {
                Some("Invalid endianness")
            } else if call.val_len > 12 {
                Some("InvalidLength")
            } else {
                None
            };
            if let Some(f) = fault {
                return Want::Spent { err: "ProgramFailedToComplete", log: f, cu: *pre };
            }
            let c = cost(call.val_len) as i64;
            return if *left < c {
                // step 4: fewer units than the cost: the meter goes to 0 and the call aborts with the budget error
                Want::Spent { err: "ComputationalBudgetExceeded", log: "", cu: limit }
            } else if *left == c {
                // exactly the cost: the call passes step 4 with 0 left; the program stops at its next instruction
                out_at_instruction
            } else {
                Want::Any
            };
        }
        if p > 1 || (p == 1 && !active) {
            return Want::Abort("Invalid parameters");
        }
        match &self.body {
            Body::Call(c, kind) => {
                // the deprecated loader is exempt from the alignment rule
                if progs[self.prog].loader == Loader::L1 && c.vals_mode == 2 {
                    return evaluate(c, &Kind::Value, p, reference);
                }
                evaluate(c, kind, p, reference)
            }
            Body::Chain { .. } => Want::Ok,
            Body::Exact { below, .. } => {
                if *below {
                    out_at_instruction
                } else {
                    Want::OkUnits(limit)
                }
            }
            Body::Budget { .. } => unreachable!(),
        }
    }
}

fn bn_chain(x: [u8; 32], little: bool, first: usize, last: usize, count: usize) -> [u8; 32] {
    let e = || if little { solana_poseidon::Endianness::LittleEndian } else { solana_poseidon::Endianness::BigEndian };
    let mut y = x;
    for n in first..=last {
        for _ in 0..count {
            let refs: Vec<&[u8]> = vec![&y; n];
            y = solana_poseidon::hashv(solana_poseidon::Parameters::Bn254X5, e(), &refs).unwrap().to_bytes();
        }
    }
    y
}

/// `limits`: (program, n) -> units of a whole transaction with one successful BN254 call of n inputs.
/// `pre`: (program, n) -> units a transaction of n inputs spends up to and including the call instruction.
fn vectors(progs: &[Prog], reference: &Reference, limits: &BTreeMap<(usize, u64), u32>, pre: &BTreeMap<(usize, u64), u64>) -> Vec<Vector> {
    let mut out = vec![];
    let names = ["v0", "v3", "l2", "l1"];
    // Step 4 inside the syscall, first in each round. For n = 1..12 and parameters 0 and 1: cost - 1 units left at the call
    // (must abort in step 4 with the budget error and spend the whole limit), exactly the cost (passes step 4 with 0 left);
    // for 1 and 12 inputs also 0 left, and -1 (the VM stops before the call: the control of `pre`). The faults of steps 1 to 3
    // with 0 left and with cost - 1 left: they must still end with their own error and spend exactly `pre`.
    for (pi, prog) in progs.iter().enumerate() {
        if prog.loader == Loader::L2 {
            continue;
        }
        let ins = |n: u64| (1..=n).map(int).collect::<Vec<_>>();
        let mut add = |name: String, call: Call, left: i64| {
            let pre = pre[&(pi, call.inputs.len() as u64)];
            let what = match left {
                -1 => "the VM stops one instruction before the call".to_string(),
                0 => "0 units left at the call".to_string(),
                l if l == cost(call.val_len.min(12)) as i64 => "exactly the cost left at the call".to_string(),
                l if l == cost(call.val_len.min(12)) as i64 - 1 => "cost - 1 units left at the call".to_string(),
                l => format!("{l} units left at the call"),
            };
            out.push(Vector { name: format!("{} budget {name}: {what}", names[pi]), prog: pi, cpi: false, body: Body::Budget { call, pre, left } });
        };
        for n in 1..=12u64 {
            for p in 0..2u64 {
                for left in [cost(n) as i64 - 1, cost(n) as i64] {
                    add(format!("p={p} {n} inputs"), Call::new(p, 0, &ins(n)), left);
                }
                if n == 1 || n == 12 {
                    for left in [0, -1] {
                        add(format!("p={p} {n} inputs"), Call::new(p, 0, &ins(n)), left);
                    }
                }
            }
        }
        for n in [1u64, 12] {
            for left in [0, cost(n) as i64 - 1] {
                add(format!("p=2 (step 1) {n} inputs"), Call::new(2, 0, &ins(n)), left);
            }
        }
        add("p=4294967297 (step 1, low half is 1) 12 inputs".into(), Call::new((1 << 32) + 1, 0, &ins(12)), 0);
        for p in 0..2u64 {
            for left in [0, cost(12) as i64 - 1] {
                add(format!("p={p} endianness 2 (step 2) 12 inputs"), Call::new(p, 2, &ins(12)), left);
                add(format!("p={p} 13 inputs (step 3)"), Call::new(p, 0, &ins(13)), left);
            }
        }
    }
    for (pi, prog) in progs.iter().enumerate() {
        let calls_through: &[bool] = if matches!(prog.loader, Loader::V0 | Loader::V3) { &[false, true] } else { &[false] };
        for &cpi in calls_through {
            for case in cases() {
                let ps: Vec<u64> = if case.call.parameters == 1 { vec![1, 0, 7] } else { vec![case.call.parameters] };
                for p in ps {
                    // an unknown value is sent for the ordinary calls only
                    if p == 7 && cpi {
                        continue;
                    }
                    let mut c = case.call.clone();
                    c.parameters = p;
                    out.push(Vector { name: format!("{}{} p={p} {}", names[pi], if cpi { " cpi" } else { "" }, case.name), prog: pi, cpi, body: Body::Call(c, case.kind.clone()) });
                }
            }
        }
        if prog.loader == Loader::L2 {
            continue;
        }
        // random inputs below both moduli, all input counts, both byte orders, both parameter sets
        for n in 1..=12u64 {
            for e in 0..2u64 {
                for p in 0..2u64 {
                    let inputs: Vec<Vec<u8>> = (0..n)
                        .map(|k| {
                            let x: ark_bls12_381::Fr = kit::test_scalar("traffic", pi as u64 * 1000 + n * 10 + k);
                            let mut v = fr_bytes(&x, false).to_vec();
                            v[0] = 0;
                            v[1] &= 0x0f; // below the BN254 modulus too
                            if e == 1 {
                                v.reverse();
                            }
                            v
                        })
                        .collect();
                    out.push(Vector { name: format!("{} p={p} random {n} inputs {}", names[pi], ["big-endian", "little-endian"][e as usize]), prog: pi, cpi: false, body: Body::Call(Call::new(p, e, &inputs), Kind::Value) });
                }
            }
        }
        if prog.loader == Loader::L1 {
            continue;
        }
        // the chained value through all widths, and three rounds at each width, both byte orders
        for e in 0..2u64 {
            let little = e == 1;
            let zero = [0u8; 32];
            let y1 = fr_bytes(&reference.chain(ark_bls12_381::Fr::from(0u64), 1, 12, 1), little);
            out.push(Vector { name: format!("{} p=1 chained value 1..12, {}", names[pi], ["big-endian", "little-endian"][e as usize]), prog: pi, cpi: false, body: Body::Chain { p: 1, e, first: 1, last: 12, count: 1, x: zero, y: y1 } });
            out.push(Vector { name: format!("{} p=0 chained value 1..12, {}", names[pi], ["big-endian", "little-endian"][e as usize]), prog: pi, cpi: false, body: Body::Chain { p: 0, e, first: 1, last: 12, count: 1, x: zero, y: bn_chain(zero, little, 1, 12, 1) } });
        }
        // exactly the units, and one unit less
        for n in 1..=12u64 {
            for p in 0..2u64 {
                for below in [false, true] {
                    let inputs: Vec<Vec<u8>> = (1..=n).map(int).collect();
                    let limit = limits[&(pi, n)] - below as u32;
                    out.push(Vector { name: format!("{} p={p} {n} inputs with {} units", names[pi], if below { "one unit too few" } else { "exactly enough" }), prog: pi, cpi: false, body: Body::Exact { call: Call::new(p, 0, &inputs), below, limit } });
                }
            }
        }
    }
    // the 96 test vectors of the proposal, through the first program
    let v: Value = serde_json::from_str(&fs::read_to_string(std::env::var("CT_TOP").map(PathBuf::from).unwrap_or_default().join("simd-poseidon-bls-doc/v5/assets/test-vectors.json")).unwrap()).unwrap();
    for (i, x) in v["vectors"].as_array().unwrap().iter().enumerate() {
        let inputs: Vec<Vec<u8>> = x["inputs"].as_array().unwrap().iter().map(|h| unhex(h.as_str().unwrap())).collect();
        let call = Call::new(1, (x["endianness"] == "little") as u64, &inputs);
        out.push(Vector { name: format!("v0 p=1 test vector {i} ({} inputs, {})", inputs.len(), x["endianness"].as_str().unwrap_or("")), prog: 0, cpi: false, body: Body::Call(call, Kind::Value) });
    }
    out
}

// ------------------------------------------------------------------------------------------------ traffic

struct Sent {
    vector: usize,
    round: u32,
    sig: String,
}

fn instructions(v: &Vector, progs: &[Prog], lane: usize, nonce: u64) -> Vec<Instruction> {
    let prog = &progs[v.prog];
    let mut accounts = vec![AccountMeta::new(prog.rec[lane], false), AccountMeta::new_readonly(prog.ro, false)];
    if v.cpi {
        accounts.push(AccountMeta::new_readonly(prog.id, false));
    }
    vec![ix_cu_limit(v.limit()), ix_heap(65536), Instruction { program_id: prog.id, accounts, data: v.data(nonce) }]
}

fn judge(w: &Want, l: &Landed) -> bool {
    let r = returned(&l.ret);
    match w {
        Want::Hash(h) => l.err.is_none() && r.is_some_and(|r| r.0 == 0 && r.1 == *h),
        Want::One { untouched } => l.err.is_none() && r.is_some_and(|r| r.0 == 1 && (!untouched || r.1 == "aa".repeat(32))),
        Want::Abort(t) => l.err.is_some() && l.why().contains(t),
        Want::Ok => l.err.is_none(),
        Want::OkUnits(cu) => l.err.is_none() && l.cu == *cu,
        Want::Fail(t) => l.err.is_some() && l.logs.join("\n").contains(t),
        Want::Spent { err, log, cu } => l.err.as_deref().is_some_and(|e| e.contains(err)) && l.logs.join("\n").contains(log) && l.cu == *cu,
        Want::Any => true,
    }
}

fn traffic(dir: &Path, addrs: &[String], before: u32, after: u32, activate: bool) -> bool {
    let run = Run::new(dir, "traffic");
    let reference = Reference::load(&fs::read_to_string(run.top.join("simd-poseidon-bls-doc/v5/assets/bls12381_x5_params.txt")).unwrap());
    std::env::set_var("CT_TOP", &run.top);
    let rpcs: Vec<Rpc> = addrs.iter().map(|a| Rpc::new(a)).collect();
    let rpc = &rpcs[0];
    let payer = read_key(&dir.join("payer.json"));
    let feature = feature_keypair().pubkey();
    let names = nodes(dir);
    run.head(&format!("cluster {:?}; transactions sent through {addrs:?}", names.iter().map(|n| format!("{} {} {}", n.0, n.1, n.2)).collect::<Vec<_>>()));
    if let Err(e) = (|| -> Result<(), String> {
        // wait for the cluster
        let t = Instant::now();
        while rpc.slot("finalized").unwrap_or(0) < 8 {
            if t.elapsed() > Duration::from_secs(180) {
                return Err("the cluster does not finalize".into());
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        run.say(&format!("version {}", rpc.call("getVersion", json!([]))?));
        run.check("the feature account does not exist before the test", rpc.account(&feature).is_none(), &feature.to_string());

        // ------------------------------------------------ programs and accounts
        run.head("programs");
        let so = |d: &str| run.top.join(format!("simd-poseidon-bls-coverage/clients-together/{d}/probe2.so"));
        let v0 = deploy(&run, rpc, &dir.join("payer.json"), &so("sbf-v0"))?;
        let v3 = deploy(&run, rpc, &dir.join("payer.json"), &so("sbf-v3"))?;
        let e2e = deploy(&run, rpc, &dir.join("payer.json"), &run.top.join("simd-poseidon-bls-e2e/sbf-out/e2e_program.so"))?;
        let l2 = read_key(&dir.join("loader2.json")).pubkey();
        let l1 = read_key(&dir.join("loader1.json")).pubkey();
        let mut progs = vec![];
        for (loader, id) in [(Loader::V0, v0), (Loader::V3, v3), (Loader::L2, l2), (Loader::L1, l1)] {
            let mut keys = vec![];
            let mut ixs = vec![];
            for _ in 0..=LANES {
                let k = Keypair::new();
                ixs.push(ix_create_account(&payer.pubkey(), &k.pubkey(), 10_000_000, 128, &id));
                keys.push(k);
            }
            let refs: Vec<&Keypair> = keys.iter().collect();
            let l = send(rpc, &payer, &ixs, &refs)?;
            if let Some(e) = l.err {
                return Err(format!("records of {loader:?}: {e}"));
            }
            let ro = keys.pop().unwrap().pubkey();
            progs.push(Prog { loader, id, rec: keys.iter().map(|k| k.pubkey()).collect(), ro });
        }
        run.say(&format!("loader v2 program {l2}, loader v1 program {l1} (both in genesis); {LANES} writable records and one read-only record per program"));
        // fee payers, one per lane
        let mut lanes = vec![];
        for _ in 0..LANES {
            let k = Keypair::new();
            let l = send(rpc, &payer, &[ix_transfer(&payer.pubkey(), &k.pubkey(), 1_000_000_000_000)], &[])?;
            if l.err.is_some() {
                return Err("funding".into());
            }
            lanes.push(k);
        }

        // ------------------------------------------------ the units each call needs
        let mut limits = BTreeMap::new();
        let mut pre: BTreeMap<(usize, u64), u64> = BTreeMap::new();
        for (pi, prog) in progs.iter().enumerate() {
            if prog.loader == Loader::L2 {
                continue;
            }
            // p = 0, n = 1..12: a whole successful transaction; p = 2, n = 1..13: a step-1 abort, which charges nothing, so it
            // spends what comes before the syscall (the program does not branch on the value of `parameters`)
            let shapes: Vec<(u64, u64)> = (1..=12u64).map(|n| (0, n)).chain((1..=13u64).map(|n| (2, n))).collect();
            let ixs: Vec<Vec<Instruction>> = shapes
                .iter()
                .map(|&(p, n)| {
                    let v = Vector { name: String::new(), prog: pi, cpi: false, body: Body::Call(Call::new(p, 0, &(1..=n).map(int).collect::<Vec<_>>()), Kind::Value) };
                    let mut ixs = instructions(&v, &progs, 0, 0);
                    ixs[0] = ix_cu_limit(1_400_000);
                    ixs
                })
                .collect();
            let landed = send_many(rpc, &lanes[0], &ixs)?;
            for (&(p, n), l) in shapes.iter().zip(&landed) {
                if p == 0 {
                    if l.err.is_some() {
                        return Err(format!("measuring {:?} with {n} inputs: {}", prog.loader, l.outcome()));
                    }
                    limits.insert((pi, n), l.cu as u32);
                } else {
                    if !l.why().contains("Invalid parameters") {
                        return Err(format!("measuring the step-1 abort of {:?} with {n} inputs: {}", prog.loader, l.outcome()));
                    }
                    pre.insert((pi, n), l.cu);
                }
            }
        }
        run.say(&format!("units of a whole transaction with one BN254 call, measured: {:?}", limits.iter().map(|((p, n), u)| format!("{:?}/{n}:{u}", progs[*p].loader)).collect::<Vec<_>>().join(" ")));
        run.say("     (with one unit less the same transaction must fail, and with p = 1 it must need exactly the same units: the \"Exact\" calls below)");
        run.say(&format!("units spent up to and including the call instruction (a step-1 abort, parameters = 2), measured: {:?}", pre.iter().map(|((p, n), u)| format!("{:?}/{n}:{u}", progs[*p].loader)).collect::<Vec<_>>().join(" ")));
        run.say("     (the \"budget\" calls below set the limit to that plus the units they leave at the call; -1 must stop before the call)");
        let list = vectors(&progs, &reference, &limits, &pre);
        run.say(&format!("{} calls in the list, {} of them budget calls", list.len(), list.iter().filter(|v| matches!(v.body, Body::Budget { .. })).count()));

        // ------------------------------------------------ the end-to-end flows, gate off
        run.head("end-to-end program, gate off");
        let bn = flow::jobs::<kit::Bn>(&run, 1);
        let bls = flow::jobs::<kit::Bls>(&run, 1);
        let tree_bn = flow::new_tree::<kit::Bn>(rpc, &payer, &e2e)?;
        // the end-to-end transactions, as rows of txs.tsv: (name, parameters, what it gives once active, the transaction)
        let mut e2e_rows: Vec<(&str, u64, &str, Landed)> = vec![];
        let l = flow::transact::<kit::Bn>(rpc, &payer, &e2e, &tree_bn, &bn[0], 157_000)?;
        e2e_rows.push(("e2e BN254 flow", 0, "Ok", l.clone()));
        let ok = l.err.is_none() && flow::root_of::<kit::Bn>(rpc, &tree_bn, &bn[0].root_after).1;
        run.check("BN254: Groth16 proof and two leaves in one transaction", ok, &format!("{}, slot {}, {} CU", l.outcome(), l.slot, l.cu));
        let tree_bls = flow::new_tree::<kit::Bls>(rpc, &payer, &e2e)?;
        let l = flow::transact::<kit::Bls>(rpc, &payer, &e2e, &tree_bls, &bls[0], 157_000)?;
        e2e_rows.push(("e2e BLS12-381 flow, gate off", 1, "Ok", l.clone()));
        run.check("BLS12-381: the same flow fails while the gate is off", l.why().contains("Invalid parameters"), &format!("{}, slot {}", l.outcome(), l.slot));

        // ------------------------------------------------ rounds
        let sent: Mutex<Vec<Sent>> = Mutex::new(vec![]);
        let mut nonce = 1u64;
        // the calls `which` once each; round numbers from 1000 on are catch-up rounds
        let mut send_round = |round: u32, which: &[usize]| -> Result<(), String> {
            let t = Instant::now();
            let mut bh = rpc.blockhash()?;
            let mut at = Instant::now();
            for &i in which {
                let v = &list[i];
                if at.elapsed() > Duration::from_secs(2) {
                    bh = rpc.blockhash()?;
                    at = Instant::now();
                }
                let lane = (i + round as usize) % LANES;
                nonce += 1;
                let (w, sig) = wire(&instructions(v, &progs, lane, nonce), &lanes[lane], &[], &bh);
                let r = &rpcs[(i + round as usize) % rpcs.len()];
                if r.send_wire(&w).is_ok() || rpc.send_wire(&w).is_ok() {
                    sent.lock().unwrap().push(Sent { vector: i, round, sig });
                }
                std::thread::sleep(Duration::from_millis(6));
            }
            run.say(&format!("round {round}: {} transactions sent in {:.1} s, now slot {}", which.len(), t.elapsed().as_secs_f32(), rpc.slot("confirmed").unwrap_or(0)));
            Ok(())
        };
        // Every landed transaction is read back soon: this RPC node answered getTransaction only for about the last 300 slots.
        let got: Mutex<BTreeMap<String, Landed>> = Mutex::new(BTreeMap::new());
        let collect = |sent: &Mutex<Vec<Sent>>| -> Result<(), String> {
            let open: Vec<String> = { let g = got.lock().unwrap(); sent.lock().unwrap().iter().filter(|s| !g.contains_key(&s.sig)).map(|s| s.sig.clone()).collect() };
            let st = rpc.landed(&open)?;
            for (sig, s) in open.iter().zip(st) {
                if s.is_some() {
                    if let Some(l) = rpc.transaction(sig) {
                        got.lock().unwrap().insert(sig.clone(), l);
                    }
                }
            }
            Ok(())
        };
        // the calls that have not landed yet in the rounds from `from` on
        let missing = |from: u32, sent: &Mutex<Vec<Sent>>| -> Result<Vec<usize>, String> {
            collect(sent)?;
            let g = got.lock().unwrap();
            let done: BTreeSet<usize> = sent.lock().unwrap().iter().filter(|s| s.round >= from && g.contains_key(&s.sig)).map(|s| s.vector).collect();
            Ok((0..list.len()).filter(|i| !done.contains(i)).collect())
        };
        let everything: Vec<usize> = (0..list.len()).collect();
        // transactions sent in the first epoch were dropped in large numbers (see ../../README.md): start in the second
        let first_epoch = rpc.epoch_info()?["slotsInEpoch"].as_u64().unwrap_or(256);
        wait_until(rpc, first_epoch + 8)?;
        run.head(&format!("{} calls per round, from slot {}", list.len(), rpc.slot("confirmed")?));
        let mut round = 0;
        for _ in 0..before {
            send_round(round, &everything)?;
            collect(&sent)?;
            round += 1;
        }
        let mut catchup = 1000;
        for _ in 0..4 {
            std::thread::sleep(Duration::from_secs(6));
            let m = missing(0, &sent)?;
            if m.is_empty() {
                break;
            }
            send_round(catchup, &m)?;
            catchup += 1;
        }
        let mut boundary = u64::MAX;
        if activate {
            let f = feature_keypair();
            let l = send(rpc, &payer, &ixs_activate(&payer.pubkey(), &f.pubkey(), 1_000_000), &[&f])?;
            if let Some(e) = &l.err {
                return Err(format!("activation: {e}"));
            }
            let e = rpc.epoch_info()?;
            let (abs, idx, n) = (e["absoluteSlot"].as_u64().unwrap(), e["slotIndex"].as_u64().unwrap(), e["slotsInEpoch"].as_u64().unwrap());
            boundary = abs - idx + n;
            run.say(&format!("activation transaction {} signed by the feature's key landed in slot {}; the epoch ends before slot {boundary}", l.sig, l.slot));
            // whole rounds while one still ends well before the boundary (a round takes about 25 slots)
            while rpc.slot("processed")? + 45 < boundary {
                send_round(round, &everything)?;
                collect(&sent)?;
                round += 1;
            }
            // The boundary itself: from six slots before it to three after it, the correct calls with random inputs (parameters
            // 1 and 0) and the budget calls of the first program, sent without a pause and without reading any result in
            // between (results are read afterwards; the node keeps them for about 300 slots).
            let burst: Vec<usize> = (0..list.len())
                .filter(|&i| {
                    let v = &list[i];
                    v.prog == 0
                        && !v.cpi
                        && (v.name.contains(" random ") || matches!(v.body, Body::Budget { ref call, left, .. } if call.parameters < 2 && call.endianness == 0 && call.val_len <= 12 && left >= cost(call.val_len) as i64 - 1))
                })
                .collect();
            // interleaved, a random call then a budget call: sent in list order (as in run agave-ledger5) a whole slot could
            // hold budget calls only
            let (b, r): (Vec<usize>, Vec<usize>) = burst.iter().partition(|&&i| matches!(list[i].body, Body::Budget { .. }));
            let burst: Vec<usize> = (0..b.len().max(r.len())).flat_map(|k| [r.get(k), b.get(k)]).flatten().copied().collect();
            while rpc.slot("processed")? + 6 < boundary {
                std::thread::sleep(Duration::from_millis(100));
            }
            let (t, from) = (Instant::now(), rpc.slot("processed")?);
            let mut k = 0;
            while rpc.slot("processed")? < boundary + 3 && t.elapsed() < Duration::from_secs(40) {
                send_round(3000 + k, &burst)?;
                k += 1;
            }
            run.say(&format!("boundary burst: {k} times {} calls, from slot {from} to {}", burst.len(), rpc.slot("processed")?));
        }
        let after_from = round;
        for _ in 0..after {
            send_round(round, &everything)?;
            collect(&sent)?;
            round += 1;
        }
        for _ in 0..4 {
            std::thread::sleep(Duration::from_secs(6));
            let m = missing(after_from, &sent)?;
            if m.is_empty() {
                break;
            }
            send_round(catchup, &m)?;
            catchup += 1;
        }
        // After activation every call must land in a block of each client that holds stake: send the ones still missing
        // for a client while that client leads, a few at a time, for at most ten minutes.
        let staked: BTreeSet<char> = names.iter().filter_map(|n| n.1.chars().next()).filter(|c| c.is_ascii_uppercase()).collect();
        if activate && staked.len() > 1 {
            let client_of = |id: &str| names.iter().find(|x| x.2.to_string() == id).and_then(|x| x.1.chars().next());
            let t = Instant::now();
            let mut filled = 0;
            while t.elapsed() < Duration::from_secs(600) {
                collect(&sent)?;
                let mut have: BTreeMap<usize, BTreeSet<char>> = BTreeMap::new();
                let lead: BTreeMap<u64, char> = {
                    let g = got.lock().unwrap();
                    let slots: BTreeSet<u64> = g.values().map(|l| l.slot).filter(|s| *s >= boundary).collect();
                    let (lo, hi) = (slots.iter().next().copied().unwrap_or(boundary), slots.iter().last().copied().unwrap_or(boundary));
                    let v = rpc.call("getSlotLeaders", json!([lo, (hi - lo + 1).min(5000)]))?;
                    v.as_array().cloned().unwrap_or_default().iter().enumerate().filter_map(|(k, id)| Some((lo + k as u64, client_of(id.as_str()?)?))).collect()
                };
                {
                    let g = got.lock().unwrap();
                    for s in sent.lock().unwrap().iter() {
                        if let Some(l) = g.get(&s.sig) {
                            if let Some(c) = lead.get(&l.slot) {
                                if l.slot >= boundary {
                                    have.entry(s.vector).or_default().insert(*c);
                                }
                            }
                        }
                    }
                }
                let now = rpc.slot("processed")?;
                let next = rpc.call("getSlotLeaders", json!([now, 3]))?;
                let ids: Vec<Option<char>> = next.as_array().cloned().unwrap_or_default().iter().map(|id| id.as_str().and_then(client_of)).collect();
                let Some(Some(c)) = ids.first().copied() else { continue };
                if ids.iter().any(|x| *x != Some(c)) {
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                }
                let want: Vec<usize> = (0..list.len()).filter(|i| !have.get(i).is_some_and(|h| h.contains(&c))).take(24).collect();
                let left: usize = staked.iter().map(|k| (0..list.len()).filter(|i| !have.get(i).is_some_and(|h| h.contains(k))).count()).sum();
                if left == 0 {
                    break;
                }
                if !want.is_empty() {
                    send_round(2000 + filled, &want)?;
                    filled += 1;
                }
                std::thread::sleep(Duration::from_millis(400));
            }
        }
        std::thread::sleep(Duration::from_secs(8));
        let active_at = if activate {
            let s = rpc.account(&feature).map(|(d, _)| (d.len() == 9 && d[0] == 1).then(|| u64::from_le_bytes(d[1..9].try_into().unwrap()))).flatten();
            run.check("the feature became active in the first slot of the next epoch", s == Some(boundary), &format!("activated_at {s:?}, boundary {boundary}"));
            s.unwrap_or(boundary)
        } else {
            u64::MAX
        };

        // ------------------------------------------------ the end-to-end flows, gate on
        if activate {
            run.head("end-to-end program, gate on");
            let l = flow::transact::<kit::Bls>(rpc, &payer, &e2e, &tree_bls, &bls[0], 157_001)?;
            e2e_rows.push(("e2e BLS12-381 flow, gate on", 1, "Ok", l.clone()));
            let (root, same) = flow::root_of::<kit::Bls>(rpc, &tree_bls, &bls[0].root_after);
            run.check("BLS12-381: Groth16 proof and two leaves in one transaction, root equal to the reference", l.err.is_none() && same, &format!("{}, slot {}, {} CU, root {}...", l.outcome(), l.slot, l.cu, &root[..16]));
        }

        // ------------------------------------------------ what became of every transaction
        run.head("results");
        collect(&sent)?;
        let sent = sent.into_inner().unwrap();
        let got = got.into_inner().unwrap();
        let leaders: BTreeMap<u64, String> = {
            let last = rpc.slot("confirmed")?;
            let mut m = BTreeMap::new();
            let mut s = 0;
            while s <= last {
                let n = (last - s + 1).min(1000);
                if let Ok(v) = rpc.call("getSlotLeaders", json!([s, n])) {
                    for (k, id) in v.as_array().cloned().unwrap_or_default().iter().enumerate() {
                        let id = id.as_str().unwrap_or("");
                        let who = names.iter().find(|x| x.2.to_string() == id).map(|x| format!("{} {}", x.0, x.1)).unwrap_or("?".into());
                        m.insert(s + k as u64, who);
                    }
                }
                s += n;
            }
            m
        };
        let mut tsv = String::from("round\tvector\tsignature\tslot\tleader\tactive\terr\tcu\tfee\treturn\twant\tok\tparameters\twant_if_active\tlimit\n");
        let (mut landed, mut good, mut bad) = (0, 0, vec![]);
        // vector -> (landed before, landed after, clients that led a block with it after activation)
        let mut cover: BTreeMap<usize, (u32, u32, BTreeSet<char>)> = BTreeMap::new();
        let mut gated = (0, 0, 0, 0); // p=1 correct calls: (failed before, ok before, failed after, ok after)
        for s in sent.iter() {
            let Some(l) = got.get(&s.sig).cloned() else { continue };
            landed += 1;
            let v = &list[s.vector];
            let active = l.slot >= active_at;
            let w = v.want(active, &progs, &reference);
            let ok = judge(&w, &l);
            if ok {
                good += 1;
            } else if bad.len() < 30 {
                bad.push(format!("{} | slot {} active {active} | wanted {w:?} | got {} {:?}", v.name, l.slot, l.outcome(), returned(&l.ret)));
            }
            let who = leaders.get(&l.slot).cloned().unwrap_or("?".into());
            let c = cover.entry(s.vector).or_default();
            if active {
                c.1 += 1;
                c.2.insert(who.chars().nth(3).unwrap_or('?'));
            } else {
                c.0 += 1;
            }
            if v.parameters() == 1 && matches!(v.want(true, &progs, &reference), Want::Hash(_) | Want::Ok) {
                match (active, l.err.is_none()) {
                    (false, false) => gated.0 += 1,
                    (false, true) => gated.1 += 1,
                    (true, false) => gated.2 += 1,
                    (true, true) => gated.3 += 1,
                }
            }
            writeln!(tsv, "{}\t{}\t{}\t{}\t{who}\t{active}\t{}\t{}\t{}\t{}\t{w:?}\t{ok}\t{}\t{:?}\t{}", s.round, v.name, s.sig, l.slot, l.err.clone().unwrap_or_default(), l.cu, l.fee, hex(&l.ret), v.parameters(), v.want(true, &progs, &reference), v.limit()).unwrap();
        }
        for (name, p, wa, l) in &e2e_rows {
            writeln!(tsv, "e2e\t{name}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t-\t-\t{p}\t{wa}\t-", l.sig, l.slot, leaders.get(&l.slot).cloned().unwrap_or("?".into()), l.slot >= active_at, l.err.clone().unwrap_or_default(), l.cu, l.fee, hex(&l.ret)).unwrap();
        }
        fs::write(dir.join("txs.tsv"), &tsv).unwrap();
        run.check("every landed transaction ends as the proposal says (outcome, return value, output, and units where predicted)", bad.is_empty() && landed > 0, &format!("{good} of {landed} landed ({} sent)", sent.len()));
        for b in &bad {
            run.say(&format!("     {b}"));
        }
        // what is checked how, for the README
        let mut by_want: BTreeMap<String, (u32, BTreeSet<usize>)> = BTreeMap::new();
        for s in sent.iter() {
            let Some(l) = got.get(&s.sig) else { continue };
            let w = list[s.vector].want(l.slot >= active_at, &progs, &reference);
            let k = match w {
                Want::Any => "Any: no prediction, only the two clients are compared".to_string(),
                Want::Abort("") => "Abort(\"\"): any abort".to_string(),
                Want::Fail("") => "Fail(\"\"): any failure".to_string(),
                Want::Spent { .. } | Want::OkUnits(_) => "error or success and the exact units".to_string(),
                _ => "outcome, return value, output".to_string(),
            };
            let e = by_want.entry(k).or_default();
            e.0 += 1;
            e.1.insert(s.vector);
        }
        for (k, (n, calls)) in &by_want {
            run.say(&format!("     judged by {k}: {n} transactions, {} different calls", calls.len()));
        }
        let budget_errs: BTreeMap<String, u32> = sent.iter().filter(|s| matches!(list[s.vector].body, Body::Budget { .. })).filter_map(|s| got.get(&s.sig)).fold(BTreeMap::new(), |mut m, l| {
            *m.entry(l.err.clone().unwrap_or("ok".into())).or_default() += 1;
            m
        });
        run.check("budget calls landed, and some ended with the budget error of step 4", budget_errs.keys().any(|e| e.contains("ComputationalBudgetExceeded")), &format!("{budget_errs:?}"));
        if activate {
            let (ok, detail) = gate_rows(&tsv, active_at);
            run.check("the gate at the boundary: correct calls with parameters = 1 fail in the slot before activation and succeed in its slot", ok, &detail);
        }
        let missing_before: Vec<&str> = list.iter().enumerate().filter(|(i, _)| cover.get(i).map(|c| c.0).unwrap_or(0) == 0).map(|(_, v)| v.name.as_str()).collect();
        run.check("every call landed at least once before activation", missing_before.is_empty(), &format!("{} of {} calls never landed before: {:?}", missing_before.len(), list.len(), &missing_before[..missing_before.len().min(8)]));
        if activate {
            let missing_after: Vec<&str> = list.iter().enumerate().filter(|(i, _)| cover.get(i).map(|c| c.1).unwrap_or(0) == 0).map(|(_, v)| v.name.as_str()).collect();
            run.check("every call landed at least once after activation", missing_after.is_empty(), &format!("{} of {} never landed after: {:?}", missing_after.len(), list.len(), &missing_after[..missing_after.len().min(8)]));
            let clients: BTreeSet<char> = names.iter().filter_map(|n| n.1.chars().next()).filter(|c| c.is_ascii_uppercase()).collect();
            if clients.len() > 1 {
                let both = cover.values().filter(|c| c.2.contains(&'A') && c.2.contains(&'F')).count();
                run.check("after activation, every call landed in a block of each client", both == list.len(), &format!("{both} of {} calls in blocks led by both Agave and Firedancer", list.len()));
            }
            run.check("correct calls with parameters = 1: all fail before activation, all succeed from it on", gated.1 == 0 && gated.2 == 0 && gated.0 > 0 && gated.3 > 0, &format!("before: {} failed, {} succeeded; from slot {active_at}: {} failed, {} succeeded", gated.0, gated.1, gated.2, gated.3));
            // who made the blocks
            let last = rpc.slot("finalized")?;
            let blocks = rpc.blocks(1, last)?;
            let mut made: BTreeMap<(bool, String), u32> = BTreeMap::new();
            for b in &blocks {
                *made.entry((*b >= active_at, leaders.get(b).cloned().unwrap_or("?".into()))).or_default() += 1;
            }
            let led = |after: bool, c: char| made.iter().filter(|((a, w), _)| *a == after && w.chars().nth(3) == Some(c)).map(|(_, n)| *n).sum::<u32>();
            let staked: BTreeSet<char> = names.iter().filter_map(|n| n.1.chars().next()).filter(|c| c.is_ascii_uppercase()).collect();
            let all_lead = staked.iter().all(|c| led(false, *c) > 0 && led(true, *c) > 0);
            run.check("every staked client produced finalized blocks before and after activation", all_lead, &format!("finalized blocks by leader, before and from slot {active_at}: {made:?}"));
        }
        Ok(())
    })() {
        run.check("the run", false, &e);
    }
    run.end()
}

// ------------------------------------------------------------------------------------------------ bank hashes

/// slot -> bank hashes this node froze it with
fn agave_banks(log: &Path) -> BTreeMap<u64, BTreeSet<String>> {
    let mut out: BTreeMap<u64, BTreeSet<String>> = BTreeMap::new();
    for l in String::from_utf8_lossy(&fs::read(log).unwrap_or_default()).lines() {
        if let Some((_, rest)) = l.split_once("bank frozen: ") {
            let w: Vec<&str> = rest.split(' ').collect();
            if let (Ok(slot), Some(hash)) = (w[0].parse::<u64>(), w.get(2)) {
                out.entry(slot).or_default().insert(hash.to_string());
            }
        }
    }
    out
}
/// From the events of a Firedancer node (BLOCK lines) and, for replayed blocks, its log.
fn fd_banks(events: &Path, log: &Path) -> (BTreeMap<u64, BTreeSet<String>>, BTreeSet<u64>, BTreeSet<u64>) {
    let (mut out, mut led, mut dead): (BTreeMap<u64, BTreeSet<String>>, BTreeSet<u64>, BTreeSet<u64>) = Default::default();
    for l in String::from_utf8_lossy(&fs::read(events).unwrap_or_default()).lines() {
        let w: Vec<&str> = l.split(' ').collect();
        if w.first() == Some(&"BLOCK") && w.len() >= 5 {
            let slot: u64 = w[1].parse().unwrap_or(0);
            if w[4] == "dead=true" {
                dead.insert(slot);
            } else if w[2] != "11111111111111111111111111111111" {
                out.entry(slot).or_default().insert(w[2].to_string());
            }
            if w[3] == "leader=true" {
                led.insert(slot);
            }
        }
    }
    for l in String::from_utf8_lossy(&fs::read(log).unwrap_or_default()).lines() {
        if let Some((_, rest)) = l.split_once("[replay_block_complete]: slot ") {
            // slot N: bank hash matches, footer declares A, executed B
            let w: Vec<&str> = rest.split(' ').collect();
            if let (Ok(slot), Some(hash)) = (w[0].trim_end_matches(':').parse::<u64>(), w.last()) {
                out.entry(slot).or_default().insert(hash.trim_end_matches('.').to_string());
            }
        }
    }
    (out, led, dead)
}

fn banks(dir: &Path) -> bool {
    let run = Run::new(dir, "banks");
    let names = nodes(dir);
    // (label, build, slot -> hashes, lines that refuse a block, slots ruled dead)
    let mut per: Vec<(String, String, BTreeMap<u64, BTreeSet<String>>, Vec<String>, BTreeSet<u64>)> = vec![];
    for (i, (n, kind, _)) in names.iter().enumerate() {
        let d = dir.join(format!("n{i}"));
        let build = fs::read_to_string(d.join("build")).unwrap_or_default().trim().to_string();
        let label = format!("{n} {}{build}", &kind[..1]);
        if kind.to_uppercase().starts_with('A') {
            let log = d.join("agave.log");
            let refused = String::from_utf8_lossy(&fs::read(&log).unwrap_or_default()).lines().filter(|l| l.contains("leader said the bank hash") || l.contains("bank hash mismatch") || l.contains("panicked")).map(|l| l[..l.len().min(300)].to_string()).collect();
            per.push((label.clone(), build, agave_banks(&log), refused, BTreeSet::new()));
        } else {
            let log = d.join("fd.log");
            let text = String::from_utf8_lossy(&fs::read(&log).unwrap_or_default()).into_owned();
            // a block whose footer disagrees: the hash this node executed is not a hash it froze
            let mut m: BTreeMap<u64, BTreeSet<String>> = BTreeMap::new();
            for l in text.lines() {
                if let Some((_, rest)) = l.split_once("[replay_block_complete]: slot ") {
                    let w: Vec<&str> = rest.split(' ').collect();
                    // "slot N: bank hash matches, footer declares A, executed B" or "slot N: bank hash mismatch, footer declares A but executed B."
                    if rest.contains("bank hash matches") || rest.contains("bank hash mismatch") {
                        let executed = rest.split("executed ").nth(1).and_then(|x| x.split_whitespace().next()).map(|x| x.trim_end_matches('.').to_string());
                        if let (Ok(slot), Some(hash)) = (w[0].trim_end_matches(':').parse::<u64>(), executed) {
                            m.entry(slot).or_default().insert(hash);
                        }
                    }
                }
            }
            let (ev, led, dead) = fd_banks(&d.join("events.txt"), Path::new("/nonexistent"));
            for (s, h) in ev {
                if !dead.contains(&s) {
                    m.entry(s).or_default().extend(h);
                }
            }
            let refused = text.lines().filter(|l| l.contains("bank hash mismatch") || l.contains("HARD FORK") || l.contains("CRIT ")).map(|l| l[l.len().saturating_sub(260)..].to_string()).collect();
            run.say(&format!("{label}: {} slots with a bank hash, {} of them led by it, {} blocks it ruled dead {:?}", m.len(), led.len(), dead.len(), dead.iter().take(10).collect::<Vec<_>>()));
            per.push((label.clone(), build, m, refused, dead));
        }
    }
    let all: BTreeSet<u64> = per.iter().flat_map(|p| p.2.keys().copied()).collect();
    let mut tsv = format!("slot\t{}\n", per.iter().map(|p| p.0.clone()).collect::<Vec<_>>().join("\t"));
    // the patched nodes
    let pn: Vec<usize> = (0..per.len()).filter(|i| per[*i].1 == "P").collect();
    let (mut compared, mut differ, mut first, mut every) = (0, 0, None, 0);
    let mut truth: BTreeMap<u64, String> = BTreeMap::new();
    for s in &all {
        writeln!(tsv, "{s}\t{}", per.iter().map(|p| p.2.get(s).map(|x| x.iter().cloned().collect::<Vec<_>>().join("+")).unwrap_or_default()).collect::<Vec<_>>().join("\t")).unwrap();
        let present: Vec<&BTreeSet<String>> = pn.iter().filter_map(|i| per[*i].2.get(s)).collect();
        let u: BTreeSet<&String> = present.iter().flat_map(|x| x.iter()).collect();
        if u.len() == 1 {
            truth.insert(*s, u.iter().next().unwrap().to_string());
        }
        if present.len() >= 2 {
            compared += 1;
            every += (present.len() == pn.len()) as u32;
            if u.len() != 1 {
                differ += 1;
                first = first.or(Some(*s));
            }
        }
    }
    fs::write(dir.join("banks.tsv"), tsv).unwrap();
    let pl: Vec<String> = pn.iter().map(|i| per[*i].0.clone()).collect();
    // Coverage: from the first to the last slot with a test transaction, every slot that any patched node froze must have been
    // frozen by every patched node. (Until the fix of 8 December this was not required: differ == 0 && compared > 100.)
    let tx_slots: Vec<u64> = fs::read_to_string(dir.join("txs.tsv")).unwrap_or_default().lines().skip(1).filter_map(|l| l.split('\t').nth(3)?.parse().ok()).collect();
    let (lo, hi) = (tx_slots.iter().min().copied().unwrap_or(1), tx_slots.iter().max().copied().unwrap_or(0));
    let (mut in_range, mut missing) = (0, vec![]);
    for s in all.iter().filter(|s| **s >= lo && **s <= hi) {
        if !pn.iter().any(|i| per[*i].2.contains_key(s)) {
            continue;
        }
        in_range += 1;
        for i in &pn {
            if !per[*i].2.contains_key(s) {
                missing.push(format!("{} lacks {s}", per[*i].0));
            }
        }
    }
    run.check(
        &format!("the patched nodes {pl:?} freeze every slot with one bank hash, and each of them every slot from the first to the last test transaction"),
        differ == 0 && compared > 100 && in_range > 0 && missing.is_empty(),
        &format!("{} slots seen, {compared} frozen by two or more of them, {every} by all {}, {differ} differ, first {first:?}; slots {lo} to {hi} (first and last test transaction): {in_range} frozen, {} missing {:?}", all.len(), pn.len(), missing.len(), &missing[..missing.len().min(10)]),
    );
    let refused: Vec<String> = pn.iter().flat_map(|i| per[*i].3.iter().map(|l| format!("{}: {l}", per[*i].0))).collect();
    run.check("no patched node logs a bank hash mismatch or a panic", refused.is_empty(), &format!("{} lines", refused.len()));
    for l in refused.iter().take(6) {
        run.say(&format!("     {l}"));
    }
    // the controls: each must leave the chain at the slot the landed transactions predict
    for (label, build, m, refused, dead) in per.iter().filter(|p| p.1 != "P") {
        let mut leave = None;
        for (s, h) in &truth {
            match m.get(s) {
                Some(x) if x.len() == 1 && x.contains(h) => {}
                Some(_) => {
                    leave = Some(*s);
                    break;
                }
                None if dead.contains(s) => {
                    leave = Some(*s);
                    break;
                }
                None => {}
            }
        }
        let p = predict(dir, build, &truth);
        let ok = matches!((leave, p), (Some(f), Some((lo, hi))) if f >= lo && f <= hi);
        let last = m.keys().max().copied().unwrap_or(0);
        run.check(&format!("control {label}: leaves the chain where the transactions say"), ok, &format!("first slot it does not freeze with the cluster's hash: {leave:?}, predicted {p:?}; last slot it froze {last}; {} lines refuse a block", refused.len()));
        for l in refused.iter().take(1) {
            run.say(&format!("     {l}"));
        }
    }
    run.end()
}

// ------------------------------------------------------------------------------------------------ per transaction

/// Agave's error as Firedancer names it: (txn_err, exec_err, custom)
fn agave_err(e: &str) -> (String, String, String) {
    if e.is_empty() {
        return ("success".into(), "success".into(), "4294967295".into());
    }
    let v: Value = serde_json::from_str(e).unwrap_or(Value::Null);
    if let Some(ie) = v.get("InstructionError") {
        let x = &ie[1];
        if let Some(c) = x.get("Custom") {
            return ("instruction_error".into(), "custom_err".into(), c.to_string());
        }
        let name = x.as_str().unwrap_or("?");
        let fd = match name {
            "ProgramFailedToComplete" => "program_failed_to_complete",
            "ComputationalBudgetExceeded" => "compute_budget_exceeded",
            "InvalidArgument" => "invalid_arg",
            "InvalidInstructionData" => "invalid_instr_data",
            "AccountDataTooSmall" => "acc_data_too_small",
            "ReadonlyDataModified" => "readonly_data_modified",
            "ExternalAccountDataModified" => "external_data_modified",
            "InvalidRealloc" => "invalid_realloc",
            "AccountDataSizeChanged" => "acc_data_size_changed",
            "MissingAccount" => "missing_acc",
            other => other,
        };
        return ("instruction_error".into(), fd.into(), "4294967295".into());
    }
    (e.to_string(), "?".into(), "?".into())
}

fn results(dir: &Path, one: Option<(&Path, &str)>) -> bool {
    let run = Run::new(dir, &format!("results{}", one.map(|o| format!("-{}", o.1)).unwrap_or_default()));
    let mut names = nodes(dir);
    if one.is_some() {
        names = vec![("replay".into(), "F".into(), Pubkey::default())];
    }
    let text = fs::read_to_string(dir.join("txs.tsv")).unwrap_or_default();
    // signature -> (vector, err, cu, fee, active, parameters)
    let mut agave: BTreeMap<String, (String, String, u64, u64, bool, u64)> = BTreeMap::new();
    for l in text.lines().skip(1) {
        let w: Vec<&str> = l.split('\t').collect();
        agave.insert(w[2].to_string(), (w[1].to_string(), w[6].to_string(), w[7].parse().unwrap_or(0), w[8].parse().unwrap_or(0), w[5] == "true", w[12].parse().unwrap_or(u64::MAX)));
    }
    for (i, (n, kind, _)) in names.iter().enumerate() {
        if !kind.starts_with('F') {
            continue;
        }
        let build = one.map(|o| o.1.to_string()).unwrap_or_else(|| fs::read_to_string(dir.join(format!("n{i}/build"))).unwrap_or_default().trim().to_string());
        let file = one.map(|o| o.0.to_path_buf()).unwrap_or_else(|| dir.join(format!("n{i}/events.txt")));
        let ev = String::from_utf8_lossy(&fs::read(file).unwrap_or_default()).into_owned();
        let (mut seen, mut same, mut diff) = (0, 0, vec![]);
        // for the control C: differences outside "parameters = 1 after activation", budget calls with cost - 1 units left
        // (seen, differing as predicted), and other differences
        let (mut outside, mut m1_seen, mut m1_pred, mut other) = (0, 0, 0, 0);
        let mut m1_lines = vec![];
        let mut found = BTreeSet::new();
        for l in ev.lines().filter(|l| l.starts_with("TX ")) {
            let w: Vec<&str> = l.split(' ').collect();
            let field = |k: &str| w.iter().find_map(|x| x.strip_prefix(k)).unwrap_or("").to_string();
            let sig = w[2].to_string();
            let Some((vector, err, cu, fee, active, p)) = agave.get(&sig) else { continue };
            if field("committable=") != "true" {
                continue; // a leader's attempt that did not make it into its block
            }
            if !found.insert(sig.clone()) {
                continue;
            }
            seen += 1;
            let (te, xe, ce) = agave_err(err);
            let norm = |s: String| s.to_lowercase().trim_start_matches("runtime_txn_txn_err_").trim_start_matches("runtime_txn_exec_err_").to_string();
            let fd = (norm(field("txn_err=")), norm(field("exec_err=")), field("custom="), field("cu=").parse::<u64>().unwrap_or(0), field("fee=").parse::<u64>().unwrap_or(0) + field("prio=").parse::<u64>().unwrap_or(0));
            let equal = (te.as_str(), xe.as_str(), ce.as_str(), *cu, *fee) == (fd.0.as_str(), fd.1.as_str(), fd.2.as_str(), fd.3, fd.4);
            let line = format!("{vector} | Agave: {err} {cu} CU fee {fee} | Firedancer: {} {} {} {} CU fee {}", fd.0, fd.1, fd.2, fd.3, fd.4);
            // a call that reaches step 4 with cost - 1 left; the faults of steps 1 to 3 ("(step 2)", "(step 3)") never reach it
            // (until the second judgement of agave-ledger5 they were counted here by mistake)
            let m1 = *active && *p == 1 && vector.contains(" budget ") && vector.contains("cost - 1 units left") && !vector.contains("(step");
            if m1 {
                m1_seen += 1;
                if xe == "compute_budget_exceeded" && fd.1 == "program_failed_to_complete" && *cu == fd.3 && *fee == fd.4 {
                    m1_pred += 1;
                }
                if m1_lines.len() < 4 {
                    m1_lines.push(line.clone());
                }
            }
            if equal {
                same += 1;
            } else {
                if !(*active && *p == 1) {
                    outside += 1;
                } else if !m1 {
                    other += 1;
                }
                if diff.len() < 20 {
                    diff.push(line);
                }
            }
        }
        if build.ends_with('C') {
            // The control of this comparison: a Firedancer that charges one unit less for parameters = 1. Rule (corrected
            // after the first judgement of agave-ledger5, see ../../README.md):
            // nothing differs outside parameters = 1 after activation; every budget call with parameters = 1 and cost - 1
            // units left that it reached differs exactly as predicted (Agave: the budget error of step 4; C: the call passes
            // step 4 and the program fails at its next instruction; equal units and fee), at least one was reached; and some
            // other call with parameters = 1 differs too.
            run.check(
                &format!("{n} (Firedancer {build}, the control) differs from Agave exactly where a one-unit charge difference must show"),
                seen > 0 && outside == 0 && m1_seen > 0 && m1_pred == m1_seen && other > 0,
                &format!("{seen} of {} landed transactions seen before it left the chain, {same} equal; differences outside parameters = 1 after activation: {outside}; budget calls with cost - 1 left: {m1_seen} seen, {m1_pred} differ as predicted; other differing calls with parameters = 1: {other}", agave.len()),
            );
            for d in &m1_lines {
                run.say(&format!("     budget: {d}"));
            }
        } else {
            // Rule (coverage added on 8 December): every landed transaction is seen, and every one is equal.
            run.check(
                &format!("{n} (Firedancer {build}) and Agave give every transaction the same error, units and fee"),
                seen > 0 && seen == agave.len() && same == seen,
                &format!("{seen} of {} landed transactions seen in its events, {same} equal; budget calls with cost - 1 left after activation, parameters = 1: {m1_seen}", agave.len()),
            );
        }
        for d in &diff {
            run.say(&format!("     {d}"));
        }
    }
    run.end()
}

// ------------------------------------------------------------------------------------------------ replays

/// The first slot where a build that differs from P must leave the cluster's bank hashes, from the transactions that landed:
/// (lowest possible, highest possible). U: the first slot of the epoch of activation. N: a correct call with parameters = 1
/// before activation. W: a hash of 12 inputs with parameters = 1 after it. C: a call with parameters = 1 and one unit too few.
fn predict(dir: &Path, build: &str, truth: &BTreeMap<u64, String>) -> Option<(u64, u64)> {
    let activation: u64 = fs::read_to_string(dir.join("traffic.log")).ok()?.split("activated_at Some(").nth(1)?.split(')').next()?.parse().ok()?;
    let mut rows = vec![];
    for l in fs::read_to_string(dir.join("txs.tsv")).ok()?.lines().skip(1) {
        let w: Vec<String> = l.split('\t').map(|s| s.to_string()).collect();
        rows.push((w[3].parse::<u64>().ok()?, w[5] == "true", w[1].clone(), w[12].parse::<u64>().ok()?, w[13].clone()));
    }
    let success = |w: &str| w.starts_with("Hash") || w.starts_with("One") || w == "Ok" || w.starts_with("OkUnits");
    let low = |f: &dyn Fn(&(u64, bool, String, u64, String)) -> bool| rows.iter().filter(|r| f(r)).map(|r| r.0).min();
    match build {
        "U" => truth.keys().find(|s| **s >= activation).map(|s| (*s, *s)),
        "N" => Some((low(&|r| !r.1 && r.3 == 1 && (success(&r.4) || r.4 == "Any"))?, low(&|r| !r.1 && r.3 == 1 && success(&r.4))?)),
        "W" => {
            let wide = |n: &str| n.contains("random 12 inputs") || n.contains("12 inputs with exactly enough") || n.contains("chained value") || n.contains("(12 inputs");
            let s = low(&|r| r.1 && r.3 == 1 && wide(&r.2) && (r.4.starts_with("Hash") || r.4 == "Ok" || r.4.starts_with("OkUnits")))?;
            Some((s, s))
        }
        "C" => {
            let s = low(&|r| r.1 && r.3 == 1 && r.2.contains("one unit too few"))?;
            Some((s, s))
        }
        _ => None,
    }
}

/// The gate at the boundary, from txs.tsv: correct calls with parameters = 1 (those that succeed once the gate is on; the
/// budget calls are not among them) must have landed in the slot just before activation and all failed there, and in the
/// activation slot itself and all succeeded there. Returns (pass, the slots around the boundary).
fn gate_rows(tsv: &str, active_at: u64) -> (bool, String) {
    // slot -> (failed, succeeded, of these: calls that return a hash)
    let mut per: BTreeMap<u64, (u32, u32, u32)> = BTreeMap::new();
    for l in tsv.lines().skip(1) {
        let w: Vec<&str> = l.split('\t').collect();
        let (Ok(slot), Some(p), Some(wa)) = (w[3].parse::<u64>(), w.get(12), w.get(13)) else { continue };
        let correct = *p == "1" && (wa.starts_with("Hash") || wa.starts_with("One") || wa.starts_with("OkUnits") || *wa == "Ok") && !w[1].contains(" budget ");
        if correct && slot + 6 >= active_at && slot <= active_at + 6 {
            let e = per.entry(slot).or_default();
            if w[6].is_empty() {
                e.1 += 1
            } else {
                e.0 += 1
            }
            e.2 += wa.starts_with("Hash") as u32;
        }
    }
    let before = per.get(&(active_at - 1)).copied().unwrap_or((0, 0, 0));
    let at = per.get(&active_at).copied().unwrap_or((0, 0, 0));
    let ok = before.0 > 0 && before.1 == 0 && at.1 > 0 && at.0 == 0;
    let window = per.iter().map(|(s, (f, o, h))| format!("{s}: {f} failed {o} ok ({h} of the {} compute a hash)", f + o)).collect::<Vec<_>>().join(", ");
    (ok, format!("activation slot {active_at}; correct calls with parameters = 1 near it: {}", if window.is_empty() { "none".into() } else { window }))
}

fn gate(dir: &Path) -> bool {
    let run = Run::new(dir, "gate");
    let active_at: Option<u64> = fs::read_to_string(dir.join("traffic.log")).ok().and_then(|t| t.split("activated_at Some(").nth(1)?.split(')').next()?.parse().ok());
    let Some(active_at) = active_at else {
        run.check("the activation slot is in traffic.log", false, "");
        return run.end();
    };
    let (ok, detail) = gate_rows(&fs::read_to_string(dir.join("txs.tsv")).unwrap_or_default(), active_at);
    run.check("the gate at the boundary: correct calls with parameters = 1 fail in the slot before activation and succeed in its slot", ok, &detail);
    run.end()
}

/// `replay <run dir> <log of the replay> <agave|firedancer> <build>`: the replay's bank hashes against the cluster's.
fn replay(dir: &Path, log: &Path, client: &str, build: &str) -> bool {
    let run = Run::new(dir, &format!("replay-{client}-{build}"));
    let mut truth: BTreeMap<u64, String> = BTreeMap::new();
    for l in fs::read_to_string(dir.join("banks.tsv")).unwrap_or_default().lines().skip(1) {
        let w: Vec<&str> = l.split('\t').collect();
        if let (Ok(s), Some(h)) = (w[0].parse::<u64>(), w[1..].iter().find(|h| !h.is_empty() && !h.contains('+'))) {
            truth.insert(s, h.to_string());
        }
    }
    let text = String::from_utf8_lossy(&fs::read(log).unwrap_or_default()).into_owned();
    let mut got: BTreeMap<u64, String> = BTreeMap::new();
    if client == "agave" {
        for (s, h) in agave_banks(log) {
            got.insert(s, h.into_iter().collect::<Vec<_>>().join("+"));
        }
    } else {
        for l in text.lines() {
            if let Some((_, rest)) = l.split_once("Bank hash matches! slot=") {
                let s: u64 = rest.split(',').next().unwrap_or("").parse().unwrap_or(0);
                got.insert(s, rest.split("hash=").nth(1).unwrap_or("").split_whitespace().next().unwrap_or("").to_string());
            }
            if let Some((_, rest)) = l.split_once("Bank hash mismatch! slot=") {
                let s: u64 = rest.split(' ').next().unwrap_or("").parse().unwrap_or(0);
                got.insert(s, rest.split("got=").nth(1).unwrap_or("").split_whitespace().next().unwrap_or("").to_string());
            }
            if let Some((_, rest)) = l.split_once("replay marked slot=") {
                let s: u64 = rest.split(' ').next().unwrap_or("").parse().unwrap_or(0);
                got.insert(s, "dead".into());
            }
        }
    }
    let (mut equal, mut differ, mut first) = (0, 0, None);
    for (s, h) in &got {
        match truth.get(s) {
            Some(x) if x == h => equal += 1,
            Some(_) => {
                differ += 1;
                first = first.or(Some(*s));
            }
            None => {}
        }
    }
    let last = got.keys().max().copied().unwrap_or(0);
    let last_tx = fs::read_to_string(dir.join("txs.tsv")).unwrap_or_default().lines().skip(1).filter_map(|l| l.split('\t').nth(3)?.parse::<u64>().ok()).max().unwrap_or(0);
    let refused: Vec<&str> = text.lines().filter(|l| l.contains("mismatch") || l.contains("HARD FORK") || l.contains("marked slot")).collect();
    let detail = format!(
        "replayed slots {} to {last}: {equal} bank hashes equal to the cluster's, {differ} differ, first different slot {first:?}; the cluster's last slot with a test transaction is {last_tx}",
        got.keys().min().copied().unwrap_or(0)
    );
    if build == "P" {
        run.check(&format!("{client} P replays every slot with the cluster's bank hash"), differ == 0 && equal > 100 && last >= last_tx && refused.is_empty(), &detail);
    } else {
        let p = predict(dir, build, &truth);
        let ok = matches!((first, p), (Some(f), Some((lo, hi))) if f >= lo && f <= hi);
        let what = match build {
            "U" => "untouched: leaves the chain at the first slot of the epoch in which the feature becomes active",
            "N" => "no gate: leaves it at the first block with a correct call with parameters = 1 before activation",
            "W" => "one wrong digit: leaves it at the first block with a hash of 12 inputs",
            "C" => "one unit less: leaves it at the first block with a call that has one unit too few",
            _ => "?",
        };
        run.check(&format!("control, {client} {build} ({what})"), ok, &format!("{detail}; predicted from the landed transactions: {p:?}"));
    }
    for l in refused.iter().take(2) {
        run.say(&format!("     {}", &l[l.len().saturating_sub(300)..]));
    }
    run.end()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let a = |i: usize| args.get(i).cloned().unwrap_or_default();
    let ok = match a(0).as_str() {
        "traffic" => {
            let addrs: Vec<String> = a(2).split(',').map(|s| s.to_string()).collect();
            traffic(Path::new(&a(1)), &addrs, a(3).parse().unwrap_or(3), a(4).parse().unwrap_or(3), a(5) != "no")
        }
        "banks" => banks(Path::new(&a(1))),
        "results" => results(Path::new(&a(1)), if a(2).is_empty() { None } else { Some((Path::new(args[2].as_str()), args[3].as_str())) }),
        "replay" => replay(Path::new(&a(1)), Path::new(&a(2)), &a(3), &a(4)),
        "gate" => gate(Path::new(&a(1))),
        other => panic!("unknown command {other:?}"),
    };
    std::process::exit(if ok { 0 } else { 1 });
}

fn wait_until(rpc: &Rpc, slot: u64) -> Result<(), String> {
    let t = Instant::now();
    while rpc.slot("confirmed")? < slot {
        if t.elapsed() > Duration::from_secs(600) {
            return Err(format!("slot {slot} not reached"));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Ok(())
}
