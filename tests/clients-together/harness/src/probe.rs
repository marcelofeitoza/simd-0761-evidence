//! Instruction data of the probe program (../program/src/lib.rs), the calls the traffic is made of, and what each must give.
use crate::refhash::{fr_bytes, hex, unhex, Reference};
use ark_bls12_381::Fr;
use ark_ff::PrimeField;

pub const R: &str = "73eda753299d7d483339d80809a1d80553bda402fffe5bfeffffffff00000001";
pub const R_MINUS_1: &str = "73eda753299d7d483339d80809a1d80553bda402fffe5bfeffffffff00000000";
pub const BN254_R: &str = "30644e72e131a029b85045b68181585d2833e84879b9709143e1f593f0000001";

pub fn cost(n: u64) -> u64 {
    61 * n * n + 542
}

#[derive(Clone, Debug)]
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
    pub fn data(&self, nonce: u64) -> Vec<u8> {
        let mut d = vec![0u8];
        for v in [nonce, self.parameters, self.endianness, self.val_len] {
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
    /// The 32 bytes each input points at, when the test knows them.
    fn effective(&self) -> Option<Vec<Vec<u8>>> {
        let first = self.inputs.first().map(|x| x.2.clone());
        self.inputs
            .iter()
            .map(|(mode, len, m)| {
                if *len != 32 {
                    return None;
                }
                match mode {
                    0 => Some(m[..32].to_vec()),
                    4 | 6 => Some(vec![0; 32]),
                    7 => Some(vec![0x55; 32]),
                    9 => first.as_ref().map(|f| f[..32].to_vec()),
                    _ => None,
                }
            })
            .collect()
    }
}

pub fn chain_data(nonce: u64, parameters: u64, endianness: u64, first: u8, last: u8, count: u16, x: &[u8; 32], expected: &[u8; 32]) -> Vec<u8> {
    let mut d = vec![1u8];
    for v in [nonce, parameters, endianness] {
        d.extend_from_slice(&v.to_le_bytes());
    }
    d.extend_from_slice(&[first, last]);
    d.extend_from_slice(&count.to_le_bytes());
    d.extend_from_slice(x);
    d.extend_from_slice(expected);
    d
}

/// Return data of a Call: (return value, 32 bytes at the output)
pub fn returned(ret: &[u8]) -> Option<(u64, String)> {
    (ret.len() == 41 && ret[40] == 0xEE).then(|| (u64::from_le_bytes(ret[..8].try_into().unwrap()), hex(&ret[8..40])))
}

/// What a call must give when its parameter set is in force.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// returns 0 and writes the hash of the inputs, or returns 1 if an input is not below the modulus
    Value,
    /// returns 1 and writes nothing, whatever the inputs
    One,
    /// aborts, with this text in the log ("" for any abort)
    Abort(&'static str),
    /// the test does not predict it: only the two clients are compared
    Any,
}

/// The outcome the test expects of one transaction.
#[derive(Clone, Debug, PartialEq)]
pub enum Want {
    /// returns 0 with this output (hex)
    Hash(String),
    /// returns 1; the output is checked only where it is the 0xAA buffer
    One { untouched: bool },
    Abort(&'static str),
    /// the transaction succeeds
    Ok,
    /// the transaction succeeds and consumes exactly these units
    OkUnits(u64),
    /// the transaction fails with this text in the log
    Fail(&'static str),
    /// the transaction fails with this error (its JSON contains `err`), this text in its log, and exactly `cu` units consumed
    Spent { err: &'static str, log: &'static str, cu: u64 },
    Any,
}

/// What `call` with this parameter set gives, by the proposal (parameters 1) or by BN254 (parameters 0).
pub fn evaluate(call: &Call, kind: &Kind, parameters: u64, reference: &Reference) -> Want {
    let untouched = matches!(call.result_mode, 0 | 1 | 2 | 5 | 6 | 8 | 9 | 10);
    match kind {
        Kind::Abort(t) => Want::Abort(t),
        Kind::One => Want::One { untouched },
        Kind::Any => Want::Any,
        Kind::Value => {
            let Some(inputs) = call.effective() else { return Want::Any };
            let little = call.endianness == 1;
            if parameters == 1 {
                let r = unhex(R);
                let below = |v: &Vec<u8>| {
                    let mut be = v.clone();
                    if little {
                        be.reverse();
                    }
                    be < r
                };
                if !inputs.iter().all(below) {
                    return Want::One { untouched };
                }
                let f: Vec<Fr> = inputs.iter().map(|m| if little { Fr::from_le_bytes_mod_order(m) } else { Fr::from_be_bytes_mod_order(m) }).collect();
                Want::Hash(hex(&fr_bytes(&reference.hash(&f), little)))
            } else {
                let refs: Vec<&[u8]> = inputs.iter().map(|v| v.as_slice()).collect();
                let e = if little { solana_poseidon::Endianness::LittleEndian } else { solana_poseidon::Endianness::BigEndian };
                match solana_poseidon::hashv(solana_poseidon::Parameters::Bn254X5, e, &refs) {
                    Ok(h) => Want::Hash(hex(&h.to_bytes())),
                    Err(_) => Want::One { untouched },
                }
            }
        }
    }
}

pub struct Case {
    pub name: String,
    pub call: Call,
    pub kind: Kind,
}

pub fn int(i: u64) -> Vec<u8> {
    let mut v = vec![0u8; 24];
    v.extend_from_slice(&i.to_be_bytes());
    v
}

/// Every way to abort or return 1 in the proposal's "Order of Checks", its "Edge Cases", calls with two faults (the list of
/// simd-poseidon-bls-validator), and calls whose output, descriptors or inputs lie in account data, at the end of the heap,
/// in read-only memory or at the top of the address space. All with `parameters = 1`; the traffic also sends them with 0 and 2.
pub fn cases() -> Vec<Case> {
    let h = |s: &str| unhex(s);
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
    let mut add = |name: &str, call: Call, kind: Kind| v.push(Case { name: name.to_string(), call, kind });
    let (par, end, len, acc, ali) = ("Invalid parameters", "Invalid endianness", "InvalidLength", "Access violation", "Unaligned");
    // step 1
    for (name, p) in [("parameters 2", 2), ("parameters 3", 3), ("parameters 2^32", 1 << 32), ("parameters 2^32 + 1 (low half is 1)", (1 << 32) + 1), ("parameters 2^63 + 1", (1 << 63) + 1), ("parameters 2^64 - 1", max)] {
        add(name, with(&|c| c.parameters = p), Kind::Abort(par));
    }
    // step 2
    for (name, e) in [("endianness 2", 2), ("endianness 2^32", 1 << 32), ("endianness 2^32 + 1 (low half is 1)", (1 << 32) + 1), ("endianness 2^64 - 1", max)] {
        add(name, with(&|c| c.endianness = e), Kind::Abort(end));
    }
    // step 3
    let thirteen: Vec<Vec<u8>> = (1..=13).map(int).collect();
    add("13 inputs", Call::new(1, 0, &thirteen), Kind::Abort(len));
    for (name, l) in [("val_len 2^32", 1 << 32), ("val_len 2^32 + 2 (low half is 2)", (1 << 32) + 2), ("val_len 2^64 - 1", max)] {
        add(name, with(&|c| c.val_len = l), Kind::Abort(len));
    }
    // step 5
    add("output does not map", with(&|c| c.result_mode = 1), Kind::Abort(acc));
    add("output is read-only memory", with(&|c| c.result_mode = 2), Kind::Abort(acc));
    add("no inputs, output does not map", with(&|c| {
        c.val_len = 0;
        c.result_mode = 1
    }), Kind::Abort(acc));
    // step 6
    add("no inputs", with(&|c| c.val_len = 0), Kind::One);
    add("no inputs, descriptors do not map", with(&|c| {
        c.val_len = 0;
        c.vals_mode = 1
    }), Kind::One);
    // step 7
    add("descriptors do not map", with(&|c| c.vals_mode = 1), Kind::Abort(acc));
    add("descriptors misaligned", with(&|c| c.vals_mode = 2), Kind::Abort(ali));
    add("descriptors do not map and are misaligned", with(&|c| c.vals_mode = 3), Kind::Abort(acc));
    add("first input does not map", with(&|c| c.inputs[0].0 = 1), Kind::Abort(acc));
    add("second input does not map", with(&|c| c.inputs[1].0 = 1), Kind::Abort(acc));
    add("input of 2^63 bytes", with(&|c| c.inputs[0].1 = 1 << 63), Kind::Abort(len));
    add("input of 2^64 - 1 bytes", with(&|c| c.inputs[1].1 = max), Kind::Abort(len));
    add("input of 2^63 - 1 bytes (allowed length, does not map)", with(&|c| c.inputs[1].1 = (1 << 63) - 1), Kind::Abort(acc));
    // step 8
    add("input of 0 bytes", with(&|c| c.inputs[0].1 = 0), Kind::One);
    add("input of 0 bytes whose address does not map", with(&|c| {
        c.inputs[0].1 = 0;
        c.inputs[0].0 = 1
    }), Kind::One);
    add("input of 31 bytes", with(&|c| c.inputs[0].1 = 31), Kind::One);
    add("input of 33 bytes", with(&|c| c.inputs[1].1 = 33), Kind::One);
    add("input r, big-endian", Call::new(1, 0, &[int(1), h(R)]), Kind::Value);
    add("input r, little-endian", Call::new(1, 1, &[le(h(R)), le(int(2))]), Kind::Value);
    add("input 2^256 - 1", Call::new(1, 0, &[vec![0xff; 32], int(2)]), Kind::Value);
    add("12 inputs, the last is r", Call::new(1, 0, &(1..=11).map(int).chain([h(R)]).collect::<Vec<_>>()), Kind::Value);
    // step 9
    add("inputs 0 and 0", Call::new(1, 0, &[int(0), int(0)]), Kind::Value);
    add("input r - 1, big-endian", Call::new(1, 0, &[h(R_MINUS_1), h(R_MINUS_1)]), Kind::Value);
    add("input r - 1, little-endian", Call::new(1, 1, &[le(h(R_MINUS_1)), le(h(R_MINUS_1))]), Kind::Value);
    add("input equal to the BN254 modulus (valid here, invalid there)", Call::new(1, 0, &[h(BN254_R), int(2)]), Kind::Value);
    add("output overlaps the first input", with(&|c| c.result_mode = 3), Kind::Value);
    // two faults: the first step decides
    add("parameters 2 and endianness 2", with(&|c| {
        c.parameters = 2;
        c.endianness = 2
    }), Kind::Abort(par));
    add("endianness 2 and 13 inputs", {
        let mut c = Call::new(1, 2, &thirteen);
        c.endianness = 2;
        c
    }, Kind::Abort(end));
    add("13 inputs and the output does not map", {
        let mut c = Call::new(1, 0, &thirteen);
        c.result_mode = 1;
        c
    }, Kind::Abort(len));
    add("output and descriptors do not map", with(&|c| {
        c.result_mode = 1;
        c.vals_mode = 1
    }), Kind::Abort(acc));
    add("first input is r, second does not map", {
        let mut c = Call::new(1, 0, &[h(R), int(2)]);
        c.inputs[1].0 = 1;
        c
    }, Kind::Abort(acc));
    add("first input has 31 bytes, second does not map", with(&|c| {
        c.inputs[0].1 = 31;
        c.inputs[1].0 = 1
    }), Kind::Abort(acc));
    // where the memory is (new in this test)
    add("output in writable account data", with(&|c| c.result_mode = 4), Kind::Value);
    add("output in read-only account data", with(&|c| c.result_mode = 5), Kind::Abort(""));
    add("output across the end of account data", with(&|c| c.result_mode = 6), Kind::Any);
    add("output in the last 32 bytes of the heap", with(&|c| c.result_mode = 7), Kind::Value);
    add("output one byte past that", with(&|c| c.result_mode = 8), Kind::Abort(acc));
    // Address 0 and the top of the address space cannot be written in any sBPF version (no region there, or, in v3, the
    // read-only data at 0), nor read at the top: a memory fault in step 5 (output) or 7 (descriptors, inputs). Until the runs
    // agave-ledger5 and live4 these four were Abort("") (any abort).
    add("output at 2^64 - 16", with(&|c| c.result_mode = 9), Kind::Abort(acc));
    add("output at address 0", with(&|c| c.result_mode = 10), Kind::Abort(acc));
    add("output in the instruction data", with(&|c| c.result_mode = 11), Kind::Any);
    add("descriptors at the end of the heap", with(&|c| c.vals_mode = 4), Kind::Value);
    add("descriptors 8 bytes past the end of the heap", with(&|c| c.vals_mode = 5), Kind::Abort(acc));
    add("descriptors at 2^64 - 8", with(&|c| c.vals_mode = 6), Kind::Abort(acc));
    add("descriptors are read-only account data (zeros: two empty inputs)", with(&|c| c.vals_mode = 7), Kind::One);
    add("input is writable account data", with(&|c| c.inputs[0].0 = 2), Kind::Any);
    add("input across the end of account data", with(&|c| c.inputs[1].0 = 3), Kind::Any);
    add("input is the last 32 bytes of the heap (zeros)", with(&|c| c.inputs[0].0 = 4), Kind::Value);
    add("input one byte past that", with(&|c| c.inputs[0].0 = 5), Kind::Abort(acc));
    add("input is read-only account data (zeros)", with(&|c| c.inputs[1].0 = 6), Kind::Value);
    add("input is read-only memory (0x55 bytes: below r, above the BN254 modulus)", with(&|c| c.inputs[0].0 = 7), Kind::Value);
    add("input at 2^64 - 16", with(&|c| c.inputs[0].0 = 8), Kind::Abort(acc));
    add("both descriptors point at the first input", with(&|c| c.inputs[1].0 = 9), Kind::Value);
    add("input is the program's code", with(&|c| c.inputs[0].0 = 10), Kind::Any);
    add("output overlaps an input in the heap", {
        let mut c = two();
        c.inputs[0].0 = 4;
        c.result_mode = 7;
        c
    }, Kind::Value);
    v
}
