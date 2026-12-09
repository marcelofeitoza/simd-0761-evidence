//! Conformance probes at the syscall boundary.
//!
//! `SyscallPoseidon::rust` of the PATCHED solana-syscalls crate (vendor/solana-syscalls) is called
//! directly, the way that crate's own unit tests call a syscall: a mock invoke context, a memory
//! map built by hand, and an exact number of compute units left. No program and no VM run here,
//! so four things can be read that a program cannot report: the result of a call that aborts, the
//! units left after it, the memory after it, and a call whose charge uses up the budget exactly.
//!
//! Every probe runs six times: parameters = 0 and parameters = 1 with the gate on, the same two
//! with the gate off, parameters = 2 and parameters = 255.
use solana_account::AccountSharedData;
use solana_program_runtime::with_mock_invoke_context_with_feature_set;
use solana_pubkey::Pubkey;
use solana_sbpf::{
    memory_region::{MemoryMapping, MemoryRegion},
    program::{BuiltinFunctionDefinition, SBPFVersion},
    vm::{Config, ContextObject},
};
use solana_svm_feature_set::SVMFeatureSet;
use solana_syscalls::SyscallPoseidon;

const DESC_VA: u64 = 0x1_0000_0000; // descriptor table, read-only
const OUT_VA: u64 = 0x2_0000_0000; // 32 writable bytes
const IN_VA: u64 = 0x3_0000_0000; // input area, writable (so that an output may overlap it)
const RO_VA: u64 = 0x4_0000_0000; // 32 read-only bytes
const UNMAPPED: u64 = 0x7_0000_0000;
const INPUT_LEN: usize = 448;
const TABLE_WORDS: usize = 2 * 13 + 2;
const OUT_FILL: u8 = 0xEE;
const RO_FILL: u8 = 0x5A;
const FULL: u64 = 1_400_000;

const R_BLS_HEX: &str = "73eda753299d7d483339d80809a1d80553bda402fffe5bfeffffffff00000001";
const R_BN_HEX: &str = "30644e72e131a029b85045b68181585d2833e84879b9709143e1f593f0000001";

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
fn hexb(s: &str) -> Vec<u8> {
    (0..32).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}
fn small(v: u8) -> Vec<u8> {
    let mut b = vec![0u8; 32];
    b[31] = v;
    b
}

#[derive(Clone, Copy, PartialEq)]
enum Left {
    Full,
    /// exactly the charge for the call's input count
    Charge,
    ChargeMinusOne,
    Zero,
}

#[derive(Clone)]
struct Call {
    endian: u64,
    vals_len: u64,
    vals_addr: u64,
    out_addr: u64,
    /// (address, length) descriptors written to the table
    desc: Vec<(u64, u64)>,
    area: Vec<u8>,
    left: Left,
}

fn call(inputs: &[Vec<u8>]) -> Call {
    let (mut desc, mut area) = (vec![], vec![]);
    for i in inputs {
        desc.push((IN_VA + area.len() as u64, i.len() as u64));
        area.extend(i);
    }
    Call { endian: 0, vals_len: inputs.len() as u64, vals_addr: DESC_VA, out_addr: OUT_VA, desc, area, left: Left::Full }
}

