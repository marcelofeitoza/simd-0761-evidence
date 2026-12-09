//! What the generator sends: instruction data of the probe program (../program, the probe of the
//! clients-together test) and the outcome each transaction must have.
//!
//!   [0] Call:  u64 nonce | u64 parameters | u64 endianness | u64 val_len | u8 result mode | u8 vals mode | u8 n |
//!              n x (u8 input mode, u64 length) | n x 33 bytes of input memory
//!              return data: u64 return value | 32 bytes at the output (0xAA before the call) | 0xEE
//!   [1] Chain: u64 nonce | u64 parameters | u64 endianness | u8 first | u8 last | u16 count | 32 x | 32 expected
//!              x = H(n copies of x), `count` times for every n from first to last; fails unless x ends as expected
//! The program folds the output and the return value into the writable record it is given, so every result reaches the
//! bank hash. A call that aborts changes only the fee payer, and that reaches the bank hash too.
use crate::refhash::{fr_bytes, hex, unhex, Reference};
use ark_bls12_381::Fr;
use ark_ff::PrimeField;
use light_poseidon::{Poseidon, PoseidonBytesHasher};

pub const R: &str = "73eda753299d7d483339d80809a1d80553bda402fffe5bfeffffffff00000001";
pub const R_MINUS_1: &str = "73eda753299d7d483339d80809a1d80553bda402fffe5bfeffffffff00000000";
pub const BN254_R: &str = "30644e72e131a029b85045b68181585d2833e84879b9709143e1f593f0000001";
pub const ERR_PARAMS: &str = "Invalid parameters";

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
    /// The BLS12-381 hash of these inputs, for a call that is valid with `parameters = 1`.
    pub fn bls(&self, r: &Reference) -> [u8; 32] {
        let little = self.endianness == 1;
        let f: Vec<Fr> = self.inputs.iter().map(|(_, _, m)| if little { Fr::from_le_bytes_mod_order(&m[..32]) } else { Fr::from_be_bytes_mod_order(&m[..32]) }).collect();
        fr_bytes(&r.hash(&f), little)
    }
    /// The BN254 hash, or None if an input is not a valid BN254 element.
    pub fn bn254(&self) -> Option<[u8; 32]> {
        let refs: Vec<&[u8]> = self.inputs.iter().map(|(_, _, m)| &m[..32]).collect();
        bn254(self.endianness == 1, &refs)
    }
}

