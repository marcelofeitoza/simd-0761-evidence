//! Tests 1, 2, 3, 4 and 7: one patched validator.
use crate::{
    cluster::{frozen, frozen_at, grep, verify_ledger, Cluster, Kind},
    flow::*,
    kit::{Bls, Bn},
    probe::{cases, chain_data, cost, returned, Call, Want},
    refhash::{fr_bytes, unhex, Reference},
    rpc::*,
    Run,
};
use ark_bls12_381::Fr;
use serde_json::{json, Value};
use solana_instruction::Instruction;
use solana_keypair::Keypair;
use solana_pubkey::Pubkey;
use solana_signer::Signer;
use std::{
    collections::BTreeMap,
    fs,
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

fn int(i: u64) -> Vec<u8> {
    let mut v = vec![0u8; 24];
    v.extend_from_slice(&i.to_be_bytes());
    v
}

pub fn run(run: &Run) -> Result<(), String> {
    let reference = Reference::load(&fs::read_to_string(run.top.join("simd-poseidon-bls-doc/v5/assets/bls12381_x5_params.txt")).unwrap());
    run.head("proofs");
    let bn = jobs::<Bn>(run, 2);
    let bls = jobs::<Bls>(run, 3);
    run.say("Groth16 proofs made with arkworks for both curves; the keys are the ones the program embeds");

    run.head("a patched validator (P), the feature not active");
    let mut c = Cluster::start(run, "single", &[Kind::P], 256)?;
    let payer = Keypair::try_from(&c.payer.to_bytes()[..]).unwrap();
    let feature = feature_key(run)?;
    let rpc = &c.nodes[0].rpc;
    run.say(&format!("version {}", rpc.call("getVersion", json!([]))?));
    let first_slot = rpc.slot("confirmed")?;

    // ------------------------------------------------------------ test 1
    run.head("TEST 1. gate off");
    run.check("1.1 the feature account does not exist", feature_state(rpc, &feature.pubkey()).is_none(), &feature.pubkey().to_string());
    let e2e = deploy(run, &c, &run.top.join("simd-poseidon-bls-e2e/sbf-out/e2e_program.so"))?;
    let e2e_v3 = deploy(run, &c, &run.top.join("simd-poseidon-bls-e2e/sbf-out-v3/e2e_program.so"))?;
    let probe = deploy(run, &c, &run.work.join("sbf/probe_program.so"))?;
    run.check("1.2 three programs deployed by transactions", true, "end-to-end program as sBPF v0 and v3, probe program");

    let tree_bn = new_tree::<Bn>(rpc, &payer, &e2e)?;
    let l = transact::<Bn>(rpc, &payer, &e2e, &tree_bn, &bn[0], 157_000)?;
    let (root, same) = root_of::<Bn>(rpc, &tree_bn, &bn[0].root_after);
    run.check("1.3 BN254 flow works with the gate off", l.err.is_none() && same, &format!("{}, slot {}, {} bytes, {} CU, root {}... equal to the reference: {same} (Bank: 789 bytes, 141,215 CU) sig {}", l.outcome(), l.slot, l.size, l.cu, &root[..16], l.sig));
    run.check("1.4 its cost and size equal the Bank figures", (l.cu, l.size) == (141_215, 789), &format!("{} CU, {} bytes", l.cu, l.size));

    let tree_bls = new_tree::<Bls>(rpc, &payer, &e2e)?;
    let before = rpc.account(&tree_bls).unwrap().0;
    let l = transact::<Bls>(rpc, &payer, &e2e, &tree_bls, &bls[0], 157_000)?;
    let unchanged = rpc.account(&tree_bls).unwrap().0 == before;
    run.check("1.5 BLS12-381 flow fails with the gate off, the tree is untouched", l.err.is_some() && l.why().contains("Invalid parameters") && unchanged, &format!("{}, {} CU", l.outcome(), l.cu));

    // every case with parameters = 1 must look exactly like an unknown value
    let list = cases();
    let with = |p: u64| -> Vec<Vec<Instruction>> {
        list.iter()
            .map(|x| {
                let mut call = x.call.clone();
                call.parameters = p;
                vec![ix_cu_limit(200_000), ix_probe(&probe, call.data())]
            })
            .collect()
    };
    let shape = |l: &Landed| (l.err.clone(), l.cu, l.fee, l.logs.clone(), l.ret.clone());
    let one = send_many(rpc, &payer, &with(1))?;
    let mut differ = 0;
    for p in [2u64, 12345, u64::MAX] {
        let other = send_many(rpc, &payer, &with(p))?;
        differ += one.iter().zip(&other).filter(|(a, b)| shape(a) != shape(b)).count();
    }
    let all_fail = one.iter().all(|l| l.why().contains("Invalid parameters"));
    run.check(
        "1.6 gate off: parameters = 1 fails exactly like an unknown value",
        differ == 0 && all_fail,
        &format!("{} different calls x parameters 2, 12345 and 2^64 - 1: error, log lines, units, fee and return data compared, {differ} differences", list.len()),
    );
    run.say(&format!("     for example: {} | {:?}", one[0].outcome(), one[0].logs));

    // ------------------------------------------------------------ test 2
    run.head("TEST 2. activation by a signed transaction, and the BLS12-381 flow");
    let (act, boundary) = activate(run, &c)?;
    run.check("2.1 before the epoch ends the feature is pending, not active", feature_state(rpc, &feature.pubkey()) == Some(None), &format!("slot {}", act.slot));
    let l = transact::<Bls>(rpc, &payer, &e2e, &tree_bls, &bls[0], 157_001)?;
    run.check("2.2 pending: the BLS12-381 flow still fails", l.why().contains("Invalid parameters"), &format!("slot {} {}", l.slot, l.outcome()));
    // a stream of calls through the epoch boundary (test 7)
    let stream = stream(rpc, &payer, &probe, boundary)?;
    let activated = feature_state(rpc, &feature.pubkey()).flatten();
    run.check("2.3 the feature became active at the epoch boundary", activated.is_some_and(|s| s >= boundary && s < boundary + 8), &format!("activated_at {activated:?}, first slot of the epoch {boundary}"));
    let activated = activated.unwrap_or(boundary);

    let l = transact::<Bls>(rpc, &payer, &e2e, &tree_bls, &bls[0], 157_002)?;
    let (root, same) = root_of::<Bls>(rpc, &tree_bls, &bls[0].root_after);
    run.check("2.4 ONE transaction: Groth16 proof over BLS12-381 verified and two leaves appended", l.err.is_none() && same, &format!("{}, signature {}, slot {}, {} bytes, {} CU, fee {}, root {root} equal to the independent reference: {same}", l.outcome(), l.sig, l.slot, l.size, l.cu, l.fee));
    run.check("2.5 its cost and size equal the Bank figures", (l.cu, l.size) == (142_207, 917), &format!("{} CU, {} bytes (Bank: 142,207 CU, 917 bytes)", l.cu, l.size));
    let l = transact::<Bls>(rpc, &payer, &e2e, &tree_bls, &bls[1], 157_003)?;
    let (_, same) = root_of::<Bls>(rpc, &tree_bls, &bls[1].root_after);
    run.check("2.6 a second one on the same tree", l.err.is_none() && same && l.cu == 142_201, &format!("{}, {} CU (Bank: 142,201), root equal to the reference: {same}", l.outcome(), l.cu));
    let t3 = new_tree::<Bls>(rpc, &payer, &e2e_v3)?;
    let l = transact::<Bls>(rpc, &payer, &e2e_v3, &t3, &bls[0], 157_000)?;
    let (_, same) = root_of::<Bls>(rpc, &t3, &bls[0].root_after);
    run.check("2.7 the sBPF v3 build of the program", l.err.is_none() && same && l.cu == 142_113, &format!("{}, {} CU (Bank: 142,113), root equal to the reference: {same}", l.outcome(), l.cu));
    let l = transact::<Bn>(rpc, &payer, &e2e, &tree_bn, &bn[1], 157_000)?;
    let (_, same) = root_of::<Bn>(rpc, &tree_bn, &bn[1].root_after);
    run.check("2.8 the BN254 flow still costs the same", l.err.is_none() && same && l.cu == 141_209, &format!("{}, {} CU (Bank: 141,209), root equal to the reference: {same}", l.outcome(), l.cu));
    in_program(run, rpc, &payer, &e2e, &bls[0])?;

    // ------------------------------------------------------------ test 3
    run.head("TEST 3. the proposal's test vectors and error cases");
    let overhead = vectors(run, rpc, &payer, &probe)?;
    errors(run, rpc, &payer, &probe, &reference, overhead)?;

    // ------------------------------------------------------------ test 7 (the boundary; malformed calls are in test 3)
    run.head("TEST 7. calls in flight during activation");
    boundary_result(run, rpc, &stream, activated)?;
    budget(run, rpc, &payer, &probe)?;

    // ------------------------------------------------------------ test 4
    run.head("TEST 4. load");
    let filled = load(run, &c, &payer, &probe, &reference)?;

    // ------------------------------------------------------------ the node itself
    run.head("the validator after all of this");
    let last = rpc.slot("finalized")?;
    let blocks = rpc.blocks(first_slot, last)?;
    run.check("the validator is still healthy", rpc.call("getHealth", json!([])).is_ok() && c.nodes[0].exited().is_none(), &format!("finalized slot {last}; {} blocks in {} slots", blocks.len(), last - first_slot + 1));
    // a machine that other programs share is now and then too late for a 200 ms slot
    let late = ["block production failure", "Unable to produce window"];
    let (slow, bad): (Vec<String>, Vec<String>) = grep(&c.nodes[0].log, &["panicked", " ERROR "]).into_iter().partition(|l| late.iter().any(|x| l.contains(x)));
    run.check("no panic, and no ERROR in its log except a late block", bad.is_empty(), &format!("{} lines {}; late blocks: {}", bad.len(), bad.first().cloned().unwrap_or_default(), slow.len()));
    for l in slow {
        run.say(&format!("     {l}"));
    }
    let f = c.nodes[0].frozen();
    run.check("every bank was frozen once", f.values().all(|h| h.len() == 1), &format!("{} banks", f.len()));
    c.stop();
    replay(run, &c, &filled)
}

/// The same update with the hash in program code: eleven transactions, each after the one before.
fn in_program(run: &Run, rpc: &Rpc, payer: &Keypair, e2e: &Pubkey, job: &Job<Bls>) -> Result<(), String> {
    let tree = new_tree::<Bls>(rpc, payer, e2e)?;
    let t = Instant::now();
    let mut landed = vec![send(rpc, payer, &[ix_cu_limit(CU_MAX), ix_tree(e2e, &tree, proof_data::<Bls>(job, Some(3)))], &[])?];
    let mut level = 3u8;
    while level < 32 && landed.last().unwrap().err.is_none() {
        let n = 3.min(32 - level);
        landed.push(send(rpc, payer, &[ix_cu_limit(CU_MAX), ix_tree(e2e, &tree, vec![3, level, n])], &[])?);
        level += n;
    }
    let secs = t.elapsed().as_secs_f32();
    let (_, same) = root_of::<Bls>(rpc, &tree, &job.root_after);
    let cu: u64 = landed.iter().map(|l| l.cu).sum();
    let (a, b) = (landed[0].slot, landed.last().unwrap().slot);
    let ok = landed.iter().all(|l| l.err.is_none()) && landed.len() == 11 && same;
    run.check("2.9 the same update with the hash in program code", ok, &format!("{} transactions, all landed, slots {a} to {b} ({} slots), {secs:.1} s, {cu} CU (Bank: 11 transactions, 11,432,656 CU), root equal to the reference: {same}", landed.len(), b - a + 1));
    // one transaction with the syscall, timed in the same way
    let tree = new_tree::<Bls>(rpc, payer, e2e)?;
    let t = Instant::now();
    let l = transact::<Bls>(rpc, payer, e2e, &tree, job, 157_000)?;
    run.say(&format!("     for comparison, with the syscall: 1 transaction, 1 slot, {:.1} s until confirmed, {} CU", t.elapsed().as_secs_f32(), l.cu));
    // and all eleven sent at once, without waiting
    let tree = new_tree::<Bls>(rpc, payer, e2e)?;
    let bh = rpc.blockhash()?;
    let mut data = vec![proof_data::<Bls>(job, Some(3))];
    let mut level = 3u8;
    while level < 32 {
        let n = 3.min(32 - level);
        data.push(vec![3, level, n]);
        level += n;
    }
    let mut sigs = vec![];
    for d in data {
        let (w, s) = wire(&[ix_cu_limit(CU_MAX), ix_tree(e2e, &tree, d)], payer, &[], &bh);
        rpc.send_wire(&w)?;
        sigs.push(s);
    }
    std::thread::sleep(Duration::from_secs(8));
    let ok = sigs.iter().filter(|s| rpc.transaction(s).is_some_and(|l| l.err.is_none())).count();
    let (_, done) = root_of::<Bls>(rpc, &tree, &job.root_after);
    run.say(&format!("     the eleven sent at once, without waiting for each other: {ok} of 11 succeeded, update finished: {done}"));
    Ok(())
}

/// Returns the units the probe's own two readings of the meter add to a call.
fn vectors(run: &Run, rpc: &Rpc, payer: &Keypair, probe: &Pubkey) -> Result<u64, String> {
    let v: Value = serde_json::from_str(&fs::read_to_string(run.top.join("simd-poseidon-bls-doc/v5/assets/test-vectors.json")).unwrap()).unwrap();
    let list = v["vectors"].as_array().unwrap();
    let calls: Vec<Call> = list
        .iter()
        .map(|x| {
            let inputs: Vec<Vec<u8>> = x["inputs"].as_array().unwrap().iter().map(|h| unhex(h.as_str().unwrap())).collect();
            Call::new(1, (x["endianness"] == "little") as u64, &inputs)
        })
        .collect();
    let ixs: Vec<Vec<Instruction>> = calls.iter().map(|x| vec![ix_probe(probe, x.data())]).collect();
    let landed = send_many(rpc, payer, &ixs)?;
    let (mut good, mut overhead) = (0, BTreeMap::new());
    for ((x, l), call) in list.iter().zip(&landed).zip(&calls) {
        if let Some((rc, used, out)) = returned(&l.ret) {
            if l.err.is_none() && rc == 0 && out == x["output"].as_str().unwrap() {
                good += 1;
            }
            *overhead.entry(used - cost(call.val_len)).or_insert(0) += 1;
        }
    }
    let slots: std::collections::BTreeSet<u64> = landed.iter().map(|l| l.slot).collect();
    run.check("3.1 the 96 test vectors, both byte orders, one transaction each", good == 96 && list.len() == 96, &format!("{good} of {} outputs equal, in {} slots", list.len(), slots.len()));
    run.check("3.2 price: 61 n^2 + 542 at all 12 input counts", overhead.len() == 1, &format!("units used around the call minus the formula: {overhead:?} (one constant: the two sol_remaining_compute_units calls)"));
    let want: [u8; 32] = unhex("1d8293672b600af8c2226d8651ef1f10abab8324b485dc9e5dd03a2d84b738e2").try_into().unwrap();
    let l = send(rpc, payer, &[ix_probe(probe, chain_data(1, 0, 1, 12, 1, &[0; 32], &want))], &[])?;
    run.check("3.3 the chained value over all 12 input counts, in one transaction", l.err.is_none(), &format!("{}, {} CU", l.outcome(), l.cu));
    let mut wrong = want;
    wrong[31] ^= 1;
    let l = send(rpc, payer, &[ix_probe(probe, chain_data(1, 0, 1, 12, 1, &[0; 32], &wrong))], &[])?;
    run.check("3.4 control: one bit of the expected value changed must fail", l.err.as_deref() == Some(r#"{"InstructionError":[0,{"Custom":18}]}"#), &l.outcome());
    Ok(overhead.keys().next().copied().unwrap_or(0))
}

fn errors(run: &Run, rpc: &Rpc, payer: &Keypair, probe: &Pubkey, reference: &Reference, overhead: u64) -> Result<(), String> {
    let list = cases();
    let with = |p: Option<u64>| -> Vec<Vec<Instruction>> {
        list.iter()
            .map(|x| {
                let mut call = x.call.clone();
                call.parameters = p.unwrap_or(call.parameters);
                vec![ix_cu_limit(200_000), ix_probe(probe, call.data())]
            })
            .collect()
    };
    let got = send_many(rpc, payer, &with(None))?;
    // the same calls with an unknown value stop at step 1 and charge nothing: the baseline for units
    let base = send_many(rpc, payer, &with(Some(7)))?;
    let bn = send_many(rpc, payer, &with(Some(0)))?;
    let (mut good, mut charged, mut same, mut compared) = (0, 0, 0, 0);
    for (i, x) in list.iter().enumerate() {
        let l = &got[i];
        let r = returned(&l.ret);
        let ok = match &x.want {
            Want::Abort(text) => l.err.is_some() && l.why().contains(text) && l.ret.is_empty(),
            Want::One => l.err.is_none() && r.as_ref().is_some_and(|r| r.0 == 1 && (r.2 == "aa".repeat(32))),
            Want::Hash => l.err.is_none() && r.as_ref().is_some_and(|r| r.0 == 0 && unhex(&r.2) == x.call.reference(reference)),
        };
        // an abort: units of the transaction above the baseline. a return: the program's own reading.
        let charge = match &x.want {
            Want::Abort(_) => l.cu as i64 - base[i].cu as i64,
            _ => r.as_ref().map(|r| r.1 as i64 - overhead as i64).unwrap_or(-1),
        };
        good += ok as u32;
        charged += (charge == x.charge as i64) as u32;
        if x.same_as_bn254 {
            compared += 1;
            same += (l.err == bn[i].err && l.why() == bn[i].why() && l.cu == bn[i].cu && l.ret == bn[i].ret) as u32;
        }
        if !ok || charge != x.charge as i64 {
            run.say(&format!("     unexpected: {} | wanted {:?}, charge {} | got {} charge {charge} {:?}", x.name, x.want, x.charge, l.outcome(), l.logs));
        }
    }
    let n = list.len() as u32;
    run.check("3.5 error and edge cases: the outcome the proposal says", good == n, &format!("{good} of {n} (each step of the order of checks, the edge cases, seven calls with two faults)"));
    run.check("3.6 error and edge cases: the units the proposal says", charged == n, &format!("{charged} of {n}: nothing before step 4, the whole price after it"));
    run.check("3.7 the same calls with BN254 (parameters = 0) end the same way", same == compared, &format!("{same} of {compared}: error, log text, units and memory equal"));
    for (x, l) in list.iter().zip(&got) {
        run.say(&format!("     {:<60} {}", x.name, if l.err.is_some() { l.outcome() } else { format!("returns {}", returned(&l.ret).map(|r| r.0).unwrap_or(99)) }));
    }
    Ok(())
}

/// A budget one unit below the price aborts in the syscall; the exact price passes it.
fn budget(run: &Run, rpc: &Rpc, payer: &Keypair, probe: &Pubkey) -> Result<(), String> {
    let mut good = 0;
    let mut shown = String::new();
    for n in 1..=12u64 {
        let inputs: Vec<Vec<u8>> = (1..=n).map(int).collect();
        let data = |p: u64| Call::new(p, 0, &inputs).data();
        // an unknown value stops the program at the syscall, before any charge
        let base = send(rpc, payer, &[ix_cu_limit(199_999), ix_probe(probe, data(7))], &[])?.cu as u32;
        let price = cost(n) as u32;
        let below = send(rpc, payer, &[ix_cu_limit(base + price - 1), ix_probe(probe, data(1))], &[])?;
        let exact = send(rpc, payer, &[ix_cu_limit(base + price), ix_probe(probe, data(1))], &[])?;
        let in_syscall = |l: &Landed| l.why().to_lowercase().contains("budget exceeded") || l.why().contains("Computational budget");
        let after = |l: &Landed| l.why().contains("exceeded CUs meter");
        if n == 2 {
            shown = format!("2 inputs: one unit below: \"{}\"; exact: \"{}\" (the next instruction, past the syscall)", below.why(), exact.why());
        }
        if in_syscall(&below) && !after(&below) && after(&exact) && below.cu == (base + price - 1) as u64 && exact.cu == (base + price) as u64 {
            good += 1;
        }
    }
    run.check("7.3 not enough units: one below the price fails in the syscall, the exact price passes it", good == 12, &format!("{good} of 12 input counts. {shown}"));
    Ok(())
}

pub struct Sent {
    pub sig: String,
    pub parameters: u64,
}

/// Calls with parameters = 1 and 0, about 25 a second, from now until past the epoch boundary.
fn stream(rpc: &Rpc, payer: &Keypair, probe: &Pubkey, boundary: u64) -> Result<Vec<Sent>, String> {
    let mut out = vec![];
    let start = boundary.saturating_sub(40);
    wait_for_slot(rpc, start, Duration::from_secs(300))?;
    let (mut bh, mut at) = (rpc.blockhash()?, Instant::now());
    let mut i = 0u64;
    while rpc.slot("confirmed")? < boundary + 25 {
        if at.elapsed() > Duration::from_secs(3) {
            (bh, at) = (rpc.blockhash()?, Instant::now());
        }
        for parameters in [1, 0, 1] {
            i += 1;
            let (w, sig) = wire(&[ix_probe(probe, Call::new(parameters, 0, &[int(0xF00D0000 + i), int(2)]).data())], payer, &[], &bh);
            rpc.send_wire(&w)?;
            out.push(Sent { sig, parameters });
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    std::thread::sleep(Duration::from_secs(5));
    Ok(out)
}

fn boundary_result(run: &Run, rpc: &Rpc, sent: &[Sent], activated: u64) -> Result<(), String> {
    // slot -> (failed, succeeded) for parameters = 1
    let mut by_slot: BTreeMap<u64, (u32, u32)> = BTreeMap::new();
    let (mut lost, mut bn_bad, mut bn_ok) = (0, 0, 0);
    for s in sent {
        match rpc.transaction(&s.sig) {
            None => lost += 1,
            Some(l) if s.parameters == 0 => {
                if l.err.is_none() {
                    bn_ok += 1
                } else {
                    bn_bad += 1
                }
            }
            Some(l) => {
                let e = by_slot.entry(l.slot).or_default();
                if l.err.is_none() {
                    e.1 += 1
                } else {
                    e.0 += 1
                }
            }
        }
    }
    let before: (u32, u32) = by_slot.range(..activated).fold((0, 0), |a, (_, x)| (a.0 + x.0, a.1 + x.1));
    let after: (u32, u32) = by_slot.range(activated..).fold((0, 0), |a, (_, x)| (a.0 + x.0, a.1 + x.1));
    let near: Vec<String> = by_slot.range(activated.saturating_sub(3)..activated + 4).map(|(s, x)| format!("slot {s}: {} fail {} ok", x.0, x.1)).collect();
    run.check("7.1 parameters = 1 in flight during activation: all fail before the boundary, all succeed from it on", before.1 == 0 && after.0 == 0 && before.0 > 0 && after.1 > 0, &format!("before slot {activated}: {} failed, {} succeeded; from it on: {} failed, {} succeeded; {lost} of {} never landed; BN254 calls in the same stream: {bn_ok} ok, {bn_bad} failed", before.0, before.1, after.0, after.1, sent.len()));
    let first = by_slot.get(&activated).copied().unwrap_or((0, 0));
    run.check("7.2 in the very first slot of the epoch", first.0 == 0 && first.1 > 0 && by_slot.contains_key(&(activated - 1)), &near.join(", "));
    Ok(())
}

/// 12,000 transactions, each 32 hashes whose result the program compares with the reference: BN254
/// and BLS12-381 in turn, so that what this shared machine does by itself shows in both.
fn load(run: &Run, c: &Cluster, payer: &Keypair, probe: &Pubkey, reference: &Reference) -> Result<Vec<Filled>, String> {
    let rpc = &c.nodes[0].rpc;
    let from = rpc.slot("confirmed")?;
    std::thread::sleep(Duration::from_secs(15));
    let to = rpc.slot("confirmed")?;
    let idle = (to - from + 1) as usize - rpc.blocks(from, to)?.len();
    run.say(&format!("     idle, for comparison: {idle} skipped of {} slots", to - from + 1));
    // parameters -> transactions, landed, failed, skipped slots, slots
    let mut sum: BTreeMap<u64, [usize; 5]> = BTreeMap::new();
    for round in 0..4u64 {
        let parameters = round % 2;
        let r = load_round(run, rpc, payer, probe, reference, parameters, round)?;
        let e = sum.entry(parameters).or_default();
        for (a, b) in e.iter_mut().zip(r) {
            *a += b;
        }
    }
    let (bn, bls) = (sum[&0], sum[&1]);
    run.check("4.1 sustained load: every BLS12-381 transaction landed and its hashes equal the reference", bls[1] == bls[0] && bls[2] == 0, &format!("{} of {} landed, {} failed (BN254, the same load: {} of {}, {} failed)", bls[1], bls[0], bls[2], bn[1], bn[0], bn[2]));
    let filled = saturate(run, rpc, payer, probe, reference)?;
    let full = |bls: bool| filled.iter().filter(|f| f.bls == bls).fold((0, 0), |a, f| (a.0 + f.skipped, a.1 + (f.last - f.first + 1) as usize));
    let (full_bn, full_bls) = (full(false), full(true));
    run.check(
        "4.2 dropped slots: no more with BLS12-381 than with the same load of BN254",
        bls[3] + full_bls.0 <= bn[3] + full_bn.0,
        &format!("BLS12-381 {} of {}, BN254 {} of {}, the idle validator {idle} of {}", bls[3] + full_bls.0, bls[4] + full_bls.1, bn[3] + full_bn.0, bn[4] + full_bn.1, to - from + 1),
    );
    Ok(filled)
}

fn load_round(run: &Run, rpc: &Rpc, payer: &Keypair, probe: &Pubkey, reference: &Reference, parameters: u64, round: u64) -> Result<[usize; 5], String> {
    const N: usize = 3000;
    const THREADS: usize = 8;
    // (inputs, hashes): mostly the tree's two-input hash, some wide ones
    let shape = |i: usize| if i % 10 == 9 { (12u8, 8u16) } else { (2u8, 32u16) };
    let data: Vec<Vec<u8>> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..THREADS)
            .map(|k| {
                s.spawn(move || {
                    (k..N)
                        .step_by(THREADS)
                        .map(|i| {
                            let (n, count) = shape(i);
                            let little = i % 2 == 1;
                            // 1 to 2^64, below both moduli
                            let x = Fr::from(round << 32 | i as u64 + 1);
                            let start = fr_bytes(&x, little);
                            let y = if parameters == 1 { fr_bytes(&reference.chain(x, n as usize, n as usize, count as usize), little) } else { bn254_chain(start, little, n as usize, count as usize) };
                            (i, chain_data(parameters, little as u64, n, n, count, &start, &y))
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        let mut all: Vec<(usize, Vec<u8>)> = hs.into_iter().flat_map(|h| h.join().unwrap()).collect();
        all.sort();
        all.into_iter().map(|x| x.1).collect()
    });
    let from = rpc.slot("confirmed")?;
    let t = Instant::now();
    let sent = AtomicUsize::new(0);
    let sigs: Vec<String> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..THREADS)
            .map(|k| {
                let (data, sent) = (&data, &sent);
                let port = rpc.port;
                s.spawn(move || {
                    let rpc = Rpc::new(port);
                    let (mut bh, mut at) = (rpc.blockhash().unwrap(), Instant::now());
                    let mut out = vec![];
                    for i in (k..N).step_by(THREADS) {
                        if at.elapsed() > Duration::from_secs(3) {
                            (bh, at) = (rpc.blockhash().unwrap(), Instant::now());
                        }
                        let (w, sig) = wire(&[ix_cu_limit(120_000), ix_probe(probe, data[i].clone())], payer, &[], &bh);
                        rpc.send_wire(&w).unwrap();
                        sent.fetch_add(1, Ordering::Relaxed);
                        out.push((i, sig));
                        // about 200 a second in all
                        std::thread::sleep(Duration::from_millis(40));
                    }
                    out
                })
            })
            .collect();
        let mut all: Vec<(usize, String)> = hs.into_iter().flat_map(|h| h.join().unwrap()).collect();
        all.sort();
        all.into_iter().map(|x| x.1).collect()
    });
    let secs = t.elapsed().as_secs_f32();
    // wait for the last ones
    let mut slots: Vec<Option<u64>> = vec![];
    for _ in 0..60 {
        slots = rpc.landed(&sigs)?;
        if slots.iter().all(|s| s.is_some()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    let landed = slots.iter().filter(|s| s.is_some()).count();
    let to = slots.iter().flatten().copied().max().unwrap_or(from);
    let blocks = rpc.blocks(from, to)?;
    let skipped = (to - from + 1) as usize - blocks.len();
    let mut failed = 0;
    let mut units = 0u64;
    let mut per_slot: BTreeMap<u64, u64> = BTreeMap::new();
    for s in &sigs {
        match rpc.transaction(s) {
            Some(l) if l.err.is_none() => {
                units += l.cu;
                *per_slot.entry(l.slot).or_default() += 1;
            }
            Some(l) => {
                failed += 1;
                if failed < 4 {
                    run.say(&format!("     failed: {}", l.outcome()));
                }
            }
            None => {}
        }
    }
    run.say(&format!(
        "     {}: {landed} of {N} landed, {failed} failed, {:.0} a second for {secs:.0} s, {} hashes checked on chain, {:.0} million units; {skipped} skipped of {} slots ({from} to {to}); busiest block {} of them",
        if parameters == 0 { "BN254    " } else { "BLS12-381" },
        N as f32 / secs,
        (0..N).map(|i| shape(i).1 as usize).sum::<usize>(),
        units as f64 / 1e6,
        to - from + 1,
        per_slot.values().max().unwrap_or(&0)
    ));
    Ok([N, landed, failed, skipped, (to - from + 1) as usize])
}

fn bn254_chain(mut y: [u8; 32], little: bool, n: usize, count: usize) -> [u8; 32] {
    use solana_poseidon::{hashv, Endianness, Parameters};
    let order = || if little { Endianness::LittleEndian } else { Endianness::BigEndian };
    for _ in 0..count {
        let v: Vec<&[u8]> = vec![&y; n];
        y = hashv(Parameters::Bn254X5, order(), &v).unwrap().to_bytes();
    }
    y
}

/// Slots filled by one kind of hash, and the units in them.
struct Filled {
    name: String,
    bls: bool,
    n: usize,
    first: u64,
    last: u64,
    units: u64,
    skipped: usize,
}

/// The stopped validator's ledger replayed from genesis: every bank hash, and how long the full
/// blocks take to replay.
fn replay(run: &Run, c: &Cluster, filled: &[Filled]) -> Result<(), String> {
    run.head("TEST 6 (single). replay of the ledger from genesis");
    let log = c.dir.join("replay.log");
    let truth = c.nodes[0].frozen();
    // the best of three replays, because other programs share this machine
    let mut ns: BTreeMap<(usize, bool), f64> = BTreeMap::new();
    for round in 1..=3 {
        let status = verify_ledger(run, Kind::P, &c.nodes[0].ledger, &log)?;
        let got = frozen(&log);
        let differ = got.iter().filter(|(s, h)| truth.get(s) != Some(h)).count();
        run.check(&format!("6.1 P's ledger tool: every bank hash equal (replay {round})"), differ == 0 && got.len() > 500, &format!("{} slots, {differ} differ, {status}", got.len()));
        let at = frozen_at(&log);
        for f in filled {
            if let (Some((_, a)), Some(b)) = (at.range(..f.first).next_back(), at.get(&f.last)) {
                let x = (b - a) * 1e9 / f.units as f64;
                let best = ns.entry((f.n, f.bls)).or_insert(x);
                *best = best.min(x);
                run.say(&format!("     {}: slots {} to {}, {:.0} million units, replayed in {:.2} s, {x:.2} ns of wall time per unit", f.name, f.first, f.last, f.units as f64 / 1e6, b - a));
            }
        }
    }
    let ratio: Vec<String> = [2, 12].iter().filter_map(|n| Some(format!("{n} inputs {:.2}", ns.get(&(*n, true))? / ns.get(&(*n, false))?))).collect();
    let ok = [2, 12].iter().all(|n| ns.get(&(*n, true)).zip(ns.get(&(*n, false))).is_some_and(|(x, y)| x <= y));
    run.check("6.2 full blocks of BLS12-381 hashes replay no slower, per unit, than BN254 ones", ok, &format!("BLS12-381 time / BN254 time: {}", ratio.join(", ")));
    Ok(())
}

/// Blocks as full as this machine can make them: transactions of 1.4 million units that only hash,
/// from 64 payers so that they can run in parallel. BN254 first, as it is today, then BLS12-381.
fn saturate(run: &Run, rpc: &Rpc, payer: &Keypair, probe: &Pubkey, reference: &Reference) -> Result<Vec<Filled>, String> {
    const THREADS: usize = 8;
    // 800 of them are more than this machine can run in the 8 seconds they are sent in
    const PER_THREAD: usize = 100;
    let payers: Vec<Keypair> = (0..64).map(|_| Keypair::new()).collect();
    for group in payers.chunks(16) {
        let ixs: Vec<Instruction> = group.iter().map(|p| ix_transfer(&payer.pubkey(), &p.pubkey(), 10_000_000_000)).collect();
        send(rpc, payer, &ixs, &[])?;
    }
    let (mut landed, mut fails) = (0, 0);
    let mut filled = vec![];
    for (parameters, n, count) in [(0u64, 2usize, 1640usize), (1, 2, 1640), (0, 12, 147), (1, 12, 147)] {
        let work: Vec<Vec<u8>> = (0..16u64)
            .map(|i| {
                // below both moduli
                let mut start = [0u8; 32];
                start[16..24].copy_from_slice(&(i + 1).to_be_bytes());
                let x = <Fr as ark_ff::PrimeField>::from_be_bytes_mod_order(&start);
                let y = if parameters == 1 { fr_bytes(&reference.chain(x, n, n, count), false) } else { bn254_chain(start, false, n, count) };
                chain_data(parameters, 0, n as u8, n as u8, count as u16, &start, &y)
            })
            .collect();
        let from = rpc.slot("confirmed")?;
        let t = Instant::now();
        let sigs: Vec<String> = std::thread::scope(|s| {
            let hs: Vec<_> = (0..THREADS)
                .map(|k| {
                    let (work, payers, port) = (&work, &payers, rpc.port);
                    s.spawn(move || {
                        let rpc = Rpc::new(port);
                        let (mut bh, mut at) = (rpc.blockhash().unwrap(), Instant::now());
                        (0..PER_THREAD)
                            .map(|i| {
                                if at.elapsed() > Duration::from_secs(2) {
                                    (bh, at) = (rpc.blockhash().unwrap(), Instant::now());
                                }
                                let j = k * PER_THREAD + i;
                                // the limit makes each transaction unique
                                let ixs = [ix_cu_limit(CU_MAX - (j / 16) as u32), ix_probe(probe, work[j % 16].clone())];
                                let (w, sig) = wire(&ixs, &payers[j % 64], &[], &bh);
                                rpc.send_wire(&w).unwrap();
                                std::thread::sleep(Duration::from_millis(80));
                                sig
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
        });
        let secs = t.elapsed().as_secs_f32();
        // all of them, or until they expire, so that none is left for the next kind
        while t.elapsed() < Duration::from_secs(60) && rpc.landed(&sigs)?.iter().any(|s| s.is_none()) {
            std::thread::sleep(Duration::from_millis(500));
        }
        std::thread::sleep(Duration::from_secs(2));
        let mut per: BTreeMap<u64, u64> = BTreeMap::new();
        let (mut ok, mut failed) = (0, 0);
        for s in &sigs {
            if let Some(l) = rpc.transaction(s) {
                if l.err.is_none() {
                    ok += 1;
                } else {
                    failed += 1;
                }
                *per.entry(l.slot).or_default() += l.cu;
            }
        }
        fails += failed;
        let to = per.keys().max().copied().unwrap_or(from);
        let first = per.keys().min().copied().unwrap_or(from);
        let skipped = (to - first + 1) as usize - rpc.blocks(first, to)?.len();
        landed += ok;
        let total: u64 = per.values().sum();
        let name = format!("{} with {n:>2} inputs", if parameters == 0 { "BN254    " } else { "BLS12-381" });
        filled.push(Filled { name, bls: parameters == 1, n, first, last: to, units: total, skipped });
        run.say(&format!(
            "     {} with {n:>2} inputs: {ok} of {} transactions landed and correct, {failed} failed, sent in {secs:.0} s; {:.0} million units a block on average over slots {first} to {to}, fullest {:.0} million; {skipped} skipped slots",
            if parameters == 0 { "BN254    " } else { "BLS12-381" },
            sigs.len(),
            total as f64 / 1e6 / (to - first + 1) as f64,
            per.values().max().copied().unwrap_or(0) as f64 / 1e6
        ));
    }
    run.check("4.3 blocks as full as this machine can make them: every transaction landed and is correct", fails == 0 && landed == 4 * THREADS * PER_THREAD, &format!("{landed} landed, {fails} failed"));
    Ok(filled)
}