/// The same 28 probes as harness/tests/conformance.rs (same numbers, same meaning), then four that
/// only make sense with an exact number of units left.
fn probes(modulus: &[u8]) -> Vec<(&'static str, Call)> {
    let (one, two) = (small(1), small(2));
    let valid2 = || call(&[one.clone(), two.clone()]);
    let mut m1 = modulus.to_vec();
    m1[31] -= 1;
    vec![
        ("01 valid: two inputs (1, 2)", valid2()),
        ("02 zero inputs", call(&[])),
        ("03 zero inputs, input address not mapped", Call { vals_addr: UNMAPPED, ..call(&[]) }),
        ("04 one input, input address not mapped", Call { vals_addr: UNMAPPED, vals_len: 1, ..call(&[]) }),
        ("05 one input, its descriptor points at an unmapped address", Call { desc: vec![(UNMAPPED, 32)], vals_len: 1, ..call(&[]) }),
        ("06 output address not writable (read-only region)", Call { out_addr: RO_VA, ..valid2() }),
        ("07 output address not mapped", Call { out_addr: UNMAPPED, ..valid2() }),
        ("08 descriptor pointer misaligned by one byte, two inputs", Call { vals_addr: DESC_VA + 1, ..valid2() }),
        ("09 descriptor pointer misaligned by one byte, zero inputs", Call { vals_addr: DESC_VA + 1, ..call(&[]) }),
        ("10 one input of 31 bytes", call(&[vec![0u8; 31]])),
        ("11 one input of 33 bytes", call(&[vec![0u8; 33]])),
        ("12 one input = the modulus itself (not canonical)", call(&[modulus.to_vec()])),
        ("13 one input = the modulus minus one (valid neighbour)", call(&[m1])),
        ("14 output = address of input 0 (full overlap)", Call { out_addr: IN_VA, ..valid2() }),
        ("15 output = input area + 16 (overlaps inputs 0 and 1)", Call { out_addr: IN_VA + 16, ..valid2() }),
        ("16 TWO ERRORS endianness = 2 and 13 inputs", Call { endian: 2, ..call(&vec![one.clone(); 13]) }),
        ("17 TWO ERRORS endianness = 2 and output not writable", Call { endian: 2, out_addr: RO_VA, ..valid2() }),
        ("18 TWO ERRORS 13 inputs and output not writable", Call { out_addr: RO_VA, ..call(&vec![one.clone(); 13]) }),
        ("19 TWO ERRORS output not writable and input address not mapped", Call { out_addr: RO_VA, vals_addr: UNMAPPED, vals_len: 2, ..call(&[]) }),
        ("20 TWO ERRORS zero inputs and output not writable", Call { out_addr: RO_VA, ..call(&[]) }),
        ("21 TWO ERRORS input 0 not mapped and input 1 = the modulus", Call { desc: vec![(UNMAPPED, 32), (IN_VA, 32)], vals_len: 2, area: modulus.to_vec(), ..call(&[]) }),
        ("22 TWO ERRORS input 0 = the modulus and input 1 not mapped", Call { desc: vec![(IN_VA, 32), (UNMAPPED, 32)], vals_len: 2, area: modulus.to_vec(), ..call(&[]) }),
        ("23 TWO ERRORS input 0 of 31 bytes and input 1 = the modulus", call(&[vec![0u8; 31], modulus.to_vec()])),
        ("24 TWO ERRORS input 0 = the modulus and input 1 of 33 bytes", call(&[modulus.to_vec(), vec![0u8; 33]])),
        ("25 BUDGET exactly the charge, two valid inputs", Call { left: Left::Charge, ..valid2() }),
        ("26 BUDGET one unit below the charge, two valid inputs", Call { left: Left::ChargeMinusOne, ..valid2() }),
        ("27 TWO ERRORS budget one unit below the charge and output not writable", Call { left: Left::ChargeMinusOne, out_addr: RO_VA, ..valid2() }),
        ("28 BUDGET exactly the charge and output not writable", Call { left: Left::Charge, out_addr: RO_VA, ..valid2() }),
        // only at this level
        ("29 BUDGET zero units left, two valid inputs", Call { left: Left::Zero, ..valid2() }),
        ("30 TWO ERRORS zero units left and 13 inputs", Call { left: Left::Zero, ..call(&vec![one.clone(); 13]) }),
        ("31 TWO ERRORS zero units left and endianness = 2", Call { left: Left::Zero, endian: 2, ..valid2() }),
        ("32 BUDGET exactly the charge for zero inputs, zero inputs", Call { left: Left::Charge, ..call(&[]) }),
    ]
}

#[derive(Clone, Debug, PartialEq)]
struct Obs {
    result: String,
    r0: Option<u64>,
    left_before: u64,
    left_after: u64,
    memory: String,
    memory_changed: bool,
    hash: Option<Vec<u8>>,
    logs: String,
}

impl Obs {
    fn show(&self) -> String {
        format!("{} | units left {} before, {} after (taken: {}) | memory: {} | log: {}", self.result, self.left_before, self.left_after, self.left_before - self.left_after, self.memory, if self.logs.is_empty() { "(nothing)" } else { &self.logs })
    }
    fn without_hash(&self) -> Obs {
        Obs { hash: None, ..self.clone() }
    }
}