pub fn bn254(little: bool, inputs: &[&[u8]]) -> Option<[u8; 32]> {
    let mut h = Poseidon::<ark_bn254_05::Fr>::new_circom(inputs.len()).ok()?;
    if little {
        h.hash_bytes_le(inputs).ok()
    } else {
        h.hash_bytes_be(inputs).ok()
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

/// x = H(n copies of x), `count` times for every n from first to last, in either field.
pub fn chain(bls: Option<&Reference>, little: bool, first: usize, last: usize, count: usize, start: [u8; 32]) -> [u8; 32] {
    let mut x = start;
    for n in first..=last {
        for _ in 0..count {
            x = match bls {
                Some(r) => {
                    let f = if little { Fr::from_le_bytes_mod_order(&x) } else { Fr::from_be_bytes_mod_order(&x) };
                    fr_bytes(&r.hash(&vec![f; n]), little)
                }
                None => bn254(little, &vec![&x[..]; n]).expect("a BN254 chain value is always valid"),
            };
        }
    }
    x
}

/// The outcome a transaction must have once it lands.
#[derive(Clone, Debug, PartialEq)]
pub enum Expect {
    /// succeeds (a chain: the program itself compares the result with the reference)
    Ok,
    /// succeeds, the call returns 0 and writes this hash
    Hash([u8; 32]),
    /// succeeds, the call returns 1 and writes nothing
    One,
    /// fails, and the reason in the log contains this text
    Abort(String),
    /// fails, and the reason in the log, with digits removed, is exactly this. The syscall running out gives
    /// ComputationalBudgetExceeded, "Computational budget exceeded"; a later instruction running out gives
    /// ProgramFailedToComplete, "exceeded CUs meter at BPF instruction"
    Budget(String),
}
impl Expect {
    pub fn token(&self) -> String {
        match self {
            Expect::Ok => "ok".into(),
            Expect::Hash(h) => format!("hash:{}", hex(h)),
            Expect::One => "one".into(),
            Expect::Abort(t) => format!("abort:{}", t.replace(' ', "_")),
            Expect::Budget(t) => format!("budget:{}", t.replace(' ', "_")),
        }
    }
    pub fn parse(s: &str) -> Expect {
        let (k, v) = s.split_once(':').unwrap_or((s, ""));
        match k {
            "ok" => Expect::Ok,
            "hash" => Expect::Hash(unhex(v).try_into().unwrap()),
            "one" => Expect::One,
            "abort" => Expect::Abort(v.replace('_', " ")),
            _ => Expect::Budget(v.replace('_', " ")),
        }
    }
}

/// The reason for a failure, without digits, so that two budget failures at different instructions read the same.
pub fn norm(why: &str) -> String {
    why.chars().filter(|c| !c.is_ascii_digit()).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

pub struct Case {
    pub name: &'static str,
    pub call: Call,
    pub want: Expect,
    /// `parameters = 0` ends in exactly the same way (false when the modulus decides)
    pub same_as_bn254: bool,
}

fn int(i: u64) -> Vec<u8> {
    let mut v = vec![0u8; 24];
    v.extend_from_slice(&i.to_be_bytes());
    v
}

/// Every way to abort or to return 1 in the proposal's "Order of Checks", its "Edge Cases", and calls with two faults,
/// all with `parameters = 1` unless the case is about that argument. The list of simd-poseidon-bls-validator/src/probe.rs,
/// without the charge column: this probe does not read the meter (Firedancer has no sol_remaining_compute_units).
pub fn cases(r: &Reference) -> Vec<Case> {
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
    let ab = |s: &str| Expect::Abort(s.into());
    let (par, end, len, acc, ali) = (ERR_PARAMS, "Invalid endianness", "InvalidLength", "Access violation", "Unaligned");
    let mut add = |name, call: Call, want: Expect, same: bool| v.push(Case { name, call, want, same_as_bn254: same });
    // step 1
    for (name, p) in [("parameters 2", 2), ("parameters 3", 3), ("parameters 2^32", 1 << 32), ("parameters 2^32 + 1 (low half is 1)", (1 << 32) + 1), ("parameters 2^63 + 1", (1 << 63) + 1), ("parameters 2^64 - 1", max)] {
        add(name, with(&|c| c.parameters = p), ab(par), false);
    }
    // step 2
    for (name, e) in [("endianness 2", 2), ("endianness 2^32", 1 << 32), ("endianness 2^32 + 1 (low half is 1)", (1 << 32) + 1), ("endianness 2^64 - 1", max)] {
        add(name, with(&|c| c.endianness = e), ab(end), true);
    }
    // step 3
    let thirteen: Vec<Vec<u8>> = (1..=13).map(int).collect();
    add("13 inputs", Call::new(1, 0, &thirteen), ab(len), true);
    for (name, l) in [("val_len 2^32", 1 << 32), ("val_len 2^32 + 2 (low half is 2)", (1 << 32) + 2), ("val_len 2^64 - 1", max)] {
        add(name, with(&|c| c.val_len = l), ab(len), true);
    }
    // step 5
    add("output does not map", with(&|c| c.result_mode = 1), ab(acc), true);
    add("output is read-only memory", with(&|c| c.result_mode = 2), ab(acc), true);
    add("no inputs, output does not map", with(&|c| { c.val_len = 0; c.result_mode = 1 }), ab(acc), true);
    // step 6
    add("no inputs", with(&|c| c.val_len = 0), Expect::One, true);
    add("no inputs, descriptors do not map", with(&|c| { c.val_len = 0; c.vals_mode = 1 }), Expect::One, true);
    // step 7
    add("descriptors do not map", with(&|c| c.vals_mode = 1), ab(acc), true);
    add("descriptors misaligned", with(&|c| c.vals_mode = 2), ab(ali), true);
    add("descriptors do not map and are misaligned", with(&|c| c.vals_mode = 3), ab(acc), true);
    add("first input does not map", with(&|c| c.inputs[0].0 = 1), ab(acc), true);
    add("second input does not map", with(&|c| c.inputs[1].0 = 1), ab(acc), true);
    add("input of 2^63 bytes", with(&|c| c.inputs[0].1 = 1 << 63), ab(len), true);
    add("input of 2^64 - 1 bytes", with(&|c| c.inputs[1].1 = max), ab(len), true);
    add("input of 2^63 - 1 bytes (allowed length, does not map)", with(&|c| c.inputs[1].1 = (1 << 63) - 1), ab(acc), true);
    // step 8
    add("input of 0 bytes", with(&|c| c.inputs[0].1 = 0), Expect::One, true);
    add("input of 0 bytes whose address does not map", with(&|c| { c.inputs[0].1 = 0; c.inputs[0].0 = 1 }), Expect::One, true);
    add("input of 31 bytes", with(&|c| c.inputs[0].1 = 31), Expect::One, true);
    add("input of 33 bytes", with(&|c| c.inputs[1].1 = 33), Expect::One, true);
    add("input r, big-endian", Call::new(1, 0, &[int(1), h(R)]), Expect::One, false);
    add("input r, little-endian", Call::new(1, 1, &[le(h(R)), le(int(2))]), Expect::One, false);
    add("input 2^256 - 1", Call::new(1, 0, &[vec![0xff; 32], int(2)]), Expect::One, true);
    add("12 inputs, the last is r", Call::new(1, 0, &(1..=11).map(int).chain([h(R)]).collect::<Vec<_>>()), Expect::One, false);
    // step 9
    let hash = |c: &Call| Expect::Hash(c.bls(r));
    let c = Call::new(1, 0, &[int(0), int(0)]);
    add("inputs 0 and 0", c.clone(), hash(&c), false);
    let c = Call::new(1, 0, &[h(R_MINUS_1), h(R_MINUS_1)]);
    add("input r - 1, big-endian", c.clone(), hash(&c), false);
    let c = Call::new(1, 1, &[le(h(R_MINUS_1)), le(h(R_MINUS_1))]);
    add("input r - 1, little-endian", c.clone(), hash(&c), false);
    let c = Call::new(1, 0, &[h(BN254_R), int(2)]);
    add("input equal to the BN254 modulus (valid here, invalid there)", c.clone(), hash(&c), false);
    let c = with(&|c| c.result_mode = 3);
    add("output overlaps the first input", c.clone(), hash(&c), false);
    // two faults: the first step decides
    add("parameters 2 and endianness 2", with(&|c| { c.parameters = 2; c.endianness = 2 }), ab(par), false);
    add("endianness 2 and 13 inputs", { let mut c = Call::new(1, 2, &thirteen); c.endianness = 2; c }, ab(end), true);
    add("13 inputs and the output does not map", { let mut c = Call::new(1, 0, &thirteen); c.result_mode = 1; c }, ab(len), true);
    add("output and descriptors do not map", with(&|c| { c.result_mode = 1; c.vals_mode = 1 }), ab(acc), true);
    add("first input is r, second does not map", { let mut c = Call::new(1, 0, &[h(R), int(2)]); c.inputs[1].0 = 1; c }, ab(acc), true);
    add("first input has 31 bytes, second does not map", with(&|c| { c.inputs[0].1 = 31; c.inputs[1].0 = 1 }), ab(acc), true);
    v
}

/// The same call with `parameters = 0`: what BN254 must do with it. None when the case is not about parameter 1.
pub fn as_bn254(c: &Case) -> Option<(Call, Expect)> {
    if c.call.parameters != 1 {
        return None;
    }
    let mut call = c.call.clone();
    call.parameters = 0;
    let want = match &c.want {
        _ if c.same_as_bn254 => c.want.clone(),
        Expect::Hash(_) => match call.bn254() {
            Some(h) => Expect::Hash(h),
            None => Expect::One,
        },
        other => other.clone(),
    };
    Some((call, want))
}

/// A deterministic stream of bytes (splitmix64), so that a run can be repeated.
pub struct Rand(pub u64);
impl Rand {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
    /// 32 bytes, big-endian, below both moduli when `small`, else below r (and often above the BN254 modulus)
    pub fn element(&mut self, small: bool) -> [u8; 32] {
        let mut b = [0u8; 32];
        for i in 0..4 {
            b[i * 8..i * 8 + 8].copy_from_slice(&self.next().to_be_bytes());
        }
        b[0] = if small { b[0] % 0x30 } else { b[0] % 0x73 };
        b
    }
}
pub fn order(b: [u8; 32], little: bool) -> [u8; 32] {
    let mut b = b;
    if little {
        b.reverse();
    }
    b
}
