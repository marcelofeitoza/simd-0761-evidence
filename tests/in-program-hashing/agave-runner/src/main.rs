//! ipnt-agave-runner <program.so> <workspace.bin> <ix data hex> <interpreter|jit> <on|off|default>
//!
//! Runs the program once with one writable account (the workspace) in Agave's program runtime:
//! the same steps as `agave-ledger-tool program run` (Agave 5426d0ee), except the feature set:
//!   on      SVMFeatureSet::all_enabled()
//!   off     all_enabled() with enable_big_mod_exp_syscall = false (the SIMD-0529 gate closed)
//!   default SVMFeatureSet::default(), what the ledger tool uses (every feature off)
//! Prints: result, units consumed (the VM's instruction meter, which also carries every syscall
//! charge), return data (hex), log lines, and wall time.
use {
    solana_account::AccountSharedData,
    solana_program_runtime::{
        abi::ABI,
        create_vm,
        invoke_context::{BpfAllocator, InvokeContext},
        memory_context::MemoryContext,
        program_cache::{
            entry::{ProgramCacheEntry, ProgramCacheEntryType},
            env::ProgramRuntimeEnvironment,
            metrics::LoadProgramMetrics,
        },
        serialization::{serialize_parameters, SerializationResult},
        with_mock_invoke_context_with_feature_set,
    },
    solana_pubkey::Pubkey,
    solana_sbpf::{
        ebpf::{MM_HEAP_START, MM_INPUT_START, MM_RODATA_START, MM_STACK_START},
        elf::Executable,
        memory_region::{MemoryMapping, MemoryRegion},
        vm::{CallFrame, ContextObject, ExecutionMode},
    },
    solana_sdk_ids::{bpf_loader_upgradeable, native_loader},
    solana_svm_feature_set::SVMFeatureSet,
    solana_syscalls::create_program_runtime_environment,
    solana_transaction_context::instruction_accounts::InstructionAccount,
    std::time::Instant,
};

fn hex(b: &[u8]) -> String {
    b.iter().map(|v| format!("{v:02x}")).collect()
}
fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let elf = std::fs::read(&a[1]).unwrap();
    let ws = std::fs::read(&a[2]).unwrap();
    let ix = unhex(&a[3]);
    let jit = a[4] == "jit";
    let mut fs = SVMFeatureSet::all_enabled();
    match a[5].as_str() {
        "on" => {}
        "off" => fs.enable_big_mod_exp_syscall = false,
        "default" => fs = SVMFeatureSet::default(),
        x => panic!("features: {x}"),
    }
    let feature_set = &fs;
    let program_id = Pubkey::new_unique();
    let ws_key = Pubkey::new_unique();
    let loader_id = bpf_loader_upgradeable::id();
    let mut ws_acc = AccountSharedData::new(1_000_000_000, ws.len(), &program_id);
    ws_acc.set_data_from_slice(&ws);
    let transaction_accounts = vec![
        (ws_key, ws_acc),
        (loader_id, AccountSharedData::new(0, 0, &native_loader::id())),
        (program_id, AccountSharedData::new(0, 0, &loader_id)),
    ];
    with_mock_invoke_context_with_feature_set!(invoke_context, transaction_context, feature_set, transaction_accounts);
    invoke_context
        .transaction_context
        .configure_top_level_instruction_for_tests(2, vec![InstructionAccount::new(0, false, true)], ix)
        .unwrap();
    invoke_context.push().unwrap();
    let SerializationResult { parameter_bytes, regions, accounts_metadata: account_lengths, instruction_data_offset, .. } = serialize_parameters(
        &invoke_context.transaction_context.get_current_instruction_context().unwrap(),
        ABI::V1,
        false,
        false,
        false,
    )
    .unwrap();
    if std::env::var("IPNT_DUMP").is_ok() {
        let pb: &[u8] = parameter_bytes.as_slice();
        println!("input header: {}", hex(&pb[..pb.len().min(112)]));
    }
    let regions = [MemoryRegion::new_empty(MM_RODATA_START), MemoryRegion::new_empty(MM_STACK_START), MemoryRegion::new_empty(MM_HEAP_START)]
        .into_iter()
        .chain(regions)
        .collect();
    let env = create_program_runtime_environment(invoke_context.get_feature_set(), invoke_context.get_compute_budget(), false, false).unwrap();
    let mut metrics = LoadProgramMetrics { program_id: program_id.to_string(), ..LoadProgramMetrics::default() };
    let loaded = match ProgramCacheEntry::load(&loader_id, ProgramRuntimeEnvironment::clone(&env), 0, &elf, &mut metrics) {
        Ok(p) => p,
        Err(e) => {
            println!("result: load failed: {e:?}");
            return;
        }
    };
    #[allow(unused_mut)]
    let mut exe = match loaded.program {
        ProgramCacheEntryType::Loaded(p) => p,
        _ => unreachable!(),
    };
    if jit {
        exe.jit_compile().unwrap();
    }
    let exe: Executable<InvokeContext<'_, '_>> = unsafe { std::mem::transmute(exe) };
    let heap_size = invoke_context.get_compute_budget().heap_size;
    let vasa = invoke_context.get_feature_set().virtual_address_space_adjustments;
    let adm = invoke_context.get_feature_set().account_data_direct_mapping;
    let memory_mapping = unsafe {
        MemoryMapping::new_uninitialized(regions, exe.get_config(), exe.get_sbpf_version(), invoke_context.transaction_context.access_violation_handler(vasa, adm))
    };
    invoke_context
        .memory_contexts
        .set_memory_context_abi_v1(MemoryContext::new(BpfAllocator::new(heap_size as u64), account_lengths, memory_mapping))
        .unwrap();
    let remaining_before = invoke_context.get_remaining();
    let (mut vm, _stack, _heap) = unsafe {
        create_vm!(vm, &exe, &mut invoke_context,);
        vm.unwrap()
    };
    let mut mode = if jit { ExecutionMode::Jit } else { ExecutionMode::Interpreted };
    let mut frames = if jit { vec![] } else { vec![CallFrame::default(); exe.get_config().max_call_depth] };
    vm.registers[1] = MM_INPUT_START;
    vm.registers[2] = instruction_data_offset as u64;
    let t = Instant::now();
    let (count, result) = vm.execute_program(&exe, &mut mode, &mut frames);
    let dt = t.elapsed();
    drop(vm);
    let remaining_after = invoke_context.get_remaining();
    let (_, rd) = invoke_context.transaction_context.get_return_data();
    let rd = hex(rd);
    let log = invoke_context.get_log_collector().unwrap().borrow().get_recorded_content().to_vec();
    println!("result: {result:?}");
    println!("units consumed (instruction meter): {count}");
    println!("units consumed (compute meter before - after): {}", remaining_before.saturating_sub(remaining_after));
    println!("return data: {rd}");
    for l in log {
        println!("log: {l}");
    }
    println!("wall time: {} us", dt.as_micros());
}
