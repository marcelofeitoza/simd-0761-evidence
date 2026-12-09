//! One call of sol_poseidon with its whole environment, and the generator.

use crate::{
    field,
    mem,
    refhash,
    src::Src,
};

pub const MM_RODATA_V3: u64 = 0;
pub const MM_PROGRAM: u64 = 0x1_0000_0000;
pub const MM_STACK: u64 = 0x2_0000_0000;
pub const MM_HEAP: u64 = 0x3_0000_0000;
pub const MM_INPUT: u64 = 0x4_0000_0000;
pub const STACK_SIZE: u64 = 64 * 4096;
pub const HEAP_MAX: u64 = 256 * 1024;

pub fn b58(s: &str) -> [u8; 32] {
    let v = bs58::decode(s).into_vec().unwrap();
    let mut k = [0u8; 32];
    k.copy_from_slice(&v);
    k
}
pub fn feature_id(s: &str) -> u64 {
    u64::from_le_bytes(b58(s)[..8].try_into().unwrap())
}

pub const LOADER_V1: &str = "BPFLoader1111111111111111111111111111111111";
pub const LOADER_V2: &str = "BPFLoader2111111111111111111111111111111111";
pub const LOADER_V3: &str = "BPFLoaderUpgradeab1e11111111111111111111111";
pub const LOADER_V4: &str = "LoaderV411111111111111111111111111111111111";
pub const NATIVE: &str = "NativeLoader1111111111111111111111111111111";
pub const GATE: &str = "EqxSSjYTcCk14ue5Q7pZKkgPAxePHJz23kJazY4nqeRU";
pub const VAS: &str = "7VgiehxNxu53KdxgLspGQY8myE6f7UokaWa4jsGcaSz";
pub const DDM: &str = "CR3dVN2Yoo95Y96kLSTaziWDAQT2MNEpiWh5cqVq2pNE";
pub const DAP: &str = "ptr9umikaeAS7ZBBp2fsfRhie16F1V2jCKA2y6gXNAK";

