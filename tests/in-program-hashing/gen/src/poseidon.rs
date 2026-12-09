//! The proposal's constants file, the textbook hash for width 3 (2 inputs), and the 2-input test
//! vectors of the proposal. Everything is read from the files at run time and checked by SHA-256.
use crate::field::*;
use sha2::{Digest, Sha256};

pub const PARAMS_SHA256: &str = "1b3deaa99f1af1485535bf80b63b09fead229b2bc4db19e1b92a7b9a4ee9f4bf";
pub const VECTORS_SHA256: &str = "5d160e86bb1052d7a9eb11cf9407db871556a539f33500d9ff807a5f29d2d9fa";
pub const RF: usize = 8;
pub const RP: usize = 56;
pub const ROUNDS: usize = RF + RP;

pub fn sha256_hex(b: &[u8]) -> String {
    Sha256::digest(b).iter().map(|v| format!("{v:02x}")).collect()
}

pub struct Params {
    /// round constants, 64 rounds x 3
    pub c: Vec<F>,
    /// MDS matrix, row major
    pub m: [[F; 3]; 3],
}

impl Params {
    pub fn ck(&self, round: usize, i: usize) -> F {
        self.c[round * 3 + i].clone()
    }
}

/// Reads the width-3 block. `mutate` changes one constant (a control: one wrong digit).
pub fn load_params(path: &str, mutate: Option<usize>) -> (Params, String) {
    let bytes = std::fs::read(path).expect("read constants file");
    let sha = sha256_hex(&bytes);
    let text = String::from_utf8(bytes).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.iter().position(|l| *l == "T 3 8 56").expect("width-3 block") + 1;
    let mut vals: Vec<F> = lines[start..start + 192 + 9].iter().map(|l| from_hex_be(l)).collect();
    if let Some(i) = mutate {
        vals[i] = fadd(&vals[i], &one());
    }
    let c = vals[..192].to_vec();
    let mv = &vals[192..];
    let m = [
        [mv[0].clone(), mv[1].clone(), mv[2].clone()],
        [mv[3].clone(), mv[4].clone(), mv[5].clone()],
        [mv[6].clone(), mv[7].clone(), mv[8].clone()],
    ];
    (Params { c, m }, sha)
}

pub fn is_full(k: usize) -> bool {
    k < RF / 2 || k >= RF / 2 + RP
}

/// Textbook hash of two inputs. Returns the output and the state after the round constants of
/// every round (the S-box inputs), `pre[k][i]`.
pub fn hash_trace(p: &Params, a: &F, b: &F) -> (F, Vec<[F; 3]>) {
    let mut s = [zero(), a.clone(), b.clone()];
    let mut pre = Vec::with_capacity(ROUNDS);
    for k in 0..ROUNDS {
        for i in 0..3 {
            s[i] = fadd(&s[i], &p.ck(k, i));
        }
        pre.push(s.clone());
        if is_full(k) {
            for i in 0..3 {
                s[i] = pow5(&s[i]);
            }
        } else {
            s[0] = pow5(&s[0]);
        }
        let mut t = [zero(), zero(), zero()];
        for i in 0..3 {
            for j in 0..3 {
                t[i] = fadd(&t[i], &fmul(&p.m[i][j], &s[j]));
            }
        }
        s = t;
    }
    (s[0].clone(), pre)
}

/// The S-box output of element i in round k, from the trace.
pub fn post(pre: &[[F; 3]], k: usize, i: usize) -> F {
    if is_full(k) || i == 0 {
        pow5(&pre[k][i])
    } else {
        pre[k][i].clone()
    }
}

pub struct Vector {
    pub big_endian: bool,
    pub label: String,
    pub inputs: [String; 2],
    pub output: String,
}

fn field_str(chunk: &str, key: &str) -> Option<String> {
    let k = format!("\"{key}\": \"");
    let i = chunk.find(&k)? + k.len();
    let j = chunk[i..].find('"')? + i;
    Some(chunk[i..j].to_string())
}

/// The 2-input vectors of the proposal's test-vector file (8 of 96: 4 input sets x 2 byte orders).
pub fn load_vectors(path: &str) -> (Vec<Vector>, String) {
    let bytes = std::fs::read(path).expect("read vectors");
    let sha = sha256_hex(&bytes);
    let text = String::from_utf8(bytes).unwrap();
    let mut out = vec![];
    for chunk in text.split("{\"n_inputs\": ").skip(1) {
        let n: usize = chunk[..chunk.find(',').unwrap()].trim().parse().unwrap();
        if n != 2 {
            continue;
        }
        let end = field_str(chunk, "endianness").unwrap();
        let label = field_str(chunk, "label").unwrap_or_default();
        let i0 = chunk.find("\"inputs\": [").unwrap() + 11;
        let i1 = chunk[i0..].find(']').unwrap() + i0;
        let ins: Vec<String> =
            chunk[i0..i1].split(',').map(|s| s.trim().trim_matches('"').to_string()).collect();
        assert_eq!(ins.len(), 2);
        let output = field_str(chunk, "output").unwrap();
        out.push(Vector { big_endian: end == "big", label, inputs: [ins[0].clone(), ins[1].clone()], output });
    }
    (out, sha)
}

/// 64 hex digits in the given byte order -> integer
pub fn decode(hex: &str, big_endian: bool) -> F {
    let mut b: Vec<u8> = (0..32).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap()).collect();
    if !big_endian {
        b.reverse();
    }
    F::from_bytes_be(&b)
}
pub fn encode(x: &F, big_endian: bool) -> String {
    let mut b = x.to_bytes_be();
    while b.len() < 32 {
        b.insert(0, 0);
    }
    if !big_endian {
        b.reverse();
    }
    b.iter().map(|v| format!("{v:02x}")).collect()
}
