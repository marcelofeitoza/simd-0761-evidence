//! The run of this test. Every line that starts with `TX` is one real signed,
//! serialized transaction that went through a real Agave Bank (chain.rs): sizes are the bytes on
//! the wire, compute units are what the Bank reported. `NEG` lines are controls that must fail.
//! `CHECK` lines compare the account on chain with the independent host model, byte for byte.
//!
//! Chains:
//!   TODAY:    exactly the features active on mainnet-beta (logs/mainnet-active-features.txt).
//!             The proposal's gate is not among them. Forest kinds A, B, B3 and the queue C run here.
//!   PROPOSAL: the same plus the proposal's gate. The comparator (standard tree, 32 syscall
//!             hashes) runs here, and it is shown to FAIL on TODAY.
//!   PRICED:   the comparator again with sol_poseidon(1) priced at other values (the Bank's own
//!             RuntimeConfig::compute_budget override), because its final price is an open parameter.
//! With PLAN=<file>, every transaction of the TODAY chains is also written to that file with the
//! Bank's outcome, error and compute units, and the final bytes of every state account, so that
//! `run.sh validator` can send the very same transactions to a real Agave 4.5.0-rc.1 test validator.
use ark_bls12_381::Fr;
use ark_ff::{BigInteger, One, PrimeField, Zero};
use ark_relations::gr1cs::{ConstraintSynthesizer, ConstraintSystem};
use forest_harness::{
    chain::{test_keypair, Chain, Outcome},
    circuit::{InNote, Mode, Settle, BATCH, MODES, M},
    forest::{Forest, RefTree, FOREST_LEN, KIND_A, KIND_B, KIND_STD},
    hex, kit,
    poseidon::{le, Params, PARAMS_SHA256, PARAMS_TXT},
    root, sha256_hex,
    wallet::*,
};
use solana_instruction::Instruction;
use solana_keypair::Keypair;
use solana_pubkey::Pubkey;
use solana_rent::Rent;
use solana_signer::Signer;
use solana_transaction::Transaction;
use std::{cell::RefCell, fs::File, io::Write, rc::Rc, sync::Arc, time::Instant};

const PACKET: usize = 1232;
const ERR_NOT_CANONICAL: u32 = 0x20;
const ERR_PROOF_INVALID: u32 = 0x23;
const ERR_QUEUE: u32 = 0x27;
const IX_PAY_Q: u8 = 4;
const IX_SETTLE: u8 = 5;
const KIND_Q: u8 = 4;
const Q_LEN: usize = 3384;
const Q_CAP: u64 = 64;

struct Sent {
    out: Outcome,
    limit: u32,
    data_len: usize,
}
fn shape(s: &Sent) -> String {
    format!(
        "{} bytes on the wire ({} 1,232) | instruction data {} | CU limit {} | CU consumed {} | fee {}",
        s.out.wire_len,
        if s.out.wire_len <= PACKET { "within" } else { "OVER" },
        s.data_len,
        s.limit,
        s.out.cu,
        s.out.fee
    )
}

/// The Bank's result in the form the validator check compares: "ok", "Custom(35)",
/// "ComputationalBudgetExceeded", "ProgramFailedToComplete", ...
fn norm_err(o: &Outcome) -> String {
    if let Some(e) = &o.refused {
        return format!("refused:{}", e.split(['(', ' ']).next().unwrap_or(""));
    }
    match &o.failed {
        None => "ok".into(),
        Some(e) => match e.strip_prefix("InstructionError(").and_then(|r| r.split_once(", ")) {
            Some((_, r)) => r.strip_suffix(')').unwrap_or(r).to_string(),
            None => e.clone(),
        },
    }
}
/// failed because the transaction ran out of its compute unit limit
fn budget_exceeded(o: &Outcome) -> bool {
    o.failed.as_deref().map(|e| e.contains("ComputationalBudgetExceeded")).unwrap_or(false) || o.logs.iter().any(|l| l.contains("exceeded CUs meter"))
}

type Plan = Option<Rc<RefCell<File>>>;
fn record(p: &Rc<RefCell<File>>, id: &str, limit: u32, out: &Outcome, signer: Option<&str>, ixs: &[Instruction]) {
    let sys = pk(solana_sdk_ids::system_program::id().to_bytes());
    let enc: Vec<String> = ixs
        .iter()
        .map(|ix| {
            if ix.program_id == sys {
                let lamports = u64::from_le_bytes(ix.data[4..12].try_into().unwrap());
                let space = u64::from_le_bytes(ix.data[12..20].try_into().unwrap());
                let owner = Pubkey::new_from_array(ix.data[20..52].try_into().unwrap());
                format!("create:{}:{lamports}:{space}:{owner}", ix.accounts[1].pubkey)
            } else {
                format!("prog:{}:{}:{}", ix.program_id, ix.accounts[0].pubkey, hex(&ix.data))
            }
        })
        .collect();
    writeln!(p.borrow_mut(), "tx\t{id}\t{limit}\t{}\t{}\t{}\t{}\t{}", out.cu, out.ok() as u8, norm_err(out), signer.unwrap_or("-"), enc.join("\t")).unwrap();
}

struct Ctx {
    name: &'static str,
    chain: Chain,
    pid: Pubkey,
    plan: Plan,
    created: RefCell<Vec<Pubkey>>,
}
impl Ctx {
    fn new(name: &'static str, chain: Chain, pid: Pubkey, plan: &Plan) -> Ctx {
        Ctx { name, chain, pid, plan: plan.clone(), created: RefCell::new(vec![]) }
    }
    fn build(&self, limit: u32, ixs: &[Instruction], extra: &[&Keypair]) -> Transaction {
        let mut all = vec![ix_cu_limit(limit)];
        all.extend_from_slice(ixs);
        let mut signers: Vec<&Keypair> = vec![&self.chain.payer];
        signers.extend_from_slice(extra);
        Transaction::new_signed_with_payer(&all, Some(&self.chain.payer.pubkey()), &signers, self.chain.blockhash())
    }
    /// What a wallet sees before sending: simulated compute units on the CURRENT state.
    fn sim(&self, ixs: &[Instruction]) -> (Option<String>, u64) {
        let (e, cu, _) = self.chain.simulate(&self.build(CU_MAX, ixs, &[]));
        (e, cu)
    }
    /// Simulate, request simulated + 10 %, sign, serialize, send, next slot.
    fn send(&self, id: &str, ixs: &[Instruction]) -> Sent {
        self.send_full(id, ixs, None, None)
    }
    /// Send with a limit chosen earlier (for example from a simulation on an older state).
    fn send_limit(&self, id: &str, ixs: &[Instruction], limit: u32) -> Sent {
        self.send_full(id, ixs, None, Some(limit))
    }
    fn send_full(&self, id: &str, ixs: &[Instruction], signer: Option<&str>, limit: Option<u32>) -> Sent {
        let kp = signer.map(test_keypair);
        let extra: Vec<&Keypair> = kp.iter().collect();
        let limit = limit.unwrap_or_else(|| {
            let (e, cu, _) = self.chain.simulate(&self.build(CU_MAX, ixs, &extra));
            if e.is_none() {
                tight_limit(cu)
            } else {
                CU_MAX
            }
        });
        let tx = self.build(limit, ixs, &extra);
        let out = self.chain.send_wire(Chain::wire(&tx));
        self.chain.next_slot();
        if let Some(p) = &self.plan {
            record(p, &format!("{}.{id}", self.name), limit, &out, signer, ixs);
        }
        Sent { out, limit, data_len: ixs.last().unwrap().data.len() }
    }
    fn data(&self, a: &Pubkey) -> Vec<u8> {
        self.chain.account_data(a).expect("account")
    }
    fn create(&self, kind: u8) -> Pubkey {
        self.create_as(kind, "")
    }
    fn create_as(&self, kind: u8, tag: &str) -> Pubkey {
        let label = format!("{} state kind {kind}{tag}", self.name);
        let st = test_keypair(&label);
        let len = if kind == KIND_STD { STD_LEN } else if kind == KIND_Q { Q_LEN } else { FOREST_LEN };
        let lamports = Rent::default().minimum_balance(len);
        let s = self.send_full(
            &format!("init.kind{kind}{tag}"),
            &[ix_create_account(&self.chain.payer.pubkey(), &st.pubkey(), lamports, len as u64, &self.pid), ix_program(&self.pid, &st.pubkey(), vec![IX_INIT, kind])],
            Some(label.as_str()),
            None,
        );
        assert!(s.out.ok(), "init {}", s.out.error());
        println!("TX {}.init.kind{kind}{tag} | create the {len}-byte state account and Init | {} | result ok", self.name, shape(&s));
        self.created.borrow_mut().push(st.pubkey());
        st.pubkey()
    }
    /// the final bytes of every state account of this chain, for the validator comparison
    fn dump(&self) {
        if let Some(p) = &self.plan {
            for a in self.created.borrow().iter() {
                writeln!(p.borrow_mut(), "acct\t{a}\t{}", hex(&self.data(a))).unwrap();
            }
        }
    }
}

