//! The virtual machine's memory as a program sees it during one syscall: the regions, their
//! contents, which are writable, and how an account grows on a write past its data.
//! Built from the rules of the runtime (input serialization, memory mapping), so that the
//! model can say what every byte is after a call.

use crate::case::{self, Case, MM_HEAP, MM_INPUT, MM_PROGRAM, MM_RODATA_V3, MM_STACK, STACK_SIZE};

pub const MAX_PERMITTED_DATA_INCREASE: u64 = 10240;
pub const MAX_ACCOUNT_DATA_LEN: u64 = 10 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct Layout {
    pub image: Vec<u8>,
    pub total: u64,
    /// per unique account: offset of its data in the input region
    pub data_off: Vec<u64>,
    pub can_change: Vec<bool>,
    pub instr_data_off: u64,
    /// regions when virtual_address_space_adjustments is on:
    /// (offset, len, reserved address space, writable, account that may grow)
    pub cuts: Vec<(u64, u64, u64, bool, Option<usize>)>,
}

pub fn layout(c: &Case) -> Layout {
    let abi0 = c.abi_v0();
    let n = c.accts.len();
    let mut writable = vec![false; n];
    let mut signer = vec![false; n];
    for (i, w, s) in &c.metas {
        writable[*i] |= *w;
        signer[*i] |= *s;
    }
    let can_change: Vec<bool> = (0..n).map(|i| writable[i] && c.accts[i].owner == c.program_id).collect();
    let mut img: Vec<u8> = vec![];
    img.extend_from_slice(&(c.metas.len() as u64).to_le_bytes());
    let mut first: Vec<Option<usize>> = vec![None; n];
    let mut marker: Vec<u64> = vec![];
    let mut data_off = vec![0u64; n];
    let mut slots: Vec<(u64, u64, u64, usize)> = vec![];
    for (k, (i, _, _)) in c.metas.iter().enumerate() {
        let i = *i;
        if let Some(f) = first[i] {
            marker.push(marker[f]);
            img.push(f as u8);
            if !abi0 {
                img.extend_from_slice(&[0; 7]);
            }
            continue;
        }
        first[i] = Some(k);
        marker.push(img.len() as u64);
        let a = &c.accts[i];
        let len = a.data.len() as u64;
        if abi0 {
            img.extend_from_slice(&[0xff, signer[i] as u8, writable[i] as u8]);
            img.extend_from_slice(&a.key);
            img.extend_from_slice(&a.lamports.to_le_bytes());
            img.extend_from_slice(&len.to_le_bytes());
            data_off[i] = img.len() as u64;
            slots.push((img.len() as u64, len, len, i));
            img.extend_from_slice(&a.data);
            img.extend_from_slice(&a.owner);
            img.push(a.executable as u8);
            img.extend_from_slice(&u64::MAX.to_le_bytes());
        } else {
            img.extend_from_slice(&[0xff, signer[i] as u8, writable[i] as u8, a.executable as u8, 0, 0, 0, 0]);
            img.extend_from_slice(&a.key);
            img.extend_from_slice(&a.owner);
            img.extend_from_slice(&a.lamports.to_le_bytes());
            img.extend_from_slice(&len.to_le_bytes());
            data_off[i] = img.len() as u64;
            slots.push((img.len() as u64, len, len + MAX_PERMITTED_DATA_INCREASE, i));
            img.extend_from_slice(&a.data);
            img.resize(img.len() + MAX_PERMITTED_DATA_INCREASE as usize + ((8 - len % 8) % 8) as usize, 0);
            img.extend_from_slice(&u64::MAX.to_le_bytes());
        }
    }
    img.extend_from_slice(&(c.instr_data.len() as u64).to_le_bytes());
    let instr_data_off = img.len() as u64;
    img.extend_from_slice(&c.instr_data);
    img.extend_from_slice(&c.program_id);
    if !abi0 && c.has(case::DAP) {
        let pad = (8 - img.len() % 8) % 8;
        img.resize(img.len() + pad, 0);
        for m in &marker {
            img.extend_from_slice(&(MM_INPUT + m).to_le_bytes());
        }
    }
    let total = img.len() as u64;
    let mut cuts = vec![];
    let mut cur = 0u64;
    for (off, len, reserved, i) in slots {
        cuts.push((cur, off - cur, off - cur, true, None));
        if reserved > 0 {
            let grow = can_change[i] && reserved > len;
            cuts.push((off, len, reserved, can_change[i], if grow { Some(i) } else { None }));
        }
        cur = off + reserved;
    }
    cuts.push((cur, total - cur, total - cur, true, None));
    Layout { image: img, total, data_off, can_change, instr_data_off, cuts }
}

#[derive(Clone, Debug)]
pub struct Region {
    pub start: u64,
    pub bytes: Vec<u8>,
    pub writable: bool,
    pub grow: bool,
    pub input: bool,
}

