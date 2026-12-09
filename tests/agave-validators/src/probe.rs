//! Instruction data of the probe program (program/src/lib.rs) and what its calls must give.
use crate::refhash::{fr_bytes, hex, unhex, Reference};
use ark_bls12_381::Fr;
use ark_ff::PrimeField;

pub const R: &str = "73eda753299d7d483339d80809a1d80553bda402fffe5bfeffffffff00000001";
pub const R_MINUS_1: &str = "73eda753299d7d483339d80809a1d80553bda402fffe5bfeffffffff00000000";
pub const BN254_R: &str = "30644e72e131a029b85045b68181585d2833e84879b9709143e1f593f0000001";

pub fn cost(n: u64) -> u64 {
    61 * n * n + 542
}

#[derive(Clone)]
pub struct Call {
    pub parameters: u64,
    pub endianness: u64,
    pub val_len: u64,
    pub result_mode: u8,
    pub vals_mode: u8,
    /// (input mode, length in the descriptor, the input's memory)
    pub inputs: Vec<(u8, u64, Vec<u8>)>,
}
impl Call {
    pub fn new(parameters: u64, endianness: u64, inputs: &[Vec<u8>]) -> Self {
        Call { parameters, endianness, val_len: inputs.len() as u64, result_mode: 0, vals_mode: 0, inputs: inputs.iter().map(|v| (0, 32, v.clone())).collect() }
    }
    pub fn data(&self) -> Vec<u8> {
        let mut d = vec![0u8];
        for v in [self.parameters, self.endianness, self.val_len] {
            d.extend_from_slice(&v.to_le_bytes());
        }
        d.extend_from_slice(&[self.result_mode, self.vals_mode, self.inputs.len() as u8]);
        for (mode, len, _) in &self.inputs {
            d.push(*mode);
            d.extend_from_slice(&len.to_le_bytes());
        }
        for (_, _, m) in &self.inputs {
            let mut m = m.clone();
            m.resize(33, 0);
            d.extend_from_slice(&m);
        }
        d
    }
    /// The hash these inputs have, for a call that is valid with `parameters = 1`.
    pub fn reference(&self, r: &Reference) -> [u8; 32] {
        let little = self.endianness == 1;
        let f: Vec<Fr> = self
            .inputs
            .iter()
            .map(|(_, _, m)| if little { Fr::from_le_bytes_mod_order(&m[..32]) } else { Fr::from_be_bytes_mod_order(&m[..32]) })
            .collect();
        fr_bytes(&r.hash(&f), little)
    }
}

pub fn chain_data(parameters: u64, endianness: u64, first: u8, last: u8, count: u16, x: &[u8; 32], expected: &[u8; 32]) -> Vec<u8> {
    let mut d = vec![1u8];
    d.extend_from_slice(&parameters.to_le_bytes());
    d.extend_from_slice(&endianness.to_le_bytes());
    d.extend_from_slice(&[first, last]);
    d.extend_from_slice(&count.to_le_bytes());
    d.extend_from_slice(x);
    d.extend_from_slice(expected);
    d
}

/// Return data of a Call: (return value, units before - units after, output buffer)
pub fn returned(ret: &[u8]) -> Option<(u64, u64, String)> {
    let w = |o: usize| u64::from_le_bytes(ret[o..o + 8].try_into().unwrap());
    (ret.len() == 57 && ret[56] == 0xEE).then(|| (w(0), w(8) - w(16), hex(&ret[24..56])))
}

