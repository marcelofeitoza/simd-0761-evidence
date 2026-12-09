//! big: seven voting validators with the same stake, six patched (P0 to P5) and one untouched (U6), each in
//! its own network namespace, with delay, jitter and loss on everything it sends to the others (tc netem).
//! 1,024 slots an epoch; the feature is activated in epoch 1, so it becomes active at slot 2,048; the run goes
//! on past slot 5,100. Traffic all along.
//! big control: the same with seven patched validators (P6 in U6's place, same netem), so that no leader dies at
//! the boundary: the control for the skip rate of B6.
use crate::{
    net::{agree, Cluster, GenesisOpts, Member},
    traffic::*,
    Env,
};
use solana_keypair::Keypair;
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

const EPOCH: u64 = 1024;
const LAST: u64 = 5150;
/// one-way delay, jitter and loss per node; between two nodes the delays add up
const NETEM: [&str; 7] = [
    "delay 10ms 2ms distribution normal loss 0.2%",
    "delay 25ms 5ms distribution normal loss 0.5%",
    "delay 50ms 10ms distribution normal loss 1%",
    "delay 80ms 15ms distribution normal loss 1.5%",
    "delay 120ms 20ms distribution normal loss 2%",
    "delay 40ms 10ms distribution normal loss 1%",
    "delay 30ms 5ms distribution normal loss 0.5%",
];

/// P(X >= k) for X ~ Binomial(n, p)
fn binom_tail(k: usize, n: usize, p: f64) -> f64 {
    if k == 0 {
        return 1.0;
    }
    let mut pmf = (1.0 - p).powi(n as i32);
    let mut below = 0.0;
    for i in 0..k.min(n + 1) {
        below += pmf;
        pmf *= (n - i) as f64 / (i + 1) as f64 * p / (1.0 - p);
    }
    (1.0 - below).max(0.0)
}

/// Skipped slots after the boundary against before: (skipped before, led before, skipped after, led after, p), where p
/// is the chance of at least that many of all the skips falling after the boundary if the rate did not change
/// (one-sided, conditional binomial test).
fn rise(sb: usize, nb: usize, sa: usize, na: usize) -> (usize, usize, usize, usize, f64) {
    (sb, nb, sa, na, binom_tail(sa, sb + sa, na as f64 / (na + nb).max(1) as f64))
}

