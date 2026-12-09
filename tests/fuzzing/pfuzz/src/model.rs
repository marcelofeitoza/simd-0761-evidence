//! What the proposal says a call must do, step by step ("Order of Checks"), on the memory
//! model of `mem.rs`. Its output has the shape of the conformance effects, so it can be
//! compared field by field with what each client returns.

use crate::{
    case::{self, Case, MM_INPUT},
    mem::{self, Fault, Mem},
    refhash::Ref,
};
use protosol::protos::{InputDataRegion, SyscallEffects};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Abort {
    Params,
    Endian,
    Count,
    Budget,
    Mem(Fault),
    SliceLen,
}

#[derive(Clone, Debug)]
pub struct Pred {
    pub abort: Option<Abort>,
    pub r0: u64,
    pub cu: u64,
    pub mem: Mem,
    /// the step that decided, with a short reason, for the statistics
    pub why: String,
}

pub fn cost(n: u64) -> u64 {
    61 * n * n + 542
}

pub fn predict(r: &Ref, c: &Case) -> Pred {
    let l = mem::layout(c);
    let mut m = Mem::new(c, &l);
    let gate = c.has(case::GATE);
    let (params, endian, vals, n, result) = (c.params(), c.endian(), c.vals_addr(), c.vals_len(), c.result_addr());
    let done = |m: Mem, abort: Option<Abort>, r0: u64, cu: u64, why: String| Pred { abort, r0, cu, mem: m, why };
    let tag = if params <= 1 { format!("p{params}") } else { "p?".into() };
    // 1
    if !(params == 0 || (params == 1 && gate)) {
        let why = if params == 1 { "1: parameters=1, gate off" } else { "1: parameters unassigned" };
        return done(m, Some(Abort::Params), 0, c.cu, why.into());
    }
    // 2
    if endian > 1 {
        return done(m, Some(Abort::Endian), 0, c.cu, format!("2: endianness {tag}"));
    }
    // 3
    if n > 12 {
        return done(m, Some(Abort::Count), 0, c.cu, format!("3: more than 12 inputs {tag}"));
    }
    // 4
    let price = cost(n);
    if c.cu < price {
        return done(m, Some(Abort::Budget), 0, 0, format!("4: budget below price {tag}"));
    }
    let cu = c.cu - price;
    // 5
    if let Err(f) = m.store(result, 32) {
        return done(m, Some(Abort::Mem(f)), 0, cu, format!("5: result does not map {tag}"));
    }
    // 6
    if n == 0 {
        return done(m, None, 1, cu, format!("6: zero inputs {tag}"));
    }
    // 7
    let (k, off) = match m.load(vals, 16 * n) {
        Ok(x) => x,
        Err(f) => return done(m, Some(Abort::Mem(f)), 0, cu, format!("7: descriptors do not map {tag}")),
    };
    if !c.abi_v0() && vals % 8 != 0 {
        return done(m, Some(Abort::Mem(Fault::Unaligned)), 0, cu, format!("7: descriptors unaligned {tag}"));
    }
    let table = m.read(k, off, 16 * n as usize).to_vec();
    let mut inputs: Vec<Vec<u8>> = vec![];
    for i in 0..n as usize {
        let a = u64::from_le_bytes(table[16 * i..16 * i + 8].try_into().unwrap());
        let len = u64::from_le_bytes(table[16 * i + 8..16 * i + 16].try_into().unwrap());
        if len == 0 {
            inputs.push(vec![]);
            continue;
        }
        if len > i64::MAX as u64 {
            return done(m, Some(Abort::SliceLen), 0, cu, format!("7: input length over 2^63-1 {tag}"));
        }
        match m.load(a, len) {
            Ok((k, o)) => inputs.push(m.read(k, o, len as usize).to_vec()),
            Err(f) => return done(m, Some(Abort::Mem(f)), 0, cu, format!("7: input does not map {tag}")),
        }
    }
    // 8
    let refs: Vec<&[u8]> = inputs.iter().map(|x| x.as_slice()).collect();
    let Some(h) = r.hash(params, endian == 1, &refs) else {
        let why = if inputs.iter().any(|x| x.len() != 32) { "8: an input is not 32 bytes" } else { "8: an input is not below the modulus" };
        return done(m, None, 1, cu, format!("{why} {tag}"));
    };
    // 9
    let (k, o) = m.store(result, 32).expect("mapped in step 5");
    m.regions[k].bytes[o..o + 32].copy_from_slice(&h);
    done(m, None, 0, cu, format!("9: hash written {tag} n={n}"))
}