#[derive(Clone, Debug, Default)]
pub struct Acct {
    pub key: [u8; 32],
    pub owner: [u8; 32],
    pub lamports: u64,
    pub data: Vec<u8>,
    pub executable: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Case {
    pub regs: [u64; 12],
    pub cu: u64,
    pub sbpf: u32,
    pub heap_max: u64,
    pub rodata: Vec<u8>,
    pub heap: Vec<u8>,
    pub stack: Vec<u8>,
    pub program_id: [u8; 32],
    pub loader: [u8; 32],
    pub accts: Vec<Acct>,
    /// (index into accts, writable, signer), in instruction order; repeats are duplicates
    pub metas: Vec<(usize, bool, bool)>,
    pub instr_data: Vec<u8>,
    pub features: Vec<u64>,
}

impl Case {
    pub fn params(&self) -> u64 { self.regs[1] }
    pub fn endian(&self) -> u64 { self.regs[2] }
    pub fn vals_addr(&self) -> u64 { self.regs[3] }
    pub fn vals_len(&self) -> u64 { self.regs[4] }
    pub fn result_addr(&self) -> u64 { self.regs[5] }
    pub fn has(&self, f: &str) -> bool { self.features.contains(&feature_id(f)) }
    pub fn abi_v0(&self) -> bool { self.loader == b58(LOADER_V1) }
}

/// Feature lists, as Firedancer's sol_compat_get_features_v1 reports them.
#[derive(Clone, Debug, Default)]
pub struct Env {
    pub hardcoded: Vec<u64>,
    pub supported: Vec<u64>,
    /// run Agave alone with the memory features that Firedancer no longer gates
    pub agave_only_memory_features: bool,
}

pub fn interesting64(s: &mut dyn Src) -> u64 {
    let k = s.below(64) as u32;
    match s.below(14) {
        0 => 0,
        1 => 1,
        2 => 2,
        3 => u64::MAX,
        4 => u64::MAX - s.below(16),
        5 => 1u64 << k,
        6 => (1u64 << k).wrapping_add(1),
        7 => (1u64 << k).wrapping_sub(1),
        8 => (1u64 << 32) + s.below(16),
        9 => (1u64 << 63) + s.below(16),
        10 => s.below(256),
        11 => s.below(65536),
        12 => (s.u64() & 0xffff_ffff_0000_0000) | s.below(16),
        _ => s.u64(),
    }
}

fn cost(n: u64) -> u64 { 61 * n * n + 542 }

/// A value for one input: (bytes, what it is)
fn value(s: &mut dyn Src, modulus: &field::U, other: &field::U, le: bool) -> (Vec<u8>, &'static str) {
    let one: field::U = [1, 0, 0, 0];
    let (v, what): (field::U, &str) = match s.below(20) {
        0 => ([0; 4], "0"),
        1 => (one, "1"),
        2 => (field::sub(modulus, &one), "m-1"),
        3 => (*modulus, "m"),
        4 => (field::add_raw(modulus, &one).0, "m+1"),
        5 => (field::sub(other, &one), "other-1"),
        6 => (*other, "other modulus"),
        7 => (field::add_raw(other, &one).0, "other+1"),
        8 => ([0, 0, 0, 1u64 << 63], "2^255"),
        9 => ([0, 0, 0, 1u64 << 62], "2^254"),
        10 => ([u64::MAX; 4], "all ones"),
        11 => (field::add_raw(modulus, modulus).0, "2m"),
        12 => {
            let mut x = [0u8; 32];
            s.fill(&mut x);
            (field::from_be(&x), "random 256-bit")
        }
        13 => {
            // the encoding is reversed on purpose: valid in one byte order, maybe not in the other
            let mut x = [0u8; 32];
            s.fill(&mut x);
            x[0] &= 0x3f;
            let v = field::from_be(&x);
            let b = refhash::encode(&v, !le);
            return (b.to_vec(), "byte order swapped");
        }
        _ => {
            let mut x = [0u8; 32];
            s.fill(&mut x);
            x[0] &= if s.chance(1, 2) { 0x3f } else { 0x7f };
            let mut v = field::from_be(&x);
            while !field::lt(&v, modulus) {
                v = field::sub(&v, modulus);
            }
            (v, "random below m")
        }
    };
    (refhash::encode(&v, le).to_vec(), what)
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Store {
    Rodata,
    Stack,
    Heap,
    Instr,
    Acct(usize),
}

pub struct Gen<'a> {
    pub s: &'a mut dyn Src,
    pub c: Case,
    pub layout: Option<mem::Layout>,
}

impl Gen<'_> {
    fn space(&self, st: Store) -> (u64, u64) {
        let ro = if self.c.sbpf >= 3 { MM_RODATA_V3 } else { MM_PROGRAM };
        let l = self.layout.as_ref().unwrap();
        match st {
            Store::Rodata => (ro, self.c.rodata.len() as u64),
            Store::Stack => (MM_STACK, STACK_SIZE),
            Store::Heap => (MM_HEAP, self.c.heap_max),
            Store::Instr => (MM_INPUT + l.instr_data_off, self.c.instr_data.len() as u64),
            Store::Acct(i) => (MM_INPUT + l.data_off[i], self.c.accts[i].data.len() as u64),
        }
    }
    fn write(&mut self, st: Store, off: u64, b: &[u8]) {
        let off = off as usize;
        let v: &mut Vec<u8> = match st {
            Store::Rodata => &mut self.c.rodata,
            Store::Stack => &mut self.c.stack,
            Store::Heap => &mut self.c.heap,
            Store::Instr => &mut self.c.instr_data,
            Store::Acct(i) => &mut self.c.accts[i].data,
        };
        let cap = match st {
            Store::Stack => STACK_SIZE as usize,
            Store::Heap => self.c.heap_max as usize,
            _ => v.len(),
        };
        for (k, x) in b.iter().enumerate() {
            let p = off + k;
            if p >= cap {
                break;
            }
            if p >= v.len() {
                v.resize(p + 1, 0);
            }
            v[p] = *x;
        }
    }
    fn writable_acct(&self, i: usize) -> bool {
        self.layout.as_ref().unwrap().can_change[i]
    }
    /// A place for `size` bytes that maps, for reading (and writing if `w`).
    fn good_place(&mut self, size: u64, w: bool, align8: bool) -> (u64, Option<(Store, u64)>) {
        let mut cands = vec![Store::Stack, Store::Heap, Store::Instr];
        if !w {
            cands.push(Store::Rodata);
        }
        for i in 0..self.c.accts.len() {
            if !w || self.writable_acct(i) {
                cands.push(Store::Acct(i));
            }
        }
        for _ in 0..6 {
            let st = *self.s.pick(&cands);
            let (start, len) = self.space(st);
            if len < size {
                continue;
            }
            let mut room = len - size;
            if room > 4096 && !self.s.chance(1, 16) {
                room = 4096; // keep the stack and heap prefixes short, so contexts stay small
            }
            let mut off = if self.s.chance(1, 3) { 0 } else if self.s.chance(1, 4) { room } else { self.s.below(room + 1) };
            if align8 || self.s.chance(1, 2) {
                off &= !7;
            }
            return (start + off, Some((st, off)));
        }
        let off = self.s.below(4096) & if align8 { !7 } else { !0 };
        (MM_STACK + off, Some((Store::Stack, off)))
    }
    /// A place chosen to break one memory rule, or anywhere at all.
    fn bad_place(&mut self, size: u64, w: bool) -> u64 {
        let ro = if self.c.sbpf >= 3 { MM_RODATA_V3 } else { MM_PROGRAM };
        let l = self.layout.clone().unwrap();
        let k = self.s.range(1, size.max(1));
        match self.s.below(16) {
            0 => ro + self.s.below(self.c.rodata.len() as u64 + 1), // read only, may fit
            1 => {
                let which = *self.s.pick(&[Store::Stack, Store::Heap, Store::Rodata, Store::Instr]);
                let (st, ln) = self.space(which);
                (st + ln).wrapping_sub(size) + k // crosses the end
            }
            2 => MM_HEAP + self.c.heap_max.saturating_sub(size) + k,
            3 => MM_STACK + STACK_SIZE - size + k,
            4 => {
                // the address space after an account's data: grows on a write when the account is writable
                if l.data_off.is_empty() {
                    MM_INPUT + l.total
                } else {
                    let i = self.s.below(l.data_off.len() as u64) as usize;
                    let len = self.c.accts[i].data.len() as u64;
                    MM_INPUT + l.data_off[i] + len + self.s.below(10240 + 16).saturating_sub(8)
                }
            }
            5 => {
                // an account's data, writable or not
                if l.data_off.is_empty() { MM_INPUT } else {
                    let i = self.s.below(l.data_off.len() as u64) as usize;
                    MM_INPUT + l.data_off[i] + self.s.below(self.c.accts[i].data.len() as u64 + 1)
                }
            }
            6 => MM_INPUT + self.s.below(l.total + 64), // headers, padding, anything in the input region
            7 => MM_INPUT + l.total - size + k,
            8 => *self.s.pick(&[0, 1, 8, 0x1_0000_0000 - 1, MM_STACK - 1, MM_HEAP - 1, MM_INPUT - 1, 0x5_0000_0000, 0x6_0000_0000, u64::MAX, u64::MAX - 15, u64::MAX - 31, 1 << 63]),
            9 => MM_STACK - self.s.below(8192) - 1, // just below the stack: a stack frame "-1"
            10 => MM_STACK + STACK_SIZE + self.s.below(1 << 20),
            11 => MM_HEAP + self.c.heap_max + self.s.below(1 << 20),
            12 => if w { ro + self.s.below(64) } else { 0x5_0000_0000 + self.s.below(1 << 30) },
            13 => (self.s.u64() & 0x7_ffff_ffff) | self.s.below(4) << 32,
            _ => interesting64(self.s),
        }
    }

