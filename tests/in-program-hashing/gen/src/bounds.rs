//! A static check, over ALL inputs, that every `sol_big_mod_exp` call of the hash returns the value
//! the construction intends, and that no call reads a byte the same hash has not written yet.
//!
//! The sampled checks of `main.rs` (vectors, 200 random pairs, edges) only show that the intended
//! values were met for the inputs tried. A reduction `base mod N` is exact for every input only if
//! the intended value stays in [0, N) for every input. This pass proves that with interval bounds.
//!
//! Every value in the workspace is a sum of terms x * 2^off, each x in [lo, hi] (lo may be negative,
//! for -v^2). Inputs are anything below 2^256; constants are exact; a result modulo r is in [0, r-1].
//! A bit position P of a stored value is "clean" when the terms below P sum to [0, 2^P) for every
//! choice: then the bytes below P hold exactly that sum, and a read that starts and ends at clean
//! positions gets the terms themselves. Other reads get one term, bounded conservatively.
//!
//! The three kinds of call (see design.rs) and the condition proved for each:
//! - N = r: any result is the right residue; the result is in [0, r-1].
//! - constant N = 2^(8 len) - W ("R"): base = low + s 2^(8 len), intended low + s W; proved
//!   max(low) + max(s) W < N, and low below 2^(8 len) for every input.
//! - N = v + 2^(8K) - W, the top 33 bytes of the base being v ("SQ", trick 1): intended
//!   low + v W - v^2; proved 0 <= min and max < min(N).
//! - N = v + 2^(8M), base = L + t 2^(16M) ("C", trick 3): intended L + t v^2; proved max < min(N).
//! The smallest slack, log2(N / (max + 1)) (and for SQ, log2 of the positive part of its lowest slot
//! over v^2), is reported per kind. `validate` runs the hash on real inputs and checks that every
//! value written lies inside its bounds, so the bounds themselves are checked too.
use crate::field::r;
use crate::machine::*;
use num_bigint::{BigInt, BigUint};
use num_traits::{One, Signed, ToPrimitive, Zero};

#[derive(Clone, Debug)]
pub struct Term {
    pub off: u64,
    pub lo: BigInt,
    pub hi: BigInt,
}

fn p2(n: u64) -> BigInt {
    BigInt::one() << (n as usize)
}
fn bi(x: &BigUint) -> BigInt {
    BigInt::from(x.clone())
}
fn exact(off: u64, v: BigInt) -> Term {
    Term { off, lo: v.clone(), hi: v }
}
/// sum of the terms relative to bit `base` (every term at or above it)
fn sum(ts: &[Term], base: u64) -> (BigInt, BigInt) {
    let (mut lo, mut hi) = (BigInt::zero(), BigInt::zero());
    for t in ts {
        let s = (t.off - base) as usize;
        lo += &t.lo << s;
        hi += &t.hi << s;
    }
    (lo, hi)
}
fn log2(x: &BigInt) -> f64 {
    let b = x.bits();
    if b <= 60 {
        return (x.to_u64().unwrap() as f64).log2();
    }
    let top = (x >> (b - 60) as usize).to_u64().unwrap() as f64;
    top.log2() + (b - 60) as f64
}

#[derive(Clone)]
struct Val {
    terms: Vec<Term>,
    clean: Vec<u64>,
}

fn clean_points(terms: &[Term], bits: u64) -> Vec<u64> {
    let mut ts = terms.to_vec();
    ts.sort_by_key(|t| t.off);
    let (mut lo, mut hi) = (BigInt::zero(), BigInt::zero());
    let (mut i, mut p, mut out) = (0, 0u64, vec![]);
    while p <= bits {
        while i < ts.len() && ts[i].off < p {
            lo += &ts[i].lo << ts[i].off as usize;
            hi += &ts[i].hi << ts[i].off as usize;
            i += 1;
        }
        if !lo.is_negative() && hi < p2(p) {
            out.push(p);
        }
        p += 8;
    }
    out
}

/// bits [a, e) of a stored value, as terms relative to a. Strict: the read must start at a clean
/// position and end at one (or above every bit the value can have), otherwise a carry or borrow can
/// cross its edge and the bytes read are not the value the construction means.
fn slice(v: &Val, a: u64, e: u64) -> Result<Vec<Term>, u64> {
    let mut out = vec![];
    for w in v.clean.windows(2) {
        let (ps, pe) = (w[0], w[1]);
        if pe <= a || ps >= e {
            continue;
        }
        let seg: Vec<Term> = v.terms.iter().filter(|t| t.off >= ps && t.off < pe).cloned().collect();
        let (_, shi) = sum(&seg, ps);
        let shi = shi.min(p2(pe - ps) - 1);
        let (from, to) = (ps.max(a), pe.min(e));
        let (cut, plen) = (from - ps, to - from);
        if cut == 0 && (pe <= e || shi < p2(plen)) {
            out.extend(seg.into_iter().map(|t| Term { off: t.off - a, ..t }));
        } else {
            return Err(if cut != 0 { from } else { to });
        }
    }
    Ok(out)
}

