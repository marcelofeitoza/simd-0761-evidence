//! The fifth process of the four-machine cluster test, and its tools. All take the work folder first.
//!   rc <dir> setup <rpc>                 fund 64 fee payers, make 64 records for each of the two probe programs
//!   rc <dir> calibrate <rpc> <0|1>       the limits of the price check, by simulation (cu-<program>-<p>.txt)
//!   rc <dir> gen <rpc> [<rpc>...]        the traffic generator; reads <dir>/mode
//!   rc <dir> activate <rpc>              the activation, a transaction signed by the feature's key
//!   rc <dir> check <rpc> <from> <to>     judge every transaction of the generator in the finalized blocks
//!   rc <dir> watch <name=rpc>...         every 2 s each node's slots; every 10 s votes and roots
//!   rc <dir> blocks <rpc> <from> <to>    slot, leader, whether the finalized chain has a block (CSV on stdout)
//!   rc <dir> stats <blocks.csv> <windows.log> <exclude.txt> <B> [replay.txt...]   rule 7 (stats.rs)
//! The work folder holds payer.json (the faucet key of genesis), feature.json (the feature's throwaway key),
//! programs.txt (the two probe programs: sBPF v0 under loader v2, sBPF v3 under the upgradeable loader),
//! bls12381_x5_params.txt and test-vectors.json (the proposal's two files).
mod check;
mod gen;
mod refhash;
mod rpc;
mod stats;
mod traffic;

use rpc::*;
use serde_json::json;
use solana_keypair::Keypair;
use solana_pubkey::Pubkey;
use solana_signer::Signer;
use std::{fs, io::Write, path::PathBuf, time::Duration};

pub const PAYERS: usize = 64;
pub const RECORD_LEN: u64 = 128;

#[derive(Clone)]
pub struct Work {
    pub dir: PathBuf,
}
pub fn read_key(path: &std::path::Path) -> Keypair {
    let bytes: Vec<u8> = serde_json::from_str(&fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))).unwrap();
    Keypair::try_from(&bytes[..]).unwrap()
}
pub fn write_key(path: &std::path::Path, k: &Keypair) {
    fs::write(path, format!("{:?}", k.to_bytes().to_vec())).unwrap();
}
impl Work {
    pub fn payer(&self) -> Keypair {
        read_key(&self.dir.join("payer.json"))
    }
    pub fn feature(&self) -> Pubkey {
        read_key(&self.dir.join("feature.json")).pubkey()
    }
    pub fn payers(&self) -> Vec<Keypair> {
        (0..PAYERS).map(|j| read_key(&self.dir.join(format!("payers/{j}.json")))).collect()
    }
    pub fn programs(&self) -> [Pubkey; 2] {
        let t = fs::read_to_string(self.dir.join("programs.txt")).unwrap();
        let v: Vec<Pubkey> = t.split_whitespace().map(|s| s.parse().unwrap()).collect();
        [v[0], v[1]]
    }
    pub fn records(&self) -> [Vec<Pubkey>; 2] {
        let r = |p: usize| fs::read_to_string(self.dir.join(format!("records-{p}.txt"))).unwrap().split_whitespace().map(|s| s.parse().unwrap()).collect::<Vec<Pubkey>>();
        [r(0), r(1)]
    }
    pub fn reference(&self) -> refhash::Reference {
        refhash::Reference::load(&fs::read_to_string(self.dir.join("bls12381_x5_params.txt")).unwrap())
    }
}

fn setup(w: &Work, rpc: &Rpc) -> Result<(), String> {
    let faucet = w.payer();
    fs::create_dir_all(w.dir.join("payers")).unwrap();
    for j in 0..PAYERS {
        let p = w.dir.join(format!("payers/{j}.json"));
        if !p.exists() {
            write_key(&p, &Keypair::new());
        }
    }
    let payers = w.payers();
    let progs = w.programs();
    // fund in groups of 16 transfers
    for group in payers.chunks(16) {
        let ixs: Vec<_> = group.iter().filter(|p| rpc.balance(&p.pubkey()) == 0).map(|p| ix_transfer(&faucet.pubkey(), &p.pubkey(), 100_000_000_000)).collect();
        if !ixs.is_empty() {
            let l = send(rpc, &faucet, &ixs, &[])?;
            println!("funded {} payers in slot {}: {}", ixs.len(), l.slot, l.outcome_text());
        }
    }
    let rent = rpc.call("getMinimumBalanceForRentExemption", json!([RECORD_LEN]))?.as_u64().unwrap();
    for (p, prog) in progs.iter().enumerate() {
        let file = w.dir.join(format!("records-{p}.txt"));
        if file.exists() {
            continue;
        }
        let keys: Vec<Keypair> = (0..PAYERS).map(|_| Keypair::new()).collect();
        let made: Vec<Result<Landed, String>> = std::thread::scope(|s| {
            let hs: Vec<_> = keys.chunks(4).map(|ks| s.spawn(|| send(rpc, &faucet, &ks.iter().map(|k| ix_create_account(&faucet.pubkey(), &k.pubkey(), rent, RECORD_LEN, prog)).collect::<Vec<_>>(), &ks.iter().collect::<Vec<_>>()))).collect();
            hs.into_iter().map(|h| h.join().unwrap()).collect()
        });
        for m in &made {
            match m {
                Ok(l) if l.err.is_none() => {}
                Ok(l) => return Err(format!("record: {}", l.outcome_text())),
                Err(e) => return Err(e.clone()),
            }
        }
        fs::write(&file, keys.iter().map(|k| k.pubkey().to_string()).collect::<Vec<_>>().join("\n")).unwrap();
        println!("{PAYERS} records of {RECORD_LEN} bytes owned by {prog}");
    }
    Ok(())
}