fn xh(b: &[u8]) -> u64 {
    if b.is_empty() { 0 } else { xxhash_rust::xxh64::xxh64(b, 0) }
}

/// The error code and kind each harness reports. `detail` is the harness change that tells
/// the two Poseidon errors apart (both official harnesses report -1 for either).
pub fn code(a: &Abort, detail: bool) -> (i64, i32) {
    match a {
        Abort::Params => (if detail { -101 } else { -1 }, 2),
        Abort::Endian => (if detail { -102 } else { -1 }, 2),
        Abort::Count | Abort::SliceLen => (15, 2),
        Abort::Budget => (BUDGET_CODE, 3),
        Abort::Mem(Fault::Unaligned) => (8, 2),
        Abort::Mem(Fault::Access(_, false)) => (12, 1),
        Abort::Mem(Fault::Access(_, true)) => (13, 1),
    }
}
/// InstructionError::ComputationalBudgetExceeded, as the harnesses number it (checked at start-up)
pub const BUDGET_CODE: i64 = 38;

pub fn effects(p: &Pred, c: &Case, detail: bool) -> SyscallEffects {
    let mut e = SyscallEffects::default();
    match &p.abort {
        Some(a) => {
            let (err, kind) = code(a, detail);
            e.error = err;
            e.error_kind = kind;
            e.r0 = 0;
        }
        None => e.r0 = p.r0,
    }
    e.cu_avail = p.cu;
    for r in &p.mem.regions {
        if r.start == case::MM_STACK {
            e.stack_hash = xh(&r.bytes);
        } else if r.start == case::MM_HEAP {
            e.heap_hash = xh(&r.bytes);
        } else if !r.input {
            e.rodata_hash = xh(&r.bytes);
        }
    }
    let vas = c.has(case::VAS);
    // Agave's harness drops the input regions after an abort only when the address space
    // adjustments are on; Firedancer always drops them (and always has them on). The detail
    // change to both harnesses keeps them, so memory is compared after an abort too.
    if p.abort.is_none() || !vas || detail {
        for r in p.mem.regions.iter().filter(|r| r.input) {
            e.input_data_regions.push(InputDataRegion { offset: r.start - MM_INPUT, content_hash: xh(&r.bytes), is_writable: r.writable });
        }
    }
    e
}

/// Where an address falls, for the statistics only.
pub fn place(c: &Case, l: &mem::Layout, a: u64) -> String {
    let ro = if c.sbpf >= 3 { case::MM_RODATA_V3 } else { case::MM_PROGRAM };
    if a >= ro && a < ro + c.rodata.len() as u64 {
        return "rodata".into();
    }
    if a >= case::MM_STACK && a < case::MM_STACK + case::STACK_SIZE {
        return "stack".into();
    }
    if a >= case::MM_HEAP && a < case::MM_HEAP + c.heap_max {
        return "heap".into();
    }
    if a >= MM_INPUT && a < MM_INPUT + l.total {
        let o = a - MM_INPUT;
        for (i, d) in l.data_off.iter().enumerate() {
            if !c.metas.iter().any(|m| m.0 == i) {
                continue;
            }
            let len = c.accts[i].data.len() as u64;
            let w = if l.can_change[i] { "writable" } else { "read-only" };
            if o >= *d && o < d + len {
                return format!("input: {w} account data");
            }
            if !c.abi_v0() && o >= d + len && o < d + len + mem::MAX_PERMITTED_DATA_INCREASE {
                return format!("input: after the data of a {w} account");
            }
        }
        if o >= l.instr_data_off && o < l.instr_data_off + c.instr_data.len() as u64 {
            return "input: instruction data".into();
        }
        return "input: other serialized bytes".into();
    }
    "nothing mapped".into()
}

