//! The checker: reads the finalized blocks of a range from a patched Agave node and judges every transaction of the
//! generator found in them by the outcome its class must have. A call with `parameters = 1` must fail with
//! InvalidParameters in a slot before activation, whatever its class says.
//! Writes check/<from>-<to>.{summary,bad,slots.csv}.
use crate::{rpc::*, traffic::*, Work};
use serde_json::json;
use std::{collections::BTreeMap, collections::HashMap, fmt::Write as _, fs};

pub struct Sent {
    pub ms: u64,
    pub class: String,
    pub gated: bool,
    pub expect: String,
    pub nmax: u8,
    pub mode: String,
    pub tag: u64,
}

pub fn load_sent(w: &Work) -> HashMap<String, Sent> {
    let mut out = HashMap::new();
    for e in fs::read_dir(w.dir.join("sent")).into_iter().flatten().flatten() {
        for l in fs::read_to_string(e.path()).unwrap_or_default().lines() {
            let f: Vec<&str> = l.split(' ').collect();
            if f.len() < 9 {
                continue;
            }
            out.insert(
                f[1].to_string(),
                Sent { ms: f[0].parse().unwrap_or(0), class: f[2].into(), gated: f[3] == "1", expect: f[4].into(), nmax: f[6].parse().unwrap_or(0), mode: f[7].into(), tag: f[8].parse().unwrap_or(0) },
            );
        }
    }
    out
}

/// Some(slot) once the feature is active (finalized state of the node asked)
pub fn activation(w: &Work, rpc: &Rpc) -> Option<u64> {
    let (d, owner) = rpc.account(&w.feature(), "finalized")?;
    (owner == "Feature111111111111111111111111111111111111" && d.len() == 9 && d[0] == 1).then(|| u64::from_le_bytes(d[1..9].try_into().unwrap()))
}

fn returned(ret: &[u8]) -> Option<(u64, [u8; 32])> {
    (ret.len() == 41 && ret[40] == 0xEE).then(|| (u64::from_le_bytes(ret[..8].try_into().unwrap()), ret[8..40].try_into().unwrap()))
}

pub fn judge(e: &Expect, l: &Landed) -> bool {
    match e {
        Expect::Ok => l.err.is_none(),
        Expect::Hash(h) => l.err.is_none() && returned(&l.ret) == Some((0, *h)),
        Expect::One => l.err.is_none() && returned(&l.ret) == Some((1, [0xAA; 32])),
        Expect::Abort(t) => l.err.is_some() && l.why().contains(t.as_str()),
        Expect::Budget(t) => l.err.is_some() && norm(&l.why()) == *t,
    }
}

pub fn run(w: &Work, rpc: &Rpc, from: u64, to: u64) -> Result<(), String> {
    let sent = load_sent(w);
    let b = activation(w, rpc).unwrap_or(u64::MAX);
    let blocks = rpc.blocks(from, to)?;
    let dir = w.dir.join("check");
    fs::create_dir_all(&dir).unwrap();
    // (class, after activation, as expected) -> count
    let mut count: BTreeMap<(String, bool, bool), u64> = BTreeMap::new();
    // (class, tag) -> count of expected outcomes after activation
    let mut cover: BTreeMap<(String, u64), u64> = BTreeMap::new();
    let mut bad = String::new();
    let mut slots = String::from("slot,our_txs,other_txs,our_cu,p1_would_succeed,wide_bls_ok,ok,unexpected\n");
    let (mut ours, mut others) = (0u64, 0u64);
    for &slot in &blocks {
        let v = rpc.call("getBlock", json!([slot, {"encoding": "json", "transactionDetails": "full", "rewards": false, "commitment": "finalized", "maxSupportedTransactionVersion": 0}]))?;
        let (mut n_ours, mut n_other, mut cu, mut p1, mut wide, mut good, mut unexpected) = (0, 0, 0u64, 0, 0, 0, 0);
        for t in v["transactions"].as_array().cloned().unwrap_or_default() {
            let sig = t["transaction"]["signatures"][0].as_str().unwrap_or("").to_string();
            let Some(s) = sent.get(&sig) else {
                n_other += 1;
                continue;
            };
            n_ours += 1;
            let l = Landed::from_json(&sig, slot, &t["meta"]).unwrap();
            cu += l.cu;
            let after = slot >= b;
            let want = Expect::parse(&s.expect);
            let expect = if s.gated && !after { Expect::Abort(ERR_PARAMS.into()) } else { want.clone() };
            // the slots where a build without the gate, or with a wrong constant, must part from the rest
            if s.gated && matches!(want, Expect::Ok | Expect::Hash(_) | Expect::One) {
                p1 += 1;
            }
            if s.gated && after && s.nmax == 12 && l.err.is_none() {
                wide += 1;
            }
            let ok = judge(&expect, &l);
            *count.entry((s.class.clone(), after, ok)).or_default() += 1;
            if ok {
                good += 1;
                if after {
                    *cover.entry((s.class.clone(), s.tag)).or_default() += 1;
                }
            } else {
                unexpected += 1;
                writeln!(bad, "{slot} {sig} {} tag {} mode {} sent {}: expected {:?}, got err {:?} cu {} ret {} why {:?}", s.class, s.tag, s.mode, s.ms, expect, l.err, l.cu, crate::refhash::hex(&l.ret), l.why()).unwrap();
            }
        }
        ours += n_ours;
        others += n_other;
        writeln!(slots, "{slot},{n_ours},{n_other},{cu},{p1},{wide},{good},{unexpected}").unwrap();
    }
    let mut s = String::new();
    writeln!(s, "slots {from} to {to}: {} finalized blocks; activation slot {}; {ours} transactions of the generator, {others} others", blocks.len(), if b == u64::MAX { "not yet".into() } else { b.to_string() }).unwrap();
    writeln!(s, "class | phase | as expected | unexpected").unwrap();
    let classes: std::collections::BTreeSet<(String, bool)> = count.keys().map(|(c, a, _)| (c.clone(), *a)).collect();
    let (mut total_ok, mut total_bad) = (0, 0);
    for (c, a) in classes {
        let ok = count.get(&(c.clone(), a, true)).copied().unwrap_or(0);
        let no = count.get(&(c.clone(), a, false)).copied().unwrap_or(0);
        total_ok += ok;
        total_bad += no;
        writeln!(s, "{c} | {} | {ok} | {no}", if a { "after" } else { "before" }).unwrap();
    }
    writeln!(s, "TOTAL as expected {total_ok}, unexpected {total_bad}").unwrap();
    writeln!(s, "coverage after activation (class tag count):").unwrap();
    for ((c, t), n) in &cover {
        write!(s, "{c}:{t}={n} ").unwrap();
    }
    s.push('\n');
    let name = format!("{from}-{to}");
    fs::write(dir.join(format!("{name}.summary")), &s).unwrap();
    fs::write(dir.join(format!("{name}.bad")), &bad).unwrap();
    fs::write(dir.join(format!("{name}.slots.csv")), &slots).unwrap();
    print!("{s}");
    if !bad.is_empty() {
        println!("first unexpected:\n{}", bad.lines().take(10).collect::<Vec<_>>().join("\n"));
    }
    Ok(())
}
