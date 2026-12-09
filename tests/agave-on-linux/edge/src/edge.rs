//! edge a|b: one cluster of three patched validators (P) in namespaces of their own, 512 slots an epoch.
//!   - programs of loader v1, v2 and v4 put in genesis (they can no longer be deployed), loader v3 in genesis
//!     and by transactions, the probe as sBPF v0, v1, v2 and v3. Loader v4: a well-formed account (48-byte state,
//!     then the ELF) through --primordial-accounts-file, and the raw-ELF account of the earlier runs as a control
//!   - CPI from depth 0 to the limit, return data checked on the way up
//!   - the output and the inputs in every kind of memory a program has
//!   - simulateTransaction and the preflight of sendTransaction, before, at and after the boundary
//!   - programs deployed long before, in the last slots before, and upgraded just before the boundary, and
//!     called from the first slot after it
//! b: the SHA-512 syscall feature is put in genesis as pending, so it activates at the same boundary. It
//!    changes the program runtime environment, so the program cache recompiles the programs for it and prunes the
//!    old entries there (E5c, read from the cache's own statistics; a is the control, with no such change).
use crate::{
    feature_id,
    net::{agree, sh, verify_ledger, write_key, Cluster, GenesisOpts, Member},
    probe::{cases, cost, returned, Call, Want},
    refhash::{fr_bytes, hex, unhex},
    rpc::*,
    traffic::*,
    Env,
};
use ark_bls12_381::Fr;
use ark_ff::PrimeField;
use base64::{prelude::BASE64_STANDARD, Engine};
use serde_json::{json, Value};
use solana_instruction::{AccountMeta, Instruction};
use solana_keypair::Keypair;
use solana_pubkey::Pubkey;
use solana_signer::Signer;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};

const LOADER_V1: &str = "BPFLoader1111111111111111111111111111111111";
const LOADER_V2: &str = "BPFLoader2111111111111111111111111111111111";
const LOADER_V3: &str = "BPFLoaderUpgradeab1e11111111111111111111111";
const LOADER_V4: &str = "LoaderV411111111111111111111111111111111111";

/// Every transaction whose fate the replays depend on.
#[derive(Default)]
struct Book {
    /// (signature, changes state, a correct call with parameters = 1, of 12 inputs)
    list: Mutex<Vec<(String, bool, bool, bool)>>,
}
impl Book {
    fn add(&self, sig: &str, stateful: bool, one: bool, wide: bool) {
        self.list.lock().unwrap().push((sig.to_string(), stateful, one, wide));
    }
}

fn bn254(inputs: &[Vec<u8>], little: bool) -> [u8; 32] {
    use solana_poseidon::{hashv, Endianness, Parameters};
    let refs: Vec<&[u8]> = inputs.iter().map(|v| v.as_slice()).collect();
    hashv(Parameters::Bn254X5, if little { Endianness::LittleEndian } else { Endianness::BigEndian }, &refs).unwrap().to_bytes()
}
fn bls(env: &Env, inputs: &[Vec<u8>]) -> [u8; 32] {
    let f: Vec<Fr> = inputs.iter().map(|v| Fr::from_be_bytes_mod_order(v)).collect();
    fr_bytes(&env.reference.hash(&f), false)
}

