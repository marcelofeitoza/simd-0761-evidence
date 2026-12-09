//! The hash as the proposal defines it, from its text alone: constants made by the
//! Grain LFSR steps of "Constants", the plain loop of "Hash". No code of either client.
//! BN254 (parameters = 0) is built the same way with its own prime, 254-bit draws and the
//! partial-round table of `Bn254X5`, so the model can also predict BN254 results.

use crate::field::{self, Field, U};

pub const BLS_R: &str = "0x73eda753299d7d483339d80809a1d80553bda402fffe5bfeffffffff00000001";
pub const BN_P: &str = "0x30644e72e131a029b85045b68181585d2833e84879b9709143e1f593f0000001";
const BN_RP: [u32; 12] = [56, 57, 56, 60, 60, 63, 64, 63, 60, 66, 60, 65];

struct Grain {
    b: [u8; 80],
}

impl Grain {
    fn new(n: u32, t: u32, rf: u32, rp: u32) -> Self {
        let mut bits = Vec::with_capacity(80);
        let mut push = |v: u64, w: u32| {
            for k in (0..w).rev() {
                bits.push(((v >> k) & 1) as u8);
            }
        };
        push(1, 2);
        push(0, 4);
        push(n as u64, 12);
        push(t as u64, 12);
        push(rf as u64, 10);
        push(rp as u64, 10);
        push((1u64 << 30) - 1, 30);
        let mut g = Grain { b: [0; 80] };
        g.b.copy_from_slice(&bits);
        for _ in 0..160 {
            g.update();
        }
        g
    }
    fn update(&mut self) -> u8 {
        let b = &mut self.b;
        let z = b[62] ^ b[51] ^ b[38] ^ b[23] ^ b[13] ^ b[0];
        b.copy_within(1..80, 0);
        b[79] = z;
        z
    }
    fn bit(&mut self) -> u8 {
        loop {
            let first = self.update();
            let second = self.update();
            if first == 1 {
                return second;
            }
        }
    }
    fn draw(&mut self, n: u32) -> U {
        let mut r: U = [0; 4];
        for _ in 0..n {
            let b = self.bit() as u64;
            // shift left by one
            r[3] = (r[3] << 1) | (r[2] >> 63);
            r[2] = (r[2] << 1) | (r[1] >> 63);
            r[1] = (r[1] << 1) | (r[0] >> 63);
            r[0] = (r[0] << 1) | b;
        }
        r
    }
}

pub struct Width {
    pub t: usize,
    pub rf: usize,
    pub rp: usize,
    pub c_plain: Vec<U>,
    pub m_plain: Vec<U>, // row by row
    c: Vec<U>,           // Montgomery form
    m: Vec<U>,
}

pub struct Set {
    pub field: Field,
    pub widths: Vec<Width>, // index t-2
}

impl Set {
    fn build(p: U, n: u32, rp_of: impl Fn(usize) -> usize) -> Set {
        let f = Field::new(p, n);
        let mut widths = vec![];
        for t in 2..=13usize {
            let (rf, rp) = (8usize, rp_of(t));
            let mut g = Grain::new(n, t as u32, rf as u32, rp as u32);
            let mut c_plain = vec![];
            while c_plain.len() < (rf + rp) * t {
                let d = g.draw(n);
                if field::lt(&d, &p) {
                    c_plain.push(d);
                }
            }
            let draws: Vec<U> = (0..2 * t).map(|_| f.reduce_once(&g.draw(n))).collect();
            let mut m_plain = vec![];
            for i in 0..t {
                for j in 0..t {
                    let s = f.add(&f.to_mont(&draws[i]), &f.to_mont(&draws[t + j]));
                    m_plain.push(f.from_mont(&f.inv(&s)));
                }
            }
            let c = c_plain.iter().map(|x| f.to_mont(x)).collect();
            let m = m_plain.iter().map(|x| f.to_mont(x)).collect();
            widths.push(Width { t, rf, rp, c_plain, m_plain, c, m });
        }
        Set { field: f, widths }
    }

    /// The constants file in the format of "Constants".
    pub fn render(&self) -> String {
        let mut s = String::new();
        for w in &self.widths {
            s += &format!("T {} {} {}\n", w.t, w.rf, w.rp);
            for x in w.c_plain.iter().chain(w.m_plain.iter()) {
                s += &field::hex(x);
                s.push('\n');
            }
        }
        s
    }

    /// `in` already canonical; returns the hash as an integer.
    pub fn permute(&self, inputs: &[U]) -> U {
        let f = &self.field;
        let w = &self.widths[inputs.len() - 1];
        let t = w.t;
        let mut s: Vec<U> = std::iter::once([0u64; 4]).chain(inputs.iter().map(|x| f.to_mont(x))).collect();
        for k in 0..w.rf + w.rp {
            for i in 0..t {
                s[i] = f.add(&s[i], &w.c[k * t + i]);
            }
            if k < w.rf / 2 || k >= w.rf / 2 + w.rp {
                for i in 0..t {
                    s[i] = f.pow5(&s[i]);
                }
            } else {
                s[0] = f.pow5(&s[0]);
            }
            let mut n = vec![[0u64; 4]; t];
            for i in 0..t {
                let mut acc = [0u64; 4];
                for j in 0..t {
                    acc = f.add(&acc, &f.mul(&w.m[i * t + j], &s[j]));
                }
                n[i] = acc;
            }
            s = n;
        }
        f.from_mont(&s[0])
    }
}

pub struct Ref {
    pub bn: Set,
    pub bls: Set,
}

pub fn decode(b: &[u8], le: bool) -> U {
    let mut x = [0u8; 32];
    x.copy_from_slice(b);
    if le {
        x.reverse();
    }
    field::from_be(&x)
}

pub fn encode(a: &U, le: bool) -> [u8; 32] {
    let mut x = field::to_be(a);
    if le {
        x.reverse();
    }
    x
}

impl Ref {
    pub fn new() -> Ref {
        let bls = Set::build(field::from_hex(BLS_R), 255, |t| if t < 6 { 56 } else { 57 });
        let bn = Set::build(field::from_hex(BN_P), 254, |t| BN_RP[t - 2] as usize);
        Ref { bn, bls }
    }
    pub fn set(&self, params: u64) -> &Set {
        if params == 0 { &self.bn } else { &self.bls }
    }
    /// Steps 8 and 9: `None` is "return 1".
    pub fn hash(&self, params: u64, le: bool, inputs: &[&[u8]]) -> Option<[u8; 32]> {
        let set = self.set(params);
        if inputs.is_empty() || inputs.len() > 12 {
            return None;
        }
        let mut xs = vec![];
        for i in inputs {
            if i.len() != 32 {
                return None;
            }
            let x = decode(i, le);
            if !field::lt(&x, &set.field.p) {
                return None;
            }
            xs.push(x);
        }
        Some(encode(&set.permute(&xs), le))
    }
}
