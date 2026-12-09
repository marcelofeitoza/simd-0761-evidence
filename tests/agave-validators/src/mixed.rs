//! Test 5: three voting validators with the same stake, patched (P) and unpatched (U). Test 6: the
//! ledger one of them leaves, replayed from genesis by the ledger tool of each build.
use crate::{
    cluster::{frozen, grep, verify_ledger, Cluster, Kind},
    flow::*,
    kit::{Bls, Bn},
    probe::{cases, chain_data, Call},
    refhash::{fr_bytes, Reference},
    rpc::*,
    Run,
};
use ark_bls12_381::Fr;
use serde_json::json;
use solana_instruction::AccountMeta;
use solana_keypair::Keypair;
use solana_pubkey::Pubkey;
use solana_signer::Signer;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
    fs,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};

pub fn kinds(which: &str) -> Result<Vec<Kind>, String> {
    match which {
        "ppu" => Ok(vec![Kind::P, Kind::P, Kind::U]),
        "uup" => Ok(vec![Kind::U, Kind::U, Kind::P]),
        _ => Err("mixed needs ppu or uup".into()),
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Eq, PartialOrd, Ord)]
enum Sort {
    /// BN254 hashes: succeed always
    Bn254,
    /// a correct call with parameters = 1: fails while the gate is off
    One,
    /// an unknown value, or a malformed call with parameters = 1: never hashes
    Broken,
}

struct Sent {
    sig: String,
    sort: Sort,
    i: u64,
}

/// The slots the replays are judged by.
struct Facts {
    boundary: u64,
    /// the first slot with a correct call with parameters = 1 that the gate made fail
    first_gated: Option<u64>,
    /// the first slot with a successful hash of 12 inputs
    first_wide: Option<u64>,
}

/// The instruction of the i-th transaction of the traffic.
fn traffic(i: u64, reference: &Reference) -> (Sort, Vec<u8>) {
    let x: Fr = crate::kit::test_scalar("traffic", i);
    let small = |k: u64| {
        // below both moduli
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
            // a malformed call; its own memory makes the transaction unique
            let all: Vec<_> = cases().into_iter().filter(|x| matches!(x.want, crate::probe::Want::Abort(_))).collect();
            let mut call = all[(i / 8) as usize % all.len()].call.clone();
            let last = call.inputs.len() - 1;
            call.inputs[last].2 = small(3);
            (Sort::Broken, call.data())
        }
    }
}