fn run(features: &SVMFeatureSet, param: u64, c: &Call, charge: u64) -> Obs {
    let loader = solana_sdk_ids::bpf_loader_upgradeable::id();
    let program = Pubkey::new_from_array([9u8; 32]);
    #[allow(deprecated)]
    let transaction_accounts = vec![(loader, AccountSharedData::new(0, 0, &solana_sdk_ids::native_loader::id())), (program, AccountSharedData::new(0, 0, &loader))];
    with_mock_invoke_context_with_feature_set!(invoke_context, transaction_context, features, transaction_accounts);
    invoke_context.transaction_context.configure_top_level_instruction_for_tests(1, vec![], vec![]).unwrap();
    invoke_context.push().unwrap();
    // an upgradeable-loader program: pointers given to a syscall must be aligned
    assert!(invoke_context.get_check_aligned());

    let mut table = vec![0u64; TABLE_WORDS];
    for (i, (addr, len)) in c.desc.iter().enumerate() {
        table[2 * i] = *addr;
        table[2 * i + 1] = *len;
    }
    let mut out = [OUT_FILL; 32];
    let mut area = c.area.clone();
    area.resize(INPUT_LEN, 0);
    let initial = area.clone();
    let ro = [RO_FILL; 32];
    let config = Config::default();
    let mapping = unsafe {
        MemoryMapping::new(
            vec![
                MemoryRegion::new(core::ptr::slice_from_raw_parts(table.as_ptr().cast::<u8>(), TABLE_WORDS * 8), DESC_VA),
                MemoryRegion::new(core::ptr::slice_from_raw_parts_mut(out.as_mut_ptr(), 32), OUT_VA),
                MemoryRegion::new(core::ptr::slice_from_raw_parts_mut(area.as_mut_ptr(), INPUT_LEN), IN_VA),
                MemoryRegion::new(core::ptr::slice_from_raw_parts(ro.as_ptr(), 32), RO_VA),
            ],
            &config,
            SBPFVersion::V3,
        )
        .unwrap()
    };
    invoke_context.memory_contexts.mock_set_mapping_abi_v1(mapping);
    let left_before = match c.left {
        Left::Full => FULL,
        Left::Charge => charge,
        Left::ChargeMinusOne => charge - 1,
        Left::Zero => 0,
    };
    invoke_context.mock_set_remaining(left_before);

    let result = SyscallPoseidon::rust(&mut invoke_context, param, c.endian, c.vals_addr, c.vals_len, c.out_addr);

    let left_after = invoke_context.get_remaining();
    let logs = invoke_context.get_log_collector().map(|l| l.borrow().get_recorded_content().join(" ~ ")).unwrap_or_default();
    // the syscall wrote through the raw pointers of the memory map
    let out_after: [u8; 32] = unsafe { core::ptr::read_volatile(&out) };
    let area_after: Vec<u8> = (0..INPUT_LEN).map(|i| unsafe { core::ptr::read_volatile(area.as_ptr().add(i)) }).collect();
    let ro_after: [u8; 32] = unsafe { core::ptr::read_volatile(&ro) };
    let table_after: Vec<u64> = (0..TABLE_WORDS).map(|i| unsafe { core::ptr::read_volatile(table.as_ptr().add(i)) }).collect();
    let mut expect_table = vec![0u64; TABLE_WORDS];
    for (i, (addr, len)) in c.desc.iter().enumerate() {
        expect_table[2 * i] = *addr;
        expect_table[2 * i + 1] = *len;
    }
    assert_eq!(table_after, expect_table, "the descriptor table must never change");
    assert!(ro_after.iter().all(|b| *b == RO_FILL), "the read-only region must never change");

    let mut hash = None;
    let out_changed = out_after.iter().any(|b| *b != OUT_FILL);
    if out_changed {
        hash = Some(out_after.to_vec());
    }
    let changed: Vec<usize> = (0..INPUT_LEN).filter(|i| area_after[*i] != initial[*i]).collect();
    let in_s = match (changed.first(), changed.last()) {
        (Some(a), Some(b)) => {
            let o = (c.out_addr - IN_VA) as usize;
            hash = Some(area_after[o..o + 32].to_vec());
            format!("input area changed in bytes {a}..={b}")
        }
        _ => "input area unchanged".to_string(),
    };
    let memory = format!("{}, {in_s}, read-only region unchanged", if out_changed { "OUT area written" } else { "OUT area unchanged" });
    let (result_s, r0) = match &result {
        Ok(v) => (format!("returned r0 = {v}"), Some(*v)),
        Err(e) => (format!("ABORT `{e}`"), None),
    };
    Obs { result: result_s, r0, left_before, left_after, memory, memory_changed: out_changed || !changed.is_empty(), hash, logs }
}

fn host_hash(param: u64, c: &Call) -> Option<Vec<u8>> {
    use solana_poseidon::{hashv, Endianness, Parameters};
    let p = match param {
        0 => Parameters::Bn254X5,
        1 => Parameters::Bls12381X5,
        _ => return None,
    };
    let mut ins: Vec<&[u8]> = vec![];
    for (addr, len) in c.desc.iter().take(c.vals_len as usize) {
        if *addr < IN_VA || *addr + *len > IN_VA + c.area.len() as u64 {
            return None;
        }
        ins.push(&c.area[(*addr - IN_VA) as usize..(*addr - IN_VA + *len) as usize]);
    }
    hashv(p, Endianness::BigEndian, &ins).ok().map(|h| h.to_bytes().to_vec())
}

