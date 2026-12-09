//! Shared pieces: deploy and activate through a node, a stream of mixed traffic, and what became of it.
//! The traffic is that of simd-poseidon-bls-validator/src/mixed.rs (same mix, same probe calls).
use crate::{
    net::{sh, write_key, Cluster},
    probe::{cases, chain_data, Call, Want},
    refhash::{fr_bytes, Reference},
    rpc::*,
    Env,
};
use ark_bls12_381::Fr;
use ark_ff::PrimeField;
use serde_json::json;
use solana_instruction::{AccountMeta, Instruction};
use solana_keypair::Keypair;
use solana_pubkey::Pubkey;
use solana_signer::Signer;
use std::{
    collections::BTreeMap,
    fs,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

pub fn int(i: u64) -> Vec<u8> {
    let mut v = vec![0u8; 24];
    v.extend_from_slice(&i.to_be_bytes());
    v
}

pub fn scalar(tag: &str, i: u64) -> Fr {
    use sha2::{Digest, Sha256};
    Fr::from_le_bytes_mod_order(&Sha256::digest(format!("{tag} {i}").as_bytes()))
}

pub fn ix(program: &Pubkey, data: Vec<u8>, accounts: &[AccountMeta]) -> Instruction {
    Instruction { program_id: *program, accounts: accounts.to_vec(), data }
}

/// `solana program deploy` of the patched CLI, as a developer does. With a buffer: the one transaction
/// that deploys (or upgrades) from a buffer written before.
pub fn cli(env: &Env, c: &Cluster, node: usize, args: &[&str]) -> Result<String, String> {
    let url = format!("http://{}:8899", c.nodes[node].ip);
    let cfg = c.dir.join("cli.yml");
    fs::write(&cfg, format!("json_rpc_url: {url}\nwebsocket_url: ''\nkeypair_path: {}\naddress_labels: {{}}\ncommitment: confirmed\n", c.dir.join("payer.json").display())).unwrap();
    let mut a: Vec<&str> = vec!["-C", cfg.to_str().unwrap(), "--url", &url, "--keypair"];
    let payer = c.dir.join("payer.json");
    a.push(payer.to_str().unwrap());
    a.extend_from_slice(args);
    env.run(&env.p.bin("solana"), &a)
}

pub fn deploy(env: &Env, c: &Cluster, node: usize, so: &Path, program: &Keypair) -> Result<Pubkey, String> {
    let kp = c.dir.join(format!("program-{}.json", program.pubkey()));
    write_key(&kp, program);
    let t = Instant::now();
    cli(env, c, node, &["program", "deploy", "--use-rpc", "--commitment", "confirmed", "--program-id", kp.to_str().unwrap(), so.to_str().unwrap()])?;
    let bytes = fs::read(so).unwrap();
    use sha2::{Digest, Sha256};
    env.say(&format!("deployed {} ({} bytes, sha256 {}..., sBPF v{}) as {} in {:.1} s", so.file_name().unwrap().to_string_lossy(), bytes.len(), &crate::refhash::hex(&Sha256::digest(&bytes))[..16], bytes[48], program.pubkey(), t.elapsed().as_secs_f32()));
    Ok(program.pubkey())
}

pub fn write_buffer(env: &Env, c: &Cluster, node: usize, so: &Path, buffer: &Keypair) -> Result<(), String> {
    let kp = c.dir.join(format!("buffer-{}.json", buffer.pubkey()));
    write_key(&kp, buffer);
    cli(env, c, node, &["program", "write-buffer", "--use-rpc", "--commitment", "confirmed", "--buffer", kp.to_str().unwrap(), so.to_str().unwrap()]).map(|_| ())
}

/// Deploy a new program, or upgrade one, from a buffer: one transaction.
pub fn deploy_buffer(env: &Env, c: &Cluster, node: usize, buffer: &Pubkey, program: &Path) -> Result<String, String> {
    cli(env, c, node, &["program", "deploy", "--use-rpc", "--commitment", "confirmed", "--buffer", &buffer.to_string(), "--program-id", program.to_str().unwrap()])
}

/// The slot of the last deployment of a loader-v3 program, from its ProgramData account.
pub fn deployed_slot(rpc: &Rpc, program: &Pubkey) -> Option<u64> {
    let (d, _) = rpc.account(program)?;
    if d.len() < 36 || d[0] != 2 {
        return None;
    }
    let pd = Pubkey::try_from(&d[4..36]).ok()?;
    let (d, _) = rpc.account(&pd)?;
    (d.len() >= 12 && d[0] == 3).then(|| u64::from_le_bytes(d[4..12].try_into().unwrap()))
}

/// Some(None): the feature account exists, not active yet. Some(Some(slot)): active since slot.
pub fn feature_state(rpc: &Rpc, feature: &Pubkey) -> Option<Option<u64>> {
    let (d, owner) = rpc.account(feature)?;
    if owner != "Feature111111111111111111111111111111111111" || d.len() != 9 {
        return None;
    }
    Some((d[0] == 1).then(|| u64::from_le_bytes(d[1..9].try_into().unwrap())))
}

/// Activate the new feature with its own key. Returns the first slot of the next epoch.
pub fn activate(env: &Env, c: &Cluster, node: usize) -> Result<(Landed, u64), String> {
    let rpc = &c.nodes[node].rpc;
    let l = send(rpc, &c.payer, &ixs_activate(&c.payer.pubkey(), &env.feature.pubkey(), 1_000_000), &[&env.feature])?;
    if let Some(e) = &l.err {
        return Err(format!("activation: {e}"));
    }
    let e = rpc.epoch_info()?;
    let (abs, idx, n) = (e["absoluteSlot"].as_u64().unwrap(), e["slotIndex"].as_u64().unwrap(), e["slotsInEpoch"].as_u64().unwrap());
    // the epoch of the slot the transaction landed in
    let boundary = if l.slot >= abs - idx { abs - idx + n } else { abs - idx };
    env.say(&format!("activation transaction {} signed by the feature's key landed in slot {}; its epoch ends before slot {boundary}", l.sig, l.slot));
    Ok((l, boundary))
}

pub fn wait_for_slot(rpc: &Rpc, slot: u64, timeout: Duration) -> Result<u64, String> {
    let t = Instant::now();
    loop {
        if let Ok(s) = rpc.slot("processed") {
            if s >= slot {
                return Ok(s);
            }
        }
        if t.elapsed() > timeout {
            return Err(format!("slot {slot} not reached on {}", rpc.host));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// slot -> identity of its leader
pub fn leaders(rpc: &Rpc, from: u64, to: u64) -> BTreeMap<u64, String> {
    let mut out = BTreeMap::new();
    let mut s = from;
    while s <= to {
        let n = (to - s + 1).min(1000);
        if let Ok(v) = rpc.call("getSlotLeaders", json!([s, n])) {
            for (k, id) in v.as_array().cloned().unwrap_or_default().iter().enumerate() {
                out.insert(s + k as u64, id.as_str().unwrap_or("").to_string());
            }
        }
        s += n;
    }
    out
}

// ---------------------------------------------------------------- traffic

#[derive(Clone, Copy, PartialEq, Debug, Eq, PartialOrd, Ord)]
pub enum Sort {
    /// BN254 hashes: succeed always
    Bn254,
    /// a correct call with parameters = 1: fails while the gate is off
    One,
    /// an unknown value, or a malformed call with parameters = 1: never hashes
    Broken,
}

pub struct Sent {
    pub sig: String,
    pub sort: Sort,
    pub i: u64,
}

/// The instruction of the i-th transaction of the traffic (as in mixed.rs).
pub fn traffic(i: u64, reference: &Reference) -> (Sort, Vec<u8>) {
    let x: Fr = scalar("traffic", i);
    let small = |k: u64| {
        let mut v = vec![0u8; 16];
        v.extend_from_slice(&fr_bytes(&x, false)[..8]);
        v.extend_from_slice(&(i * 16 + k).to_be_bytes());
        v
    };
    let bn_chain = |n: usize, count: usize| {
        let start: [u8; 32] = small(0).try_into().unwrap();
        let mut y = start;
        for _ in 0..count {
            let refs: Vec<&[u8]> = vec![&y; n];
            y = solana_poseidon::hashv(solana_poseidon::Parameters::Bn254X5, solana_poseidon::Endianness::BigEndian, &refs).unwrap().to_bytes();
        }
        chain_data(0, 0, n as u8, n as u8, count as u16, &start, &y)
    };
    match i % 8 {
        0 | 1 => (Sort::Bn254, bn_chain(2, 16)),
        2 => (Sort::Bn254, bn_chain(1 + (i / 8 % 12) as usize, 3)),
        3 | 4 => {
            let n = 1 + (i / 8 % 12) as usize;
            let y = reference.chain(x, n, n, 3);
            let little = i % 2 == 0;
            (Sort::One, chain_data(1, little as u64, n as u8, n as u8, 3, &fr_bytes(&x, little), &fr_bytes(&y, little)))
        }
        5 => (Sort::One, Call::new(1, 0, &[small(1), small(2)]).data()),
        6 => {
            let mut c = Call::new(2 + i, 0, &[small(1), small(2)]);
            if i % 16 == 6 {
                c.parameters = u64::MAX;
            }
            (Sort::Broken, c.data())
        }
        _ => {
            let all: Vec<_> = cases().into_iter().filter(|x| matches!(x.want, Want::Abort(_))).collect();
            let mut call = all[(i / 8) as usize % all.len()].call.clone();
            let last = call.inputs.len() - 1;
            call.inputs[last].2 = small(3);
            (Sort::Broken, call.data())
        }
    }
}
/// whether the i-th transaction is a hash of 12 inputs with parameters = 1
pub fn wide(i: u64) -> bool {
    matches!(i % 8, 3 | 4) && i / 8 % 12 == 11
}

/// A thread that sends the traffic to the nodes in turn, about `per_second` transactions a second, each
/// adding its result to one of four record accounts, so that every result reaches the bank hash.
pub struct Traffic {
    pub stop: Arc<AtomicBool>,
    /// while set, nothing is sent (the snapshot test makes slots without calls after a joiner's snapshot)
    pub paused: Arc<AtomicBool>,
    pub sent: Arc<Mutex<Vec<Sent>>>,
    handle: Option<std::thread::JoinHandle<()>>,
}
impl Traffic {
    pub fn start(env: &Env, targets: Vec<(String, u16)>, payer: &Keypair, probe: Pubkey, records: Vec<Pubkey>, per_second: u64) -> Traffic {
        let stop = Arc::new(AtomicBool::new(false));
        let paused = Arc::new(AtomicBool::new(false));
        let sent = Arc::new(Mutex::new(vec![]));
        let (s2, sent2, p2) = (stop.clone(), sent.clone(), paused.clone());
        let payer = Keypair::try_from(&payer.to_bytes()[..]).unwrap();
        let reference = Reference::load(&fs::read_to_string(env.top.join("simd-poseidon-bls-doc/v5/assets/bls12381_x5_params.txt")).unwrap());
        let handle = std::thread::spawn(move || {
            let rpcs: Vec<Rpc> = targets.iter().map(|(h, p)| Rpc::at(h, *p)).collect();
            let (mut bh, mut at) = (None, Instant::now());
            let mut i = 0u64;
            let pause = Duration::from_millis(1000 / per_second.max(1));
            while !s2.load(Ordering::Relaxed) {
                if p2.load(Ordering::Relaxed) {
                    std::thread::sleep(pause);
                    continue;
                }
                if bh.is_none() || at.elapsed() > Duration::from_secs(2) {
                    bh = (0..rpcs.len()).find_map(|k| rpcs[(i as usize + k) % rpcs.len()].blockhash().ok());
                    at = Instant::now();
                }
                if let Some(h) = &bh {
                    let (sort, data) = traffic(i, &reference);
                    let ix = ix(&probe, data, &[AccountMeta::new(records[i as usize % records.len()], false)]);
                    let (w, sig) = wire(&[ix_cu_limit(150_000), ix], &payer, &[], h);
                    // each node forwards in turn; a node that is down cannot
                    let n = rpcs.len();
                    if (0..n).any(|k| rpcs[(i as usize + k) % n].send_wire(&w).is_ok()) {
                        sent2.lock().unwrap().push(Sent { sig, sort, i });
                    }
                    i += 1;
                }
                std::thread::sleep(pause);
            }
        });
        Traffic { stop, paused, sent, handle: Some(handle) }
    }
    pub fn pause(&self, on: bool) {
        self.paused.store(on, Ordering::Relaxed);
    }
    pub fn halt(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}
impl Drop for Traffic {
    fn drop(&mut self) {
        self.halt();
    }
}

/// What became of the traffic that landed between two slots: (pass, detail, first slot with a correct
/// call with parameters = 1, first slot with such a call of 12 inputs).
pub fn tally(rpc: &Rpc, sent: &[Sent], from: u64, to: u64, hashes: bool) -> (bool, String, Option<u64>, Option<u64>) {
    let (mut first_one, mut first_wide) = (None::<u64>, None::<u64>);
    let mut seen: BTreeMap<(Sort, bool), u32> = BTreeMap::new();
    let mut lost = 0;
    for s in sent {
        let Some(l) = rpc.transaction(&s.sig) else {
            lost += 1;
            continue;
        };
        if l.slot < from || l.slot > to {
            continue;
        }
        if s.sort == Sort::One {
            first_one = Some(first_one.unwrap_or(l.slot).min(l.slot));
            if wide(s.i) {
                first_wide = Some(first_wide.unwrap_or(l.slot).min(l.slot));
            }
        }
        *seen.entry((s.sort, l.err.is_none())).or_default() += 1;
    }
    let n = |s: Sort, ok: bool| seen.get(&(s, ok)).copied().unwrap_or(0);
    let ok = n(Sort::Bn254, false) == 0 && n(Sort::Bn254, true) > 50 && n(Sort::One, !hashes) == 0 && n(Sort::One, hashes) > 50 && n(Sort::Broken, true) == 0 && n(Sort::Broken, false) > 20;
    let detail = format!(
        "slots {from} to {to}: BN254 {} ok {} failed; correct calls with parameters = 1: {} ok {} failed; unknown values and malformed calls: {} ok {} failed ({lost} of {} sent never landed, or landed outside these slots)",
        n(Sort::Bn254, true),
        n(Sort::Bn254, false),
        n(Sort::One, true),
        n(Sort::One, false),
        n(Sort::Broken, true),
        n(Sort::Broken, false),
        sent.len()
    );
    (ok, detail, first_one, first_wide)
}

/// Four record accounts owned by the probe.
pub fn records(rpc: &Rpc, payer: &Keypair, probe: &Pubkey, n: usize) -> Result<Vec<Pubkey>, String> {
    let mut out = vec![];
    for _ in 0..n {
        let k = Keypair::new();
        let l = send(rpc, payer, &[ix_create_account(&payer.pubkey(), &k.pubkey(), 2_000_000, 33, probe)], &[&k])?;
        if let Some(e) = l.err {
            return Err(format!("record account: {e}"));
        }
        out.push(k.pubkey());
    }
    Ok(out)
}

/// A machine shared with other tests: the load while a test runs, for the log.
pub fn load() -> String {
    sh("cut -d' ' -f1-3 /proc/loadavg").unwrap_or_default().trim().to_string()
}
