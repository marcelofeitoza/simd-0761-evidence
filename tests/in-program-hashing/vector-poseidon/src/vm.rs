//! Runs a program in the interpreter of one of the two prototypes and returns the compute units.
macro_rules! vm {
    ($module:ident, $krate:ident) => {
        pub mod $module {
            use std::{ptr::NonNull, sync::Arc};
            use $krate::{
                aligned_memory::AlignedMemory,
                ebpf,
                elf::Executable,
                memory_region::{MemoryMapping, MemoryRegion},
                program::{BuiltinProgram, FunctionRegistry, SBPFVersion},
                verifier::RequisiteVerifier,
                vm::{CallFrame, Config, ContextObject, EbpfVm, ExecutionMode},
            };
            struct Ctx {
                remaining: u64,
                mapping: MemoryMapping,
            }
            impl ContextObject for Ctx {
                fn consume(&mut self, amount: u64) {
                    self.remaining = self.remaining.saturating_sub(amount);
                }
                fn get_remaining(&self) -> u64 {
                    self.remaining
                }
                fn active_mapping_ptr(&mut self) -> NonNull<MemoryMapping> {
                    NonNull::from_mut(&mut self.mapping)
                }
            }
            /// `memory` is one writable region. The program starts with r1 = its address plus `r1_offset`
            /// and r2 = `r2`. Returns the compute units, or the error.
            pub fn run(code: &[u64], memory: &mut [u8], r1_offset: u64, r2: u64, budget: u64) -> Result<u64, String> {
                run_gate(code, memory, r1_offset, r2, budget, true)
            }
            /// the same, with the prototype's own switch for the vector instructions (the "gate")
            pub fn run_gate(code: &[u64], memory: &mut [u8], r1_offset: u64, r2: u64, budget: u64, vector_ops: bool) -> Result<u64, String> {
                let config = Config { enable_vector_ops: vector_ops, aligned_memory_mapping: true, ..Config::default() };
                let loader = Arc::new(BuiltinProgram::<Ctx>::new_loader(config));
                let bytes: Vec<u8> = code.iter().flat_map(|w| w.to_le_bytes()).collect();
                let exe = Executable::from_text_bytes(&bytes, loader, SBPFVersion::V3, FunctionRegistry::default())
                    .map_err(|e| format!("load: {e:?}"))?;
                exe.verify::<RequisiteVerifier>().map_err(|e| format!("verify: {e:?}"))?;
                let config = exe.get_config();
                let mut stack = AlignedMemory::<{ ebpf::HOST_ALIGN }>::zero_filled(config.stack_size());
                let mut heap = AlignedMemory::<{ ebpf::HOST_ALIGN }>::zero_filled(32 * 1024);
                let regions = vec![
                    exe.get_ro_region(),
                    MemoryRegion::new(&raw mut *stack.as_slice_mut(), ebpf::MM_STACK_START),
                    MemoryRegion::new(&raw mut *heap.as_slice_mut(), ebpf::MM_HEAP_START),
                    MemoryRegion::new(&raw mut memory[..], ebpf::MM_INPUT_START),
                ];
                let mut ctx = Ctx {
                    remaining: budget,
                    // SAFETY: the regions outlive the mapping
                    mapping: unsafe { MemoryMapping::new(regions, config, exe.get_sbpf_version()) }.map_err(|e| format!("{e:?}"))?,
                };
                let mut frames = vec![CallFrame::default(); config.max_call_depth];
                let mut vm = EbpfVm::new(exe.get_loader().clone(), exe.get_sbpf_version(), &mut ctx, stack.len());
                vm.registers[1] = ebpf::MM_INPUT_START + r1_offset;
                vm.registers[2] = r2;
                let (cu, result) = vm.execute_program(&exe, &mut ExecutionMode::Interpreted, &mut frames);
                Result::from(result).map_err(|e| format!("{e:?}"))?;
                Ok(cu)
            }
        }
    };
}
vm!(now, sbpf_now);
vm!(wide, sbpf_wide);