pub fn run(env: &Env, control: bool) -> Result<(), String> {
    let np = if control { 7 } else { 6 };
    let mut members: Vec<Member> = (0..np).map(|i| Member { name: format!("P{i}"), build: env.p.clone(), staked: true }).collect();
    if !control {
        members.push(Member { name: "U6".into(), build: env.u.clone(), staked: true });
    }
    let last = members[6].name.clone();
    env.head(&if control { "big control: seven patched voting validators with delay and loss between them, more than 5,000 slots".to_string() } else { "big: seven voting validators (six P, one U) with delay and loss between them, more than 5,000 slots".to_string() });
    let name = if control { "big-control" } else { "big" };
    let mut c = Cluster::new(env, name, if control { 21 } else { 14 }, &members, &GenesisOpts { slots_per_epoch: EPOCH, extra: vec![] })?;
    for (i, spec) in NETEM.iter().enumerate() {
        c.net.netem(i, Some(spec))?;
        env.say(&format!("     {}: {spec}", c.nodes[i].name));
    }
    let no_snap = vec!["--no-snapshots".to_string()];
    c.start_from_genesis(env, "P0", None, &no_snap)?;
    std::thread::sleep(Duration::from_secs(3));
    for i in 1..7 {
        let n = c.nodes[i].name.clone();
        c.start_from_genesis(env, &n, Some("P0"), &no_snap)?;
    }
    c.wait_finalized(env, 8, 300)?;
    let payer = Keypair::try_from(&c.payer.to_bytes()[..]).unwrap();
    let probe = deploy(env, &c, 0, &env.sbf.join("probe_sbpv0.so"), &Keypair::new())?;
    let recs = records(&c.nodes[0].rpc, &payer, &probe, 4)?;
    let targets: Vec<(String, u16)> = c.nodes.iter().map(|n| (n.ip.clone(), 8899)).collect();
    let mut traffic = Traffic::start(env, targets, &payer, probe, recs, 30);
    let rpc = crate::rpc::Rpc::at(&c.nodes[1].ip, 8899);
    wait_for_slot(&rpc, EPOCH + 60, Duration::from_secs(1800))?;
    let (act, boundary) = activate(env, &c, 1)?;
    if boundary != 2 * EPOCH {
        return Err(format!("activation in the wrong epoch: boundary {boundary}"));
    }
    let mut last_say = 0;
    loop {
        let s = rpc.slot("processed").unwrap_or(0);
        if s >= LAST {
            break;
        }
        if s >= last_say + 500 {
            last_say = s;
            let alive: Vec<String> = c.nodes.iter().map(|n| format!("{}:{}", n.name, if n.alive() { n.rpc.slot("finalized").map(|x| x.to_string()).unwrap_or("?".into()) } else { "exited".into() })).collect();
            env.say(&format!("     slot {s}; finalized {}; machine load {}", alive.join(" "), load()));
        }
        std::thread::sleep(Duration::from_secs(5));
        if c.nodes[..np].iter().any(|n| !n.alive()) {
            return Err(format!("a patched node exited: {:?}", c.nodes.iter().map(|n| (n.name.clone(), n.exit_status())).collect::<Vec<_>>()));
        }
    }
    traffic.halt();
    let sent = std::mem::take(&mut *traffic.sent.lock().unwrap());
    std::thread::sleep(Duration::from_secs(5));

    env.head(&format!("{name}: the evidence"));
    let fin: Vec<u64> = c.nodes[..np].iter().map(|n| n.rpc.slot("finalized").unwrap_or(0)).collect();
    let end = *fin.iter().min().unwrap();
    let (ok, detail, first_gated, _) = tally(&rpc, &sent, 20, boundary - 1, false);
    env.check("B1 traffic before the boundary: BN254 hashes, parameters = 1 fails, malformed calls fail", ok, &detail);
    let (ok, detail, _, _) = tally(&rpc, &sent, boundary, end, true);
    env.check("B2 traffic after the boundary: parameters = 1 hashes", ok, &detail);
    // the first state-changing hash of 12 inputs, for the control W
    let mut first_wide = None::<u64>;
    for s in sent.iter().filter(|s| s.sort == Sort::One && wide(s.i)) {
        if let Some(l) = rpc.transaction(&s.sig) {
            if l.err.is_none() {
                first_wide = Some(first_wide.unwrap_or(l.slot).min(l.slot));
            }
        }
    }
    let blocks = rpc.blocks(1, end)?;
    let lead = leaders(&rpc, 1, end);
    let names: BTreeMap<String, String> = c.nodes.iter().map(|n| (n.identity.to_string(), n.name.clone())).collect();
    let who = |s: u64| lead.get(&s).and_then(|id| names.get(id)).cloned().unwrap_or_default();
    let set: BTreeSet<u64> = blocks.iter().copied().collect();
    // skipped slots among those led by P0 to P5, before and after the boundary; after it, apart: the leader window that
    // comes right after a window of the seventh node (U6, which stops at the boundary; in the control P6, which does not)
    let p_led = |s: u64| who(s).starts_with('P') && who(s) != last;
    let after_last = |s: u64| {
        let mut w = s;
        while w > 0 && who(w - 1) == who(s) {
            w -= 1;
        }
        w > 0 && who(w - 1) == last
    };
    let count = |slots: Vec<u64>| -> (usize, usize) { (slots.iter().filter(|s| !set.contains(s)).count(), slots.len()) };
    let (sb, nb) = count((20..boundary).filter(|s| p_led(*s)).collect());
    let (sa, na) = count((boundary..=end).filter(|s| p_led(*s)).collect());
    let (sa1, na1) = count((boundary..=end).filter(|s| p_led(*s) && after_last(*s)).collect());
    let (sa2, na2) = count((boundary..=end).filter(|s| p_led(*s) && !after_last(*s)).collect());
    let (sb1, nb1) = count((20..boundary).filter(|s| p_led(*s) && after_last(*s)).collect());
    let qd: Vec<String> = (0..7).map(|i| c.net.qdisc(i).lines().filter(|l| l.contains("Sent") || l.contains("netem")).map(|l| l.trim().to_string()).collect::<Vec<_>>().join(" ")).collect();
    let u_end = c.nodes[6].exit_status();
    c.stop_all();
    let f: Vec<_> = c.nodes.iter().map(|n| n.frozen()).collect();
    let p_refs: Vec<&BTreeMap<u64, Vec<String>>> = f[..np].iter().collect();
    let (common, differ, first) = agree(&p_refs, 0, end);
    let panics: Vec<usize> = c.nodes[..np].iter().map(|n| n.grep(&["panicked at", "bank hash mismatch", "leader said the bank hash"]).len()).collect();
    env.check(
        &format!("B3 at least 5 nodes and 5,000 slots: the {np} P nodes froze the same bank hash in every slot, and none panicked or refused a block"),
        differ == 0 && end >= 5000 && common >= 4500 && panics.iter().all(|p| *p == 0),
        &format!("finalized up to slot {end} (per node {fin:?}); {common} slots frozen by two or more P nodes, {differ} differ {first:?}; panics or mismatches {panics:?}"),
    );
    let finals_after = blocks.iter().filter(|s| **s >= boundary).count();
    let final_differ = blocks
        .iter()
        .filter(|s| {
            let hs: BTreeSet<&String> = f[..np].iter().filter_map(|m| m.get(s)).flatten().collect();
            hs.len() != 1
        })
        .count();
    env.check(&format!("B4 every block of the finalized chain has one bank hash on all {np} P nodes"), final_differ == 0 && finals_after > 2000, &format!("{} blocks in the chain to slot {end}, {finals_after} after activation, {final_differ} with more than one hash or none", blocks.len()));
    if !control {
        let (common_u, differ_u, first_u) = agree(&[&f[0], &f[6]], 0, boundary - 1);
        let (_, _, first_after) = agree(&[&f[0], &f[6]], boundary, end);
        let first_block = blocks.iter().find(|s| **s >= boundary).copied();
        env.check(
            "B5 U6 agrees on every slot before activation, refuses the first block of the new epoch and stops",
            differ_u == 0 && common_u > 1500 && first_after == first_block && !c.nodes[6].refusals().is_empty() && u_end.is_some(),
            &format!("{common_u} slots before the boundary compared, {differ_u} differ {first_u:?}; first different after it {first_after:?} (first block of the epoch {first_block:?}); process: {u_end:?}"),
        );
    }
    // B6. logs/big.log was judged with "no more than 5 points more" and passed with 7 of 1752 before and 26 of 2706
    // after, 2.4 times the rate. The rule below replaces it and was not run: the rise is reported with the
    // one-sided conditional binomial test; skipped P-led slots are split by whether their leader window comes right
    // after a window of the seventh node. Judged: in the run with U6, the P-led slots that do not follow a U6 window
    // (B6a); in the control, all P-led slots (B6c). FAIL if p < 0.01.
    let all = rise(sb, nb, sa, na);
    let other = rise(sb, nb, sa2, na2);
    let detail = format!(
        "P0 to P5 led: before {sb} of {nb} skipped ({:.2}%), after {sa} of {na} ({:.2}%), p = {:.4}; after, in the window right after a {last} window {sa1} of {na1} ({:.2}%; before the boundary {sb1} of {nb1}), in the others {sa2} of {na2} ({:.2}%), p = {:.4}; activation transaction in slot {}",
        100.0 * sb as f64 / nb.max(1) as f64,
        100.0 * sa as f64 / na.max(1) as f64,
        all.4,
        100.0 * sa1 as f64 / na1.max(1) as f64,
        100.0 * sa2 as f64 / na2.max(1) as f64,
        other.4,
        act.slot
    );
    if control {
        env.check("B6c control (no leader dies): slots led by P0 to P5 skip no more often after activation than before (one-sided binomial test, p >= 0.01)", all.4 >= 0.01, &detail);
    } else {
        env.say(&format!("     B6 skip rate of slots led by P0 to P5, before and after activation (U6 stops at the boundary, so its windows are dead after it): {detail}"));
        env.check("B6a slots led by P0 to P5 that do not follow a U6 window skip no more often after activation than before (one-sided binomial test, p >= 0.01)", other.4 >= 0.01, &detail);
    }
    for (i, q) in qd.iter().enumerate() {
        env.say(&format!("     {}: {q}", c.nodes[i].name));
    }
    crate::edge::replays(env, &c, 0, boundary, first_gated, first_wide, &Default::default())
}