/// splits a constant into pieces separated by at least 8 zero bytes: (bit offset, value)
fn pieces(w: &BigInt) -> Vec<(u64, BigInt)> {
    let (_, b) = w.to_bytes_le();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        if b[i] == 0 {
            i += 1;
            continue;
        }
        let s = i;
        let mut last = i;
        while i < b.len() && i - last < 8 {
            if b[i] != 0 {
                last = i;
            }
            i += 1;
        }
        out.push((8 * s as u64, bi(&BigUint::from_bytes_le(&b[s..=last]))));
        i = last + 1;
    }
    out
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Own {
    Const,
    Stale,
    W(usize),
}

struct Write {
    start: usize,
    op: usize,
    val: Val,
}

struct State<'a> {
    img: &'a [u8],
    own: Vec<Own>,
    writes: Vec<Write>,
}

impl State<'_> {
    fn read(&self, a: usize, len: usize) -> Result<Vec<Term>, String> {
        let mut out = vec![];
        let mut i = a;
        while i < a + len {
            let o = self.own[i];
            let mut j = i + 1;
            while j < a + len && self.own[j] == o {
                j += 1;
            }
            let rel = 8 * (i - a) as u64;
            match o {
                Own::Const => {
                    // constant bytes: one exact term per non-zero byte, so that no constant term
                    // straddles a slot boundary
                    for k in i..j {
                        if self.img[k] != 0 {
                            out.push(exact(8 * (k - a) as u64, BigInt::from(self.img[k])));
                        }
                    }
                }
                Own::Stale => return Err(format!("workspace bytes {i}..{j} are read before this hash writes them")),
                Own::W(id) => {
                    let w = &self.writes[id];
                    let ts = slice(&w.val, 8 * (i - w.start) as u64, 8 * (j - w.start) as u64).map_err(|bit| {
                        format!("reading bytes {i}..{j} cuts the value written by op {} at its bit {bit}, where a carry or borrow can cross", w.op)
                    })?;
                    for t in ts {
                        out.push(Term { off: t.off + rel, ..t });
                    }
                }
            }
            i = j;
        }
        Ok(out)
    }
    fn write(&mut self, op: usize, start: usize, len: usize, terms: Vec<Term>) -> Result<(BigInt, BigInt), String> {
        let (lo, hi) = sum(&terms, 0);
        if lo.is_negative() || hi >= p2(8 * len as u64) {
            return Err(format!("value written at {start} does not fit {len} bytes for every input"));
        }
        let clean = clean_points(&terms, 8 * len as u64);
        self.writes.push(Write { start, op, val: Val { terms, clean } });
        let id = self.writes.len() - 1;
        for b in &mut self.own[start..start + len] {
            *b = Own::W(id);
        }
        Ok((lo, hi))
    }
}

#[derive(Default, Debug, Clone)]
pub struct KindStat {
    pub calls: usize,
    pub min_slack: f64,
    pub at: usize,
    /// for SQ: smallest log2(positive part of the lowest slot / v^2)
    pub min_low_slack: f64,
    pub low_at: usize,
}

pub struct Report {
    pub ok: bool,
    pub errors: Vec<String>,
    pub kinds: std::collections::BTreeMap<String, KindStat>,
    pub mod_r_calls: usize,
    pub output_below_r: bool,
    /// bounds of the value each op writes, by op index
    pub bounds: Vec<Option<(BigInt, BigInt)>>,
}

fn note(kinds: &mut std::collections::BTreeMap<String, KindStat>, kind: &str, slack: f64, at: usize) {
    let k = kinds.entry(kind.to_string()).or_insert(KindStat { min_slack: f64::INFINITY, min_low_slack: f64::INFINITY, ..Default::default() });
    k.calls += 1;
    if slack < k.min_slack {
        k.min_slack = slack;
        k.at = at;
    }
}

