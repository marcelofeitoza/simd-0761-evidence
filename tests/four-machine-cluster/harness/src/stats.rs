//! Rule 7: missed slots by kind of window, and replay times.
//!   rc <dir> stats <blocks.csv> <windows.log> <exclude.txt> <B> [<replay.txt of a node>...]
//! blocks.csv: slot,leader,block (rc blocks). windows.log: "<time> <slot> window <kind> start|end" (windows.sh).
//! exclude.txt: "<from slot> <to slot> <reason>" for every period in which a node was down, restarting, or under netem;
//! a window that overlaps one is left out whole. A slot is missed when the leader schedule has it and the finalized
//! chain has no block in it. Only windows that start at or after B count as "after".
use std::{collections::BTreeMap, fmt::Write as _, fs};

struct Win {
    kind: String,
    from: u64,
    to: u64,
}

fn ln_fact(n: usize, t: &mut Vec<f64>) -> f64 {
    while t.len() <= n {
        let k = t.len();
        let prev = *t.last().unwrap();
        t.push(prev + (k as f64).ln());
    }
    t[n]
}
/// One-sided Fisher exact test: the probability, given the margins, that the first group has `a` or more misses.
pub fn fisher_greater(a: u64, n1: u64, c: u64, n2: u64) -> f64 {
    let (n, k) = ((n1 + n2) as usize, (a + c) as usize);
    let mut t = vec![0.0f64];
    let lc = |x: usize, y: usize, t: &mut Vec<f64>| ln_fact(x, t) - ln_fact(y, t) - ln_fact(x - y, t);
    let total = lc(n, n1 as usize, &mut t);
    let mut p = 0.0;
    for x in a as usize..=k.min(n1 as usize) {
        if k - x > n2 as usize {
            continue;
        }
        p += (lc(k, x, &mut t) + lc(n - k, n1 as usize - x, &mut t) - total).exp();
    }
    p.min(1.0)
}
fn wilson(x: u64, n: u64) -> (f64, f64) {
    if n == 0 {
        return (0.0, 1.0);
    }
    let (z, p, n) = (1.96f64, x as f64 / n as f64, n as f64);
    let c = (p + z * z / (2.0 * n)) / (1.0 + z * z / n);
    let h = z * (p * (1.0 - p) / n + z * z / (4.0 * n * n)).sqrt() / (1.0 + z * z / n);
    ((c - h).max(0.0), (c + h).min(1.0))
}
/// The smallest increase over `p0` that a one-sided test at 5 % detects with 80 % power, for these sample sizes.
fn detectable(p0: f64, n1: u64, n2: u64) -> f64 {
    let p0 = if p0 > 0.0 { p0 } else { 3.0 / n2.max(1) as f64 };
    (1.645 + 0.842) * (p0 * (1.0 - p0) * (1.0 / n1 as f64 + 1.0 / n2 as f64)).sqrt()
}

