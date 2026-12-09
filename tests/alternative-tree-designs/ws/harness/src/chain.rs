//! COPIED from simd-poseidon-bls-e2e/harness/src/chain.rs; changed: `Chain::new` takes the set of
//! ACTIVE features (for example mainnet's, read by tools/mainnet-all-features.sh) instead of
//! "everything but"; the test key labels; `account` returns the whole account.
//!
//! The transaction-level harness: a real Agave `Bank` (solana-runtime 4.4.2, built against the
//! prototype's four patched crates) fed with SERIALIZED, SIGNED transactions.
//!
//! Path of every transaction (`Chain::send_wire`), all inside the Bank's own code:
//!   wire bytes
//!     -> agave_transaction_view (parse)
//!     -> Bank::verify_transaction(FullVerification): size limit of the packet (1,232 bytes for
//!        legacy and v0), sanitisation, ed25519 signature check of every signer
//!     -> Bank::prepare_sanitized_batch (account locks)
//!     -> Bank::load_execute_and_commit_transactions: blockhash age, fee payer, compute budget
//!        instruction, account loading, the loader-v3 program in the sBPF VM, commit, fee
//! The setup mirrors solana-program-test 4.4.2 (`ProgramTest::setup_bank`, `warp_to_slot`); that
//! crate itself is not used because its BanksServer path skips the signature check.
//!
//! This is a Bank in a process. It is not a validator, there is no network, no leader schedule,
//! no vote, no block production and no fee market.
use agave_feature_set::FeatureSet;
use agave_transaction_view::transaction_view::UnsanitizedTransactionView;
use solana_account::{AccountSharedData, ReadableAccount, WritableAccount};
use solana_accounts_db::accounts_db::ACCOUNTS_DB_CONFIG_FOR_TESTING;
use solana_cluster_type::ClusterType;
use solana_compute_budget::compute_budget::ComputeBudget;
use solana_fee_calculator::FeeRateGovernor;
use solana_hash::Hash;
use solana_keypair::Keypair;
use solana_pubkey::Pubkey;
use solana_rent::Rent;
use solana_runtime::{
    bank::Bank,
    bank_forks::BankForks,
    genesis_utils::create_genesis_config_with_leader_ex,
    runtime_config::RuntimeConfig,
};
use solana_signer::Signer;
use solana_svm::transaction_processor::ExecutionRecordingConfig;
use solana_svm_timings::ExecuteTimings;
use solana_transaction::{Transaction, TransactionVerificationMode};
use std::sync::{Arc, RwLock};

pub const LAMPORTS_PER_SOL: u64 = 1_000_000_000;
/// what the Bank charges per signature in this harness (the genesis fee rate governor below)
pub const LAMPORTS_PER_SIGNATURE: u64 = 5_000;

pub struct Chain {
    pub forks: Arc<RwLock<BankForks>>,
    pub payer: Keypair,
}

/// What happened to one transaction.
#[derive(Debug, Clone)]
pub struct Outcome {
    pub wire_len: usize,
    /// `Some(error)` when the transaction was refused BEFORE execution (parse, size, signature,
    /// sanitisation, blockhash, fee payer): nothing was executed and no fee was charged.
    pub refused: Option<String>,
    /// `Some(error)` when it was executed, failed and was committed as failed (fee charged, no
    /// account change besides the fee).
    pub failed: Option<String>,
    pub cu: u64,
    pub fee: u64,
    pub logs: Vec<String>,
}
impl Outcome {
    pub fn ok(&self) -> bool {
        self.refused.is_none() && self.failed.is_none()
    }
    pub fn error(&self) -> String {
        match (&self.refused, &self.failed) {
            (Some(e), _) => format!("refused before execution: {e}"),
            (_, Some(e)) => format!("executed and failed: {e}"),
            _ => "ok".to_string(),
        }
    }
}

fn keypair(label: &str) -> Keypair {
    use sha2::{Digest, Sha256};
    let seed: [u8; 32] = Sha256::digest(label.as_bytes()).into();
    Keypair::new_from_array(seed)
}
/// Deterministic test keypair from a label. Test keys only.
pub fn test_keypair(label: &str) -> Keypair {
    keypair(&format!("in-program-tricks test key: {label}"))
}