pub fn run(env: &Env, b: bool) -> Result<(), String> {
    let name = if b { "edge-b" } else { "edge-a" };
    // 7 with every feature active (SIMD-0268 allows 8 levels of CPI); EDGE_MAX_DEPTH for another feature set
    let max_depth: u8 = std::env::var("EDGE_MAX_DEPTH").ok().and_then(|s| s.parse().ok()).unwrap_or(7);
    let sbf = |f: &str| env.sbf.join(f).display().to_string();
    let (k1, k2, k3, k4, k5) = (Keypair::new().pubkey(), Keypair::new().pubkey(), Keypair::new().pubkey(), Keypair::new().pubkey(), Keypair::new().pubkey());
    let mut extra: Vec<String> = vec![];
    // k5: the loader-v4 account of the earlier runs. `solana-genesis --bpf-program` stores the raw ELF as the data for any
    // loader, so loader v4 reads the ELF header as its 48-byte LoaderV4State (slot, authority, status). Kept as a control.
    for (k, loader, so) in [(k1, LOADER_V1, "probe_v1.so"), (k2, LOADER_V2, "probe_sbpv0.so"), (k5, LOADER_V4, "probe_sbpv0.so")] {
        extra.extend(["--bpf-program".into(), k.to_string(), loader.into(), sbf(so)]);
    }
    extra.extend(["--upgradeable-program".into(), k3.to_string(), LOADER_V3.into(), sbf("probe_sbpv0.so"), "none".into()]);
    let source = fs::read_to_string(&env.feature_source).map_err(|e| e.to_string())?;
    let sha512 = feature_id(&source, "enable_sha512_syscall");
    let dir = env.work.join("run");
    fs::create_dir_all(&dir).unwrap();
    // k4: a well-formed loader-v4 program account, as loader v4's deploy leaves it: LoaderV4State { slot: 0, authority,
    // status: Deployed (1) } (8 + 32 + 8 bytes, solana-loader-v4-interface state.rs), then the ELF.
    let mut v4_data = vec![0u8; 8];
    v4_data.extend_from_slice(&Keypair::new().pubkey().to_bytes());
    v4_data.extend_from_slice(&1u64.to_le_bytes());
    v4_data.extend_from_slice(&fs::read(env.sbf.join("probe_sbpv0.so")).map_err(|e| e.to_string())?);
    let mut yaml_text = format!("---\n{k4}:\n  balance: 1000000000\n  owner: {LOADER_V4}\n  data: {}\n  executable: true\n", BASE64_STANDARD.encode(&v4_data));
    if b {
        // pending: the account exists with data None, so it activates at the first epoch boundary
        yaml_text.push_str(&format!("{sha512}:\n  balance: 1000000\n  owner: Feature111111111111111111111111111111111111\n  data: {}\n  executable: false\n", BASE64_STANDARD.encode([0u8; 9])));
        extra.extend(["--deactivate-feature".into(), sha512.clone()]);
    }
    let yaml = dir.join(format!("{name}-primordial.yml"));
    fs::write(&yaml, yaml_text).unwrap();
    extra.extend(["--primordial-accounts-file".into(), yaml.display().to_string()]);
    env.head(&format!("{name}: three patched validators, 512 slots an epoch{}", if b { "; the SHA-512 syscall feature pending in genesis" } else { "" }));
    env.say(&format!("genesis programs: loader v1 {k1}, loader v2 {k2}, loader v3 {k3}, loader v4 well-formed {k4} (state header of {} bytes, then the ELF), loader v4 raw ELF as in the earlier runs {k5}", v4_data.len() - fs::read(env.sbf.join("probe_sbpv0.so")).unwrap().len()));
    let members: Vec<Member> = (0..3).map(|i| Member { name: format!("P{i}"), build: env.p.clone(), staked: true }).collect();
    let mut c = Cluster::new(env, name, if b { 12 } else { 11 }, &members, &GenesisOpts { slots_per_epoch: 512, extra })?;
    let no_snap = vec!["--no-snapshots".to_string()];
    c.start_from_genesis(env, "P0", None, &no_snap)?;
    std::thread::sleep(Duration::from_secs(3));
    c.start_from_genesis(env, "P1", Some("P0"), &no_snap)?;
    c.start_from_genesis(env, "P2", Some("P0"), &no_snap)?;
    c.wait_finalized(env, 8, 180)?;
    let payer = Keypair::try_from(&c.payer.to_bytes()[..]).unwrap();
    let rpc = &c.nodes[0].rpc;
    let book = Book::default();

    // activation first, so that the boundary is the end of epoch 0 whatever the rest takes
    let (act, boundary) = activate(env, &c, 0)?;
    let b_ = boundary;
    env.check("E0 the feature is pending in epoch 0", feature_state(rpc, &env.feature.pubkey()) == Some(None) && b_ == 512, &format!("activation landed in slot {}, boundary {b_}", act.slot));
    if b {
        env.say(&format!("SHA-512 feature {sha512}: {:?}", feature_state(rpc, &sha512.parse().unwrap())));
    }

    // ------------------------------------------------------------ programs
    let deploy_list: Vec<(&str, &str)> = vec![("T", "probe_sbpv0.so"), ("X", "probe_sbpv0.so"), ("Y", "probe_sbpv0.so"), ("S1", "probe_sbpv1.so"), ("S2", "probe_sbpv2.so"), ("S3", "probe_sbpv3.so"), ("H0", "probe_hi_v0.so"), ("H3", "probe_hi_v3.so"), ("C", "cpi_program.so"), ("C3", "cpi_v3.so"), ("CB", "cpi_branch.so")];
    let keys: BTreeMap<&str, Keypair> = deploy_list.iter().map(|(n, _)| (*n, Keypair::new())).collect();
    let late: Vec<(&str, i64)> = vec![("Z1", -60), ("Z2", -12), ("Z3", -6), ("Z4", -3), ("Z5", -2), ("Z6", -1), ("Z7", 1)];
    let zkeys: BTreeMap<&str, Keypair> = late.iter().map(|(n, _)| (*n, Keypair::new())).collect();
    let buffers: BTreeMap<&str, Keypair> = late.iter().map(|(n, _)| (*n, Keypair::new())).chain([("Xup", Keypair::new())]).collect();
    let errors = Mutex::new(vec![]);
    std::thread::scope(|s| {
        for (n, so) in &deploy_list {
            let (c, keys, errors) = (&c, &keys, &errors);
            s.spawn(move || {
                if let Err(e) = deploy(env, c, 1, &env.sbf.join(so), &keys[n]) {
                    errors.lock().unwrap().push(format!("{n}: {e}"));
                }
            });
        }
        for (n, k) in &buffers {
            let (c, errors) = (&c, &errors);
            // X is upgraded to the sBPF v3 build of the same probe; the others are new deployments
            let so = if *n == "Xup" { "probe_sbpv3.so" } else { "probe_sbpv0.so" };
            s.spawn(move || {
                if let Err(e) = write_buffer(env, c, 2, &env.sbf.join(so), k) {
                    errors.lock().unwrap().push(format!("buffer {n}: {e}"));
                }
            });
        }
    });
    if !errors.lock().unwrap().is_empty() {
        return Err(format!("deployments: {:?}", errors.lock().unwrap()));
    }
    let pk = |n: &str| keys[n].pubkey();
    let (t, x, y, cp, cp3) = (pk("T"), pk("X"), pk("Y"), pk("C"), pk("C3"));
    for (n, k) in &zkeys {
        write_key(&c.dir.join(format!("{n}.json")), k);
    }
    env.say(&format!("buffers written; slot {}", rpc.slot("processed")?));

    // ------------------------------------------------------------ before activation
    env.head("before activation: every loader, CPI, memory, simulation, preflight");
    let targets: Vec<(&str, Pubkey, bool)> = vec![("loader v3 by transaction, sBPF v0 (T)", t, false), ("loader v3 in genesis", k3, false), ("loader v2", k2, false), ("loader v1", k1, true), ("sBPF v1", pk("S1"), false), ("sBPF v2", pk("S2"), false), ("sBPF v3", pk("S3"), false), ("probe with an address that maps in no version, sBPF v0 (H0)", pk("H0"), false), ("the same, sBPF v3 (H3)", pk("H3"), false)];
    let two = Call::new(1, 0, &[int(1), int(2)]);
    let shape = |l: &Landed| (l.err.clone(), l.why(), l.ret.clone());
    let mut pre_ok = 0;
    let mut pre_detail = vec![];
    for (label, p, _) in &targets {
        let one = send(rpc, &payer, &[ix_cu_limit(200_000), ix(p, two.data(), &[])], &[])?;
        book.add(&one.sig, false, true, false);
        let mut c2 = two.clone();
        c2.parameters = 2;
        let unknown = send(rpc, &payer, &[ix_cu_limit(200_000), ix(p, c2.data(), &[])], &[])?;
        let mut c0 = two.clone();
        c0.parameters = 0;
        let zero = send(rpc, &payer, &[ix_cu_limit(200_000), ix(p, c0.data(), &[])], &[])?;
        let ok = one.why().contains("Invalid parameters") && shape(&one) == shape(&unknown) && one.cu == unknown.cu && zero.err.is_none();
        pre_ok += ok as u32;
        pre_detail.push(format!("{label}: {}", if ok { "fails like 2".to_string() } else { format!("{} / {} / {}", one.outcome(), unknown.outcome(), zero.outcome()) }));
    }
    env.check("E1 gate off: parameters = 1 fails exactly like parameters = 2 in every loader and sBPF version, and BN254 works", pre_ok == targets.len() as u32, &pre_detail.join("; "));
    // Loader v4: each program is called with parameters 1, 0 and 2, simulated and then sent; what landed is read 8 s later.
    // One line per call: (what simulation and the sent transaction gave, whether the probe ran: a "consumed" log line).
    let v4 = |key: &Pubkey| -> Result<Vec<(String, bool)>, String> {
        let mut pending = vec![];
        for p in [1u64, 0, 2] {
            let mut c = two.clone();
            c.parameters = p;
            let (w, sig) = wire(&[ix_cu_limit(200_000), ix(key, c.data(), &[])], &payer, &[], &rpc.blockhash()?);
            let sim = simulate(rpc, &w, "processed", true)?;
            rpc.send_wire(&w)?;
            pending.push((sim, sig));
        }
        std::thread::sleep(Duration::from_secs(8));
        Ok(pending
            .into_iter()
            .map(|(sim, sig)| {
                let landed = rpc.transaction(&sig);
                let ran = sim.logs.iter().chain(landed.iter().flat_map(|l| l.logs.iter())).any(|l| l.contains(" consumed ") || l.contains("Invalid parameters"));
                (format!("simulated: {} {:?}; sent: {}", sim.err.unwrap_or("ok".into()), sim.logs.last(), landed.map(|l| format!("landed, {}", l.outcome())).unwrap_or("never landed".into())), ran)
            })
            .collect())
    };
    let (v4_pre, v4_raw_pre) = (v4(&k4)?, v4(&k5)?);
    env.say(&format!("     loader v4, well-formed account, before activation, parameters 1, 0, 2: {:?}", v4_pre));
    env.say(&format!("     loader v4, raw ELF (the earlier runs' account), before activation, parameters 1, 0, 2: {:?}", v4_raw_pre));

    // the state-changing call the control without the gate must refuse
    let record = records(rpc, &payer, &t, 2)?;
    let l = send(rpc, &payer, &[ix_cu_limit(200_000), ix(&t, two.data(), &[AccountMeta::new(record[0], false)])], &[])?;
    book.add(&l.sig, true, true, false);
    env.check("E2 gate off: a correct call with parameters = 1 that would write an account fails and writes nothing", l.why().contains("Invalid parameters") && rpc.account(&record[0]).map(|a| a.0 == vec![0u8; 33]).unwrap_or(false), &l.outcome());

    // CPI before activation
    let nest = |depth: u8, flags: u8, leaf: &Pubkey, leaf_call: &Call, top: &Pubkey| -> Instruction {
        let mut d = vec![0u8, depth, flags];
        d.extend_from_slice(&leaf_call.data());
        ix(top, d, &[AccountMeta::new_readonly(*top, false), AccountMeta::new_readonly(*leaf, false)])
    };
    let mut cpi_pre = vec![];
    for depth in 0..=max_depth {
        let l = send(rpc, &payer, &[ix_cu_limit(1_400_000), nest(depth, 1, &t, &two, &cp)], &[])?;
        book.add(&l.sig, false, true, false);
        cpi_pre.push(l.why().contains("Invalid parameters"));
    }
    env.check(&format!("E3 gate off: parameters = 1 fails at every CPI depth from 0 to {max_depth}"), cpi_pre.iter().all(|x| *x), &format!("{cpi_pre:?}"));

    // simulation and preflight before activation
    let bh = rpc.blockhash()?;
    let (w, _) = wire(&[ix_cu_limit(200_000), ix(&t, Call::new(1, 0, &[int(3), int(4)]).data(), &[])], &payer, &[], &bh);
    let sim = simulate(rpc, &w, "processed", true)?;
    let pre_fail = rpc.call("sendTransaction", json!([BASE64_STANDARD.encode(&w), {"encoding": "base64", "skipPreflight": false, "preflightCommitment": "processed"}]));
    env.check(
        "E4 gate off: simulateTransaction and the preflight of sendTransaction refuse parameters = 1",
        sim.err.as_deref().is_some_and(|e| e.contains("ProgramFailedToComplete")) && sim.logs.iter().any(|l| l.contains("Invalid parameters")) && pre_fail.as_ref().is_err_and(|e| e.contains("Invalid parameters") || e.contains("simulation failed")),
        &format!("simulation: {:?} in slot {}; preflight: {}", sim.err, sim.slot, pre_fail.err().unwrap_or("accepted".into()).chars().take(160).collect::<String>()),
    );

    // X is called (and so cached) before activation; Y never is
    let lx = send(rpc, &payer, &[ix(&x, Call::new(0, 0, &[int(1), int(2)]).data(), &[])], &[])?;
    let lx1 = send(rpc, &payer, &[ix(&x, two.data(), &[])], &[])?;
    book.add(&lx1.sig, false, true, false);
    env.say(&format!("     X called before activation: BN254 {}, parameters = 1 {}", lx.outcome(), lx1.outcome()));
    env.say(&format!("     slot {} of {b_}; machine load {}", rpc.slot("processed")?, load()));

    // ------------------------------------------------------------ the boundary
    env.head(&format!("the boundary, slot {b_}: deployments in the last slots, calls and simulations in every slot"));
    wait_for_slot(rpc, b_ - 70, Duration::from_secs(400))?;
    let stop = AtomicBool::new(false);
    // (target name, signature, landed later), simulations (commitment, context slot, err, return data ok)
    let calls: Mutex<Vec<(String, String, u64)>> = Mutex::new(vec![]);
    let sims: Mutex<Vec<(String, u64, Option<String>, bool, u64)>> = Mutex::new(vec![]);
    let pre_flight: Mutex<Vec<(u64, Result<String, String>)>> = Mutex::new(vec![]);
    let deployed: Mutex<BTreeMap<String, Result<String, String>>> = Mutex::new(BTreeMap::new());
    let mut stream_targets: Vec<(String, Pubkey, Option<Pubkey>)> = vec![("X".into(), x, None), ("Y".into(), y, None), ("T".into(), t, None), ("loader v1".into(), k1, None), ("loader v2".into(), k2, None), ("loader v3 genesis".into(), k3, None), ("CPI depth 2".into(), cp, Some(t))];
    for (n, _) in &late {
        stream_targets.push((n.to_string(), zkeys[n].pubkey(), None));
    }
    let ips: Vec<String> = c.nodes.iter().map(|n| n.ip.clone()).collect();
    std::thread::scope(|s| {
        // calls: every target, about every 100 ms, until 30 slots past the boundary
        for (k, (tn, tp, leaf)) in stream_targets.iter().enumerate() {
            let (stop, calls, payer, ips, book) = (&stop, &calls, &payer, &ips, &book);
            s.spawn(move || {
                let rpcs: Vec<Rpc> = ips.iter().map(|h| Rpc::at(h, 8899)).collect();
                let mut i = 0u64;
                let (mut bh, mut at) = (rpcs[0].blockhash().ok(), Instant::now());
                while !stop.load(Ordering::Relaxed) {
                    if at.elapsed() > Duration::from_secs(2) {
                        bh = rpcs[0].blockhash().ok().or(bh);
                        at = Instant::now();
                    }
                    i += 1;
                    let call = Call::new(1, 0, &[int(0x5EED_0000 + ((k as u64) << 16) + i), int(2)]);
                    let ixs = match leaf {
                        None => vec![ix_cu_limit(200_000), ix(tp, call.data(), &[])],
                        Some(l) => vec![ix_cu_limit(400_000), nest(2, 0, l, &call, tp)],
                    };
                    if let Some(h) = &bh {
                        let (w, sig) = wire(&ixs, payer, &[], h);
                        if rpcs[i as usize % rpcs.len()].send_wire(&w).is_ok() {
                            book.add(&sig, false, true, false);
                            calls.lock().unwrap().push((tn.clone(), sig, i));
                        }
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            });
        }
        // simulations at the three commitments, on P1
        {
            let (stop, sims, payer, ips) = (&stop, &sims, &payer, &ips);
            s.spawn(move || {
                let r = Rpc::at(&ips[1], 8899);
                let mut i = 0u64;
                while !stop.load(Ordering::Relaxed) {
                    i += 1;
                    let commitment = ["processed", "confirmed", "finalized"][i as usize % 3];
                    let call = Call::new(1, 0, &[int(0xC0DE_0000 + i), int(2)]);
                    if let Ok(bh) = r.blockhash() {
                        let (w, _) = wire(&[ix_cu_limit(200_000), ix(&t, call.data(), &[])], payer, &[], &bh);
                        if let Ok(sim) = simulate(&r, &w, commitment, false) {
                            let good = returned(&sim.ret).is_some_and(|(rc, _, out)| rc == 0 && unhex(&out) == bls(env, &[int(0xC0DE_0000 + i), int(2)]));
                            sims.lock().unwrap().push((commitment.into(), sim.slot, sim.err.clone(), good, sim.units));
                        }
                    }
                    std::thread::sleep(Duration::from_millis(40));
                }
            });
        }
        // the preflight of sendTransaction, on P2
        {
            let (stop, pre_flight, payer, ips, book) = (&stop, &pre_flight, &payer, &ips, &book);
            s.spawn(move || {
                let r = Rpc::at(&ips[2], 8899);
                let mut i = 0u64;
                while !stop.load(Ordering::Relaxed) {
                    i += 1;
                    let call = Call::new(1, 0, &[int(0xF11E_0000 + i), int(2)]);
                    if let Ok(bh) = r.blockhash() {
                        let (w, sig) = wire(&[ix_cu_limit(200_000), ix(&t, call.data(), &[])], payer, &[], &bh);
                        let slot = r.slot("processed").unwrap_or(0);
                        let res = r.call("sendTransaction", json!([BASE64_STANDARD.encode(&w), {"encoding": "base64", "skipPreflight": false, "preflightCommitment": "processed"}])).map(|v| v.as_str().unwrap_or("").to_string());
                        if res.is_ok() {
                            book.add(&sig, false, true, false);
                        }
                        pre_flight.lock().unwrap().push((slot, res));
                    }
                    std::thread::sleep(Duration::from_millis(150));
                }
            });
        }
        // deployments and the upgrade of X, each sent when the cluster reaches its slot
        {
            let (deployed, zkeys, buffers, late, c) = (&deployed, &zkeys, &buffers, &late, &c);
            s.spawn(move || {
                let r = Rpc::at(&c.nodes[0].ip, 8899);
                let mut todo: Vec<(String, i64)> = late.iter().map(|(n, d)| (n.to_string(), *d)).collect();
                todo.push(("Xup".into(), -4));
                todo.sort_by_key(|x| x.1);
                std::thread::scope(|s2| {
                    for (n, d) in todo {
                        // a deploy takes a little over a slot to be sent; send it one slot early
                        let at = (b_ as i64 + d - 1) as u64;
                        let _ = wait_for_slot(&r, at, Duration::from_secs(200));
                        let buffer = buffers[n.as_str()].pubkey();
                        let program = if n == "Xup" { c.dir.join(format!("program-{x}.json")) } else { c.dir.join(format!("{n}.json")) };
                        let _ = zkeys;
                        s2.spawn(move || {
                            let res = deploy_buffer(env, c, 0, &buffer, &program);
                            deployed.lock().unwrap().insert(n, res);
                        });
                    }
                });
            });
        }
        let _ = wait_for_slot(rpc, b_ + 30, Duration::from_secs(300));
        std::thread::sleep(Duration::from_secs(1));
        stop.store(true, Ordering::Relaxed);
    });
    std::thread::sleep(Duration::from_secs(3));
    let activated = feature_state(rpc, &env.feature.pubkey()).flatten();
    env.check("E5 the feature became active in the first slot of epoch 1", activated == Some(b_), &format!("activated_at {activated:?}"));
    if b {
        let s = feature_state(rpc, &sha512.parse().unwrap()).flatten();
        env.check("E5b the SHA-512 feature became active at the same boundary (the program runtime environment changes there)", s == Some(b_), &format!("activated_at {s:?}"));
    }
    // the deployment slots
    let mut dslot: BTreeMap<String, u64> = BTreeMap::new();
    for (n, res) in deployed.lock().unwrap().iter() {
        let p = if n == "Xup" { x } else { zkeys[n.as_str()].pubkey() };
        let s = deployed_slot(rpc, &p);
        env.say(&format!("     {n}: deployed {} in slot {s:?} ({:+} from the boundary)", if res.is_ok() { "by one transaction" } else { "FAILED" }, s.map(|s| s as i64 - b_ as i64).unwrap_or(0)));
        if let Err(e) = res {
            env.say(&format!("       {}", e.chars().take(300).collect::<String>()));
        }
        if let Some(s) = s {
            dslot.insert(n.clone(), s);
        }
    }
    let xup = dslot.get("Xup").copied();
    // each call: where it landed and what it gave
    let mut by: BTreeMap<String, Vec<(u64, Option<String>, String, bool)>> = BTreeMap::new();
    for (tn, sig, i) in calls.lock().unwrap().iter() {
        if let Some(l) = rpc.transaction(sig) {
            let k = stream_targets.iter().position(|s| &s.0 == tn).unwrap() as u64;
            let want = bls(env, &[int(0x5EED_0000 + (k << 16) + i), int(2)]);
            let good = returned(&l.ret).is_some_and(|(rc, _, out)| rc == 0 && unhex(&out) == want);
            by.entry(tn.clone()).or_default().push((l.slot, l.err.clone(), l.why(), good));
        }
    }
    let mut bad = vec![];
    let mut table = vec![];
    for (tn, list) in &by {
        let dep = dslot.get(tn).copied();
        let mut first_ok = None;
        let (mut before_fail, mut after_ok) = (0, 0);
        for (slot, err, why, good) in list {
            // a program deployed in slot d can be called from slot d + 1
            let not_yet = dep.is_some_and(|d| *slot <= d);
            // X in the slot of its upgrade: the old version until the upgrade, not callable after it in that slot
            let upgrading = tn == "X" && xup == Some(*slot);
            let expect_ok = *slot >= b_ && !not_yet;
            let fine = if not_yet || upgrading {
                err.is_some() && (why.contains("not deployed") || why.contains("Invalid parameters") || err.as_deref().is_some_and(|e| ["Unsupported", "InvalidAccountData", "ProgramAccountNotFound", "AccountNotFound", "InvalidProgramForExecution"].iter().any(|k| e.contains(k)))) || (*good && *slot >= b_)
            } else if expect_ok {
                err.is_none() && *good
            } else {
                why.contains("Invalid parameters")
            };
            if !fine {
                bad.push(format!("{tn} slot {slot}: {err:?} {why}"));
            }
            if err.is_none() && *good {
                first_ok = Some(first_ok.unwrap_or(*slot).min(*slot));
                after_ok += 1;
            } else if *slot < b_ {
                before_fail += 1;
            }
        }
        let reach = dep.map(|d| (d + 1).max(b_)).unwrap_or(b_);
        if first_ok.is_none_or(|f| f > reach + 4) {
            bad.push(format!("{tn}: first success {first_ok:?}, callable from {reach}"));
        }
        table.push(format!("{tn}: {} calls, {before_fail} failed before, {after_ok} hashed, first hash in slot {first_ok:?}{}", list.len(), dep.map(|d| format!(", deployed in {d}")).unwrap_or_default()));
    }
    env.check("E6 calls in flight: parameters = 1 fails before the boundary and hashes from it on, in every program, also those deployed or upgraded in the last slots", bad.is_empty() && by.len() == stream_targets.len(), &format!("{} programs; {} unexpected{}", by.len(), bad.len(), if bad.is_empty() { String::new() } else { format!(": {:?}", &bad[..bad.len().min(6)]) }));
    for l in &table {
        env.say(&format!("     {l}"));
    }
    let z_in_window = dslot.iter().filter(|(n, s)| n.starts_with('Z') && **s < b_ && **s + 6 >= b_).count();
    env.check("E7 at least three programs were deployed in the last six slots before the boundary, and X upgraded there", z_in_window >= 3 && xup.is_some_and(|u| u < b_ && u + 6 >= b_), &format!("deployed in the last six slots: {z_in_window}; X upgraded in {xup:?}"));
    // simulations
    let sims = sims.lock().unwrap();
    let mut sbad = vec![];
    let mut sc: BTreeMap<(String, bool), u32> = BTreeMap::new();
    let units: BTreeSet<u64> = sims.iter().filter(|s| s.2.is_none()).map(|s| s.4).collect();
    for (cm, slot, err, good, _) in sims.iter() {
        let after = *slot >= b_;
        *sc.entry((cm.clone(), after)).or_default() += 1;
        if after != (err.is_none() && *good) {
            sbad.push(format!("{cm} slot {slot}: {err:?}"));
        }
    }
    let crossed = ["processed", "confirmed", "finalized"].iter().all(|cm| sc.get(&(cm.to_string(), false)).is_some() && sc.get(&(cm.to_string(), true)).is_some());
    env.check("E8 simulateTransaction follows the bank it runs on: fails before the boundary, hashes from it on, at every commitment", sbad.is_empty() && crossed && units.len() == 1, &format!("{} simulations, {} unexpected {:?}; (commitment, after) counts {sc:?}; units of the successful ones {units:?}", sims.len(), sbad.len(), &sbad[..sbad.len().min(4)]));
    let pf = pre_flight.lock().unwrap();
    let pf_bad: Vec<String> = pf.iter().filter(|(slot, r)| (*slot + 2 < b_ && r.is_ok()) || (*slot > b_ + 2 && r.is_err())).map(|(s, r)| format!("{s}: {r:?}")).collect();
    env.check("E9 the preflight of sendTransaction refuses parameters = 1 before the boundary and accepts it after", pf_bad.is_empty() && pf.iter().any(|x| x.1.is_ok()) && pf.iter().any(|x| x.1.is_err()), &format!("{} sent, {} accepted, {} refused; unexpected (more than 2 slots from the boundary): {:?}", pf.len(), pf.iter().filter(|x| x.1.is_ok()).count(), pf.iter().filter(|x| x.1.is_err()).count(), &pf_bad[..pf_bad.len().min(4)]));
    drop(pf);
    drop(sims);

    // ------------------------------------------------------------ after activation
    env.head("after activation: every loader and sBPF version, the whole battery");
    let mut summary = vec![];
    let mut all_ok = true;
    let mut ref_rows: Option<Vec<String>> = None;
    // the probe of the validator test passes 0x10 as an address that does not map; in sBPF v3 it maps (read-only
    // data starts at 0), so that probe's sBPF v3 build is judged as H3, which differs in that one constant only.
    // What the old one does with the five calls that use 0x10 is shown, not judged.
    {
        let s3 = pk("S3");
        for x in cases().iter().filter(|x| x.call.inputs.iter().any(|i| i.0 == 1) || x.call.vals_mode == 3) {
            let mut lines = vec![];
            for p_ in [1u64, 0] {
                let mut call = x.call.clone();
                call.parameters = p_;
                let l = send(rpc, &payer, &[ix_cu_limit(200_000), ix(&s3, call.data(), &[])], &[])?;
                lines.push(format!("parameters {p_}: {} {:?}", l.outcome(), returned(&l.ret).map(|r| (r.0, r.1))));
            }
            env.say(&format!("     old probe, sBPF v3, {}: {}", x.name, lines.join(" | ")));
        }
    }
    for (label, p, v1) in targets.iter().filter(|t| t.1 != pk("S3")) {
        let (ok, detail, rows) = battery(env, rpc, &payer, p, *v1, &book)?;
        all_ok &= ok;
        summary.push(format!("{label}: {detail}"));
        // the outcome of each case must be the same in every program, but for the alignment rule of loader v1
        if !v1 {
            match &ref_rows {
                None => ref_rows = Some(rows),
                Some(r) => {
                    if *r != rows {
                        all_ok = false;
                        summary.push(format!("{label}: outcomes differ from loader v3 sBPF v0"));
                    }
                }
            }
        }
    }
    env.check("E10 after activation: 96 vectors and 46 error and edge cases with their charges, in every loader and sBPF version", all_ok, &summary.join("; "));
    let (v4_post, v4_raw_post) = (v4(&k4)?, v4(&k5)?);
    env.say(&format!("     loader v4, well-formed account, after activation, parameters 1, 0, 2: {:?}", v4_post));
    env.say(&format!("     loader v4, raw ELF, after activation, parameters 1, 0, 2: {:?}", v4_raw_post));
    // The rule, written from the source before the run (agave 5426d0ee): svm/src/program_loader.rs loads a loader-v4
    // account whose state is not Retracted; invoke_context.rs process_executable_chain then looks up the loader of the
    // program (LoaderV4...) as a builtin, and no builtin of loader v4 exists (builtins/src has none; its feature
    // enable_loader_v4 is LoaderV4WasAbandoned...), so every call ends in UnsupportedProgramId, inside a transaction
    // that lands, before the probe runs. The raw-ELF account must still give what the earlier runs saw.
    let want = "simulated: {\"InstructionError\":[1,\"UnsupportedProgramId\"]}";
    let well: Vec<&(String, bool)> = v4_pre.iter().chain(&v4_post).collect();
    let well_ok = well.iter().all(|(s, ran)| *s == well[0].0 && !ran) && well[0].0.starts_with(want) && well[0].0.contains("landed, {\"InstructionError\":[1,\"UnsupportedProgramId\"]}");
    let raw: Vec<&(String, bool)> = v4_raw_pre.iter().chain(&v4_raw_post).collect();
    let raw_ok = raw.iter().all(|(s, _)| *s == raw[0].0) && raw[0].0.contains("ProgramCacheHitMaxLimit") && raw[0].0.contains("never landed");
    env.check(
        "E11 loader v4: a well-formed program account cannot run (UnsupportedProgramId, the transaction lands, the probe never runs), before and after activation, whatever parameters says; the raw-ELF account of the earlier runs gives ProgramCacheHitMaxLimit and never lands",
        well_ok && raw_ok,
        &format!("well-formed, all six calls: {} (probe ran: {}); raw ELF, all six calls: {}", well[0].0, well.iter().any(|x| x.1), raw[0].0),
    );

    // CPI
    env.head("after activation: CPI");
    let (mut cpi_ok, mut cpi_rows) = (true, vec![]);
    for (leaf_name, leaf) in [("T", t), ("loader v1", k1), ("loader v2", k2)] {
        for (top_name, top) in [("sBPF v0", cp), ("sBPF v3", cp3)] {
            let mut row = vec![];
            for depth in 0..=max_depth + 1 {
                let bl = send(rpc, &payer, &[ix_cu_limit(1_400_000), nest(depth, 1 | 2, &leaf, &two, &top)], &[])?;
                book.add(&bl.sig, false, true, false);
                let mut zero = two.clone();
                zero.parameters = 0;
                let bn = send(rpc, &payer, &[ix_cu_limit(1_400_000), nest(depth, 1 | 2 | 4, &leaf, &zero, &top)], &[])?;
                // expected: the leaf's H(1, 2), then H(x, x) at every level on the way up
                let (mut xb, mut xn) = (bls(env, &[int(1), int(2)]), bn254(&[int(1), int(2)], false));
                for _ in 0..=depth {
                    xb = bls(env, &[xb.to_vec(), xb.to_vec()]);
                    xn = bn254(&[xn.to_vec(), xn.to_vec()], false);
                }
                let fine = if depth <= max_depth {
                    bl.err.is_none() && bl.ret == xb && bn.err.is_none() && bn.ret == xn && bl.cu == bn.cu
                } else {
                    bl.err.is_some() && bl.err == bn.err && bl.why() == bn.why() && bl.cu == bn.cu
                };
                cpi_ok &= fine;
                row.push(if fine { if depth <= max_depth { format!("{}", bl.cu) } else { "limit".into() } } else { format!("BAD({} {} CU / {} {} CU / ret {} want {})", bl.outcome(), bl.cu, bn.outcome(), bn.cu, hex(&bl.ret), hex(&xb)) });
                if depth == max_depth + 1 && fine {
                    cpi_rows.push(format!("depth {} with {top_name} over {leaf_name}: {}", max_depth + 1, bl.outcome()));
                }
            }
            cpi_rows.push(format!("{top_name} over {leaf_name}: units at depth 0..{max_depth} (equal for both curves): {}", row.join(" ")));
        }
    }
    env.check(&format!("E12 CPI depth 0 to {max_depth}, every level hashes before and after its call and passes the result up as return data: equal to the reference, same units as BN254; depth {} refused alike", max_depth + 1), cpi_ok, &format!("{} rows", cpi_rows.len()));
    for r in &cpi_rows {
        env.say(&format!("     {r}"));
    }
    // why E12 failed in the first run: that build of the CPI program chose the curve with a branch
    {
        let cb = pk("CB");
        let mut zero = two.clone();
        zero.parameters = 0;
        let mut row = vec![];
        for depth in 0..=2u8 {
            let bl = send(rpc, &payer, &[ix_cu_limit(1_400_000), nest(depth, 1 | 2, &t, &two, &cb)], &[])?;
            let bn = send(rpc, &payer, &[ix_cu_limit(1_400_000), nest(depth, 1 | 2 | 4, &t, &zero, &cb)], &[])?;
            row.push(format!("depth {depth}: BLS12-381 {} {} CU, BN254 {} {} CU", bl.outcome(), bl.cu, bn.outcome(), bn.cu));
        }
        env.say(&format!("     the CPI program of the first run (curve chosen by a branch): {}", row.join("; ")));
    }

    // memory
    env.head("after activation: the output and the inputs in every kind of memory");
    memory(env, rpc, &payer, &cp, &t, &book)?;

    // simulation after activation
    let call = Call::new(1, 0, &[int(7), int(8)]);
    let bh = rpc.blockhash()?;
    let (w, _) = wire(&[ix_cu_limit(200_000), ix(&t, call.data(), &[])], &payer, &[], &bh);
    let sim = simulate(rpc, &w, "confirmed", true)?;
    let real = send(rpc, &payer, &[ix_cu_limit(200_000), ix(&t, call.data(), &[])], &[])?;
    let sim2 = rpc.call("simulateTransaction", json!([BASE64_STANDARD.encode(&w), {"encoding": "base64", "sigVerify": false, "replaceRecentBlockhash": true, "commitment": "processed"}]))?;
    let deep = wire(&[ix_cu_limit(1_400_000), nest(max_depth, 1 | 2, &t, &two, &cp)], &payer, &[], &bh).0;
    let sim3 = rpc.call("simulateTransaction", json!([BASE64_STANDARD.encode(&deep), {"encoding": "base64", "commitment": "processed", "innerInstructions": true}]))?;
    let mut xb = bls(env, &[int(1), int(2)]);
    for _ in 0..=max_depth {
        xb = bls(env, &[xb.to_vec(), xb.to_vec()]);
    }
    let ret3 = sim3["value"]["returnData"]["data"][0].as_str().and_then(|s| BASE64_STANDARD.decode(s).ok()).unwrap_or_default();
    let inner = sim3["value"]["innerInstructions"][0]["instructions"].as_array().map(|a| a.len()).unwrap_or(0);
    let want = bls(env, &[int(7), int(8)]);
    let ok = sim.err.is_none() && returned(&sim.ret).is_some_and(|r| unhex(&r.2) == want) && sim.units == real.cu && real.ret == sim.ret && sim2["value"]["err"].is_null() && ret3 == xb && inner == max_depth as usize + 1;
    env.check(
        &format!("E13 simulateTransaction after activation: the hash, its return data and its units equal the real transaction; without signature check; CPI depth {max_depth} with {} inner instructions ({max_depth} levels and the leaf)", max_depth + 1),
        ok,
        &format!("simulated {} units, real {}; replaced blockhash: {}; depth {max_depth}: return data {} the reference, {inner} inner instructions", sim.units, real.cu, if sim2["value"]["err"].is_null() { "ok" } else { "error" }, if ret3 == xb { "equal to" } else { "NOT equal to" }),
    );

    // the state-changing calls the controls are judged by
    let l = send(rpc, &payer, &[ix_cu_limit(200_000), ix(&t, two.data(), &[AccountMeta::new(record[1], false)])], &[])?;
    book.add(&l.sig, true, true, false);
    let inputs: Vec<Vec<u8>> = (1..=12).map(int).collect();
    let l12 = send(rpc, &payer, &[ix_cu_limit(200_000), ix(&t, Call::new(1, 0, &inputs).data(), &[AccountMeta::new(record[1], false)])], &[])?;
    book.add(&l12.sig, true, true, true);
    env.check("E14 a hash of 12 inputs written to an account", l12.err.is_none() && returned(&l12.ret).is_some_and(|r| unhex(&r.2) == bls(env, &inputs)), &format!("slot {} {}", l12.slot, l12.outcome()));

    // ------------------------------------------------------------ the nodes, and replays
    env.head("the three nodes, then replays of P0's ledger");
    std::thread::sleep(Duration::from_secs(4));
    let mut slots = (None::<u64>, None::<u64>);
    for (sig, stateful, one, wide) in book.list.lock().unwrap().iter().filter(|e| e.1) {
        if let Some(l) = rpc.transaction(sig) {
            if *one && l.err.is_some() {
                slots.0 = Some(slots.0.unwrap_or(l.slot).min(l.slot));
            }
            if *wide && l.err.is_none() {
                slots.1 = Some(slots.1.unwrap_or(l.slot).min(l.slot));
            }
        }
    }
    let end = c.nodes.iter().map(|n| n.rpc.slot("finalized").unwrap_or(0)).min().unwrap();
    c.stop_all();
    let f: Vec<_> = c.nodes.iter().map(|n| n.frozen()).collect();
    let refs: Vec<&BTreeMap<u64, Vec<String>>> = f.iter().collect();
    let (common, differ, first) = agree(&refs, 0, end);
    let panics: Vec<usize> = c.nodes.iter().map(|n| n.grep(&["panicked at", "bank hash mismatch"]).len()).collect();
    env.check("E15 the three nodes froze the same bank hash in every slot, and none panicked", differ == 0 && common > 600 && panics.iter().all(|p| *p == 0), &format!("{common} slots frozen by at least two of them (0 to {end}), {differ} differ {first:?}; panics or mismatches per node {panics:?}"));
    // The program cache, from its own statistics (one debug line a bank, see net.rs): in b the SHA-512 feature changes the
    // program runtime environment at the boundary, so entries compiled for the old one are pruned when the root passes it
    // (Prunes-Environment), after the cache recompiled the programs in the last 256 slots of the epoch (Insertions there).
    // In a only the new feature activates; it is read at run time inside the syscall and does not change the
    // environment, so nothing is pruned for that reason. Rule written before the run: b > 0 on every node, first after a
    // bank of the new epoch was frozen; a = 0 on every node; both need the statistics lines to be there.
    let stats: Vec<(u64, u64, Option<u64>, u64)> = c.nodes.iter().map(|n| crate::net::cache_stats(&n.logs[0], b_ - 256, b_)).collect();
    let stats_ok = stats.iter().all(|s| s.0 > 500) && if b { stats.iter().all(|s| s.1 > 0 && s.2.is_some_and(|f| f >= b_)) } else { stats.iter().all(|s| s.1 == 0) };
    env.check(
        &if b { "E5c the program cache was rebuilt for the new program runtime environment at the boundary: entries of the old one pruned after the first bank of the new epoch".to_string() } else { "E5c control: no program runtime environment change, nothing pruned for it (the new feature does not change the environment)".to_string() },
        stats_ok,
        &format!("per node (statistics lines, Prunes-Environment in all, last bank frozen before the first prune, Insertions while the banks {} to {} were frozen): {stats:?}", b_ - 256, b_ - 1),
    );
    // the slots the controls must stop at: the first state-changing call that the gate refused, and the first
    // state-changing hash of 12 inputs (read while P0 still ran; see above)
    replays(env, &c, 0, b_, slots.0, slots.1, &BTreeSet::new())
}

pub struct Sim {
    pub err: Option<String>,
    pub logs: Vec<String>,
    pub slot: u64,
    pub ret: Vec<u8>,
    pub units: u64,
}
/// simulateTransaction. With `sig_verify` the transaction's own blockhash is used; without, the node
/// replaces it, so that the call can run on the bank of any commitment.
pub fn simulate(rpc: &Rpc, w: &[u8], commitment: &str, sig_verify: bool) -> Result<Sim, String> {
    let v = rpc.call("simulateTransaction", json!([BASE64_STANDARD.encode(w), {"encoding": "base64", "commitment": commitment, "sigVerify": sig_verify, "replaceRecentBlockhash": !sig_verify}]))?;
    let x = &v["value"];
    Ok(Sim {
        err: if x["err"].is_null() { None } else { Some(x["err"].to_string()) },
        logs: x["logs"].as_array().map(|a| a.iter().map(|l| l.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default(),
        slot: v["context"]["slot"].as_u64().unwrap_or(0),
        ret: x["returnData"]["data"][0].as_str().and_then(|s| BASE64_STANDARD.decode(s).ok()).unwrap_or_default(),
        units: x["unitsConsumed"].as_u64().unwrap_or(0),
    })
}

/// The 96 vectors and the 46 cases of the validator test against one program. Returns (pass, detail, one
/// row per case that does not depend on addresses, to compare programs).
fn battery(env: &Env, rpc: &Rpc, payer: &Keypair, p: &Pubkey, v1: bool, _book: &Book) -> Result<(bool, String, Vec<String>), String> {
    let v: Value = serde_json::from_str(&fs::read_to_string(env.top.join("simd-poseidon-bls-doc/v5/assets/test-vectors.json")).unwrap()).unwrap();
    let list = v["vectors"].as_array().unwrap();
    let calls: Vec<Call> = list
        .iter()
        .map(|x| {
            let inputs: Vec<Vec<u8>> = x["inputs"].as_array().unwrap().iter().map(|h| unhex(h.as_str().unwrap())).collect();
            Call::new(1, (x["endianness"] == "little") as u64, &inputs)
        })
        .collect();
    let landed = send_many(rpc, payer, &calls.iter().map(|c| vec![ix(p, c.data(), &[])]).collect::<Vec<_>>())?;
    let no_meter = std::env::var("EDGE_NO_METER").is_ok();
    let (mut good, mut overhead) = (0, BTreeMap::new());
    for ((x, l), call) in list.iter().zip(&landed).zip(&calls) {
        if let Some((rc, used, out)) = returned(&l.ret) {
            if l.err.is_none() && rc == 0 && out == x["output"].as_str().unwrap() {
                good += 1;
            }
            if !no_meter {
                *overhead.entry(used - cost(call.val_len)).or_insert(0) += 1;
            }
        }
    }
    let overhead_value = overhead.keys().next().copied().unwrap_or(0);
    let cs = cases();
    let with = |p_: Option<u64>| -> Vec<Vec<Instruction>> {
        cs.iter()
            .map(|x| {
                let mut call = x.call.clone();
                call.parameters = p_.unwrap_or(call.parameters);
                vec![ix_cu_limit(200_000), ix(p, call.data(), &[])]
            })
            .collect()
    };
    let got = send_many(rpc, payer, &with(None))?;
    let base = send_many(rpc, payer, &with(Some(7)))?;
    let bn = send_many(rpc, payer, &with(Some(0)))?;
    let (mut ok_n, mut charged, mut same, mut compared) = (0, 0, 0, 0);
    let mut rows = vec![];
    let mut odd = vec![];
    for (i, x) in cs.iter().enumerate() {
        let l = &got[i];
        let r = returned(&l.ret);
        // loader v1 is exempt from the alignment rule: its misaligned descriptors are read, and the call hashes
        let misaligned_only = x.name == "descriptors misaligned";
        let want = if v1 && misaligned_only { Want::Hash } else { x.want.clone() };
        let ok = match &want {
            Want::Abort(text) => l.err.is_some() && l.why().contains(text) && l.ret.is_empty(),
            Want::One => l.err.is_none() && r.as_ref().is_some_and(|r| r.0 == 1 && (r.2 == "aa".repeat(32))),
            Want::Hash => l.err.is_none() && r.as_ref().is_some_and(|r| r.0 == 0 && unhex(&r.2) == x.call.reference(&env.reference)),
        };
        let charge = match &want {
            Want::Abort(_) => l.cu as i64 - base[i].cu as i64,
            // without sol_remaining_compute_units (EDGE_NO_METER) a call that returns cannot measure its own charge
            _ if no_meter => x.charge as i64,
            _ => r.as_ref().map(|r| r.1 as i64 - overhead_value as i64).unwrap_or(-1),
        };
        ok_n += ok as u32;
        charged += (charge == x.charge as i64) as u32;
        if x.same_as_bn254 && !(v1 && misaligned_only) {
            compared += 1;
            same += (l.err == bn[i].err && l.why() == bn[i].why() && l.cu == bn[i].cu && l.ret == bn[i].ret) as u32;
        }
        if !ok || charge != x.charge as i64 {
            odd.push(format!("{}: wanted {want:?} charge {}, got {} charge {charge}", x.name, x.charge, l.outcome()));
        }
        rows.push(format!("{}|{:?}|{}|{}", x.name, want, ok, charge));
    }
    let n = cs.len() as u32;
    let pass = good == 96 && (no_meter || overhead.len() == 1) && ok_n == n && charged == n && same == compared;
    let mut detail = format!("vectors {good}/96, cases {ok_n}/{n}, charges {charged}/{n}{}, same as BN254 {same}/{compared}", if no_meter { " (aborts only: no meter)" } else { "" });
    if !odd.is_empty() {
        detail.push_str(&format!(" UNEXPECTED {odd:?}"));
    }
    if v1 {
        let i = cs.iter().position(|x| x.name == "descriptors misaligned").unwrap();
        detail.push_str(&format!(" (misaligned descriptors: {})", if got[i].err.is_none() { format!("returns {}", returned(&got[i].ret).map(|r| r.0).unwrap_or(99)) } else { got[i].outcome() }));
    }
    Ok((pass, detail, rows))
}

/// 64 bytes, each below 0x30, so that every 32 of them in a row are below both moduli
fn pattern(seed: u8) -> Vec<u8> {
    (0..64u32).map(|i| ((seed as u32 * 31 + i * 7) % 0x30) as u8).collect()
}

/// The output and the inputs in each kind of memory (see programs/cpi): BLS12-381 must end exactly as BN254,
/// hash right where the inputs are known, and leave the hash in the account when the output is there.
fn memory(env: &Env, rpc: &Rpc, payer: &Keypair, cp: &Pubkey, probe: &Pubkey, _book: &Book) -> Result<(), String> {
    let (a0, a1, a2) = (Keypair::new(), Keypair::new(), Keypair::new());
    for (k, owner) in [(&a0, cp), (&a1, cp), (&a2, probe)] {
        let l = send(rpc, payer, &[ix_create_account(&payer.pubkey(), &k.pubkey(), 10_000_000, 64, owner)], &[k])?;
        if l.err.is_some() {
            return Err(format!("memory account: {}", l.outcome()));
        }
    }
    let (p1, p2, p3) = (pattern(1), pattern(2), pattern(3));
    let fill = |k: &Pubkey, p: &[u8]| -> Instruction {
        let mut d = vec![2u8];
        d.extend_from_slice(p);
        ix(cp, d, &[AccountMeta::new(*k, false)])
    };
    send(rpc, payer, &[fill(&a1.pubkey(), &p2)], &[])?;
    let mem = |params: u64, out: u8, inp: u8| -> Instruction {
        let mut d = vec![1u8];
        d.extend_from_slice(&params.to_le_bytes());
        d.extend_from_slice(&[out, inp]);
        d.extend_from_slice(&p3);
        ix(cp, d, &[AccountMeta::new(a0.pubkey(), false), AccountMeta::new_readonly(a1.pubkey(), false), AccountMeta::new(a2.pubkey(), false)])
    };
    // what the output memory holds before the call, where it is known
    let at_out = |out: u8| -> Option<Vec<u8>> {
        match out {
            0 | 1 => Some(vec![0xAA; 32]),
            2 => Some(p1[0..32].to_vec()),
            3 => Some(p1[1..33].to_vec()),
            4 => Some(p1[32..64].to_vec()),
            6 => Some(p2[0..32].to_vec()),
            7 => Some(vec![0; 32]),
            8 => Some(p3[0..32].to_vec()),
            _ => None,
        }
    };
    let inputs = |out: u8, inp: u8| -> Option<(Vec<u8>, Vec<u8>)> {
        match inp {
            0 | 3 => Some((p3[..32].to_vec(), p3[32..].to_vec())),
            1 => Some((p1[..32].to_vec(), p1[32..].to_vec())),
            2 => Some((p2[..32].to_vec(), p2[32..].to_vec())),
            5 => at_out(out).map(|m| (m.clone(), m)),
            _ => None,
        }
    };
    let combos: Vec<(u8, u8)> = (0..=9u8).flat_map(|o| (0..=5u8).map(move |i| (o, i))).collect();
    let txs = |params: u64| -> Vec<Vec<Instruction>> { combos.iter().map(|(o, i)| vec![ix_cu_limit(200_000), fill(&a0.pubkey(), &p1), mem(params, *o, *i)]).collect() };
    let one = send_many(rpc, payer, &txs(1))?;
    let zero = send_many(rpc, payer, &txs(0))?;
    let (mut same, mut right, mut known, mut bad) = (0, 0, 0, vec![]);
    let mut table: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (k, (o, i)) in combos.iter().enumerate() {
        let (l1, l0) = (&one[k], &zero[k]);
        let rc = |l: &Landed| (l.ret.len() == 40).then(|| u64::from_le_bytes(l.ret[..8].try_into().unwrap()));
        let eq = l1.err == l0.err && l1.why() == l0.why() && l1.cu == l0.cu && rc(l1) == rc(l0);
        same += eq as u32;
        if !eq {
            bad.push(format!("out {o} in {i}: {} rc {:?} / BN254 {} rc {:?}", l1.outcome(), rc(l1), l0.outcome(), rc(l0)));
        }
        if let (Some(0), Some((x, y))) = (rc(l1), inputs(*o, *i)) {
            known += 1;
            if l1.ret[8..40] == bls(env, &[x, y]) {
                right += 1;
            } else {
                bad.push(format!("out {o} in {i}: wrong hash"));
            }
        }
        let what = match (&l1.err, rc(l1)) {
            (None, Some(r)) => format!("returns {r}"),
            _ => l1.why().split(" at address").next().unwrap_or("").to_string(),
        };
        table.entry(what).or_default().push(format!("{o}/{i}"));
    }
    // persisted: the output in account 0 must be in the account afterwards
    let mut persisted = 0;
    for o in 2..=4u8 {
        for i in [0u8, 1, 5] {
            let l = send(rpc, payer, &[ix_cu_limit(200_000), fill(&a0.pubkey(), &p1), mem(1, o, i)], &[])?;
            let off = [0usize, 0, 0, 1, 32][o as usize];
            let acct = rpc.account(&a0.pubkey()).map(|a| a.0).unwrap_or_default();
            if l.err.is_none() && l.ret.len() == 40 && acct.len() == 64 && acct[off..off + 32] == l.ret[8..40] {
                persisted += 1;
            } else {
                bad.push(format!("out {o} in {i}: account after the call does not hold the hash ({})", l.outcome()));
            }
        }
    }
    env.check(
        "E16 the output and the inputs in each kind of memory: BLS12-381 ends exactly as BN254 (error, log, units, return value); the hash is right where the inputs are known; written into an account it stays there",
        same == combos.len() as u32 && right == known && known >= 20 && persisted == 9,
        &format!("{same} of {} combinations end as with BN254; {right} of {known} hashes with known inputs right; {persisted} of 9 hashes found in the account afterwards{}", combos.len(), if bad.is_empty() { String::new() } else { format!("; {bad:?}") }),
    );
    for (what, list) in &table {
        env.say(&format!("     {what:<60} out/in: {}", list.join(" ")));
    }
    Ok(())
}

/// Replays of P0's ledger from genesis by each build: P must agree with every bank hash, the others must
/// refuse exactly where they differ (the controls show that the comparison can see a difference).
pub fn replays(env: &Env, c: &Cluster, from: usize, boundary: u64, gated: Option<u64>, wide: Option<u64>, forks: &BTreeSet<u64>) -> Result<(), String> {
    let truth = c.nodes[from].frozen();
    // U refuses the first bank of the new epoch that this node froze
    let first_new = truth.keys().find(|s| **s >= boundary).copied();
    env.say(&format!("replaying the ledger of {}", c.nodes[from].name));
    for (build, expect, label) in [
        (&env.p, None, "P: every bank hash equal"),
        (&env.u, first_new,"U (untouched): equal until the first slot of the new epoch, then it refuses"),
        (&env.n, gated, "control N (no gate): refuses the first block with a state-changing call that the gate refused"),
        (&env.w, wide, "control W (one wrong digit): refuses the first block with a state-changing hash of 12 inputs"),
    ] {
        let log = c.dir.join(format!("replay-{}.log", build.name));
        let t = Instant::now();
        let status = verify_ledger(env, build, &c.nodes[from].ledger, &log, &["--no-snapshot"])?; // from genesis, also when the ledger holds snapshots
        let got = crate::net::frozen(&log);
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
        let refused = crate::net::grep(&log, &["bank hash mismatch"]);
        let last = got.keys().max().copied().unwrap_or(0);
        let detail = format!("expected first difference {expect:?}; slots 0 to {last}: {equal} equal, {differ} differ (first {first:?}), {:.0} s, {status}", t.elapsed().as_secs_f32());
        // A ledger with forks (the fork test) holds more than one first bank of the new epoch: the ledger tool
        // replays every fork, so U refuses each of them. `forks` lists those banks; elsewhere it is empty and a
        // control must stop at its first difference.
        let wrong: Vec<u64> = got.iter().filter(|(s, h)| truth.get(s).is_some_and(|x| x != *h)).map(|(s, _)| *s).collect();
        let ok = match expect {
            None => differ == 0 && refused.is_empty() && last > boundary + 50 && equal > 500,
            Some(s) => first == Some(s) && !refused.is_empty() && equal > 10 && (last == s || (build.name == "U" && wrong.iter().all(|w| forks.contains(w)) && forks.contains(&last))),
        };
        env.check(&format!("R replay by {label}"), ok, &detail);
        // every refusal, not only the first (the fork test's U refuses more than one bank)
        for l in refused.iter().take(20) {
            env.say(&format!("     {l}"));
        }
    }
    let _ = sh("true");
    Ok(())
}