pub fn run(args: &[String]) -> Result<(), String> {
    let blocks = fs::read_to_string(&args[0]).map_err(|e| format!("{}: {e}", args[0]))?;
    let mut leader: BTreeMap<u64, (String, bool)> = BTreeMap::new();
    for l in blocks.lines().skip(1) {
        let f: Vec<&str> = l.split(',').collect();
        if f.len() == 3 {
            leader.insert(f[0].parse().unwrap(), (f[1][..6.min(f[1].len())].to_string(), f[2] == "1"));
        }
    }
    let mut wins = vec![];
    let mut open: BTreeMap<String, u64> = BTreeMap::new();
    for l in fs::read_to_string(&args[1]).unwrap_or_default().lines() {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.len() < 5 || f[2] != "window" {
            continue;
        }
        let slot: u64 = f[1].parse().unwrap_or(0);
        if f[4] == "start" {
            open.insert(f[3].to_string(), slot);
        } else if let Some(s) = open.remove(f[3]) {
            wins.push(Win { kind: f[3].into(), from: s, to: slot });
        }
    }
    let excl: Vec<(u64, u64, String)> = fs::read_to_string(&args[2])
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.splitn(3, ' ').collect();
            Some((f.first()?.parse().ok()?, f.get(1)?.parse().ok()?, f.get(2).unwrap_or(&"").to_string()))
        })
        .collect();
    let b: u64 = args[3].parse().unwrap_or(u64::MAX);
    let last = leader.keys().max().copied().unwrap_or(0);
    let mut out = String::new();
    // (phase, kind) -> (slots, missed); and per leader
    let mut tot: BTreeMap<(bool, String), (u64, u64)> = BTreeMap::new();
    let mut per: BTreeMap<(bool, String, String), (u64, u64)> = BTreeMap::new();
    let mut slots_of: BTreeMap<(bool, String), Vec<(u64, u64)>> = BTreeMap::new();
    writeln!(out, "window | slots | kept | missed | reason left out").unwrap();
    for w in &wins {
        let after = w.from >= b;
        let to = w.to.min(last);
        let cut = excl.iter().find(|(f, t, _)| *f < to && *t > w.from);
        let (mut n, mut m) = (0, 0);
        for s in w.from..to {
            if let Some((l, has)) = leader.get(&s) {
                n += 1;
                m += (!has) as u64;
                if cut.is_none() {
                    let e = per.entry((after, w.kind.clone(), l.clone())).or_default();
                    e.0 += 1;
                    e.1 += (!has) as u64;
                }
            }
        }
        writeln!(out, "{} {} {}..{} | {n} | {} | {m} | {}", if after { "after" } else { "before" }, w.kind, w.from, w.to, cut.is_none(), cut.map(|c| c.2.clone()).unwrap_or_default()).unwrap();
        if cut.is_none() {
            let e = tot.entry((after, w.kind.clone())).or_default();
            e.0 += n;
            e.1 += m;
            slots_of.entry((after, w.kind.clone())).or_default().push((w.from, to));
        }
    }
    writeln!(out, "\nphase kind | slots | missed | rate | 95 % interval").unwrap();
    for ((a, k), (n, m)) in &tot {
        let (lo, hi) = wilson(*m, *n);
        writeln!(out, "{} {k} | {n} | {m} | {:.3} % | {:.3} to {:.3} %", if *a { "after" } else { "before" }, 100.0 * *m as f64 / (*n).max(1) as f64, 100.0 * lo, 100.0 * hi).unwrap();
    }
    writeln!(out, "\nby leader (phase kind leader: slots missed)").unwrap();
    for ((a, k, l), (n, m)) in &per {
        writeln!(out, "{} {k} {l}: {n} {m}", if *a { "after" } else { "before" }).unwrap();
    }
    let get = |k: &str| tot.get(&(true, k.to_string())).copied().unwrap_or((0, 0));
    let (bls, bn, idle) = (get("bls"), get("bn"), get("idle"));
    writeln!(out, "\nrule 7, windows after activation only:").unwrap();
    let mut pass = bls.0 > 0;
    for (name, other) in [("BN254 load", bn), ("idle", idle)] {
        let p = fisher_greater(bls.1, bls.0, other.1, other.0);
        let pooled = (bls.1 + other.1) as f64 / (bls.0 + other.0).max(1) as f64;
        let d = detectable(pooled, bls.0, other.0);
        pass &= p >= 0.05 && other.0 > 0;
        writeln!(out, "  BLS12-381 load {}/{} against {name} {}/{}: one-sided Fisher p = {p:.4}; with these counts a rise of {:.3} percentage points over {:.3} % would be detected with 80 % power", bls.1, bls.0, other.1, other.0, 100.0 * d, 100.0 * pooled).unwrap();
    }
    writeln!(out, "  rule 7: {}", if pass { "PASS" } else { "FAIL (or not measured)" }).unwrap();
    // replay times of the Agave nodes, by kind of window (kept windows only)
    if args.len() > 4 {
        writeln!(out, "\nreplay per slot (Agave datapoint replay-slot-stats, microseconds): node phase kind measure | slots | median | p90 | p99 | max\n  total = replay_total_elapsed (wall time of the slot, shreds arrive over it); execute = execute_us (time executing the transactions, summed over threads)").unwrap();
        for f in &args[4..] {
            let node = f.split('/').rev().nth(1).unwrap_or(f).to_string();
            let mut by: BTreeMap<(bool, String, &str), Vec<u64>> = BTreeMap::new();
            for l in fs::read_to_string(f).unwrap_or_default().lines() {
                let v: Vec<&str> = l.split_whitespace().collect();
                let (Some(s), Some(t), Some(x)) = (v.first().and_then(|x| x.parse::<u64>().ok()), v.get(1).and_then(|x| x.parse::<u64>().ok()), v.get(2).and_then(|x| x.parse::<u64>().ok())) else { continue };
                for ((a, k), ranges) in &slots_of {
                    if ranges.iter().any(|(x0, y0)| s >= *x0 && s < *y0) {
                        by.entry((*a, k.clone(), "total")).or_default().push(t);
                        by.entry((*a, k.clone(), "execute")).or_default().push(x);
                    }
                }
            }
            for ((a, k, m), mut v) in by {
                v.sort();
                let q = |p: f64| v[((v.len() - 1) as f64 * p) as usize];
                writeln!(out, "{node} {} {k} {m} | {} | {} | {} | {} | {}", if a { "after" } else { "before" }, v.len(), q(0.5), q(0.9), q(0.99), v[v.len() - 1]).unwrap();
            }
        }
    }
    print!("{out}");
    Ok(())
}