/// The two accounts of a loader-v3 (upgradeable loader) program holding `elf`, as they look after
/// a deployment in slot 0 with no upgrade authority. Byte layout of `UpgradeableLoaderState`:
/// Program = u32 LE 2 + programdata address; ProgramData = u32 LE 3 + u64 LE slot + Option<Pubkey>.
pub fn program_accounts(program_id: &Pubkey, elf: &[u8], rent: &Rent) -> Vec<(Pubkey, AccountSharedData)> {
    let loader = solana_sdk_ids::bpf_loader_upgradeable::id();
    let (programdata, _) = Pubkey::find_program_address(&[program_id.as_ref()], &loader);
    let mut prog = 2u32.to_le_bytes().to_vec();
    prog.extend_from_slice(programdata.as_ref());
    let mut data = 3u32.to_le_bytes().to_vec();
    data.extend_from_slice(&0u64.to_le_bytes());
    data.push(0); // upgrade authority: None
    data.extend_from_slice(&[0u8; 32]);
    assert_eq!(data.len(), 45);
    data.extend_from_slice(elf);
    let mut a = AccountSharedData::default();
    a.set_lamports(rent.minimum_balance(prog.len()));
    a.set_owner(loader);
    a.set_data_from_slice(&prog);
    a.set_executable(true);
    let mut b = AccountSharedData::default();
    b.set_lamports(rent.minimum_balance(data.len()));
    b.set_owner(loader);
    b.set_data_from_slice(&data);
    vec![(*program_id, a), (programdata, b)]
}

impl Chain {
    /// A new chain: genesis with exactly the features in `active` active (every other feature this
    /// Agave knows is inactive), 5,000 lamports per signature, default rent, the given programs
    /// placed as loader-v3 programs, then one child bank so that transactions run in slot 1.
    pub fn new(active: &[Pubkey], programs: &[(Pubkey, Vec<u8>)]) -> Chain {
        Self::new_priced(active, programs, None)
    }

    /// As `new`, with the price of `sol_poseidon` set to a * n^2 + c compute units for n inputs
    /// (`RuntimeConfig::compute_budget`, the Bank's own override; nothing else of the cost table
    /// changes). None keeps Agave's default (a = 61, c = 542).
    pub fn new_priced(active: &[Pubkey], programs: &[(Pubkey, Vec<u8>)], poseidon: Option<(u64, u64)>) -> Chain {
        let rent = Rent::default();
        let payer = test_keypair("payer");
        let mut feature_set = FeatureSet::all_enabled();
        for f in agave_feature_set::FEATURE_NAMES.keys() {
            if !active.contains(f) {
                feature_set.deactivate(f);
            }
        }
        let genesis_config = create_genesis_config_with_leader_ex(
            1_000_000 * LAMPORTS_PER_SOL,
            &payer.pubkey(),
            &test_keypair("validator").pubkey(),
            &test_keypair("vote").pubkey(),
            &test_keypair("stake").pubkey(),
            None,
            1_000_010 * LAMPORTS_PER_SOL,
            890_880,
            FeeRateGovernor { lamports_per_signature: LAMPORTS_PER_SIGNATURE, ..FeeRateGovernor::default() },
            rent.clone(),
            ClusterType::Development,
            &feature_set,
            vec![],
        );
        let runtime_config = match poseidon {
            None => RuntimeConfig::default(),
            Some((a, c)) => RuntimeConfig {
                compute_budget: Some(ComputeBudget { poseidon_cost_coefficient_a: a, poseidon_cost_coefficient_c: c, ..ComputeBudget::new_with_defaults(feature_set.is_active(&agave_feature_set::raise_cpi_nesting_limit_to_8::id())) }),
                ..RuntimeConfig::default()
            },
        };
        let bank = Bank::new_from_genesis(&genesis_config, Arc::new(runtime_config), Vec::default(), None, ACCOUNTS_DB_CONFIG_FOR_TESTING, None, None, Arc::default(), None, None);
        for (id, elf) in programs {
            for (address, account) in program_accounts(id, elf, &rent) {
                bank.store_account(&address, &account);
            }
        }
        bank.set_capitalization_for_tests(bank.calculate_capitalization_for_tests());
        bank.fill_bank_with_ticks_for_tests();
        let forks = BankForks::new_rw_arc(bank);
        let chain = Chain { forks, payer };
        chain.next_slot();
        chain
    }

    pub fn bank(&self) -> Arc<Bank> {
        self.forks.read().unwrap().working_bank()
    }
    pub fn blockhash(&self) -> Hash {
        self.bank().last_blockhash()
    }
    pub fn slot(&self) -> u64 {
        self.bank().slot()
    }
    pub fn epoch(&self) -> u64 {
        self.bank().epoch()
    }

