//! The program as data: a workspace image (bytes that are constant across hashes, plus room for
//! values), and a straight list of operations. `simulate` runs the list with the exact semantics of
//! SIMD-0529 for exponent 1 (result = base mod modulus, little-endian, written as modulus_len bytes,
//! the modulus odd and above 1) and its price:
//!     50 + ceil((w^2 + 22) / 15),  w = ceil(max(base_len, modulus_len) / 8)
use crate::field::*;
use num_traits::One;

#[derive(Clone, Debug)]
pub enum Op {
    /// sol_big_mod_exp with exponent 1. `params` is the offset of the 48-byte record.
    Mx { params: usize, base: usize, blen: usize, m: usize, mlen: usize, res: usize, tag: &'static str },
    /// copy `len` bytes inside the workspace (a multiple of 8)
    Copy { dst: usize, src: usize, len: usize },
    /// copy input number `which` (32 bytes, little-endian) into the workspace
    Input { dst: usize, which: usize },
    /// the hash is the 32 bytes at `src`
    Output { src: usize },
    /// checked only by the simulator: mulv * value + addv == sum coeffs[i] * trace(round, i) + cst
    Check(Check),
}

#[derive(Clone, Debug)]
pub struct Check {
    pub off: usize,
    pub len: usize,
    pub mulv: F,
    pub addv: F,
    pub round: usize,
    /// false: S-box inputs of `round`; true: S-box outputs of `round`
    pub post: bool,
    pub coeffs: [F; 3],
    pub cst: F,
    pub what: String,
}

pub struct Machine {
    pub img: Vec<u8>,
    pub ops: Vec<Op>,
    /// virtual address of workspace byte 0 in the program
    pub ws: u64,
    pub exp1: usize,
    pub rmod: usize,
    pub nc: usize,
}

pub fn price(blen: usize, mlen: usize) -> u64 {
    let w = (blen.max(mlen) as u64 + 7) / 8;
    50 + (w * w + 22 + 14) / 15
}

pub fn le_bytes(v: &F, len: usize) -> Vec<u8> {
    let mut b = v.to_bytes_le();
    assert!(b.len() <= len, "value of {} bytes does not fit in {len}", b.len());
    b.resize(len, 0);
    b
}

impl Machine {
    pub fn new(ws: u64) -> Self {
        let mut m = Machine { img: vec![], ops: vec![], ws, exp1: 0, rmod: 0, nc: 0 };
        m.exp1 = m.alloc(8);
        m.img[m.exp1] = 1;
        m.rmod = m.alloc(32);
        let rb = le_bytes(r(), 32);
        m.put(m.rmod, &rb);
        m
    }
    pub fn alloc(&mut self, len: usize) -> usize {
        let off = (self.img.len() + 7) & !7;
        self.img.resize(off + len, 0);
        off
    }
    pub fn put(&mut self, off: usize, b: &[u8]) {
        self.img[off..off + b.len()].copy_from_slice(b);
    }
    pub fn put_int(&mut self, off: usize, len: usize, v: &F) {
        let b = le_bytes(v, len);
        self.put(off, &b);
    }
    pub fn mx(&mut self, base: usize, blen: usize, m: usize, mlen: usize, res: usize, tag: &'static str) {
        assert!(blen <= 512 && mlen <= 512 && mlen > 0);
        let p = self.alloc(48);
        let ws = self.ws;
        let rec = [ws + base as u64, blen as u64, ws + self.exp1 as u64, 1, ws + m as u64, mlen as u64];
        for (i, v) in rec.iter().enumerate() {
            let b = v.to_le_bytes();
            self.put(p + 8 * i, &b);
        }
        self.ops.push(Op::Mx { params: p, base, blen, m, mlen, res, tag });
    }
    pub fn red(&mut self, base: usize, blen: usize, res: usize, tag: &'static str) {
        let rm = self.rmod;
        self.mx(base, blen, rm, 32, res, tag);
    }
    pub fn copy(&mut self, dst: usize, src: usize, len: usize) {
        assert!(len % 8 == 0);
        self.ops.push(Op::Copy { dst, src, len });
    }
    pub fn check(&mut self, c: Check) {
        self.ops.push(Op::Check(c));
    }

    /// Runs the operations on `mem` (the caller keeps it between hashes, as an account would).
    /// Returns the hash and the units charged by the syscalls.
    pub fn run(&self, mem: &mut [u8], inp: [&[u8; 32]; 2], trace: Option<&[[F; 3]]>, units: &mut Units) -> [u8; 32] {
        let mut out = [0u8; 32];
        for op in &self.ops {
            match op {
                Op::Mx { base, blen, m, mlen, res, tag, .. } => {
                    let b = F::from_bytes_le(&mem[*base..base + blen]);
                    let n = F::from_bytes_le(&mem[*m..m + mlen]);
                    assert!(n.bit(0) && n > F::one(), "invalid modulus in {tag}");
                    let v = le_bytes(&(b % n), *mlen);
                    mem[*res..res + mlen].copy_from_slice(&v);
                    units.syscall += price(*blen, *mlen);
                    units.calls += 1;
                    *units.by_tag.entry(tag).or_default() += price(*blen, *mlen);
                }
                Op::Copy { dst, src, len } => {
                    let t = mem[*src..src + len].to_vec();
                    mem[*dst..dst + len].copy_from_slice(&t);
                    units.copy_words += (*len / 8) as u64;
                }
                Op::Input { dst, which } => {
                    mem[*dst..dst + 32].copy_from_slice(inp[*which]);
                }
                Op::Output { src } => out.copy_from_slice(&mem[*src..src + 32]),
                Op::Check(c) => {
                    if let Some(tr) = trace {
                        let v = F::from_bytes_le(&mem[c.off..c.off + c.len]);
                        let lhs = fadd(&fmul(&c.mulv, &v), &c.addv);
                        let mut rhs = c.cst.clone();
                        for i in 0..3 {
                            let t = if c.post { crate::poseidon::post(tr, c.round, i) } else { tr[c.round][i].clone() };
                            rhs = fadd(&rhs, &fmul(&c.coeffs[i], &t));
                        }
                        assert!(lhs == rhs, "check failed: {} (round {})", c.what, c.round);
                    }
                }
            }
        }
        out
    }
}

#[derive(Default, Debug, Clone)]
pub struct Units {
    pub syscall: u64,
    pub calls: u64,
    pub copy_words: u64,
    pub by_tag: std::collections::BTreeMap<&'static str, u64>,
}