pub fn check(m: &Machine) -> Report {
    let mut own = vec![Own::Const; m.img.len()];
    let mut protected = vec![(m.exp1, 8)];
    for op in &m.ops {
        match op {
            Op::Mx { params, res, mlen, .. } => {
                protected.push((*params, 48));
                own[*res..res + mlen].iter_mut().for_each(|b| *b = Own::Stale);
            }
            Op::Copy { dst, len, .. } => own[*dst..dst + len].iter_mut().for_each(|b| *b = Own::Stale),
            Op::Input { dst, .. } => own[*dst..dst + 32].iter_mut().for_each(|b| *b = Own::Stale),
            _ => {}
        }
    }
    let mut errors = vec![];
    for (p, len) in &protected {
        if own[*p..p + len].iter().any(|o| *o != Own::Const) {
            errors.push(format!("a call record or the exponent at {p} is overwritten by the hash"));
        }
    }
    let rr = bi(r());
    let mut st = State { img: &m.img, own, writes: vec![] };
    let mut kinds = std::collections::BTreeMap::new();
    let mut bounds = vec![None; m.ops.len()];
    let mut mod_r_calls = 0;
    let mut output_below_r = false;
    for (i, op) in m.ops.iter().enumerate() {
        let r: Result<(), String> = (|| {
            match op {
                Op::Input { dst, .. } => {
                    bounds[i] = Some(st.write(i, *dst, 32, vec![Term { off: 0, lo: BigInt::zero(), hi: p2(256) - 1 }])?);
                }
                Op::Copy { dst, src, len } => {
                    let t = st.read(*src, *len)?;
                    bounds[i] = Some(st.write(i, *dst, *len, t)?);
                }
                Op::Output { src } => {
                    let (_, hi) = sum(&st.read(*src, 32)?, 0);
                    output_below_r = hi < rr;
                }
                Op::Check(_) => {}
                Op::Mx { base, blen, m: md, mlen, res, tag, .. } => {
                    let nt = st.read(*md, *mlen)?;
                    let bt = st.read(*base, *blen)?;
                    let nconst = nt.iter().all(|t| t.lo == t.hi);
                    let out: Vec<Term>;
                    if nconst {
                        let n = sum(&nt, 0).0;
                        if n == rr {
                            mod_r_calls += 1;
                            out = vec![Term { off: 0, lo: BigInt::zero(), hi: &rr - 1 }];
                        } else {
                            // trick 2: constant modulus 2^(8 mlen) - W
                            let k = 8 * *mlen as u64;
                            let w = p2(k) - &n;
                            if !w.is_positive() || !n.is_positive() {
                                return Err(format!("{tag}: constant modulus not of the form 2^(8 len) - W"));
                            }
                            let (low, high): (Vec<Term>, Vec<Term>) = bt.into_iter().partition(|t| t.off < k);
                            let (llo, lhi) = sum(&low, 0);
                            if llo.is_negative() || lhi >= p2(k) {
                                return Err(format!("{tag}: the base does not split at the modulus length for every input"));
                            }
                            let (slo, shi) = sum(&high, k);
                            let mut o = low;
                            for (off, c) in pieces(&w) {
                                o.push(Term { off, lo: &c * &slo, hi: &c * &shi });
                            }
                            let (ilo, ihi) = sum(&o, 0);
                            if ilo.is_negative() || ihi >= n {
                                return Err(format!("{tag}: low + s W can reach N (max {} bits, N {} bits)", ihi.bits(), n.bits()));
                            }
                            note(&mut kinds, &format!("{tag} (constant N)"), log2(&n) - log2(&(&ihi + 1)), i);
                            out = o;
                        }
                    } else {
                        // the variable part of N is in its first 33 bytes, the rest is constant
                        let (vt, ct): (Vec<Term>, Vec<Term>) = nt.into_iter().partition(|t| t.off < 264);
                        if !ct.iter().all(|t| t.lo == t.hi) {
                            return Err(format!("{tag}: modulus varies above its first 33 bytes"));
                        }
                        let (vlo, vhi) = sum(&vt, 0);
                        if vlo.is_negative() || vhi >= p2(264) {
                            return Err(format!("{tag}: the variable part of N does not fit 33 bytes"));
                        }
                        let nc = sum(&ct, 0).0;
                        let nmin = &vlo + &nc;
                        if *md + 33 == base + blen {
                            // trick 1: N = v + 2^(8K) - W, base = low + v 2^(8K)
                            let k = 8 * (*blen as u64 - 33);
                            let w = p2(k) - &nc;
                            if w.is_negative() {
                                return Err(format!("{tag}: N above 2^(8K) + v"));
                            }
                            let (low, _): (Vec<Term>, Vec<Term>) = bt.into_iter().partition(|t| t.off < k);
                            let (llo, lhi) = sum(&low, 0);
                            if llo.is_negative() || lhi >= p2(k) {
                                return Err(format!("{tag}: the base does not split below v for every input"));
                            }
                            let mut o = low;
                            for (off, c) in pieces(&w) {
                                o.push(Term { off, lo: &c * &vlo, hi: &c * &vhi });
                            }
                            o.push(Term { off: 0, lo: -(&vhi * &vhi), hi: -(&vlo * &vlo) });
                            let (ilo, ihi) = sum(&o, 0);
                            if ilo.is_negative() {
                                return Err(format!("{tag}: low + v W - v^2 can be negative"));
                            }
                            if ihi >= nmin {
                                return Err(format!("{tag}: low + v W - v^2 can reach N"));
                            }
                            note(&mut kinds, tag, log2(&nmin) - log2(&(&ihi + 1)), i);
                            // the lowest slot: its positive terms against v^2
                            let cl = clean_points(&o, 8 * *mlen as u64);
                            let p1 = cl.iter().copied().find(|&p| p > 0).unwrap_or(8 * *mlen as u64);
                            let pos: BigInt = o.iter().filter(|t| t.off < p1 && !t.lo.is_negative()).map(|t| &t.lo << t.off as usize).sum();
                            let s = log2(&pos) - log2(&(&vhi * &vhi));
                            let k = kinds.get_mut(*tag).unwrap();
                            if s < k.min_low_slack {
                                k.min_low_slack = s;
                                k.low_at = i;
                            }
                            out = o;
                        } else if nc.bits() >= 1 && nc == p2(nc.bits() - 1) && (nc.bits() - 1) % 8 == 0 {
                            // trick 3: N = v + 2^(8M), base = L + t 2^(16M)
                            let k = 2 * (nc.bits() - 1);
                            let (low, high): (Vec<Term>, Vec<Term>) = bt.into_iter().partition(|t| t.off < k);
                            let (llo, lhi) = sum(&low, 0);
                            if llo.is_negative() || lhi >= p2(k) {
                                return Err(format!("{tag}: the base does not split at 2^(16M) for every input"));
                            }
                            let (tlo, thi) = sum(&high, k);
                            let mut o = low;
                            o.push(Term { off: 0, lo: &tlo * &vlo * &vlo, hi: &thi * &vhi * &vhi });
                            let (ilo, ihi) = sum(&o, 0);
                            if ilo.is_negative() {
                                return Err(format!("{tag}: L + t v^2 can be negative"));
                            }
                            if ihi >= nmin {
                                return Err(format!("{tag}: L + t v^2 can reach N"));
                            }
                            note(&mut kinds, tag, log2(&nmin) - log2(&(&ihi + 1)), i);
                            out = o;
                        } else {
                            return Err(format!("{tag}: a modulus of no known form"));
                        }
                    }
                    bounds[i] = Some(st.write(i, *res, *mlen, out)?);
                }
            }
            Ok(())
        })();
        if let Err(e) = r {
            errors.push(format!("op {i}: {e}"));
            // keep going with no knowledge of the value, so that one violation is reported once
            let target = match op {
                Op::Mx { res, mlen, .. } => Some((*res, *mlen)),
                Op::Copy { dst, len, .. } => Some((*dst, *len)),
                Op::Input { dst, .. } => Some((*dst, 32)),
                _ => None,
            };
            if let Some((at, len)) = target {
                let any_byte = (0..len).map(|k| Term { off: 8 * k as u64, lo: BigInt::zero(), hi: BigInt::from(255) }).collect();
                let _ = st.write(i, at, len, any_byte);
            }
        }
    }
    Report { ok: errors.is_empty() && output_below_r, errors, kinds, mod_r_calls, output_below_r, bounds }
}