    /// Freeze the working bank and open its child in the next slot.
    pub fn next_slot(&self) {
        let bank = self.bank();
        bank.fill_bank_with_ticks_for_tests();
        bank.freeze();
        let child = Bank::new_from_parent(bank.clone(), *bank.leader(), bank.slot() + 1);
        self.forks.write().unwrap().insert(child);
    }

    /// Jump the working bank to `slot` (same steps as solana-program-test's `warp_to_slot`).
    pub fn warp_to_slot(&self, slot: u64) {
        let bank = self.bank();
        bank.fill_bank_with_ticks_for_tests();
        assert!(slot > bank.slot());
        let pre = slot - 1;
        let parent = if pre == bank.slot() {
            bank.freeze();
            bank.clone()
        } else {
            let warped = Bank::warp_from_parent(bank.clone(), *bank.leader(), pre);
            self.forks.write().unwrap().insert(warped).clone_without_scheduler()
        };
        self.forks.write().unwrap().set_root(pre, None, Some(pre));
        let child = Bank::new_from_parent(parent, *bank.leader(), slot);
        self.forks.write().unwrap().insert(child);
    }

    pub fn account_data(&self, address: &Pubkey) -> Option<Vec<u8>> {
        self.bank().get_account(address).map(|a| a.data().to_vec())
    }
    pub fn balance(&self, address: &Pubkey) -> u64 {
        self.bank().get_balance(address)
    }
    /// Direct account write into the working bank (NOT a transaction). Used only for the
    /// feature account of the prototype's placeholder feature id, for which nobody holds a key.
    pub fn store_account(&self, address: &Pubkey, account: &AccountSharedData) {
        self.bank().store_account(address, account);
    }

    /// The legacy wire format: what a client would put in a packet.
    pub fn wire(tx: &Transaction) -> Vec<u8> {
        bincode::serialize(tx).unwrap()
    }

    pub fn send(&self, tx: &Transaction) -> Outcome {
        self.send_wire(Self::wire(tx))
    }

    /// Verify, execute and commit one serialized transaction in the working bank.
    pub fn send_wire(&self, wire: Vec<u8>) -> Outcome {
        let wire_len = wire.len();
        let refuse = |e: String| Outcome { wire_len, refused: Some(e), failed: None, cu: 0, fee: 0, logs: vec![] };
        let bank = self.bank();
        let view = match UnsanitizedTransactionView::try_new_unsanitized(Arc::new(wire)) {
            Ok(v) => v,
            Err(e) => return refuse(format!("transaction view: {e:?}")),
        };
        let tx = match bank.verify_transaction(view, TransactionVerificationMode::FullVerification) {
            Ok(t) => t,
            Err(e) => return refuse(format!("{e:?}")),
        };
        let batch = bank.prepare_sanitized_batch(std::slice::from_ref(&tx));
        let recording = ExecutionRecordingConfig { enable_cpi_recording: false, enable_log_recording: true, enable_return_data_recording: true, enable_transaction_balance_recording: false };
        let (mut results, _) = bank.load_execute_and_commit_transactions(&batch, recording, &mut ExecuteTimings::default(), Some(1_000_000));
        match results.remove(0) {
            Err(e) => refuse(format!("{e:?}")),
            Ok(c) => Outcome { wire_len, refused: None, failed: c.status.as_ref().err().map(|e| format!("{e:?}")), cu: c.executed_units, fee: c.fee_details.total_fee(), logs: c.log_messages.unwrap_or_default() },
        }
    }

    /// Simulate one serialized transaction on the working bank without committing (what a wallet
    /// does to choose a compute unit limit). Returns (error, compute units, logs).
    pub fn simulate(&self, tx: &Transaction) -> (Option<String>, u64, Vec<String>) {
        let bank = self.bank();
        let view = match UnsanitizedTransactionView::try_new_unsanitized(Arc::new(Self::wire(tx))) {
            Ok(v) => v,
            Err(e) => return (Some(format!("transaction view: {e:?}")), 0, vec![]),
        };
        let tx = match bank.verify_transaction(view, TransactionVerificationMode::FullVerification) {
            Ok(t) => t,
            Err(e) => return (Some(format!("{e:?}")), 0, vec![]),
        };
        let r = bank.simulate_transaction_unchecked(&tx, false);
        (r.result.err().map(|e| format!("{e:?}")), r.units_consumed, r.logs)
    }
}
