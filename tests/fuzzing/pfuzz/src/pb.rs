//! The case as a conformance SyscallContext, and the two libraries that run it.

use crate::case::{b58, Case};
use prost::Message;
use protosol::protos::{
    acct_state::DataRepr, AcctState, FeatureSet, FixtureMetadata, InstrAcct, InstrContext, SyscallContext,
    SyscallEffects, SyscallFixture, SyscallInvocation, VmContext,
};

const SYSVAR_OWNER: &str = "Sysvar1111111111111111111111111111111111111";
const RENT: &str = "SysvarRent111111111111111111111111111111111";
const CLOCK: &str = "SysvarC1ock11111111111111111111111111111111";
const EPOCH_SCHEDULE: &str = "SysvarEpochSchedu1e111111111111111111111111";

fn acct(address: [u8; 32], lamports: u64, data: Vec<u8>, executable: bool, owner: [u8; 32]) -> AcctState {
    AcctState { address: address.to_vec(), lamports, executable, owner: owner.to_vec(), data_repr: Some(DataRepr::Data(data)) }
}

pub fn context(c: &Case) -> SyscallContext {
    let mut rent = 3480u64.to_le_bytes().to_vec();
    rent.extend_from_slice(&2.0f64.to_le_bytes());
    rent.push(50);
    let mut clock = vec![];
    for v in [10u64, 0, 0, 1, 0] {
        clock.extend_from_slice(&v.to_le_bytes());
    }
    let mut es = vec![];
    es.extend_from_slice(&432000u64.to_le_bytes());
    es.extend_from_slice(&432000u64.to_le_bytes());
    es.push(0);
    es.extend_from_slice(&0u64.to_le_bytes());
    es.extend_from_slice(&0u64.to_le_bytes());
    let so = b58(SYSVAR_OWNER);
    let mut accounts = vec![
        acct(c.program_id, 1, vec![], true, c.loader),
        acct(b58(RENT), 1, rent, false, so),
        acct(b58(CLOCK), 1, clock, false, so),
        acct(b58(EPOCH_SCHEDULE), 1, es, false, so),
    ];
    for a in &c.accts {
        accounts.push(acct(a.key, a.lamports, a.data.clone(), a.executable, a.owner));
    }
    let instr_accounts = c.metas.iter().map(|(i, w, s)| InstrAcct { index: (4 + i) as u32, is_writable: *w, is_signer: *s }).collect();
    let r = &c.regs;
    SyscallContext {
        vm_ctx: Some(VmContext {
            heap_max: c.heap_max,
            rodata: c.rodata.clone(),
            r0: r[0], r1: r[1], r2: r[2], r3: r[3], r4: r[4], r5: r[5],
            r6: r[6], r7: r[7], r8: r[8], r9: r[9], r10: r[10], r11: r[11],
            sbpf_version: c.sbpf,
            ..Default::default()
        }),
        instr_ctx: Some(InstrContext {
            program_id: c.program_id.to_vec(),
            accounts,
            instr_accounts,
            data: c.instr_data.clone(),
            cu_avail: c.cu,
            features: Some(FeatureSet { features: c.features.clone() }),
        }),
        syscall_invocation: Some(SyscallInvocation { function_name: b"sol_poseidon".to_vec(), heap_prefix: c.heap.clone(), stack_prefix: c.stack.clone() }),
    }
}

pub fn fixture(ctx: &SyscallContext, out: &SyscallEffects) -> Vec<u8> {
    SyscallFixture {
        metadata: Some(FixtureMetadata { fn_entrypoint: "sol_compat_vm_syscall_execute_v1".into() }),
        input: Some(ctx.clone()),
        output: Some(out.clone()),
    }
    .encode_to_vec()
}

type ExecFn = unsafe extern "C" fn(*mut u8, *mut u64, *const u8, u64) -> i32;

pub struct Lib {
    _lib: libloading::Library,
    exec: ExecFn,
    out: Vec<u8>,
    pub name: String,
}

#[repr(C)]
struct Features {
    struct_size: u64,
    hardcoded: *const u64,
    hardcoded_cnt: u64,
    supported: *const u64,
    supported_cnt: u64,
}

impl Lib {
    pub fn load(path: &str) -> Lib {
        unsafe {
            let lib = libloading::Library::new(path).unwrap_or_else(|e| panic!("load {path}: {e}"));
            if let Ok(init) = lib.get::<unsafe extern "C" fn(i32)>(b"sol_compat_init") {
                init(5);
            }
            let exec: ExecFn = *lib.get::<ExecFn>(b"sol_compat_vm_syscall_execute_v1").unwrap();
            Lib { _lib: lib, exec, out: vec![0u8; 4 << 20], name: path.to_string() }
        }
    }
    /// (hardcoded, supported) feature prefixes, if the library reports them
    pub fn features(&self) -> Option<(Vec<u64>, Vec<u64>)> {
        unsafe {
            let f = self._lib.get::<unsafe extern "C" fn() -> *const Features>(b"sol_compat_get_features_v1").ok()?;
            let f = &*f();
            let h = std::slice::from_raw_parts(f.hardcoded, f.hardcoded_cnt as usize).to_vec();
            let s = std::slice::from_raw_parts(f.supported, f.supported_cnt as usize).to_vec();
            Some((h, s))
        }
    }
    pub fn run_raw(&mut self, input: &[u8]) -> Option<Vec<u8>> {
        let mut sz = self.out.len() as u64;
        let ok = unsafe { (self.exec)(self.out.as_mut_ptr(), &mut sz, input.as_ptr(), input.len() as u64) };
        if ok == 0 { None } else { Some(self.out[..sz as usize].to_vec()) }
    }
    pub fn run(&mut self, input: &[u8]) -> Option<SyscallEffects> {
        let mut sz = self.out.len() as u64;
        let ok = unsafe { (self.exec)(self.out.as_mut_ptr(), &mut sz, input.as_ptr(), input.len() as u64) };
        if ok == 0 {
            return None;
        }
        SyscallEffects::decode(&self.out[..sz as usize]).ok()
    }
}