fn custom_err(o: &Outcome) -> Option<u32> {
    let e = o.failed.as_ref()?;
    let i = e.find("Custom(")?;
    e[i + 7..].split(')').next()?.parse().ok()
}

#[allow(clippy::too_many_arguments)]
fn forest_pay(cx: &Ctx, keys: &Keys, st: &Pubkey, f: &mut Forest, wallet: &mut Vec<Note>, spend: [Option<usize>; 2], outs: [u64; 2], eval: bool, compressed: bool, offer: bool, tag: u64, id: &str, stats: &mut Stats) -> u64 {
    forest_pay_m(cx, keys, st, f, wallet, spend, outs, eval, compressed, offer, tag, id, stats, false)
}
/// One forest payment end to end; `three` = KIND_B with up to three facts in the evaluation.
#[allow(clippy::too_many_arguments)]
fn forest_pay_m(cx: &Ctx, keys: &Keys, st: &Pubkey, f: &mut Forest, wallet: &mut Vec<Note>, spend: [Option<usize>; 2], outs: [u64; 2], eval: bool, compressed: bool, offer: bool, tag: u64, id: &str, stats: &mut Stats, three: bool) -> u64 {
    let merge = f.kind == KIND_B;
    let mode = if three { Mode::Facts } else { Mode::Forest { eval, merge } };
    let ins = [spend[0].map(|i| wallet[i].clone()), spend[1].map(|i| wallet[i].clone())];
    let b = build(keys, mode, Some(f), None, [ins[0].as_ref(), ins[1].as_ref()], outs, tag, offer && merge);
    assert!(satisfied(&b.pay), "{id}: honest assignment must satisfy the circuit");
    let (proof, ms) = prove_timed(keys, &b.pay, tag);
    let d = pay_data(&b, &proof, compressed);
    // what the recipient reads from the transaction: the sibling commitment, checked against node
    let (c0, c1, node) = recipient_view(&d);
    let recipient_ok = keys.p.h2(c0, c1) == node && c0 == b.outs[0].cm && c1 == b.outs[1].cm;
    let s = cx.send(id, &[ix_program(&cx.pid, st, d)]);
    assert!(s.out.ok(), "{id}: {} {:?}", s.out.error(), s.out.logs);
    let levels_before = f.live_levels();
    let e = if three { f.pay_facts(&keys.p, b.outs[0].cm, b.outs[1].cm, &b.facts3) } else { f.pay(&keys.p, b.outs[0].cm, b.outs[1].cm, b.fact) };
    let same = cx.data(st) == f.account_bytes();
    let levels: Vec<String> = f.live_levels().iter().map(|l| l.to_string()).collect();
    let spent: Vec<String> = ins.iter().map(|n| match n { Some(n) => format!("{}", n.amount), None => "dummy".into() }).collect();
    let anchor_levels: Vec<usize> = b.pay.ins.iter().filter(|n| n.amount > 0).map(|n| n.level).collect();
    println!(
        "TX {}.{id} | {} | {}{} | spends [{}] (anchor levels {:?}) -> outputs {:?} | {} | live before {} after {} (levels {}) | merge: {} | prover {:.0} ms | recipient: H(cm0, cm1) == node: {} | account == model: {}",
        cx.name,
        mode.describe(),
        if compressed { "compressed proof" } else { "uncompressed proof" },
        if b.fact.is_some() { format!(", offers merge of slots {:?}", b.fact.unwrap()) } else if three { format!(", offers {} facts {:?}", b.facts3.iter().flatten().count(), b.facts3.iter().flatten().collect::<Vec<_>>()) } else { String::new() },
        spent.join(", "),
        anchor_levels,
        outs,
        shape(&s),
        levels_before.len(),
        f.live,
        levels.join(","),
        if three { format!("{} facts applied, {} stale{}", e.applied, e.stale_n, if e.merged_in_program { ", plus one hash in program code (fallback)" } else { "" }) } else if e.merged_in_program { "one hash in program code".into() } else if e.fact_applied { "fact from the proof applied".into() } else if e.fact_stale { "fact STALE, ignored".into() } else { "none".into() },
        ms,
        if recipient_ok { "yes" } else { "NO" },
        if same { "yes" } else { "NO" }
    );
    assert!(same, "{id}: account differs from the model");
    assert!(recipient_ok, "{id}: recipient check");
    // remove spent notes (higher index first), add outputs
    let mut idx: Vec<usize> = spend.iter().flatten().copied().collect();
    idx.sort_unstable_by(|a, b| b.cmp(a));
    for i in idx {
        wallet.remove(i);
    }
    wallet.extend(b.outs.iter().cloned());
    stats.rows.push(format!(
        "{} | {} | {} | {} | {} | {} | {}",
        cx.name,
        mode.describe(),
        if compressed { "compressed" } else { "uncompressed" },
        if three { format!("{} applied {} stale{}", e.applied, e.stale_n, if e.merged_in_program { " + in program" } else { "" }) } else if e.merged_in_program { "in program".into() } else if e.fact_applied { "fact".into() } else if e.fact_stale { "stale".into() } else { "none".into() },
        s.out.wire_len,
        s.out.cu,
        id
    ));
    s.out.cu
}

fn expect_fail(cx: &Ctx, st: &Pubkey, data: Vec<u8>, want: Option<u32>, id: &str, what: &str, before: &[u8]) {
    let s = cx.send(id, &[ix_program(&cx.pid, st, data)]);
    let got = custom_err(&s.out);
    let unchanged = cx.data(st) == before;
    let pass = !s.out.ok() && (want.is_none() || got == want) && unchanged;
    println!(
        "NEG {}.{id} | {what} | {} | result {} | custom error {} (want {}) | state unchanged: {} | {}",
        cx.name,
        shape(&s),
        s.out.error(),
        got.map(|x| format!("0x{x:x}")).unwrap_or("-".into()),
        want.map(|x| format!("0x{x:x}")).unwrap_or("any failure".into()),
        if unchanged { "yes" } else { "NO" },
        if pass { "PASS (rejected as it must be)" } else { "FAIL" }
    );
    assert!(pass, "{id}");
}

/// A payment proved and simulated on one state lands after another payment changed that state.
/// The limit taken from the simulation must now be too small (NEG), and the same proof with a limit
/// from a simulation on the state it lands on must pass.
fn land_late(cx: &Ctx, st: &Pubkey, d: &[u8], tight: u32, id: &str, what: &str) -> Sent {
    let before = cx.data(st);
    let s = cx.send_limit(&format!("{id}.tight"), &[ix_program(&cx.pid, st, d.to_vec())], tight);
    let unchanged = cx.data(st) == before;
    let pass = !s.out.ok() && budget_exceeded(&s.out) && unchanged;
    println!(
        "NEG {}.{id}.tight | {what} | {} | result {} | ran out of its CU limit: {} | state unchanged: {} | {}",
        cx.name,
        shape(&s),
        s.out.error(),
        budget_exceeded(&s.out),
        if unchanged { "yes" } else { "NO" },
        if pass { "PASS (fails on its CU limit, as predicted)" } else { "FAIL" }
    );
    assert!(pass, "{id}.tight");
    let s = cx.send(&format!("{id}.wide"), &[ix_program(&cx.pid, st, d.to_vec())]);
    assert!(s.out.ok(), "{id}.wide {}", s.out.error());
    s
}