/// Runs `hashes` hashes in a row on one workspace with the given inputs and checks that every value
/// written lies inside the bounds of `check`. Returns the number of values checked.
pub fn validate(m: &Machine, rep: &Report, inputs: &[([u8; 32], [u8; 32])]) -> Result<usize, String> {
    let mut mem = m.img.clone();
    let mut n = 0;
    for (a, b) in inputs {
        for (i, op) in m.ops.iter().enumerate() {
            let (at, len) = match op {
                Op::Mx { base, blen, m: md, mlen, res, .. } => {
                    let bv = BigUint::from_bytes_le(&mem[*base..base + blen]);
                    let nv = BigUint::from_bytes_le(&mem[*md..md + mlen]);
                    let v = le_bytes(&(bv % nv), *mlen);
                    mem[*res..res + mlen].copy_from_slice(&v);
                    (*res, *mlen)
                }
                Op::Copy { dst, src, len } => {
                    let t = mem[*src..src + len].to_vec();
                    mem[*dst..dst + len].copy_from_slice(&t);
                    (*dst, *len)
                }
                Op::Input { dst, which } => {
                    mem[*dst..dst + 32].copy_from_slice(if *which == 0 { a } else { b });
                    (*dst, 32)
                }
                _ => continue,
            };
            let x = bi(&BigUint::from_bytes_le(&mem[at..at + len]));
            let (lo, hi) = rep.bounds[i].as_ref().ok_or(format!("op {i} has no bounds"))?;
            if x < *lo || x > *hi {
                return Err(format!("op {i}: value outside its bounds"));
            }
            n += 1;
        }
    }
    Ok(n)
}
