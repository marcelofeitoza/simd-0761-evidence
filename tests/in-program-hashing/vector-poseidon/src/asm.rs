//! A small assembler for straight-line vector code: one 8-byte word per instruction, registers handed
//! out by hand, all data in one memory region that r1 points into.

pub type Lanes = [u64; 8];

pub const LD: u8 = 0x00;
pub const ST: u8 = 0x01;
pub const LDBC_Q: u8 = 0x03;
pub const ADD: u8 = 0x13;
pub const SUB: u8 = 0x17;
pub const MULLO: u8 = 0x1a;
pub const AND: u8 = 0x28;
pub const SHRI: u8 = 0x35;
pub const SARI: u8 = 0x38;
pub const ROLV: u8 = 0x40;
pub const PERMQ: u8 = 0x5c;
// only in the wide prototype
pub const ZERO: u8 = 0x08;
pub const MADD52LO: u8 = 0x54;
pub const MADD52HI: u8 = 0x55;
pub const ALIGN_Q: u8 = 0x80;

/// A vector register. Not `Copy`, so that a value cannot be used after it was freed by accident.
pub struct V(pub u8);

pub struct Asm {
    pub code: Vec<u64>,
    pub mem: Vec<u8>,
    /// where r1 points, as an offset into `mem`
    pub r1: i64,
    free: Vec<u8>,
    pub least_free: usize,
}

/// A scalar instruction word.
pub fn insn(opc: u8, dst: u8, src: u8, off: i16, imm: i32) -> u64 {
    opc as u64 | ((dst | src << 4) as u64) << 8 | (off as u16 as u64) << 16 | (imm as u32 as u64) << 32
}
pub const ADD64_IMM: u8 = 0x07;
pub const MOV64_IMM: u8 = 0xb7;
pub const MOV64_REG: u8 = 0xbf;
pub const JNE_IMM: u8 = 0x55;
pub const CALL_IMM: u8 = 0x85;
pub const EXIT: u8 = 0x95;

impl Asm {
    pub fn new(registers: u8, r1: i64) -> Self {
        let free: Vec<u8> = (0..registers).rev().collect();
        Asm { code: vec![], mem: vec![], r1, least_free: free.len(), free }
    }
    pub fn alloc(&mut self) -> V {
        let v = V(self.free.pop().expect("out of vector registers"));
        self.least_free = self.least_free.min(self.free.len());
        v
    }
    pub fn free(&mut self, v: V) {
        assert!(!self.free.contains(&v.0));
        self.free.push(v.0);
    }
    pub fn free_count(&self) -> usize {
        self.free.len()
    }
    fn word(&mut self, op: u8, imm8: u8, out: u8, in0: u8, in1: u8, off: i16) {
        let imm = (op as u32) << 24 | (imm8 as u32) << 16 | (out as u32) << 10 | (in0 as u32) << 5 | in1 as u32;
        self.code.push(CALL_IMM as u64 | 2 << 12 | (off as u16 as u64) << 16 | (imm as u64) << 32);
    }
    fn off(&self, addr: i64) -> i16 {
        assert!(addr >= 0 && addr + 64 <= self.mem.len() as i64, "address {addr} outside the region");
        i16::try_from(addr - self.r1).expect("address out of reach of r1")
    }
    pub fn ld(&mut self, addr: i64) -> V {
        let v = self.alloc();
        let off = self.off(addr);
        self.word(LD, 0, v.0, 0, 0, off);
        v
    }
    pub fn st(&mut self, addr: i64, v: &V) {
        let off = self.off(addr);
        self.word(ST, 0, 0, v.0, 0, off);
    }
    /// all eight lanes = the 8 bytes at `addr`
    pub fn ldbc(&mut self, addr: i64) -> V {
        let v = self.alloc();
        let off = self.off(addr);
        self.word(LDBC_Q, 0, v.0, 0, 0, off);
        v
    }
    /// out = op(a, b)
    pub fn op3(&mut self, op: u8, out: &V, a: &V, b: &V) {
        self.word(op, 0, out.0, a.0, b.0, 0);
    }
    /// out = op(a, b, imm8)
    pub fn op3i(&mut self, op: u8, imm8: u8, out: &V, a: &V, b: &V) {
        self.word(op, imm8, out.0, a.0, b.0, 0);
    }
    /// out = op(a, imm8)
    pub fn op2i(&mut self, op: u8, imm8: u8, out: &V, a: &V) {
        self.word(op, imm8, out.0, a.0, 0, 0);
    }
    pub fn zero(&mut self) -> V {
        let v = self.alloc();
        self.word(ZERO, 0, v.0, 0, 0, 0);
        v
    }
    /// moves r1 to another place of the region
    pub fn point(&mut self, r1: i64) {
        self.code.push(insn(ADD64_IMM, 1, 0, 0, i32::try_from(r1 - self.r1).unwrap()));
        self.r1 = r1;
    }
    pub fn poke(&mut self, addr: i64, lanes: &Lanes) {
        for (i, l) in lanes.iter().enumerate() {
            let at = addr as usize + 8 * i;
            self.mem[at..at + 8].copy_from_slice(&l.to_le_bytes());
        }
    }
}
