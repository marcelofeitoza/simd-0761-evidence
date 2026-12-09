//! fork delay|cut: five patched validators, 256 slots an epoch. Just before the boundary, the leader L of the
//! first slot of the new epoch is cut off from the others for its sending (delay: everything it sends arrives
//! 1.5 s late; cut: everything it sends is lost), while it still hears them. L builds its blocks of the new
//! epoch on its own fork, which activates the feature in L's first bank of the epoch; the others skip those
//! slots and activate it in a later first bank. When the cut ends, L must leave its fork.
use crate::{
    net::{agree, frozen, grep, verify_ledger, Cluster, GenesisOpts, Member},
    traffic::*,
    Env,
};
use solana_keypair::Keypair;
use solana_signer::Signer;
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

const EPOCH: u64 = 256;

pub fn run(env: &Env, how: &str) -> Result<(), String> {
    let spec = match how {
        "delay" => "delay 1500ms",
        "cut" => "loss 100%",
        _ => return Err("fork needs delay or cut".into()),
    };
    let members: Vec<Member> = (0..5).map(|i| Member { name: format!("P{i}"), build: env.p.clone(), staked: true }).collect();
    env.head(&format!("fork {how}: five patched validators; the leader of the first slot of epoch 1 gets \"{spec}\" on what it sends, from 12 slots before the boundary to 40 after"));
    let mut c = Cluster::new(env, &format!("fork-{how}"), if how == "delay" { 15 } else { 16 }, &members, &GenesisOpts { slots_per_epoch: EPOCH, extra: vec![] })?;
    let no_snap = vec!["--no-snapshots".to_string()];
    c.start_from_genesis(env, "P0", None, &no_snap)?;
    std::thread::sleep(Duration::from_secs(3));
    for i in 1..5 {
        c.start_from_genesis(env, &format!("P{i}"), Some("P0"), &no_snap)?;
    }
    c.wait_finalized(env, 8, 180)?;
    let payer = Keypair::try_from(&c.payer.to_bytes()[..]).unwrap();
    let probe = deploy(env, &c, 0, &env.sbf.join("probe_sbpv0.so"), &Keypair::new())?;
    let recs = records(&c.nodes[0].rpc, &payer, &probe, 4)?;
    let (act, boundary) = activate(env, &c, 0)?;
    if boundary != EPOCH {
        return Err(format!("activation too late: boundary {boundary}"));
    }
    let lead = leaders(&c.nodes[0].rpc, boundary, boundary + 3);
    let names: BTreeMap<String, usize> = c.nodes.iter().enumerate().map(|(i, n)| (n.identity.to_string(), i)).collect();
    let li = *lead.get(&boundary).and_then(|id| names.get(id)).ok_or("no leader for the boundary")?;
    let lname = c.nodes[li].name.clone();
    env.say(&format!("leader of slots {boundary} to {}: {lname} ({:?})", boundary + 3, (boundary..=boundary + 3).map(|s| lead.get(&s).and_then(|id| names.get(id)).map(|i| c.nodes[*i].name.clone())).collect::<Vec<_>>()));
    // traffic to the others only, so that it reaches the chain the others build
    let targets: Vec<(String, u16)> = c.nodes.iter().enumerate().filter(|(i, _)| *i != li).map(|(_, n)| (n.ip.clone(), 8899)).collect();
    let mut traffic = Traffic::start(env, targets, &payer, probe, recs, 30);
    let other = (li + 1) % 5;
    let rpc = crate::rpc::Rpc::at(&c.nodes[other].ip, 8899);
    wait_for_slot(&rpc, boundary - 12, Duration::from_secs(300))?;
    c.net.netem(li, Some(spec))?;
    env.say(&format!("{lname} cut at slot {}", rpc.slot("processed")?));
    wait_for_slot(&rpc, boundary + 40, Duration::from_secs(300))?;
    let lslot = c.nodes[li].rpc.slot("processed").unwrap_or(0);
    c.net.netem(li, None)?;
    env.say(&format!("{lname} reconnected at slot {} (its own processed slot {lslot})", rpc.slot("processed")?));
    wait_for_slot(&rpc, boundary + 400, Duration::from_secs(600))?;
    std::thread::sleep(Duration::from_secs(5));
    traffic.halt();
    let sent = std::mem::take(&mut *traffic.sent.lock().unwrap());

    env.head(&format!("fork {how}: the evidence"));
    let end = c.nodes.iter().map(|n| n.rpc.slot("finalized").unwrap_or(0)).min().unwrap();
    let blocks: BTreeSet<u64> = rpc.blocks(boundary - 20, end)?.into_iter().collect();
    let states: Vec<(String, Option<Option<u64>>)> = c.nodes.iter().map(|n| (n.name.clone(), feature_state(&n.rpc, &env.feature.pubkey()))).collect();
    let (ok_b, detail_b, gated, _) = tally(&rpc, &sent, 20, boundary - 1, false);
    let (ok_a, detail_a, _, _) = tally(&rpc, &sent, boundary, end, true);
    let mut first_wide = None::<u64>;
    for s in sent.iter().filter(|s| s.sort == Sort::One && wide(s.i)) {
        if let Some(l) = rpc.transaction(&s.sig) {
            if l.err.is_none() {
                first_wide = Some(first_wide.unwrap_or(l.slot).min(l.slot));
            }
        }
    }
    let tips: Vec<u64> = c.nodes.iter().map(|n| n.rpc.slot("finalized").unwrap_or(0)).collect();
    c.stop_all();
    // every bank in which a node activated the feature: "Feature <id> activated at slot <s>"
    let id = env.feature.pubkey().to_string();
    let mut activations: BTreeMap<String, BTreeSet<u64>> = BTreeMap::new();
    for n in &c.nodes {
        for l in n.grep(&[&format!("Feature {id} activated at slot")]) {
            if let Some(s) = l.rsplit(' ').next().and_then(|s| s.trim().parse::<u64>().ok()) {
                activations.entry(n.name.clone()).or_default().insert(s);
            }
        }
    }
    let all: BTreeSet<u64> = activations.values().flatten().copied().collect();
    let canonical = blocks.iter().find(|s| **s >= boundary).copied();
    let orphans: Vec<u64> = all.iter().copied().filter(|s| Some(*s) != canonical).collect();
    let f: Vec<BTreeMap<u64, Vec<String>>> = c.nodes.iter().map(|n| n.frozen()).collect();
    let lf = &f[li];
    let l_orphan_banks: Vec<u64> = lf.keys().copied().filter(|s| *s >= boundary && *s < boundary + 40 && !blocks.contains(s)).collect();
    env.check(
        "F1 a fork at activation was provoked: two different first banks of the new epoch activated the feature",
        !orphans.is_empty() && canonical.is_some(),
        &format!("activation slots logged per node {activations:?}; first block of the epoch in the final chain {canonical:?}; banks {lname} froze in the new epoch that are not in the final chain: {l_orphan_banks:?}"),
    );
    let refs: Vec<&BTreeMap<u64, Vec<String>>> = f.iter().collect();
    let (common, differ, first) = agree(&refs, 0, end);
    let panics: Vec<usize> = c.nodes.iter().map(|n| n.grep(&["panicked at", "bank hash mismatch", "leader said the bank hash"]).len()).collect();
    // the banks of the new epoch that are not in the final chain, and how many nodes froze each: only those frozen by two
    // or more are compared across nodes here (in the cut run only the leader froze its own; F7 replays them)
    let orphan_banks: BTreeMap<u64, usize> = (boundary..boundary + 40).filter(|s| !blocks.contains(s)).map(|s| (s, f.iter().filter(|m| m.contains_key(&s)).count())).filter(|x| x.1 > 0).collect();
    let compared: Vec<u64> = orphan_banks.iter().filter(|x| *x.1 >= 2).map(|x| *x.0).collect();
    env.check(
        "F2 every slot that two nodes froze has one bank hash (orphaned banks included where two or more nodes froze them); nobody panicked or refused a block",
        differ == 0 && common > 300 && panics.iter().all(|p| *p == 0),
        &format!("{common} slots, {differ} differ {first:?}; panics or mismatches per node {panics:?}; orphaned banks and how many nodes froze each {orphan_banks:?}, so compared across nodes: {compared:?}"),
    );
    let same_state = states.iter().all(|s| s.1 == Some(canonical));
    env.check("F3 after the fork, every node has the feature active since the first block of the final chain's epoch", same_state, &format!("{states:?}"));
    env.check(&format!("F4 {lname} left its fork and kept up"), tips[li] + 30 >= *tips.iter().max().unwrap(), &format!("finalized slots {tips:?}"));
    env.check("F5 traffic before the boundary", ok_b, &detail_b);
    env.check("F6 traffic after the boundary (the final chain)", ok_a, &detail_a);
    // L's ledger holds its own fork: P's ledger tool must give the same hash for every bank L froze
    let log = c.dir.join("replay-L-P.log");
    let status = verify_ledger(env, &env.p, &c.nodes[li].ledger, &log, &[])?;
    let got = frozen(&log);
    let differ = got.iter().filter(|(s, h)| lf.get(s).is_some_and(|x| x != *h)).count();
    let replayed_orphans: Vec<u64> = l_orphan_banks.iter().copied().filter(|s| got.contains_key(s)).collect();
    env.check(&format!("F7 P's ledger tool on {lname}'s ledger: every bank hash equal to {lname}'s"), differ == 0 && grep(&log, &["bank hash mismatch"]).is_empty() && got.len() > 300, &format!("{} slots, {differ} differ; of {lname}'s orphaned banks it replayed {replayed_orphans:?}; {status}", got.len()));
    let _ = act;
    // the controls replay a ledger without an orphaned bank, if one exists, so that their stop is known
    let clean = (0..5).filter(|i| *i != li).find(|i| !f[*i].keys().any(|s| *s >= boundary && *s < boundary + 40 && !blocks.contains(s))).unwrap_or(other);
    crate::edge::replays(env, &c, clean, boundary, gated, first_wide, &all)
}
