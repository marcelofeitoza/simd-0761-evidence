//! The end-to-end program's flow as transactions: create a tree, verify a Groth16 proof and append two leaves. Taken from
//! simd-poseidon-bls-validator/src/flow.rs without its cluster code.
use crate::{
    circuit::{TestCircuit, N_PUBLIC, PUB_LEAF0, PUB_LEAF1},
    kit::{prove, setup, test_scalar, verify_host, Fr, Kit},
    rpc::*,
    tree::RefTree,
    Run,
};
use solana_instruction::{AccountMeta, Instruction};
use solana_keypair::Keypair;
use solana_pubkey::Pubkey;
use solana_signer::Signer;
use std::{fs, sync::Arc};

pub const ACCOUNT_LEN: usize = 1400;
const O_ROOT: usize = 16;
fn hex(b: &[u8]) -> String {
    crate::refhash::hex(b)
}

/// One proof and its nine public inputs, and the reference root after it.
pub struct Job<K: Kit> {
    pub proof: Vec<u8>,
    pub publics: Vec<u8>,
    pub root_after: Fr<K>,
}

/// `n` proofs, each made against the root the one before leaves.
pub fn jobs<K: Kit>(run: &Run, n: u64) -> Vec<Job<K>> {
    let (pk, vk) = setup::<K>();
    let file = fs::read(run.top.join(format!("simd-poseidon-bls-e2e/artifacts/vk_{}.bin", K::STEM))).unwrap();
    assert_eq!(K::vk_bytes(&vk), file, "{}: the proving key made here is not the one of the program", K::NAME);
    let p = Arc::new(K::params());
    let mut tree = RefTree::new(K::params());
    (0..n)
        .map(|j| {
            let s = |name: &str| -> Fr<K> { test_scalar(&format!("{} job {j} {name}", K::NAME), 0) };
            let c = TestCircuit::honest(p.clone(), tree.root(), s("k0"), s("k1"), s("ext0"), s("ext1"), s("ext2"));
            let publics = c.publics;
            let proof = prove::<K>(&pk, c, 1000 + j);
            assert!(verify_host::<K>(&vk, &publics, &proof) && publics.len() == N_PUBLIC);
            tree.push(publics[PUB_LEAF0]);
            tree.push(publics[PUB_LEAF1]);
            Job { proof: K::proof_bytes(&proof, false), publics: publics.iter().flat_map(|x| K::fr_bytes(x)).collect(), root_after: tree.root() }
        })
        .collect()
}

pub fn ix_tree(program: &Pubkey, tree: &Pubkey, data: Vec<u8>) -> Instruction {
    Instruction { program_id: *program, accounts: vec![AccountMeta::new(*tree, false)], data }
}
pub fn ix_probe(program: &Pubkey, data: Vec<u8>) -> Instruction {
    Instruction { program_id: *program, accounts: vec![], data }
}
/// Transact (tag 1) or SplitStart (tag 2, with the number of hashes)
pub fn proof_data<K: Kit>(job: &Job<K>, split: Option<u8>) -> Vec<u8> {
    let mut d = match split {
        None => vec![1, 0],
        Some(n) => vec![2, 0, n],
    };
    d.extend_from_slice(&job.proof);
    d.extend_from_slice(&job.publics);
    d
}

pub fn new_tree<K: Kit>(rpc: &Rpc, payer: &Keypair, program: &Pubkey) -> Result<Pubkey, String> {
    let tree = Keypair::new();
    let l = send(
        rpc,
        payer,
        &[ix_create_account(&payer.pubkey(), &tree.pubkey(), 20_000_000, ACCOUNT_LEN as u64, program), ix_tree(program, &tree.pubkey(), vec![0, K::CURVE])],
        &[&tree],
    )?;
    match l.err {
        None => Ok(tree.pubkey()),
        Some(e) => Err(format!("tree init: {e} {:?}", l.logs)),
    }
}

/// The root in a tree account and whether it is the reference root.
pub fn root_of<K: Kit>(rpc: &Rpc, tree: &Pubkey, want: &Fr<K>) -> (String, bool) {
    let data = rpc.account(tree).map(|a| a.0).unwrap_or_default();
    if data.len() != ACCOUNT_LEN {
        return ("no tree account".into(), false);
    }
    let root = &data[O_ROOT..O_ROOT + 32];
    (hex(root), root == K::fr_bytes(want))
}

/// The limit a client asks for: what a simulation would say is close to `cu`, plus 10 percent.
pub fn transact<K: Kit>(rpc: &Rpc, payer: &Keypair, program: &Pubkey, tree: &Pubkey, job: &Job<K>, limit: u32) -> Result<Landed, String> {
    send(rpc, payer, &[ix_cu_limit(limit), ix_tree(program, tree, proof_data::<K>(job, None))], &[])
}