#[derive(Clone, Debug)]
pub struct Mem {
    pub regions: Vec<Region>, // sorted by start
    pub aligned_mapping: bool,
    pub sbpf: u32,
    pub resize_delta: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fault {
    /// an access violation at this address; true if it counts as a stack frame
    Access(u64, bool),
    Unaligned,
}

impl Mem {
    pub fn new(c: &Case, l: &Layout) -> Mem {
        let mut regions = vec![];
        let ro = if c.sbpf >= 3 { MM_RODATA_V3 } else { MM_PROGRAM };
        regions.push(Region { start: ro, bytes: c.rodata.clone(), writable: false, grow: false, input: false });
        let mut stack = c.stack.clone();
        stack.resize(STACK_SIZE as usize, 0);
        regions.push(Region { start: MM_STACK, bytes: stack, writable: true, grow: false, input: false });
        let mut heap = c.heap.clone();
        heap.resize(c.heap_max as usize, 0);
        regions.push(Region { start: MM_HEAP, bytes: heap, writable: true, grow: false, input: false });
        let vas = c.has(case::VAS);
        if !vas {
            regions.push(Region { start: MM_INPUT, bytes: l.image.clone(), writable: true, grow: false, input: true });
        } else {
            for (off, len, _reserved, w, g) in &l.cuts {
                let b = l.image[*off as usize..(*off + *len) as usize].to_vec();
                regions.push(Region { start: MM_INPUT + off, bytes: b, writable: *w, grow: g.is_some(), input: true });
            }
        }
        regions.sort_by_key(|r| r.start);
        Mem { regions, aligned_mapping: !vas, sbpf: c.sbpf, resize_delta: 0 }
    }

    fn find(&self, vaddr: u64) -> Option<usize> {
        if self.aligned_mapping {
            let idx = vaddr >> 32;
            return self.regions.iter().position(|r| r.start >> 32 == idx && r.start == idx << 32);
        }
        let mut best = None;
        for (k, r) in self.regions.iter().enumerate() {
            if r.start <= vaddr {
                best = Some(k);
            }
        }
        best
    }

    fn fits(r: &Region, vaddr: u64, len: u64) -> bool {
        if vaddr < r.start {
            return false;
        }
        let b = vaddr - r.start;
        match b.checked_add(len) {
            Some(e) => e <= r.bytes.len() as u64,
            None => false,
        }
    }

    fn violation(&self, vaddr: u64) -> Fault {
        let frame = (vaddr as i64).saturating_sub(MM_STACK as i64) / 4096;
        let manual_bump = self.sbpf == 1 || self.sbpf == 2;
        Fault::Access(vaddr, !manual_bump && (-1..=64).contains(&frame))
    }

    /// translate for reading; returns the offset in the region
    pub fn load(&self, vaddr: u64, len: u64) -> Result<(usize, usize), Fault> {
        match self.find(vaddr) {
            Some(k) if Self::fits(&self.regions[k], vaddr, len) => Ok((k, (vaddr - self.regions[k].start) as usize)),
            _ => Err(self.violation(vaddr)),
        }
    }

    /// translate for writing; may grow an account, as the runtime does on a write past its data
    pub fn store(&mut self, vaddr: u64, len: u64) -> Result<(usize, usize), Fault> {
        let Some(k) = self.find(vaddr) else { return Err(self.violation(vaddr)) };
        if self.regions[k].writable && Self::fits(&self.regions[k], vaddr, len) {
            return Ok((k, (vaddr - self.regions[k].start) as usize));
        }
        if self.regions[k].grow {
            let start = self.regions[k].start;
            let max_len = self.regions.get(k + 1).map_or(u64::MAX, |n| n.start).saturating_sub(start);
            let requested = vaddr.saturating_add(len).saturating_sub(start);
            let old = self.regions[k].bytes.len() as u64;
            if requested <= max_len && requested > old {
                let remaining = (20 * 1024 * 1024u64).saturating_sub(self.resize_delta);
                let new_len = max_len.min(MAX_ACCOUNT_DATA_LEN).min(old.saturating_add(remaining));
                if requested <= new_len {
                    self.resize_delta += new_len - old;
                    self.regions[k].bytes.resize(new_len as usize, 0);
                }
            }
            if self.regions[k].writable && Self::fits(&self.regions[k], vaddr, len) {
                return Ok((k, (vaddr - self.regions[k].start) as usize));
            }
        }
        Err(self.violation(vaddr))
    }

    pub fn read(&self, k: usize, off: usize, len: usize) -> &[u8] {
        &self.regions[k].bytes[off..off + len]
    }

    pub fn region_of(&self, vaddr: u64) -> Option<&Region> {
        self.find(vaddr).map(|k| &self.regions[k])
    }
}