#[derive(Clone, Debug, PartialEq)]
pub enum Want {
    /// returns 0 and writes the reference hash
    Hash,
    /// returns 1 and writes nothing
    One,
    /// aborts, with this text in the log
    Abort(&'static str),
}

pub struct Case {
    pub name: &'static str,
    pub call: Call,
    pub want: Want,
    /// the units the syscall charges
    pub charge: u64,
    /// `parameters = 0` must end in exactly the same way (false when the modulus decides)
    pub same_as_bn254: bool,
}

/// Every way to abort or to return 1 in the proposal's "Order of Checks", its "Edge Cases", and
/// calls with two faults. All with `parameters = 1` unless the case is about that argument.
pub fn cases() -> Vec<Case> {
    let h = |s: &str| unhex(s);
    let int = |i: u64| {
        let mut v = vec![0u8; 24];
        v.extend_from_slice(&i.to_be_bytes());
        v
    };
    let le = |mut v: Vec<u8>| {
        v.reverse();
        v
    };
    let two = || Call::new(1, 0, &[int(1), int(2)]);
    let with = |f: &dyn Fn(&mut Call)| {
        let mut c = two();
        f(&mut c);
        c
    };
    let max = u64::MAX;
    let mut v: Vec<Case> = vec![];
    let mut add = |name, call: Call, want: Want, charge: u64, same: bool| v.push(Case { name, call, want, charge, same_as_bn254: same });
    let (par, end, len, acc, ali) = ("Invalid parameters", "Invalid endianness", "InvalidLength", "Access violation", "Unaligned");
    // step 1
    for (name, p) in [("parameters 2", 2), ("parameters 3", 3), ("parameters 2^32", 1 << 32), ("parameters 2^32 + 1 (low half is 1)", (1 << 32) + 1), ("parameters 2^63 + 1", (1 << 63) + 1), ("parameters 2^64 - 1", max)] {
        add(name, with(&|c| c.parameters = p), Want::Abort(par), 0, false);
    }
    // step 2
    for (name, e) in [("endianness 2", 2), ("endianness 2^32", 1 << 32), ("endianness 2^32 + 1 (low half is 1)", (1 << 32) + 1), ("endianness 2^64 - 1", max)] {
        add(name, with(&|c| c.endianness = e), Want::Abort(end), 0, true);
    }
    // step 3
    let thirteen: Vec<Vec<u8>> = (1..=13).map(int).collect();
    add("13 inputs", Call::new(1, 0, &thirteen), Want::Abort(len), 0, true);
    for (name, l) in [("val_len 2^32", 1 << 32), ("val_len 2^32 + 2 (low half is 2)", (1 << 32) + 2), ("val_len 2^64 - 1", max)] {
        add(name, with(&|c| c.val_len = l), Want::Abort(len), 0, true);
    }
    // step 5
    add("output does not map", with(&|c| c.result_mode = 1), Want::Abort(acc), cost(2), true);
    add("output is read-only memory", with(&|c| c.result_mode = 2), Want::Abort(acc), cost(2), true);
    add("no inputs, output does not map", with(&|c| { c.val_len = 0; c.result_mode = 1 }), Want::Abort(acc), cost(0), true);
    // step 6
    add("no inputs", with(&|c| c.val_len = 0), Want::One, cost(0), true);
    add("no inputs, descriptors do not map", with(&|c| { c.val_len = 0; c.vals_mode = 1 }), Want::One, cost(0), true);
    // step 7
    add("descriptors do not map", with(&|c| c.vals_mode = 1), Want::Abort(acc), cost(2), true);
    add("descriptors misaligned", with(&|c| c.vals_mode = 2), Want::Abort(ali), cost(2), true);
    add("descriptors do not map and are misaligned", with(&|c| c.vals_mode = 3), Want::Abort(acc), cost(2), true);
    add("first input does not map", with(&|c| c.inputs[0].0 = 1), Want::Abort(acc), cost(2), true);
    add("second input does not map", with(&|c| c.inputs[1].0 = 1), Want::Abort(acc), cost(2), true);
    add("input of 2^63 bytes", with(&|c| c.inputs[0].1 = 1 << 63), Want::Abort(len), cost(2), true);
    add("input of 2^64 - 1 bytes", with(&|c| c.inputs[1].1 = max), Want::Abort(len), cost(2), true);
    add("input of 2^63 - 1 bytes (allowed length, does not map)", with(&|c| c.inputs[1].1 = (1 << 63) - 1), Want::Abort(acc), cost(2), true);
    // step 8
    add("input of 0 bytes", with(&|c| c.inputs[0].1 = 0), Want::One, cost(2), true);
    add("input of 0 bytes whose address does not map", with(&|c| { c.inputs[0].1 = 0; c.inputs[0].0 = 1 }), Want::One, cost(2), true);
    add("input of 31 bytes", with(&|c| c.inputs[0].1 = 31), Want::One, cost(2), true);
    add("input of 33 bytes", with(&|c| c.inputs[1].1 = 33), Want::One, cost(2), true);
    add("input r, big-endian", Call::new(1, 0, &[int(1), h(R)]), Want::One, cost(2), false);
    add("input r, little-endian", Call::new(1, 1, &[le(h(R)), le(int(2))]), Want::One, cost(2), false);
    add("input 2^256 - 1", Call::new(1, 0, &[vec![0xff; 32], int(2)]), Want::One, cost(2), true);
    add("12 inputs, the last is r", Call::new(1, 0, &(1..=11).map(int).chain([h(R)]).collect::<Vec<_>>()), Want::One, cost(12), false);
    // step 9
    add("inputs 0 and 0", Call::new(1, 0, &[int(0), int(0)]), Want::Hash, cost(2), false);
    add("input r - 1, big-endian", Call::new(1, 0, &[h(R_MINUS_1), h(R_MINUS_1)]), Want::Hash, cost(2), false);
    add("input r - 1, little-endian", Call::new(1, 1, &[le(h(R_MINUS_1)), le(h(R_MINUS_1))]), Want::Hash, cost(2), false);
    add("input equal to the BN254 modulus (valid here, invalid there)", Call::new(1, 0, &[h(BN254_R), int(2)]), Want::Hash, cost(2), false);
    add("output overlaps the first input", with(&|c| c.result_mode = 3), Want::Hash, cost(2), false);
    // two faults: the first step decides
    add("parameters 2 and endianness 2", with(&|c| { c.parameters = 2; c.endianness = 2 }), Want::Abort(par), 0, false);
    add("endianness 2 and 13 inputs", { let mut c = Call::new(1, 2, &thirteen); c.endianness = 2; c }, Want::Abort(end), 0, true);
    add("13 inputs and the output does not map", { let mut c = Call::new(1, 0, &thirteen); c.result_mode = 1; c }, Want::Abort(len), 0, true);
    add("output and descriptors do not map", with(&|c| { c.result_mode = 1; c.vals_mode = 1 }), Want::Abort(acc), cost(2), true);
    add("first input is r, second does not map", { let mut c = Call::new(1, 0, &[h(R), int(2)]); c.inputs[1].0 = 1; c }, Want::Abort(acc), cost(2), true);
    add("first input has 31 bytes, second does not map", with(&|c| { c.inputs[0].1 = 31; c.inputs[1].0 = 1 }), Want::Abort(acc), cost(2), true);
    v
}