    pub fn generate(env: &Env, s: &mut dyn Src) -> Case {
        let mut g = Gen { s, c: Case::default(), layout: None };
        g.environment(env);
        g.layout = Some(mem::layout(&g.c));
        g.call();
        g.c
    }

    fn environment(&mut self, env: &Env) {
        let s = &mut *self.s;
        let c = &mut self.c;
        c.sbpf = s.below(4) as u32;
        c.loader = b58(*s.pick(&[LOADER_V1, LOADER_V1, LOADER_V2, LOADER_V3, LOADER_V3, LOADER_V3, LOADER_V4, NATIVE]));
        s.fill(&mut c.program_id);
        c.program_id[0] |= 0x80; // never equal to an account address below, nor to a sysvar
        c.heap_max = match s.below(8) {
            0 => 0,
            1 => s.below(64),
            2 => HEAP_MAX,
            3 => s.below(HEAP_MAX + 1),
            _ => 32 * 1024,
        };
        c.rodata = vec![0; match s.below(6) { 0 => 0, 1 => s.below(40) as usize, 5 => s.below(4096) as usize, _ => 64 + s.below(1024) as usize }];
        s.fill(&mut c.rodata);
        c.heap = vec![];
        c.stack = vec![];
        if s.chance(1, 40) {
            c.stack = vec![0; STACK_SIZE as usize];
            s.fill(&mut c.stack[STACK_SIZE as usize - 64..]);
        }
        // accounts of the instruction
        let n = match s.below(8) { 0 => 0, 1..=3 => 1, 4 | 5 => 2, 6 => 3, _ => 4 };
        for _ in 0..n {
            let mut a = Acct::default();
            s.fill(&mut a.key);
            // addresses are unique in a transaction: the harnesses disagree on a list that repeats one
            a.key[0] = c.accts.len() as u8;
            a.key[1] = 0xac;
            a.owner = if s.chance(3, 4) { c.program_id } else { let mut o = [0u8; 32]; s.fill(&mut o); o };
            a.lamports = 1 + s.below(1 << 40);
            let len = match s.below(8) { 0 => 0, 1 => s.below(8), 2 => 32 * s.range(1, 13), 7 => s.below(3000), _ => s.below(600) } as usize;
            a.data = vec![0; len];
            s.fill(&mut a.data);
            a.executable = s.chance(1, 16);
            c.accts.push(a);
        }
        let nmeta = if c.accts.is_empty() { 0 } else { c.accts.len() + s.below(3) as usize };
        for k in 0..nmeta {
            let i = if k < c.accts.len() { k } else { s.below(c.accts.len() as u64) as usize };
            c.metas.push((i, s.chance(3, 4), s.chance(1, 3)));
        }
        if c.metas.len() > 1 && s.chance(1, 3) {
            // shuffle a little so duplicates come in other orders
            let a = s.below(c.metas.len() as u64) as usize;
            let b = s.below(c.metas.len() as u64) as usize;
            c.metas.swap(a, b);
        }
        c.instr_data = vec![0; match s.below(4) { 0 => 0, 1 => s.below(64) as usize, _ => 32 + s.below(800) as usize }];
        s.fill(&mut c.instr_data);
        // features: everything Firedancer hardcodes, a random part of the rest, the gate as chosen
        let gate = feature_id(GATE);
        c.features = env.hardcoded.clone();
        let half = s.chance(1, 2);
        for f in &env.supported {
            if *f == gate {
                continue;
            }
            if if half { s.chance(1, 2) } else { s.chance(9, 10) } {
                c.features.push(*f);
            }
        }
        if s.chance(5, 6) {
            c.features.push(gate);
        }
        if env.agave_only_memory_features {
            for f in [VAS, DDM] {
                let id = feature_id(f);
                c.features.retain(|x| *x != id);
                if s.chance(1, 2) {
                    c.features.push(id);
                }
            }
            if !c.has(VAS) {
                c.features.retain(|x| *x != feature_id(DDM));
            }
        }
        c.features.sort_unstable();
        c.features.dedup();
        for r in c.regs.iter_mut() {
            *r = s.u64();
        }
    }