/// slot -> identity of its leader
fn leaders(rpc: &Rpc, from: u64, to: u64) -> BTreeMap<u64, String> {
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

pub fn run(run: &Run, which: &str) -> Result<(), String> {
    let kinds = kinds(which)?;
    let (major, minor) = (kinds[0], kinds[2]);
    let reference = Reference::load(&fs::read_to_string(run.top.join("simd-poseidon-bls-doc/v5/assets/bls12381_x5_params.txt")).unwrap());
    let bn = jobs::<Bn>(run, 1);
    let bls = jobs::<Bls>(run, 1);
    run.head(&format!("TEST 5 ({which}). three voting validators, equal stake: {kinds:?}"));
    let mut c = Cluster::start(run, &format!("mixed-{which}"), &kinds, 256)?;
    let payer = Keypair::try_from(&c.payer.to_bytes()[..]).unwrap();
    let probe = deploy(run, &c, &run.work.join("sbf/probe_program.so"))?;
    let e2e = deploy(run, &c, &run.top.join("simd-poseidon-bls-e2e/sbf-out/e2e_program.so"))?;
    let feature = feature_key(run)?;
    // accounts the probe adds its results to, so that every result reaches the bank hash
    let mut records = vec![];
    for _ in 0..4 {
        let k = Keypair::new();
        let l = send(&c.nodes[0].rpc, &payer, &[ix_create_account(&payer.pubkey(), &k.pubkey(), 2_000_000, 33, &probe)], &[&k])?;
        if let Some(e) = l.err {
            return Err(format!("record account: {e}"));
        }
        records.push(k.pubkey());
    }
    let names: BTreeMap<String, String> = c.nodes.iter().map(|n| (n.identity.to_string(), n.name.clone())).collect();
    let ports: Vec<u16> = c.nodes.iter().map(|n| n.rpc.port).collect();

    let stop = AtomicBool::new(false);
    let log: Mutex<Vec<Sent>> = Mutex::new(vec![]);
    let outcome = std::thread::scope(|s| {
        s.spawn(|| {
            let rpcs: Vec<Rpc> = ports.iter().map(|p| Rpc::new(*p)).collect();
            let mut bh = None;
            let mut at = Instant::now();
            let mut i = 0u64;
            while !stop.load(Ordering::Relaxed) {
                if bh.is_none() || at.elapsed() > Duration::from_secs(2) {
                    bh = rpcs[0].blockhash().ok();
                    at = Instant::now();
                }
                if let Some(h) = &bh {
                    let (sort, data) = traffic(i, &reference);
                    let mut ix = ix_probe(&probe, data);
                    ix.accounts.push(AccountMeta::new(records[i as usize % 4], false));
                    let (w, sig) = wire(&[ix_cu_limit(150_000), ix], &payer, &[], h);
                    // each node forwards in turn; a node that has stopped cannot
                    if rpcs[i as usize % 3].send_wire(&w).is_ok() || rpcs[0].send_wire(&w).is_ok() {
                        log.lock().unwrap().push(Sent { sig, sort, i });
                    }
                    i += 1;
                }
                std::thread::sleep(Duration::from_millis(22));
            }
        });
        let r = phases(run, which, &mut c, &payer, &probe, &e2e, &feature, &bn[0], &bls[0], &names, &log, major, minor);
        stop.store(true, Ordering::Relaxed);
        r
    });
    c.stop();
    let facts = outcome?;
    replay(run, which, &c, &facts, major, minor)
}

#[allow(clippy::too_many_arguments)]
fn phases(
    run: &Run,
    which: &str,
    c: &mut Cluster,
    payer: &Keypair,
    _probe: &Pubkey,
    e2e: &Pubkey,
    feature: &Keypair,
    bn: &Job<Bn>,
    bls: &Job<Bls>,
    names: &BTreeMap<String, String>,
    log: &Mutex<Vec<Sent>>,
    major: Kind,
    minor: Kind,
) -> Result<Facts, String> {
    // ------------------------------------------------------------ gate off
    let start = c.nodes[0].rpc.slot("confirmed")?;
    let tree = new_tree::<Bn>(&c.nodes[0].rpc, payer, e2e)?;
    let l = transact::<Bn>(&c.nodes[1].rpc, payer, e2e, &tree, bn, 157_000)?;
    run.check("5.1 gate off: the BN254 flow works", l.err.is_none() && root_of::<Bn>(&c.nodes[2].rpc, &tree, &bn.root_after).1, &format!("{}, {} CU, root read from {}", l.outcome(), l.cu, c.nodes[2].name));
    let tree = new_tree::<Bls>(&c.nodes[0].rpc, payer, e2e)?;
    let l = transact::<Bls>(&c.nodes[2].rpc, payer, e2e, &tree, bls, 157_000)?;
    run.check("5.2 gate off: the BLS12-381 flow fails", l.why().contains("Invalid parameters"), &l.outcome());
    wait_for_slot(&c.nodes[0].rpc, start + 600, Duration::from_secs(600))?;
    let end = c.nodes.iter().map(|n| n.rpc.slot("finalized").unwrap_or(0)).min().unwrap();
    let lead = leaders(&c.nodes[0].rpc, start, end);
    let f: Vec<_> = c.nodes.iter().map(|n| n.frozen()).collect();
    let (mut common, mut differ) = (0, 0);
    let mut by_leader: BTreeMap<String, u32> = BTreeMap::new();
    for s in start..=end {
        if f.iter().all(|m| m.contains_key(&s)) {
            common += 1;
            let h: BTreeSet<&String> = f.iter().flat_map(|m| &m[&s]).collect();
            differ += (h.len() != 1) as u32;
            *by_leader.entry(lead.get(&s).and_then(|id| names.get(id)).cloned().unwrap_or("?".into())).or_default() += 1;
        }
    }
    run.check("5.3 gate off: all three nodes freeze the same bank hash in every slot", differ == 0 && common > 500, &format!("{common} slots frozen by all three ({start} to {end}), {differ} differ; blocks by leader {by_leader:?}"));
    let here: Vec<usize> = c.nodes.iter().map(|n| n.grep(&["leader said the bank hash"]).len()).collect();
    run.check("5.4 gate off: no node reports a bank hash mismatch", here.iter().all(|n| *n == 0), &format!("{here:?}"));
    let (first_gated, _) = tally(run, "5.5 gate off", c, log, names, &lead, start, end, false)?;

    // ------------------------------------------------------------ activation
    let (_, boundary) = activate(run, c)?;
    wait_for_slot(&c.nodes[0].rpc, boundary + 300, Duration::from_secs(600))?;
    std::thread::sleep(Duration::from_secs(3));
    let end = c.nodes[..2].iter().map(|n| n.rpc.slot("finalized").unwrap_or(0)).min().unwrap();
    let state: Vec<String> = c.nodes[..2].iter().map(|n| format!("{}: {:?}", n.name, feature_state(&n.rpc, &feature.pubkey()))).collect();
    run.say(&format!("feature account after the boundary {boundary}: {}", state.join(", ")));
    let f: Vec<_> = c.nodes.iter().map(|n| n.frozen()).collect();
    let count = |a: usize, b: usize, from: u64, to: u64| {
        let (mut common, mut differ, mut first) = (0, 0, None);
        for s in from..=to {
            if let (Some(x), Some(y)) = (f[a].get(&s), f[b].get(&s)) {
                common += 1;
                if x != y {
                    differ += 1;
                    first = first.or(Some(s));
                }
            }
        }
        (common, differ, first)
    };
    let (common, differ, _) = count(0, 2, start, boundary - 1);
    run.check("5.6 up to the last slot before activation all nodes agree", differ == 0 && common > 500, &format!("{common} slots from {start} to {}, {differ} differ", boundary - 1));
    let (common, differ, first) = count(0, 1, boundary, end);
    let lead = leaders(&c.nodes[0].rpc, start, end);
    let blocks = c.nodes[0].rpc.blocks(boundary, end)?;
    let mut made: BTreeMap<String, u32> = BTreeMap::new();
    for b in &blocks {
        *made.entry(lead.get(b).and_then(|id| names.get(id)).cloned().unwrap_or("?".into())).or_default() += 1;
    }
    // a block of the minority may be frozen with another hash and then refused: only finalized blocks count
    let final_differ = blocks.iter().filter(|s| f[0].get(s) != f[1].get(s)).count();
    run.check(&format!("5.7 after activation the two {major:?} nodes keep agreeing, and finalize"), final_differ == 0 && blocks.len() > 100, &format!("{common} slots frozen by both, {differ} differ {first:?}; {} finalized blocks in slots {boundary} to {end}, {final_differ} differ; by leader {made:?}", blocks.len()));
    let (_, _, first) = count(0, 2, boundary, end);
    let dead = c.nodes[2].exited();
    let mismatch = c.nodes[2].grep(&["leader said the bank hash should be"]);
    let mut panics: Vec<String> = c.nodes[2].grep(&["panicked at", "has been finalized, however"]);
    panics.extend(grep(&c.dir.join(format!("{}.out", c.nodes[2].name)), &["has been finalized, however"]));
    run.check(
        &format!("5.8 the {minor:?} node refuses the first block of the new epoch and stops"),
        dead.is_some() && first.is_some_and(|s| s >= boundary && s < boundary + 12) && !mismatch.is_empty(),
        &format!("first slot it froze with another hash: {first:?} (boundary {boundary}); process: {}", dead.unwrap_or("still running".into())),
    );
    for l in mismatch.iter().take(2).chain(panics.iter().take(2)) {
        run.say(&format!("     {l}"));
    }
    if major == Kind::P {
        let l = transact::<Bls>(&c.nodes[1].rpc, payer, e2e, &tree, bls, 157_001)?;
        let same = root_of::<Bls>(&c.nodes[0].rpc, &tree, &bls.root_after).1;
        run.check("5.9 the BLS12-381 flow in one transaction on the patched majority", l.err.is_none() && same, &format!("{}, slot {}, {} CU, root equal to the reference: {same}", l.outcome(), l.slot, l.cu));
    } else {
        let l = transact::<Bls>(&c.nodes[1].rpc, payer, e2e, &tree, bls, 157_001)?;
        run.check("5.9 the unpatched majority goes on as before: the BLS12-381 flow still fails", l.why().contains("Invalid parameters"), &format!("slot {} {}", l.slot, l.outcome()));
    }
    let (_, first_wide) = tally(run, "5.10 after activation", c, log, names, &lead, boundary, end, major == Kind::P)?;

    // the evidence, slot by slot
    let mut csv = String::from("slot,leader");
    for n in &c.nodes {
        write!(csv, ",{}", n.name).unwrap();
    }
    csv.push('\n');
    let last = f.iter().filter_map(|m| m.keys().max()).max().copied().unwrap_or(0);
    for s in 1..=last {
        write!(csv, "{s},{}", lead.get(&s).and_then(|id| names.get(id)).cloned().unwrap_or_default()).unwrap();
        for m in &f {
            write!(csv, ",{}", m.get(&s).map(|h| h.join("+")).unwrap_or_default()).unwrap();
        }
        csv.push('\n');
    }
    fs::write(run.top.join(format!("simd-poseidon-bls-validator/logs/mixed-{which}-bank-hashes.csv")), csv).unwrap();
    Ok(Facts { boundary, first_gated, first_wide })
}

/// What became of the traffic that landed between two slots. Returns the first slot with a correct
/// call with parameters = 1, and the first one where such a call has 12 inputs.
#[allow(clippy::too_many_arguments)]
fn tally(run: &Run, name: &str, c: &Cluster, log: &Mutex<Vec<Sent>>, names: &BTreeMap<String, String>, lead: &BTreeMap<u64, String>, from: u64, to: u64, hashes: bool) -> Result<(Option<u64>, Option<u64>), String> {
    let rpc = &c.nodes[0].rpc;
    let (mut first_one, mut first_wide): (Option<u64>, Option<u64>) = (None, None);
    // (sort, succeeded) -> count, and parameters = 1 by leader
    let mut seen: BTreeMap<(Sort, bool), u32> = BTreeMap::new();
    let mut by_leader: BTreeMap<String, u32> = BTreeMap::new();
    let list: Vec<(String, Sort, u64)> = log.lock().unwrap().iter().map(|s| (s.sig.clone(), s.sort, s.i)).collect();
    for (sig, sort, i) in list {
        let Some(l) = rpc.transaction(&sig) else { continue };
        if l.slot < from || l.slot > to {
            continue;
        }
        if sort == Sort::One {
            first_one = Some(first_one.unwrap_or(l.slot).min(l.slot));
            if matches!(i % 8, 3 | 4) && i / 8 % 12 == 11 {
                first_wide = Some(first_wide.unwrap_or(l.slot).min(l.slot));
            }
        }
        *seen.entry((sort, l.err.is_none())).or_default() += 1;
        if sort != Sort::Bn254 {
            *by_leader.entry(lead.get(&l.slot).and_then(|id| names.get(id)).cloned().unwrap_or("?".into())).or_default() += 1;
        }
    }
    let n = |s: Sort, ok: bool| seen.get(&(s, ok)).copied().unwrap_or(0);
    let ok = n(Sort::Bn254, false) == 0 && n(Sort::Bn254, true) > 100 && n(Sort::One, !hashes) == 0 && n(Sort::One, hashes) > 100 && n(Sort::Broken, true) == 0 && n(Sort::Broken, false) > 50;
    run.check(
        &format!("{name}: the traffic in those blocks"),
        ok,
        &format!(
            "BN254 {} ok {} failed; correct calls with parameters = 1: {} ok {} failed; unknown values and malformed calls: {} ok {} failed; the last two kinds by leader {by_leader:?}",
            n(Sort::Bn254, true),
            n(Sort::Bn254, false),
            n(Sort::One, true),
            n(Sort::One, false),
            n(Sort::Broken, true),
            n(Sort::Broken, false)
        ),
    );
    Ok((first_one, first_wide))
}

/// Test 6: replay node 0's ledger from genesis with the ledger tool of each build, and with two
/// builds that are wrong on purpose. Those must fail, or this whole comparison would prove nothing.
fn replay(run: &Run, which: &str, c: &Cluster, facts: &Facts, major: Kind, minor: Kind) -> Result<(), String> {
    run.head(&format!("TEST 6 ({which}). replay of {}'s ledger from genesis", c.nodes[0].name));
    let truth = c.nodes[0].frozen();
    let boundary = facts.boundary;
    let mut list = vec![major, minor];
    if major == Kind::P {
        list.extend([Kind::N, Kind::W]);
    }
    for kind in list {
        let log = c.dir.join(format!("replay-{kind:?}.log"));
        let t = Instant::now();
        let status = verify_ledger(run, kind, &c.nodes[0].ledger, &log)?;
        let got = frozen(&log);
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
        let refused = grep(&log, &["bank hash mismatch"]);
        let last = got.keys().max().copied().unwrap_or(0);
        let detail = format!("slots {} to {last}: {equal} bank hashes equal, {differ} differ (first {first:?}), activation in slot {boundary}, {:.0} s, {status}", got.keys().min().copied().unwrap_or(0), t.elapsed().as_secs_f32());
        let stops_at = |slot: Option<u64>| first.is_some() && first == slot && !refused.is_empty() && last == first.unwrap();
        match kind {
            k if k == major => run.check(&format!("6.1 {kind:?}'s ledger tool: every bank hash equal"), differ == 0 && refused.is_empty() && last > boundary + 100, &detail),
            k if k == minor => run.check(&format!("6.2 {kind:?}'s ledger tool: equal up to activation, then it refuses"), first.is_some_and(|s| s >= boundary && s < boundary + 12) && !refused.is_empty() && equal > 500, &detail),
            Kind::N => run.check("6.3 control, P without the gate: refuses the first block with a correct call with parameters = 1", stops_at(facts.first_gated), &format!("expected slot {:?}; {detail}", facts.first_gated)),
            _ => run.check("6.4 control, P with one digit of one constant wrong (12 inputs): refuses the first block with such a hash", stops_at(facts.first_wide), &format!("expected slot {:?}; {detail}", facts.first_wide)),
        };
        for l in refused.iter().take(1) {
            run.say(&format!("     {l}"));
        }
    }
    Ok(())
}
