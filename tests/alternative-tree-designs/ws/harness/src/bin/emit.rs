//! Transactions for a real validator (Agave 4.5.0-rc.1 solana-test-validator with mainnet's feature
//! set, see run.sh). `run` (with PLAN=<file>) writes every transaction of its TODAY chains, with the
//! Bank's outcome, error and compute units; this tool signs them again for the validator: the same
//! instructions and the same compute unit limit, but the validator's payer and a fresh blockhash.
//! Signing happens in small batches right before sending, so no proof time eats the blockhash's life.
//!   emit keys <dir>                                 write the throwaway payer and program keypairs
//!   emit sign <plan> <blockhash> <start> <count>    print tx lines [start, start + count) of the plan:
//!                                                   id, base64 transaction, Bank CU, Bank ok, limit,
//!                                                   signature, Bank error (tab-separated)
use forest_harness::{chain::test_keypair, wallet::*};
use solana_hash::Hash;
use solana_keypair::Keypair;
use solana_pubkey::Pubkey;
use solana_signer::Signer;
use solana_transaction::Transaction;

fn keypair_json(k: &Keypair) -> String {
    let b = k.to_bytes();
    format!("[{}]", b.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","))
}
fn unhex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}
fn key(s: &str) -> Pubkey {
    s.parse().unwrap_or_else(|_| panic!("not a key: {s}"))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let vpayer = test_keypair("validator payer");
    let program = test_keypair("program id");
    if args[1] == "keys" {
        let dir = std::path::PathBuf::from(&args[2]);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("payer.json"), keypair_json(&vpayer)).unwrap();
        std::fs::write(dir.join("program.json"), keypair_json(&program)).unwrap();
        println!("PAYER {}\nPROGRAM {}", vpayer.pubkey(), program.pubkey());
        return;
    }
    assert_eq!(args[1], "sign", "usage: emit keys <dir> | emit sign <plan> <blockhash> <start> <count>");
    let plan = std::fs::read_to_string(&args[2]).unwrap();
    let vhash: Hash = args[3].parse().unwrap();
    let start: usize = args[4].parse().unwrap();
    let count: usize = args[5].parse().unwrap();
    use base64::Engine;
    for (i, line) in plan.lines().filter(|l| l.starts_with("tx\t")).enumerate() {
        if i < start || i >= start + count {
            continue;
        }
        // tx id limit bank_cu bank_ok bank_err signer ix...
        let f: Vec<&str> = line.split('\t').collect();
        let (id, limit, cu, ok, err, signer) = (f[1], f[2].parse::<u32>().unwrap(), f[3], f[4], f[5], f[6]);
        let mut ixs = vec![ix_cu_limit(limit)];
        for e in &f[7..] {
            let p: Vec<&str> = e.split(':').collect();
            match p[0] {
                // the payer of CreateAccount is the validator's payer here
                "create" => ixs.push(ix_create_account(&vpayer.pubkey(), &key(p[1]), p[2].parse().unwrap(), p[3].parse().unwrap(), &key(p[4]))),
                "prog" => ixs.push(ix_program(&key(p[1]), &key(p[2]), unhex(p[3]))),
                other => panic!("unknown instruction kind {other}"),
            }
        }
        let extra = (signer != "-").then(|| test_keypair(signer));
        let mut signers: Vec<&Keypair> = vec![&vpayer];
        if let Some(k) = &extra {
            signers.push(k);
        }
        let tx = Transaction::new_signed_with_payer(&ixs, Some(&vpayer.pubkey()), &signers, vhash);
        let b64 = base64::engine::general_purpose::STANDARD.encode(bincode::serialize(&tx).unwrap());
        println!("{id}\t{b64}\t{cu}\t{ok}\t{limit}\t{}\t{err}", tx.signatures[0]);
    }
}