fn main() {
    let t0 = Instant::now();
    let p = Arc::new(Params::load());
    println!("# in-program-tricks run, {}", root().display());
    println!("ENV constants file sha256 {} (want {PARAMS_SHA256}): {}", sha256_hex(PARAMS_TXT.as_bytes()), if sha256_hex(PARAMS_TXT.as_bytes()) == PARAMS_SHA256 { "ok" } else { "MISMATCH" });
    assert_eq!(sha256_hex(PARAMS_TXT.as_bytes()), PARAMS_SHA256);
    // reference hash against the proposal's published values and the patched syscall's host code
    let h12 = p.h2(Fr::from(1u64), Fr::from(2u64));
    let want = "3fb8310b0e962b75bffec5f9cfcbf3f965a7b1d2dcac8d95ccb13d434e08e5fa";
    let got: String = hex(&h12.into_bigint().to_bytes_be());
    let sys = solana_poseidon::hashv(solana_poseidon::Parameters::Bls12381X5, solana_poseidon::Endianness::LittleEndian, &[&le(&Fr::from(1u64)), &le(&Fr::from(2u64))]).unwrap().to_bytes();
    println!("ENV H(1,2) = {got} (proposal: {want}) | patched syscall host code agrees: {}", sys == le(&h12));
    assert_eq!(got, want);
    assert_eq!(sys, le(&h12));

    let so = std::env::var("FOREST_SO").unwrap_or_else(|_| root().join("sbf-out/forest_program.so").display().to_string());
    let elf = std::fs::read(&so).unwrap_or_else(|e| panic!("{so}: {e}"));
    println!("ENV program {so} {} bytes sha256 {} | ELF e_flags {} (sBPF version)", elf.len(), sha256_hex(&elf), u32::from_le_bytes(elf[48..52].try_into().unwrap()));
    let (active, unknown) = forest_harness::mainnet_features();
    let gate = pk(agave_feature_set::enable_poseidon_bls12_381::id().to_bytes());
    println!(
        "ENV mainnet-active features known to this Agave: {} (unknown to it among these: {}; tools/mainnet-unknown-features.sh checks the ids of newer Agave sources) | proposal gate {gate} among them: {} | SIMD-0388 BLS12-381 syscalls among them: {}",
        active.len(),
        unknown.len(),
        active.contains(&gate),
        active.contains(&pk(agave_feature_set::enable_bls12_381_syscall::id().to_bytes()))
    );
    assert!(!active.contains(&gate));
    let plan: Plan = std::env::var("PLAN").ok().map(|path| Rc::new(RefCell::new(File::create(&path).unwrap_or_else(|e| panic!("{path}: {e}")))));
    if let Some(f) = &plan {
        writeln!(f.borrow_mut(), "# transactions of the TODAY chains, program sha256 {}", sha256_hex(&elf)).unwrap();
        println!("ENV writing the TODAY transactions for the validator to {}", std::env::var("PLAN").unwrap());
    }

    let t = Instant::now();
    let keys = Keys::new(p.clone());
    println!("ENV five Groth16 setups (seeded, test only) in {:.1} s", t.elapsed().as_secs_f64());
    for m in MODES {
        let cs = ConstraintSystem::<Fr>::new_ref();
        kit::dummy(p.clone(), m).generate_constraints(cs.clone()).unwrap();
        println!("CIRCUIT {} | {} public inputs | {} constraints | {} witness variables", m.describe(), m.n_public(), cs.num_constraints(), cs.num_witness_variables());
    }
    let pid = pk(test_keypair("program id").pubkey().to_bytes());
    let mut stats = Stats { rows: vec![] };

    // ======================================================== TODAY: forest kind A
    {
        let cx = Ctx::new("today.A", Chain::new(&active, &[(pid, elf.clone())]), pid, &plan);
        let st = cx.create(KIND_A);
        let mut f = Forest::new(KIND_A);
        let mut w: Vec<Note> = vec![];
        let mut tag = 1000u64;
        // deposits, then spends of real notes; eval and direct alternate; one compressed of each
        for i in 0..4 {
            tag += 1;
            forest_pay(&cx, &keys, &st, &mut f, &mut w, [None, None], [60 + i, 40], i % 2 == 0, false, false, tag, &format!("deposit{i}"), &mut stats);
        }
        for i in 0..12 {
            tag += 1;
            let eval = i % 2 == 0;
            let compressed = i % 4 >= 2;
            let a = w[0].amount;
            let b = w[1].amount;
            forest_pay(&cx, &keys, &st, &mut f, &mut w, [Some(0), Some(1)], [a + b - 7, 7], eval, compressed, false, tag, &format!("spend{i}"), &mut stats);
        }
        // a spend proved against an OLD state lands after three other payments (root-history analogue)
        tag += 1;
        let old = f.clone();
        let note = w[0].clone();
        let b_old = build(&keys, Mode::Forest { eval: true, merge: false }, Some(&old), None, [Some(&note), None], [note.amount, 0], tag, false);
        let (proof_old, _) = prove_timed(&keys, &b_old.pay, tag);
        for i in 0..3 {
            tag += 1;
            let k = w.len() - 1;
            let a = w[k].amount;
            forest_pay(&cx, &keys, &st, &mut f, &mut w, [Some(k), None], [a, 0], i % 2 == 1, false, false, tag, &format!("between{i}"), &mut stats);
        }
        let mut uniq = b_old.slots.clone();
        uniq.sort_unstable();
        uniq.dedup();
        let retired_before = uniq.iter().filter(|s| !f.is_live(**s as usize)).count();
        let s = cx.send("old-anchors", &[ix_program(&cx.pid, &st, pay_data(&b_old, &proof_old, false))]);
        let e = f.pay(&p, b_old.outs[0].cm, b_old.outs[1].cm, None);
        let same = cx.data(&st) == f.account_bytes();
        println!(
            "TX today.A.old-anchors | proof made 3 payments earlier, against anchors of which {} are now retired | {} | result {} | merge: {} | account == model: {}",
            retired_before,
            shape(&s),
            s.out.error(),
            if e.merged_in_program { "one hash in program code" } else { "none" },
            same
        );
        assert!(s.out.ok() && same);
        w.retain(|n| n.cm != note.cm);
        w.extend(b_old.outs.iter().cloned());

        // ---- the 64 bytes cm0, cm1 are NOT checked by the program: a payer can put a wrong sibling
        // there, the payment lands, and only the recipient's wallet notices (as with a garbage note)
        tag += 1;
        let b = build(&keys, Mode::Forest { eval: true, merge: false }, Some(&f), None, [None, None], [3, 3], tag, false);
        let (proof, _) = prove_timed(&keys, &b.pay, tag);
        let mut d = pay_data(&b, &proof, false);
        let n = d.len();
        d[n - 32] ^= 1;
        let (c0, c1, node) = recipient_view(&d);
        let rec = p.h2(c0, c1) == node;
        let s = cx.send("wrong-sibling", &[ix_program(&cx.pid, &st, d)]);
        let e = f.pay(&p, b.outs[0].cm, b.outs[1].cm, None);
        let same = cx.data(&st) == f.account_bytes();
        println!(
            "CONTROL today.A.wrong-sibling | cm1 in the transaction data changed by one bit | {} | result {} | merge: {} | account == model: {} | recipient: H(cm0, cm1) == node: {} | {}",
            shape(&s),
            s.out.error(),
            if e.merged_in_program { "one hash in program code" } else { "none" },
            same,
            rec,
            if s.out.ok() && same && !rec { "PASS (the program does not check the 64 bytes; the recipient's wallet sees the wrong sibling)" } else { "FAIL" }
        );
        assert!(s.out.ok() && same && !rec);

        // ---- controls that must fail (state must not change)
        let before = cx.data(&st);
        tag += 1;
        let note = w[0].clone();
        for eval in [false, true] {
            let mode = Mode::Forest { eval, merge: false };
            let b = build(&keys, mode, Some(&f), None, [Some(&note), None], [note.amount, 0], tag, false);
            let (proof, _) = prove_timed(&keys, &b.pay, tag);
            let m = if eval { "eval" } else { "direct" };
            // 1. the transaction names other anchor slots than the proof used
            let mut d = pay_data(&b, &proof, false);
            let live = f.live_slots();
            let other = (0..=255u8).find(|s| f.value(*s as usize) != Fr::zero() && !b.slots.contains(s)).unwrap();
            let pos = b.slots.iter().position(|s| *s as usize == live[live.len() - 1]).unwrap();
            d[2 + pos] = other;
            expect_fail(&cx, &st, d, Some(ERR_PROOF_INVALID), &format!("{m}.wrong-anchor-slot"), "the same proof, one anchor slot changed to another stored node", &before);
            // 2. tampered node
            let mut d = pay_data(&b, &proof, false);
            let at = 2 + M + 2 + 384 + 2 * 32;
            d[at] ^= 1;
            expect_fail(&cx, &st, d, Some(ERR_PROOF_INVALID), &format!("{m}.tampered-node"), "node (the two new notes) changed by one bit", &before);
            // 3. tampered proof
            let d = pay_data(&b, &kit::tamper_a(&proof), false);
            expect_fail(&cx, &st, d, Some(ERR_PROOF_INVALID), &format!("{m}.tampered-proof"), "proof point A replaced by 2A", &before);
        }
        // 4. a note that is not in the forest: its own fake anchor. Direct: the anchors are public.
        tag += 1;
        let fake = Note { amount: 1_000_000, sk: kit::test_scalar("fake sk", 1), blind: Fr::one(), rho: Fr::one(), cm: Fr::zero() };
        let fake_cm = forest_harness::circuit::note_cm(&p, fake.amount, forest_harness::circuit::note_pk(&p, fake.sk), fake.blind, fake.rho);
        let fake = Note { cm: fake_cm, ..fake };
        let sib = kit::test_scalar("fake sibling", 1);
        let fake_anchor = p.h2(fake_cm, sib);
        let mut fake_forest = f.clone();
        fake_forest.up.insert(le(&fake_cm), (fake_anchor, sib, false));
        for eval in [false, true] {
            let mode = Mode::Forest { eval, merge: false };
            let mut b = build(&keys, mode, Some(&f), None, [None, None], [1_000_000, 0], tag, false);
            // the prover replaces the last anchor of ITS copy by the fake node and proves the fake note under it
            let mut fake_anchors = b.pay.anchors.clone();
            fake_anchors[M - 1] = fake_anchor;
            b.pay.anchors = fake_anchors.clone();
            let (s1, b1, _) = fake_forest.path(fake_cm, &fake_anchors).unwrap();
            b.pay.ins[0] = InNote { amount: fake.amount, sk: fake.sk, blind: fake.blind, rho: fake.rho, siblings: s1, bits: b1, level: 1 };
            b.pay.ext[0] = Fr::zero();
            let m = if eval { "eval" } else { "direct" };
            if !eval {
                // direct: the public anchors would have to be the fake ones -> unsatisfiable with the program's anchors
                b.pay.verifier_anchors = fake_anchors.clone();
                let sat_fake = satisfied(&b.pay);
                let proof = kit::prove(keys.pk(mode), b.pay.clone(), tag);
                let d = pay_data(&b, &proof, false); // the program reads the REAL anchors from its slots
                println!("INFO today.A.{m}.fake-note | circuit satisfied with the fake anchor as public input: {sat_fake} (a valid proof, but for other public inputs)");
                expect_fail(&cx, &st, d, Some(ERR_PROOF_INVALID), &format!("{m}.fake-note"), "a note that is in no tree, proved under a fake anchor", &before);
            } else {
                // eval, attempt 1: honest y from the program's anchors -> the circuit is not satisfiable
                let sat = satisfied(&b.pay);
                println!("INFO today.A.{m}.fake-note | private anchor copy with one fake node, y from the real anchors: circuit satisfied {sat} (must be false)");
                assert!(!sat);
                let proof = kit::prove(keys.pk(mode), b.pay.clone(), tag);
                expect_fail(&cx, &st, pay_data(&b, &proof, false), Some(ERR_PROOF_INVALID), &format!("{m}.fake-note-real-y"), "fake anchor in the private copy, proof forced from an unsatisfied witness", &before);
                // eval, attempt 2: the cheater makes y and rho from ITS copy (circuit satisfied) and sends that proof
                let mut cheat = b.pay.clone();
                cheat.verifier_anchors = fake_anchors.clone();
                let sat2 = satisfied(&cheat);
                let proof2 = kit::prove(keys.pk(mode), cheat.clone(), tag);
                let ok_host = kit::verify_host(keys.vk(mode), &cheat.publics(), &proof2);
                println!("INFO today.A.{m}.fake-note | cheater's own rho and y: circuit satisfied {sat2}, proof valid for the cheater's public inputs {ok_host}; the program recomputes rho and y from its slots");
                let bc = Built { pay: cheat, slots: b.slots.clone(), fact: None, facts3: vec![None; 3], outs: b.outs.clone() };
                expect_fail(&cx, &st, pay_data(&bc, &proof2, false), Some(ERR_PROOF_INVALID), &format!("{m}.fake-note-own-y"), "fake anchor, rho and y computed from the fake copy", &before);
            }
        }
        // 5. h not below r
        let b = build(&keys, Mode::Forest { eval: true, merge: false }, Some(&f), None, [Some(&note), None], [note.amount, 0], tag, false);
        let (proof, _) = prove_timed(&keys, &b.pay, tag);
        let mut d = pay_data(&b, &proof, false);
        let at = 2 + M + 2 + 384 + 7 * 32;
        let h = b.pay.publics()[7];
        let mut big = h.into_bigint();
        big.add_with_carry(&Fr::MODULUS);
        d[at..at + 32].copy_from_slice(&big.to_bytes_le());
        expect_fail(&cx, &st, d, Some(ERR_NOT_CANONICAL), "eval.h-plus-r", "h replaced by h + r (same value mod r)", &before);
        // 6. one in-program merge as a separate transaction (crank), cost of one hash in program code
        let mut f2 = f.clone();
        if f2.lowest_pair().is_some() {
            let s = cx.send("merge-crank", &[ix_program(&cx.pid, &st, vec![IX_MERGE])]);
            f2.merge_lowest(&p);
            println!("TX today.A.merge-crank | Merge instruction alone (one Poseidon in program code) | {} | result {} | account == model: {}", shape(&s), s.out.error(), cx.data(&st) == f2.account_bytes());
            // control for the comparison itself: with ONE round constant changed by one, the reference
            // hash no longer gives the node the program stored
            let newest = (0..256).filter(|s| f2.is_live(*s)).max_by_key(|s| f2.slots[*s].as_ref().unwrap().seq).unwrap();
            let node = f2.value(newest);
            let (l, r) = f2.up.iter().find_map(|(k, (par, sib, right))| if *par == node && !*right { Some((forest_harness::poseidon::from_le(k), *sib)) } else { None }).unwrap();
            let mut bad = Params::load();
            bad.by_t.get_mut(&3).unwrap().ark[10][1] += Fr::one();
            let chain_node = forest_harness::poseidon::from_le(&cx.data(&st)[32 + newest * 48..32 + newest * 48 + 32].try_into().unwrap());
            println!(
                "CONTROL today.A.wrong-constant | node stored by the program == reference H(left, right): {} | == the same hash with one of the 192 width-3 round constants plus one: {} | {}",
                chain_node == p.h2(l, r),
                chain_node == bad.h2(l, r),
                if chain_node == p.h2(l, r) && chain_node != bad.h2(l, r) { "PASS (the comparison sees one wrong digit)" } else { "FAIL" }
            );
            f = f2;
        } else {
            println!("INFO today.A.merge-crank | no level with two live nodes, nothing to merge");
        }
        // 7. the comparator's instruction fails on TODAY (the gate is not active on mainnet)
        let std_st = cx.create(KIND_STD);
        let mut rt = RefTree::new(&p);
        let b = build(&keys, Mode::Std, None, Some(&rt), [None, None], [5, 5], 7, false);
        let (proof, _) = prove_timed(&keys, &b.pay, 7);
        let before_std = cx.data(&std_st);
        let s = cx.send("std-needs-the-proposal", &[ix_program(&cx.pid, &std_st, std_data(&b.pay, &proof, false))]);
        let gate_err = s.out.logs.iter().any(|l| l.contains("Invalid parameters"));
        println!(
            "NEG today.std-needs-the-proposal | standard tree, 32 x sol_poseidon(parameters = 1), on mainnet's features | {} | result {} | log says Invalid parameters: {} | state unchanged: {} | {}",
            shape(&s),
            s.out.error(),
            gate_err,
            cx.data(&std_st) == before_std,
            if !s.out.ok() && gate_err { "PASS (fails as it must today)" } else { "FAIL" }
        );
        assert!(!s.out.ok() && gate_err);
        rt.leaves.clear();
        println!("STATE today.A | {} leaves | live nodes {} | levels {:?} | in-program merges {}", f.leaves, f.live, f.live_levels(), f.merges_in_program);

        // ---- A: the CU a payment needs is decided when it LANDS. P is proved and simulated on a
        // state where its node merges with nothing; Q, proved on the same state, lands first and
        // takes that place; P then has to merge, in program code.
        let st2 = cx.create_as(KIND_A, "-land");
        let mut f2 = Forest::new(KIND_A);
        let mut w2: Vec<Note> = vec![];
        let mut tag2 = 1500u64;
        for i in 0..2 {
            tag2 += 1;
            forest_pay(&cx, &keys, &st2, &mut f2, &mut w2, [None, None], [10 + i, 10], true, false, false, tag2, &format!("land.setup{i}"), &mut stats);
        }
        tag2 += 1;
        let bp = build(&keys, Mode::Forest { eval: true, merge: false }, Some(&f2), None, [None, None], [21, 1], tag2, false);
        let (pp, _) = prove_timed(&keys, &bp.pay, tag2);
        let dp = pay_data(&bp, &pp, false);
        let (se, cu_sim) = cx.sim(&[ix_program(&cx.pid, &st2, dp.clone())]);
        assert!(se.is_none());
        let tight = tight_limit(cu_sim);
        println!("INFO today.A.land | P proved and simulated on S (levels {:?}): {cu_sim} CU, nothing to merge, so a wallet that trusts its simulation asks for {tight}", f2.live_levels());
        tag2 += 1;
        forest_pay(&cx, &keys, &st2, &mut f2, &mut w2, [None, None], [22, 2], true, false, false, tag2, "land.Q-first", &mut stats);
        let s = land_late(&cx, &st2, &dp, tight, "land.P", "P lands after Q, with the limit from its simulation on S");
        let e = f2.pay(&p, bp.outs[0].cm, bp.outs[1].cm, None);
        let same = cx.data(&st2) == f2.account_bytes();
        println!(
            "TX today.A.land.P.wide | the same proof, limit from a simulation on the state it lands on | {} | result {} | merge: {} | account == model: {}",
            shape(&s),
            s.out.error(),
            if e.merged_in_program { "one hash in program code" } else { "none" },
            same
        );
        assert!(same && e.merged_in_program);
        cx.dump();
    }

    // ======================================================== TODAY: forest kind B
    {
        let cx = Ctx::new("today.B", Chain::new(&active, &[(pid, elf.clone())]), pid, &plan);
        let st = cx.create(KIND_B);
        let mut f = Forest::new(KIND_B);
        let mut w: Vec<Note> = vec![];
        let mut tag = 2000u64;
        for i in 0..4 {
            tag += 1;
            forest_pay(&cx, &keys, &st, &mut f, &mut w, [None, None], [60 + i, 40], i % 2 == 0, false, true, tag, &format!("deposit{i}"), &mut stats);
        }
        for i in 0..12 {
            tag += 1;
            let a = w[0].amount;
            let b = w[1].amount;
            forest_pay(&cx, &keys, &st, &mut f, &mut w, [Some(0), Some(1)], [a + b - 7, 7], i % 2 == 0, i % 4 >= 2, true, tag, &format!("spend{i}"), &mut stats);
        }
        // concurrency: two payments proved against the SAME state offer the SAME merge
        let snap = f.clone();
        let (n1, n2) = (w[0].clone(), w[1].clone());
        tag += 1;
        let b1 = build(&keys, Mode::Forest { eval: true, merge: true }, Some(&snap), None, [Some(&n1), None], [n1.amount, 0], tag, true);
        let (p1, _) = prove_timed(&keys, &b1.pay, tag);
        tag += 1;
        let b2 = build(&keys, Mode::Forest { eval: true, merge: true }, Some(&snap), None, [Some(&n2), None], [n2.amount, 0], tag, true);
        let (p2, _) = prove_timed(&keys, &b2.pay, tag);
        println!("INFO today.B.race | both proofs offer merge of slots {:?} and {:?}", b1.fact, b2.fact);
        for (i, (b, pr)) in [(&b1, &p1), (&b2, &p2)].into_iter().enumerate() {
            let s = cx.send(&format!("race{i}"), &[ix_program(&cx.pid, &st, pay_data(b, pr, false))]);
            let e = f.pay(&p, b.outs[0].cm, b.outs[1].cm, b.fact);
            let same = cx.data(&st) == f.account_bytes();
            println!(
                "TX today.B.race{i} | proved against the same state as the other | {} | result {} | merge: {} | live {} | account == model: {}",
                shape(&s),
                s.out.error(),
                if e.fact_applied { "fact applied" } else if e.fact_stale { "fact STALE, ignored, payment landed" } else { "none" },
                f.live,
                same
            );
            assert!(s.out.ok() && same);
        }
        w.retain(|n| n.cm != n1.cm && n.cm != n2.cm);
        w.extend(b1.outs.iter().cloned());
        w.extend(b2.outs.iter().cloned());
        // controls specific to B
        let before = cx.data(&st);
        tag += 1;
        let note = w[0].clone();
        let b = build(&keys, Mode::Forest { eval: true, merge: true }, Some(&f), None, [Some(&note), None], [note.amount, 0], tag, true);
        assert!(b.fact.is_some());
        let (proof, _) = prove_timed(&keys, &b.pay, tag);
        // the transaction names another pair of slots than the proof's merge fact
        let mut d = pay_data(&b, &proof, false);
        let (ia, _) = b.fact.unwrap();
        let other = f.live_slots().into_iter().find(|s| *s != ia && Some(*s) != b.fact.map(|x| x.1)).unwrap();
        d[2 + M] = other as u8;
        expect_fail(&cx, &st, d, Some(ERR_PROOF_INVALID), "fact.other-slots", "the merge fact's slot ia changed to another live node", &before);
        // a wrong C: proof forced from an unsatisfied witness
        let mut bad = b.pay.clone();
        bad.merge = [b.pay.merge[1], b.pay.merge[0]]; // C' = H(B, A) is a different value than the transaction's C...
        let proof_bad = kit::prove(keys.pk(bad.mode), bad.clone(), tag);
        let mut d = pay_data(&b, &proof_bad, false);
        let at = d.len() - CM_TAIL - 32;
        d[at..at + 32].copy_from_slice(&le(&p.h2(b.pay.merge[0], b.pay.merge[1])));
        expect_fail(&cx, &st, d, Some(ERR_PROOF_INVALID), "fact.swapped", "proof of C = H(B, A), transaction says A, B", &before);
        let mut d = pay_data(&b, &proof, false);
        let at = d.len() - CM_TAIL - 32;
        d[at] ^= 1;
        expect_fail(&cx, &st, d, Some(ERR_PROOF_INVALID), "fact.wrong-C", "C changed by one bit", &before);
        // fallback: payments that offer no merge until more than LIVE_MAX nodes are live
        let mut n = 0;
        let merges0 = f.merges_in_program;
        while f.merges_in_program < merges0 + 2 {
            tag += 1;
            let k = w.len() - 1;
            let a = w[k].amount;
            // deposits only, so the wallet keeps notes; no merge offered
            let cu = forest_pay(&cx, &keys, &st, &mut f, &mut w, [None, None], [a % 50 + 1, 1], true, false, false, tag, &format!("no-offer{n}"), &mut stats);
            let _ = cu;
            n += 1;
            if n > 60 {
                break;
            }
        }
        println!("STATE today.B | {} leaves | live nodes {} | levels {:?} | stale facts {} | in-program merges {}", f.leaves, f.live, f.live_levels(), f.stale, f.merges_in_program);
        cx.dump();
    }

    // ======================================================== TODAY: forest kind B, up to three facts inside the evaluation
    {
        let cx = Ctx::new("today.B3", Chain::new(&active, &[(pid, elf.clone())]), pid, &plan);
        let st = cx.create(KIND_B);
        let mut f = Forest::new(KIND_B);
        let mut w: Vec<Note> = vec![];
        let mut tag = 2500u64;
        for i in 0..4 {
            tag += 1;
            forest_pay_m(&cx, &keys, &st, &mut f, &mut w, [None, None], [60 + i, 40], true, false, true, tag, &format!("deposit{i}"), &mut stats, true);
        }
        for i in 0..10 {
            tag += 1;
            let a = w[0].amount;
            let b = w[1].amount;
            forest_pay_m(&cx, &keys, &st, &mut f, &mut w, [Some(0), Some(1)], [a + b - 7, 7], true, i % 3 == 2, true, tag, &format!("spend{i}"), &mut stats, true);
        }
        // race: three payments proved against the SAME state, each offering its own random facts
        let snap = f.clone();
        let notes: Vec<Note> = w[..3].to_vec();
        let mut built = Vec::new();
        for (k, n) in notes.iter().enumerate() {
            tag += 1;
            let b = build(&keys, Mode::Facts, Some(&snap), None, [Some(n), None], [n.amount, 0], tag, true);
            let (proof, _) = prove_timed(&keys, &b.pay, tag);
            println!("INFO today.B3.race{k} | proved against the same state | offers {:?}", b.facts3.iter().flatten().collect::<Vec<_>>());
            built.push((b, proof));
        }
        for (k, (b, proof)) in built.iter().enumerate() {
            let s = cx.send(&format!("race{k}"), &[ix_program(&cx.pid, &st, pay_data(b, proof, false))]);
            let e = f.pay_facts(&p, b.outs[0].cm, b.outs[1].cm, &b.facts3);
            let same = cx.data(&st) == f.account_bytes();
            println!(
                "TX today.B3.race{k} | {} | result {} | facts applied {}, stale {}{} | live {} | account == model: {}",
                shape(&s),
                s.out.error(),
                e.applied,
                e.stale_n,
                if e.merged_in_program { ", fallback hash in program code" } else { "" },
                f.live,
                same
            );
            assert!(s.out.ok() && same);
            stats.rows.push(format!("today.B3 | {} | uncompressed | {} applied {} stale | {} | {} | race{k}", Mode::Facts.describe(), e.applied, e.stale_n, s.out.wire_len, s.out.cu));
        }
        for n in &notes {
            w.retain(|x| x.cm != n.cm);
        }
        for (b, _) in &built {
            w.extend(b.outs.iter().cloned());
        }
        // controls
        let before = cx.data(&st);
        tag += 1;
        let note = w[0].clone();
        let mut b = build(&keys, Mode::Facts, Some(&f), None, [Some(&note), None], [note.amount, 0], tag, true);
        if b.facts3[0].is_none() {
            println!("INFO today.B3 | no pair to offer in this state, controls on facts skipped");
        } else {
            let (proof, _) = prove_timed(&keys, &b.pay, tag);
            let d0 = pay_data(&b, &proof, false);
            let c_at = d0.len() - CM_TAIL - 3 * 32;
            let mut d = d0.clone();
            d[c_at] ^= 1;
            expect_fail(&cx, &st, d, Some(ERR_PROOF_INVALID), "fact.wrong-C", "C of the first fact changed by one bit", &before);
            let mut d = d0.clone();
            let (ia, ib) = b.facts3[0].unwrap();
            let other = f.live_slots().into_iter().find(|s| *s != ia && *s != ib).unwrap();
            d[2 + M] = other as u8;
            expect_fail(&cx, &st, d, Some(ERR_PROOF_INVALID), "fact.other-slot", "the first fact's slot ia changed to another live node", &before);
            // a cheater claims a merge C' that is not H(A, B): the circuit cannot be satisfied
            let fake_c = kit::test_scalar("fake merge", tag);
            b.pay.verifier_facts[2] = fake_c;
            let sat = satisfied(&b.pay);
            let proof_bad = kit::prove(keys.pk(Mode::Facts), b.pay.clone(), tag);
            let mut d = pay_data(&b, &proof_bad, false);
            d[c_at..c_at + 32].copy_from_slice(&le(&fake_c));
            println!("INFO today.B3.fact.fake-merge | C' != H(A, B) in the verifier's list: circuit satisfied {sat} (must be false)");
            expect_fail(&cx, &st, d, Some(ERR_PROOF_INVALID), "fact.fake-merge", "a merge fact whose C is not H(A, B)", &before);
        }
        println!("STATE today.B3 | {} leaves | live nodes {} | levels {:?} | stale facts {} | in-program merges {}", f.leaves, f.live, f.live_levels(), f.stale, f.merges_in_program);

        // ---- B3: the CU of a payment is decided when it LANDS. A second B3 account is filled to 39
        // live nodes by payments that offer no facts. P offers three facts on that state S and is
        // simulated there (its facts apply, no fallback). Q, proved on S with the SAME facts, lands
        // first (a race of two). Payments without facts bring the account back to 40 live nodes.
        // P then lands with three stale facts, 41 live nodes, and the program must hash once itself.
        let st2 = cx.create_as(KIND_B, "-land");
        let mut f2 = Forest::new(KIND_B);
        let mut w2: Vec<Note> = vec![];
        let mut tag2 = 2700u64;
        let mut i = 0u64;
        while f2.live < 39 {
            tag2 += 1;
            forest_pay_m(&cx, &keys, &st2, &mut f2, &mut w2, [None, None], [1 + i % 7, 1], true, false, false, tag2, &format!("land.fill{i}"), &mut stats, true);
            i += 1;
        }
        let snap = f2.clone();
        tag2 += 1;
        let bp = build(&keys, Mode::Facts, Some(&snap), None, [None, None], [5, 5], tag2, true);
        let nfacts = bp.facts3.iter().flatten().count();
        let (pp, _) = prove_timed(&keys, &bp.pay, tag2);
        let dp = pay_data(&bp, &pp, false);
        let (se, cu_sim) = cx.sim(&[ix_program(&cx.pid, &st2, dp.clone())]);
        assert!(se.is_none());
        let tight = tight_limit(cu_sim);
        println!("INFO today.B3.land | S: {} live nodes | P offers {nfacts} facts {:?} | simulated on S: {cu_sim} CU, so a wallet that trusts its simulation asks for {tight}", snap.live, bp.facts3.iter().flatten().collect::<Vec<_>>());
        tag2 += 1;
        let mut bq = build(&keys, Mode::Facts, Some(&snap), None, [None, None], [6, 6], tag2, true);
        set_facts(&mut bq, &snap, &bp.facts3);
        let (pq, _) = prove_timed(&keys, &bq.pay, tag2);
        let s = cx.send("land.Q-first", &[ix_program(&cx.pid, &st2, pay_data(&bq, &pq, false))]);
        let e = f2.pay_facts(&p, bq.outs[0].cm, bq.outs[1].cm, &bq.facts3);
        let same = cx.data(&st2) == f2.account_bytes();
        println!("TX today.B3.land.Q-first | proved on S with the same {nfacts} facts as P, lands first | {} | result {} | facts applied {}, stale {} | live {} | account == model: {}", shape(&s), s.out.error(), e.applied, e.stale_n, f2.live, same);
        assert!(s.out.ok() && same && e.applied as usize == nfacts);
        let mut k = 0;
        while f2.live < 40 {
            tag2 += 1;
            forest_pay_m(&cx, &keys, &st2, &mut f2, &mut w2, [None, None], [2, 2], true, false, false, tag2, &format!("land.R{k}"), &mut stats, true);
            k += 1;
        }
        let s = land_late(&cx, &st2, &dp, tight, "land.P", "P lands after Q took its facts and the account is back at 40 live nodes, with the limit from its simulation on S");
        let e = f2.pay_facts(&p, bp.outs[0].cm, bp.outs[1].cm, &bp.facts3);
        let same = cx.data(&st2) == f2.account_bytes();
        println!(
            "TX today.B3.land.P.wide | the same proof, limit from a simulation on the state it lands on | {} | result {} | facts applied {}, stale {}{} | live {} | account == model: {}",
            shape(&s),
            s.out.error(),
            e.applied,
            e.stale_n,
            if e.merged_in_program { ", plus one hash in program code (fallback)" } else { "" },
            f2.live,
            same
        );
        assert!(same && e.merged_in_program && e.stale_n as usize == nfacts);
        cx.dump();
    }

    // ======================================================== TODAY: design C, queue + batch settle
    {
        let cx = Ctx::new("today.C", Chain::new(&active, &[(pid, elf.clone())]), pid, &plan);
        let st = cx.create(KIND_Q);
        let t = Instant::now();
        let (spk, svk) = kit::settle_setup(p.clone());
        let cs = ConstraintSystem::<Fr>::new_ref();
        kit::settle_dummy(p.clone()).generate_constraints(cs.clone()).unwrap();
        println!("CIRCUIT settle 16 queued leaves (design C) | 6 public inputs | {} constraints | setup {:.1} s", cs.num_constraints(), t.elapsed().as_secs_f64());
        let z = kit::zeros(&p);
        let mut rt = RefTree::new(&p);
        let mut queue: Vec<Fr> = vec![];
        let mut w: Vec<Note> = vec![];
        let mut pending: Vec<Note> = vec![];
        let mut tag = 4000u64;
        let settle_once = |rt: &RefTree, queue: &[Fr], cheat: bool, tag: u64| -> (Settle, ark_groth16::Proof<forest_harness::wallet::E>) {
            let leaves = queue[..BATCH].to_vec();
            let start = rt.leaves.len() as u64;
            let (sibs, _) = rt.path(&p, start as usize);
            let mut s = Settle { p: p.clone(), verifier_leaves: leaves.clone(), leaves, old_root: rt.root(&p), start, siblings: sibs[4..].to_vec(), zeros: z.clone() };
            if cheat {
                // the settler swaps one queued leaf for its own and makes rho and y from its own list
                s.leaves[3] = kit::test_scalar("cheater leaf", tag);
                s.verifier_leaves = s.leaves.clone();
            }
            let proof = kit::settle_prove(&spk, s.clone(), tag);
            assert!(kit::verify_host(&svk, &s.publics(), &proof));
            (s, proof)
        };
        let settle_data = |s: &Settle, proof: &ark_groth16::Proof<forest_harness::wallet::E>| -> Vec<u8> {
            let pu = s.publics();
            let mut d = vec![IX_SETTLE, 0];
            d.extend(kit::proof_bytes(proof, false));
            d.extend(le(&pu[1]));
            d.extend(le(&pu[3]));
            d
        };
        let queued = |cx: &Ctx| -> u64 {
            let acc = cx.data(&st);
            u64::from_le_bytes(acc[1328..1336].try_into().unwrap()) - u64::from_le_bytes(acc[8..16].try_into().unwrap())
        };
        for round in 0..3 {
            for i in 0..BATCH / 2 {
                tag += 1;
                let spend: [Option<usize>; 2] = if round == 0 { [None, None] } else { [Some(0), Some(1)] };
                let ins = [spend[0].map(|k| w[k].clone()), spend[1].map(|k| w[k].clone())];
                let outs = if round == 0 { [70 + i as u64, 30] } else { [ins[0].as_ref().unwrap().amount + ins[1].as_ref().unwrap().amount - 9, 9] };
                let b = build(&keys, Mode::Std, None, Some(&rt), [ins[0].as_ref(), ins[1].as_ref()], outs, tag, false);
                assert!(satisfied(&b.pay));
                let compressed = i % 4 == 3;
                let (proof, ms) = prove_timed(&keys, &b.pay, tag);
                let mut d = std_data(&b.pay, &proof, compressed);
                d[0] = IX_PAY_Q;
                let s = cx.send(&format!("r{round}.pay{i}"), &[ix_program(&cx.pid, &st, d)]);
                assert!(s.out.ok(), "{}", s.out.error());
                queue.push(b.outs[0].cm);
                queue.push(b.outs[1].cm);
                println!(
                    "TX today.C.r{round}.pay{i} | queue: proof against a settled root, two commitments queued, no hash on chain | {} | {} | result ok | queued now {} | prover {:.0} ms",
                    if compressed { "compressed proof" } else { "uncompressed proof" },
                    shape(&s),
                    queued(&cx),
                    ms
                );
                stats.rows.push(format!("today.C | queue: pay, membership in a settled root | {} | none (queued) | {} | {} | r{round}.pay{i}", if compressed { "compressed" } else { "uncompressed" }, s.out.wire_len, s.out.cu));
                let mut idx: Vec<usize> = spend.iter().flatten().copied().collect();
                idx.sort_unstable_by(|a, b| b.cmp(a));
                for k in idx {
                    w.remove(k);
                }
                pending.extend(b.outs.iter().cloned());
            }
            if round == 2 {
                // controls before the honest settle
                let before = cx.data(&st);
                let (s, proof) = settle_once(&rt, &queue, true, tag);
                println!("INFO today.C.settle-cheat | the cheater's proof verifies for its own leaves and rho, y: true");
                expect_fail(&cx, &st, settle_data(&s, &proof), Some(ERR_PROOF_INVALID), "settle-other-leaf", "settle with one queued leaf replaced, rho and y from the cheater's list", &before);
                let (s, proof) = settle_once(&rt, &queue, false, tag);
                let mut d = settle_data(&s, &proof);
                let at = 2 + 384;
                d[at] ^= 1;
                expect_fail(&cx, &st, d, Some(ERR_PROOF_INVALID), "settle-wrong-root", "honest settle proof, new root changed by one bit", &before);
                // a note still in the queue cannot be spent yet: the wallet has no path to a root
                let unsettled = pending.last().unwrap();
                println!("INFO today.C.unsettled | a note of this round is in the queue, not in the tree: in reference tree {}; it becomes spendable after the settle", rt.leaves.contains(&unsettled.cm));
            }
            let t = Instant::now();
            let (s, proof) = settle_once(&rt, &queue, false, tag + 77);
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            let sx = cx.send(&format!("r{round}.settle"), &[ix_program(&cx.pid, &st, settle_data(&s, &proof))]);
            assert!(sx.out.ok(), "{} {:?}", sx.out.error(), sx.out.logs);
            rt.leaves.extend(queue.drain(..BATCH));
            let acc = cx.data(&st);
            let root_ok = acc[16..48] == le(&rt.root(&p));
            let next = u64::from_le_bytes(acc[8..16].try_into().unwrap());
            println!(
                "TX today.C.r{round}.settle | 16 queued leaves (8 payments) into the depth-32 tree with one proof, anyone may send it | {} | result ok | root == reference: {root_ok} | leaves in tree {next} | prover {:.0} ms (incl. host check)",
                shape(&sx),
                ms
            );
            assert!(root_ok && next == rt.leaves.len() as u64);
            stats.rows.push(format!("today.C | queue: settle 16 leaves | uncompressed | proof | {} | {} | r{round}.settle", sx.out.wire_len, sx.out.cu));
            w.append(&mut pending);
        }

        // ---- the queue is bounded: Q_CAP = 64 leaves. With no settle, 32 payments fill it and
        // payment 33 fails (and so would every payment after it, until a settle lands).
        let mut refused: Option<Vec<u8>> = None;
        let mut refused_outs: Vec<Fr> = vec![];
        for k in 0..=32u64 {
            tag += 1;
            let b = build(&keys, Mode::Std, None, Some(&rt), [None, None], [2, 1], tag, false);
            let (proof, _) = prove_timed(&keys, &b.pay, tag);
            let mut d = std_data(&b.pay, &proof, false);
            d[0] = IX_PAY_Q;
            if k < 32 {
                let s = cx.send(&format!("full.pay{k}"), &[ix_program(&cx.pid, &st, d)]);
                assert!(s.out.ok(), "full.pay{k}: {}", s.out.error());
                queue.push(b.outs[0].cm);
                queue.push(b.outs[1].cm);
                println!("TX today.C.full.pay{k} | no settle since the last one | {} | result ok | queued now {} of {Q_CAP}", shape(&s), queued(&cx));
            } else {
                let before = cx.data(&st);
                expect_fail(&cx, &st, d.clone(), Some(ERR_QUEUE), "full.pay32", "payment 33 with no settle: 64 leaves already queued (Q_CAP)", &before);
                refused = Some(d);
                refused_outs = vec![b.outs[0].cm, b.outs[1].cm];
            }
        }
        // one settle frees 16 places; the refused payment, sent again with the same proof, lands
        let (s, proof) = settle_once(&rt, &queue, false, tag + 77);
        let sx = cx.send("full.settle", &[ix_program(&cx.pid, &st, settle_data(&s, &proof))]);
        assert!(sx.out.ok(), "{}", sx.out.error());
        rt.leaves.extend(queue.drain(..BATCH));
        println!("TX today.C.full.settle | one settle while the queue is full | {} | result ok | queued now {} of {Q_CAP}", shape(&sx), queued(&cx));
        let s = cx.send("full.pay32-again", &[ix_program(&cx.pid, &st, refused.unwrap())]);
        assert!(s.out.ok(), "{}", s.out.error());
        queue.extend(refused_outs);
        let acc = cx.data(&st);
        println!(
            "TX today.C.full.pay32-again | the refused payment, same proof (its root is still in the history), after the settle | {} | result ok | queued now {} of {Q_CAP} | root == reference: {}",
            shape(&s),
            queued(&cx),
            acc[16..48] == le(&rt.root(&p))
        );
        cx.dump();
    }

    // ======================================================== PROPOSAL: the comparator
    {
        let mut with_gate = active.clone();
        with_gate.push(gate);
        let cx = Ctx::new("proposal.std", Chain::new(&with_gate, &[(pid, elf.clone())]), pid, &None);
        let st = cx.create(KIND_STD);
        let mut rt = RefTree::new(&p);
        let mut w: Vec<Note> = vec![];
        let mut tag = 3000u64;
        for i in 0..10 {
            tag += 1;
            let spend: [Option<usize>; 2] = if i < 3 { [None, None] } else { [Some(0), Some(1)] };
            let ins = [spend[0].map(|k| w[k].clone()), spend[1].map(|k| w[k].clone())];
            let outs = if i < 3 { [60 + i as u64, 40] } else { [ins[0].as_ref().unwrap().amount + ins[1].as_ref().unwrap().amount - 7, 7] };
            let b = build(&keys, Mode::Std, None, Some(&rt), [ins[0].as_ref(), ins[1].as_ref()], outs, tag, false);
            assert!(satisfied(&b.pay));
            let compressed = i % 4 >= 2;
            let (proof, ms) = prove_timed(&keys, &b.pay, tag);
            let s = cx.send(&format!("pay{i}"), &[ix_program(&cx.pid, &st, std_data(&b.pay, &proof, compressed))]);
            rt.leaves.push(b.outs[0].cm);
            rt.leaves.push(b.outs[1].cm);
            let d = cx.data(&st);
            let root_ok = d[16..48] == le(&rt.root(&p));
            println!(
                "TX proposal.std.pay{i} | {} | {} | {} | result {} | root == reference: {} | prover {:.0} ms",
                Mode::Std.describe(),
                if compressed { "compressed proof" } else { "uncompressed proof" },
                shape(&s),
                s.out.error(),
                root_ok,
                ms
            );
            assert!(s.out.ok() && root_ok);
            stats.rows.push(format!("proposal.std | {} | {} | 32 syscall hashes | {} | {} | pay{i}", Mode::Std.describe(), if compressed { "compressed" } else { "uncompressed" }, s.out.wire_len, s.out.cu));
            let mut idx: Vec<usize> = spend.iter().flatten().copied().collect();
            idx.sort_unstable_by(|a, b| b.cmp(a));
            for k in idx {
                w.remove(k);
            }
            w.extend(b.outs.iter().cloned());
        }
    }

    // ======================================================== PRICED: the comparator at other prices of sol_poseidon(1)
    // The price is an open parameter of the proposal. cost(n) = 61 n^2 + c, c chosen so that two
    // inputs cost `price`. 786 is the placeholder (61 * 4 + 542) and must give the run above.
    {
        let prices: [(u64, &str); 7] = [
            (786, "the placeholder, 61 n^2 + 542, must equal proposal.std"),
            (1_181, "about the break-even with B3"),
            (1_407, "about the break-even with B"),
            (3_367, "7.1 ns per CU, low end (the author's estimate)"),
            (3_846, "7.1 ns per CU, high end (the author's estimate)"),
            (7_860, "ten times the placeholder"),
            (41_000, "CONTROL: so dear that 32 hashes and the proof no longer fit in 1,400,000"),
        ];
        let mut at786: Vec<u64> = vec![];
        let mut with_gate = active.clone();
        with_gate.push(gate);
        for (price, what) in prices {
            let name: &'static str = Box::leak(format!("priced{price}").into_boxed_str());
            let cx = Ctx::new(name, Chain::new_priced(&with_gate, &[(pid, elf.clone())], Some((61, price - 244))), pid, &None);
            let st = cx.create(KIND_STD);
            let mut rt = RefTree::new(&p);
            let mut w: Vec<Note> = vec![];
            for i in 0..3u64 {
                let tag = 3001 + i;
                let spend: [Option<usize>; 2] = if i < 2 { [None, None] } else { [Some(0), Some(1)] };
                let ins = [spend[0].map(|k| w[k].clone()), spend[1].map(|k| w[k].clone())];
                let outs = if i < 2 { [60 + i, 40] } else { [ins[0].as_ref().unwrap().amount + ins[1].as_ref().unwrap().amount - 7, 7] };
                let b = build(&keys, Mode::Std, None, Some(&rt), [ins[0].as_ref(), ins[1].as_ref()], outs, tag, false);
                let (proof, _) = prove_timed(&keys, &b.pay, tag);
                let before = cx.data(&st);
                let s = cx.send(&format!("pay{i}"), &[ix_program(&cx.pid, &st, std_data(&b.pay, &proof, false))]);
                if price == 41_000 {
                    let unchanged = cx.data(&st) == before;
                    let pass = !s.out.ok() && budget_exceeded(&s.out) && unchanged;
                    println!(
                        "NEG proposal.{name}.pay{i} | sol_poseidon(1) at {price} CU per two-input hash ({what}) | {} | result {} | ran out of compute units: {} | state unchanged: {} | {}",
                        shape(&s),
                        s.out.error(),
                        budget_exceeded(&s.out),
                        unchanged,
                        if pass { "PASS (fails as it must at this price)" } else { "FAIL" }
                    );
                    assert!(pass);
                    break;
                }
                rt.leaves.push(b.outs[0].cm);
                rt.leaves.push(b.outs[1].cm);
                let root_ok = cx.data(&st)[16..48] == le(&rt.root(&p));
                if price == 786 {
                    at786.push(s.out.cu);
                }
                let linear = s.out.cu == at786[i as usize] + 32 * (price - 786);
                println!(
                    "TX proposal.{name}.pay{i} | sol_poseidon(1) at {price} CU per two-input hash ({what}) | {} | result {} | root == reference: {root_ok} | CU - 32 x price = {} | == CU at 786 + 32 x (price - 786): {}",
                    shape(&s),
                    s.out.error(),
                    s.out.cu - 32 * price,
                    if linear { "yes" } else { "NO" }
                );
                assert!(s.out.ok() && root_ok && linear);
                stats.rows.push(format!("proposal.{name} | {} | uncompressed | 32 syscall hashes at {price} | {} | {} | pay{i}", Mode::Std.describe(), s.out.wire_len, s.out.cu));
                let mut idx: Vec<usize> = spend.iter().flatten().copied().collect();
                idx.sort_unstable_by(|a, b| b.cmp(a));
                for k in idx {
                    w.remove(k);
                }
                w.extend(b.outs.iter().cloned());
            }
        }
    }

    println!("SUMMARY chain | mode | proof | merge | wire bytes | CU | id");
    for r in &stats.rows {
        println!("ROW {r}");
    }
    println!("# done in {:.0} s", t0.elapsed().as_secs_f64());
}