    fn call(&mut self) {
        let params = match self.s.below(20) { 0..=9 => 1, 10..=16 => 0, 17 => self.s.below(4), _ => interesting64(self.s) };
        let endian = match self.s.below(20) { 0..=8 => 0, 9..=17 => 1, 18 => self.s.below(4), _ => interesting64(self.s) };
        let le = endian == 1;
        let (m, other) = {
            let bls = field::from_hex(refhash::BLS_R);
            let bn = field::from_hex(refhash::BN_P);
            if params == 0 || (params > 1 && self.s.chance(1, 2)) { (bn, bls) } else { (bls, bn) }
        };
        let n = match self.s.below(20) { 0 => 0, 1..=6 => self.s.range(1, 3), 7..=16 => self.s.range(1, 12), 17 => 12, _ => 13 };
        let faults = match self.s.below(20) { 0..=6 => 0, 7..=13 => 1, 14..=17 => 2, _ => 1 + self.s.below(5) };
        // which parts get a fault: 0 params 1 endian 2 count 3 budget 4 result 5 descriptors 6 input len 7 input value 8 input place
        let mut f = [false; 9];
        for _ in 0..faults {
            f[self.s.below(9) as usize] = true;
        }
        if f[0] && params <= 1 {
            // keep the chosen modulus but break the value
        }
        let abi0 = self.c.abi_v0();
        let nn = n as usize;
        // descriptors
        let desc_size = 16 * n;
        let (desc_addr, desc_store) = if f[5] && self.s.chance(2, 3) {
            if self.s.chance(1, 2) {
                // misaligned by 1 to 7 bytes, in memory that maps
                let (a, st) = self.good_place(desc_size + 8, false, true);
                let k = self.s.range(1, 7);
                (a + k, st.map(|(s, o)| (s, o + k)))
            } else {
                (self.bad_place(desc_size.max(1), false), None)
            }
        } else {
            { let al = !abi0 || self.s.chance(1, 2); self.good_place(desc_size.max(1), false, al) }
        };
        let mut desc: Vec<(u64, u64)> = vec![];
        let mut placed: Vec<u64> = vec![];
        for i in 0..nn {
            let (bytes, _what) = if f[7] && self.s.chance(1, 2) {
                value(self.s, &m, &other, le)
            } else {
                let mut x = [0u8; 32];
                self.s.fill(&mut x);
                x[0] &= 0x3f;
                if self.s.chance(1, 20) {
                    x = [0; 32];
                }
                let mut v = field::from_be(&x);
                while !field::lt(&v, &m) {
                    v = field::sub(&v, &m);
                }
                (refhash::encode(&v, le).to_vec(), "valid")
            };
            let mut len = 32u64;
            if f[6] && self.s.chance(1, 2) {
                len = *self.s.pick(&[0, 1, 31, 33, 64, 16, 1 << 31, (1 << 32) + 32, (1 << 63) - 1, 1 << 63, u64::MAX, u64::MAX - 31, (1 << 63) + 32]);
                if self.s.chance(1, 4) {
                    len = interesting64(self.s);
                }
            }
            let reuse = i > 0 && self.s.chance(1, 12);
            let addr = if reuse {
                // the same input twice, or overlapping an earlier one
                let j = self.s.below(i as u64) as usize;
                if self.s.chance(1, 2) { desc[j].0 } else { desc[j].0.wrapping_add(self.s.range(1, 31)) }
            } else if f[8] && self.s.chance(1, 2) {
                self.bad_place(len.clamp(1, 64), false)
            } else if self.s.chance(1, 20) {
                // over the descriptor array itself
                desc_addr.wrapping_add(self.s.below(desc_size.max(1)))
            } else {
                let (a, st) = self.good_place(32, false, false);
                if let Some((st, o)) = st {
                    self.write(st, o, &bytes);
                }
                a
            };
            if reuse {
                if let Some((st, o)) = self.store_of(addr, 32) {
                    if self.s.chance(1, 2) {
                        self.write(st, o, &bytes);
                    }
                }
            }
            placed.push(addr);
            desc.push((addr, len));
        }
        // the descriptor table, written last so it survives, unless an input sits on it
        if let Some((st, o)) = desc_store {
            let mut t = vec![];
            for (a, l) in &desc {
                t.extend_from_slice(&a.to_le_bytes());
                t.extend_from_slice(&l.to_le_bytes());
            }
            if !f[5] || self.s.chance(1, 2) {
                self.write(st, o, &t);
            }
        }
        // the result
        let result = if f[4] {
            match self.s.below(4) {
                0 if nn > 0 => {
                    let j = self.s.below(nn as u64) as usize;
                    placed[j].wrapping_add(self.s.below(64)).wrapping_sub(31)
                }
                1 => desc_addr.wrapping_add(self.s.below(desc_size + 32)).wrapping_sub(16),
                _ => self.bad_place(32, true),
            }
        } else if nn > 0 && self.s.chance(1, 10) {
            // over an input, which is fine: inputs are read before the result is written
            placed[self.s.below(nn as u64) as usize]
        } else {
            self.good_place(32, true, false).0
        };
        // the count actually passed
        let mut vals_len = n;
        if f[2] {
            vals_len = match self.s.below(8) {
                0 => n.saturating_sub(1),
                1 => n + 1,
                2 => 13 + self.s.below(4),
                3 => (1 << 32) + self.s.below(13),
                4 => (1 << 60) + self.s.below(13),
                5 => 1 << 61,
                6 => u64::MAX - self.s.below(13),
                _ => interesting64(self.s),
            };
        }
        let price = cost(vals_len.min(13));
        let cu = if f[3] {
            match self.s.below(8) {
                0 => price - 1,
                1 => price,
                2 => price + 1,
                3 => 0,
                4 => self.s.below(price + 2),
                5 => u64::MAX - self.s.below(4),
                6 => self.s.below(1 << 32),
                _ => self.s.u64(),
            }
        } else {
            match self.s.below(4) { 0 => price + self.s.below(100), _ => 1_400_000 }
        };
        let mut params = params;
        if f[0] {
            params = match self.s.below(6) { 0 => 2 + self.s.below(254), 1 => (1u64 << 32) | params, 2 => params | (1u64 << 63), 3 => u64::MAX, 4 => 1u64 << self.s.below(64), _ => interesting64(self.s) };
        }
        let mut endian = endian;
        if f[1] {
            endian = match self.s.below(5) { 0 => 2 + self.s.below(254), 1 => (1u64 << 32) | endian, 2 => u64::MAX, 3 => 1u64 << self.s.below(64), _ => interesting64(self.s) };
        }
        self.c.regs[1] = params;
        self.c.regs[2] = endian;
        self.c.regs[3] = desc_addr;
        self.c.regs[4] = vals_len;
        self.c.regs[5] = result;
        self.c.cu = cu;
    }

    fn store_of(&self, addr: u64, size: u64) -> Option<(Store, u64)> {
        let mut all = vec![Store::Rodata, Store::Stack, Store::Heap, Store::Instr];
        for i in 0..self.c.accts.len() {
            all.push(Store::Acct(i));
        }
        for st in all {
            let (start, len) = self.space(st);
            if addr >= start && addr.wrapping_add(size) <= start + len && addr.checked_add(size).is_some() {
                return Some((st, addr - start));
            }
        }
        None
    }
}