impl Landed {
    pub fn outcome_text(&self) -> String {
        match &self.err {
            None => "ok".into(),
            Some(e) => format!("{e} {}", self.why()),
        }
    }
}

fn activate(w: &Work, rpc: &Rpc) -> Result<(), String> {
    let payer = w.payer();
    let feature = read_key(&w.dir.join("feature.json"));
    if let Some((d, owner)) = rpc.account(&feature.pubkey(), "confirmed") {
        return Err(format!("the feature account exists already: owner {owner}, {} bytes", d.len()));
    }
    let rent = rpc.call("getMinimumBalanceForRentExemption", json!([9]))?.as_u64().unwrap();
    let l = send(rpc, &payer, &ixs_activate(&payer.pubkey(), &feature.pubkey(), rent), &[&feature])?;
    let e = rpc.epoch_info()?;
    let (abs, idx, n) = (e["absoluteSlot"].as_u64().unwrap(), e["slotIndex"].as_u64().unwrap(), e["slotsInEpoch"].as_u64().unwrap());
    let boundary = abs - idx + n;
    let text = format!("activation transaction {} signed by the feature's key {} landed in slot {}: {}; epoch {} ends before slot {boundary}\n", l.sig, feature.pubkey(), l.slot, l.outcome_text(), e["epoch"]);
    print!("{text}");
    fs::write(w.dir.join("activation.txt"), format!("{text}boundary {boundary}\n")).unwrap();
    if l.err.is_some() {
        return Err("the activation failed".into());
    }
    Ok(())
}

fn watch(w: &Work, nodes: &[(String, Rpc)]) {
    let mut slots = fs::OpenOptions::new().create(true).append(true).open(w.dir.join("watch-slots.csv")).unwrap();
    let mut votes = fs::OpenOptions::new().create(true).append(true).open(w.dir.join("watch-votes.csv")).unwrap();
    let mut n = 0u64;
    loop {
        let ms = gen::now_ms();
        for (name, rpc) in nodes {
            let s = |c: &str| rpc.slot(c).map(|x| x.to_string()).unwrap_or_else(|_| "-".into());
            let line = format!("{ms},{name},{},{},{}\n", s("processed"), s("confirmed"), s("finalized"));
            slots.write_all(line.as_bytes()).unwrap();
        }
        if n % 5 == 0 {
            for (name, rpc) in nodes {
                let Ok(v) = rpc.call("getVoteAccounts", json!([{"commitment": "confirmed"}])) else { continue };
                for (state, list) in [("current", &v["current"]), ("delinquent", &v["delinquent"])] {
                    for a in list.as_array().cloned().unwrap_or_default() {
                        let credits = a["epochCredits"].as_array().and_then(|e| e.last()).map(|e| e.to_string()).unwrap_or_default();
                        let line = format!("{ms},{name},{state},{},{},{},{},{}\n", a["nodePubkey"].as_str().unwrap_or(""), a["activatedStake"], a["lastVote"], a["rootSlot"], credits.replace(',', ";"));
                        votes.write_all(line.as_bytes()).unwrap();
                    }
                }
                break;
            }
        }
        n += 1;
        std::thread::sleep(Duration::from_secs(2));
    }
}

fn blocks(rpc: &Rpc, from: u64, to: u64) -> Result<(), String> {
    let have: std::collections::HashSet<u64> = rpc.blocks(from, to)?.into_iter().collect();
    let mut out = String::from("slot,leader,block\n");
    let mut s = from;
    while s <= to {
        let n = (to - s + 1).min(5000);
        // a node keeps the schedule of recent epochs only; an older slot gets an empty leader (merge.sh fills it in)
        let v = rpc.call("getSlotLeaders", json!([s, n])).unwrap_or_else(|_| json!(vec![""; n as usize]));
        for (k, id) in v.as_array().cloned().unwrap_or_default().iter().enumerate() {
            let slot = s + k as u64;
            out.push_str(&format!("{slot},{},{}\n", id.as_str().unwrap_or(""), have.contains(&slot) as u8));
        }
        s += n;
    }
    print!("{out}");
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let w = Work { dir: PathBuf::from(&args[0]) };
    let a = |i: usize| args.get(i).cloned().unwrap_or_default();
    let r = match a(1).as_str() {
        "setup" => setup(&w, &Rpc::new(&a(2))),
        "calibrate" => gen::calibrate(&w, &Rpc::new(&a(2)), a(3).parse().unwrap()),
        "gen" => {
            gen::run(w.clone(), args[2..].to_vec());
            Ok(())
        }
        "activate" => activate(&w, &Rpc::new(&a(2))),
        "check" => check::run(&w, &Rpc::new(&a(2)), a(3).parse().unwrap(), a(4).parse().unwrap()),
        "watch" => {
            let nodes: Vec<(String, Rpc)> = args[2..].iter().map(|x| x.split_once('=').unwrap()).map(|(n, r)| (n.to_string(), Rpc::new(r))).collect();
            watch(&w, &nodes);
            Ok(())
        }
        "stats" => stats::run(&args[2..]),
        "blocks" => blocks(&Rpc::new(&a(2)), a(3).parse().unwrap(), a(4).parse().unwrap()),
        other => Err(format!("unknown command {other:?}")),
    };
    if let Err(e) = r {
        eprintln!("ERROR {e}");
        std::process::exit(1);
    }
}