struct Row {
    name: &'static str,
    p0: Obs,
    rejected: Obs,
}

#[test]
fn syscall_boundary_probes() {
    let on = SVMFeatureSet::all_enabled();
    let mut off = SVMFeatureSet::all_enabled();
    off.enable_poseidon_bls12_381 = false;
    assert!(on.enable_poseidon_bls12_381);
    // the price list of the runtime the syscall reads its charge from
    let cost = solana_program_runtime::execution_budget::SVMTransactionExecutionCost::default();
    let (a, k) = (cost.poseidon_cost_coefficient_a, cost.poseidon_cost_coefficient_c);
    let charge = |n: u64| a * n * n + k;
    println!("BOUNDARY-NOTE SyscallPoseidon::rust of the patched vendor/solana-syscalls is called directly (no program, no VM). Memory map: descriptor table at {DESC_VA:#x} (read-only), 32 output bytes at {OUT_VA:#x} (writable), input area at {IN_VA:#x} (writable), 32 bytes at {RO_VA:#x} (read-only); {UNMAPPED:#x} is in no region. Pointer alignment is checked, as for a program of the upgradeable loader. The charge for n inputs is {a} * n * n + {k}. Units left are set to {FULL} unless the probe is about the budget.");
    let (bn, bls) = (hexb(R_BN_HEX), hexb(R_BLS_HEX));
    let (list_bn, list_bls) = (probes(&bn), probes(&bls));
    let mut rows = vec![];
    let (mut hashes, mut aborts, mut ones) = (0, 0, 0);
    for ((name, c_bn), (_, c_bls)) in list_bn.iter().zip(list_bls.iter()) {
        let ch = charge(c_bn.vals_len.min(12));
        let p0 = run(&on, 0, c_bn, ch);
        let p1 = run(&on, 1, c_bls, ch);
        // BN254 does not depend on the gate
        assert_eq!(run(&off, 0, c_bn, ch), p0, "{name}: parameters = 0 changes with the gate");
        let p1_off = run(&off, 1, c_bls, ch);
        let p2 = run(&on, 2, c_bls, ch);
        let p255 = run(&on, 255, c_bls, ch);
        assert_eq!(p0.without_hash(), p1.without_hash(), "{name}: parameters = 0 and parameters = 1 differ in more than the hash bytes");
        assert_eq!(p0.hash.is_some(), p1.hash.is_some());
        if let (Some(h0), Some(h1)) = (&p0.hash, &p1.hash) {
            assert_ne!(h0, h1);
            assert_eq!(Some(h0.clone()), host_hash(0, c_bn), "{name}: parameters = 0 hash != host function");
            assert_eq!(Some(h1.clone()), host_hash(1, c_bls), "{name}: parameters = 1 hash != host function");
            assert_eq!(p0.r0, Some(0));
            hashes += 1;
        }
        // memory changes only when the call returns 0
        assert_eq!(p0.memory_changed, p0.r0 == Some(0), "{name}: memory may change only on success, and must change then");
        if p0.r0.is_none() {
            aborts += 1;
        }
        if p0.r0 == Some(1) {
            ones += 1;
        }
        assert_eq!(p1_off, p2, "{name}: parameters = 1 with the gate off differs from parameters = 2");
        assert_eq!(p2, p255, "{name}: parameters = 2 differs from parameters = 255");
        assert!(p2.result.contains("Invalid parameters.") && p2.left_after == p2.left_before && !p2.memory_changed, "{name}: {}", p2.show());
        let h = match (&p0.hash, &p1.hash) {
            (Some(h0), Some(h1)) => format!(" | hash bytes: parameters=0 {} parameters=1 {} (each equal to the host function)", hex(h0), hex(h1)),
            _ => String::new(),
        };
        println!("BOUNDARY | {name} | parameters 0 and 1, gate on (two calls, equal apart from hash bytes): {}{h} | parameters 1 with gate off, 2 and 255 (three calls, equal): {}", p0.show(), p2.show());
        rows.push(Row { name, p0, rejected: p2 });
    }
    let n = rows.len();
    println!(
        "BOUNDARY-SUMMARY {n} probes x 6 calls = {} calls. parameters = 0: the same with the gate off and on, hash bytes included, in {n} of {n} probes. parameters = 0 and parameters = 1 with the gate on: equal in result, units left before and after, memory effect and log text in {n} of {n} probes; they differ only in the 32 hash bytes of the {hashes} probes that return 0. Of the {n} probes, {hashes} return 0 and write 32 bytes, {ones} return 1 and write nothing, {aborts} abort and write nothing. parameters = 1 with the gate off, parameters = 2 and parameters = 255: equal to each other in {n} of {n} probes; each aborts with `Invalid parameters.`, takes no unit and writes nothing.",
        n * 6
    );
    let row = |num: &str| rows.iter().find(|r| r.name.starts_with(num)).unwrap_or_else(|| panic!("no probe {num}"));
    let taken = |num: &str| row(num).p0.left_before - row(num).p0.left_after;

    // order of the checks, as in the program-level run
    assert!(row("16").p0.result.contains("Invalid endianness.") && row("17").p0.result.contains("Invalid endianness.") && row("31").p0.result.contains("Invalid endianness."));
    assert!(row("18").p0.result.contains("InvalidLength") && row("30").p0.result.contains("InvalidLength"));
    assert_eq!((taken("16"), taken("17"), taken("18"), taken("30"), taken("31")), (0, 0, 0, 0, 0));
    assert!(row("27").p0.result.contains("Computational budget exceeded") && row("29").p0.result.contains("Computational budget exceeded"));
    for num in ["04", "05", "06", "07", "08", "19", "20", "21", "22", "28"] {
        assert!(row(num).p0.r0.is_none(), "{num} must abort");
        assert_eq!(taken(num), charge(list_bn.iter().find(|p| p.0.starts_with(num)).unwrap().1.vals_len), "{num}: an abort on an address is a charged failure");
    }
    assert!(row("19").p0.result.contains(&format!("{RO_VA:#x}")) && row("20").p0.result.contains(&format!("{RO_VA:#x}")), "the output address is the one reported");
    for num in ["02", "03", "09", "10", "11", "12", "23", "24"] {
        assert_eq!(row(num).p0.r0, Some(1), "{num}");
    }
    assert!(row("08").p0.result.contains("Unaligned pointer"));
    println!("BOUNDARY-ORDER the order of the checks is the one the program-level probes show (PROBE-ORDER): parameters, endianness, more than 12 inputs (these three take no unit: probes 16, 17, 18, 30, 31 leave the units untouched, also when zero units are left), the charge, the output address, the descriptor array and the input slices (an abort after the charge was taken: probes 04, 05, 06, 07, 08, 19, 20, 21, 22, 28), then the length and canonical checks (return 1: probes 02, 03, 09, 10, 11, 12, 23, 24).");
    println!("BOUNDARY-ORDER memory: over all {n} probes and both accepted parameter values, the output bytes change only when the call returns 0. A call that returns 1 or aborts leaves the output area, the input area and the read-only region byte for byte as they were (asserted for every call).");

    // the budget
    let (at, below, zero, at0) = (row("25"), row("26"), row("29"), row("32"));
    assert_eq!((at.p0.r0, at.p0.left_before, at.p0.left_after), (Some(0), charge(2), 0));
    assert!(at.p0.memory.starts_with("OUT area written"));
    assert_eq!((below.p0.r0, below.p0.left_before, below.p0.left_after), (None, charge(2) - 1, 0));
    assert!(below.p0.result.contains("Computational budget exceeded") && !below.p0.memory_changed);
    assert_eq!((zero.p0.left_before, zero.p0.left_after), (0, 0));
    assert_eq!((at0.p0.r0, at0.p0.left_before, at0.p0.left_after), (Some(1), charge(0), 0));
    println!(
        "BOUNDARY-BUDGET exactly the charge (probe 25): {} units left before, the call returns r0 = 0, writes the 32 hash bytes, and leaves {} units. One unit below (probe 26): {} units left before, the call aborts with `Computational budget exceeded`, writes nothing, and leaves {} units: the units that were left are taken although the charge did not fit (the meter is reduced to zero, it does not keep its value). Zero units left (probe 29): the same abort, {} left. With zero inputs and exactly the charge for zero inputs (probe 32, {} units): the call returns r0 = 1 and leaves {}.",
        at.p0.left_before, at.p0.left_after, below.p0.left_before, below.p0.left_after, zero.p0.left_after, at0.p0.left_before, at0.p0.left_after
    );
    println!(
        "BOUNDARY-BUDGET a parameter value that is not accepted (1 with the gate off, 2, 255) takes no unit at any budget: probe 26 with parameters = 2 leaves {} of {}; probe 29 leaves {} of {}.",
        below.rejected.left_after, below.rejected.left_before, zero.rejected.left_after, zero.rejected.left_before
    );
}