pub fn tags(c: &Case, p: &Pred) -> Vec<String> {
    let l = mem::layout(c);
    let m0 = Mem::new(c, &l);
    let mut t = vec![];
    let (vals, n, result) = (c.vals_addr(), c.vals_len(), c.result_addr());
    let reached7 = p.why.starts_with('7') || p.why.starts_with('8') || p.why.starts_with('9');
    if p.why.starts_with('5') || reached7 || p.why.starts_with('6') {
        t.push(format!("result in {}", place(c, &l, result)));
    }
    if p.mem.resize_delta > 0 {
        t.push("an account grew on the write check of the result".into());
    }
    if reached7 && n <= 12 {
        t.push(format!("descriptors in {}", place(c, &l, vals)));
        if vals % 8 != 0 {
            t.push(format!("descriptors not 8-aligned, loader {}", if c.abi_v0() { "v1 (exempt)" } else { "v2+ (checked)" }));
        }
        if let Ok((k, o)) = m0.load(vals, 16 * n) {
            let tb = m0.read(k, o, 16 * n as usize).to_vec();
            let mut seen = vec![];
            for i in 0..n as usize {
                let a = u64::from_le_bytes(tb[16 * i..16 * i + 8].try_into().unwrap());
                let len = u64::from_le_bytes(tb[16 * i + 8..16 * i + 16].try_into().unwrap());
                t.push(format!("an input in {}", place(c, &l, a)));
                if len == 32 && c.endian() <= 1 {
                    if let Ok((k, o)) = m0.load(a, 32) {
                        t.push(format!("an input value: {}", classify(m0.read(k, o, 32), c.endian() == 1)));
                    }
                }
                if len != 32 {
                    t.push(format!("an input of length {}", match len { 0 => "0".into(), 1..=64 => format!("{len}"), l if l > i64::MAX as u64 => "over 2^63-1".into(), _ => "65 to 2^63-1".into() }));
                }
                if seen.contains(&(a, len)) {
                    t.push("the same input twice".into());
                }
                seen.push((a, len));
                let (re, ie) = (result.wrapping_add(32), a.wrapping_add(len));
                if len > 0 && result < ie && a < re {
                    t.push("result overlaps an input".into());
                }
                if vals < re && result < vals.wrapping_add(16 * n) {
                    t.push("result overlaps the descriptors".into());
                }
                if a < vals.wrapping_add(16 * n) && vals < ie && len > 0 {
                    t.push("an input overlaps the descriptors".into());
                }
            }
        }
    }
    if let Some(Abort::Mem(Fault::Access(a, s))) = p.abort {
        if m0.load(a, 1).is_ok() {
            t.push("fault: the range starts in a mapped region (crosses its end, or is read-only)".into());
        }
        t.push(format!("fault: {} at {}", if s { "stack access violation" } else { "access violation" }, place(c, &l, a)));
    }
    if c.has(case::DAP) {
        t.push("feature direct_account_pointers_in_program_input on".into());
    }
    if !c.has(case::VAS) {
        t.push("feature virtual_address_space_adjustments off".into());
    } else if !c.has(case::DDM) {
        t.push("feature account_data_direct_mapping off".into());
    }
    t.sort();
    t.dedup();
    t
}

fn classify(b: &[u8], le: bool) -> &'static str {
    use crate::field::{add_raw, from_hex, lt, sub};
    let x = crate::refhash::decode(b, le);
    let r = from_hex(crate::refhash::BLS_R);
    let p = from_hex(crate::refhash::BN_P);
    let one = [1u64, 0, 0, 0];
    if x == [0; 4] { "0" }
    else if x == one { "1" }
    else if x == sub(&r, &one) { "r - 1" }
    else if x == r { "r" }
    else if x == add_raw(&r, &one).0 { "r + 1" }
    else if x == sub(&p, &one) { "BN254 prime - 1" }
    else if x == p { "BN254 prime" }
    else if x == add_raw(&p, &one).0 { "BN254 prime + 1" }
    else if x == [u64::MAX; 4] { "all ones" }
    else if x == [0, 0, 0, 1 << 63] { "2^255" }
    else if !lt(&x, &[0, 0, 0, 1 << 63]) { "2^255 or more" }
    else if !lt(&x, &r) { "between r and 2^255" }
    else if !lt(&x, &p) { "between the BN254 prime and r" }
    else { "below the BN254 prime" }
}
