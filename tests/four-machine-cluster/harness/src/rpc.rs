//! JSON-RPC to a validator over the private network, and transactions: build, sign, send, read back.
//! Adapted from simd-poseidon-bls-validator/src/rpc.rs (there: loopback only).
use base64::{prelude::BASE64_STANDARD, Engine};
use serde_json::{json, Value};
use solana_hash::Hash;
use solana_instruction::{AccountMeta, Instruction};
use solana_keypair::Keypair;
use solana_pubkey::Pubkey;
use solana_signer::Signer;
use solana_transaction::Transaction;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    sync::Mutex,
    time::{Duration, Instant},
};

pub struct Rpc {
    /// host:port
    pub addr: String,
    conn: Mutex<Option<BufReader<TcpStream>>>,
}

impl Rpc {
    pub fn new(addr: &str) -> Self {
        Rpc { addr: addr.to_string(), conn: Mutex::new(None) }
    }

    fn post(stream: &mut BufReader<TcpStream>, host: &str, body: &str) -> std::io::Result<String> {
        let head = format!("POST / HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n", body.len());
        stream.get_mut().write_all(head.as_bytes())?;
        stream.get_mut().write_all(body.as_bytes())?;
        let mut len = 0usize;
        let mut chunked = false;
        loop {
            let mut line = String::new();
            if stream.read_line(&mut line)? == 0 {
                return Err(std::io::ErrorKind::UnexpectedEof.into());
            }
            if line == "\r\n" {
                break;
            }
            let low = line.to_ascii_lowercase();
            if let Some(v) = low.strip_prefix("content-length:") {
                len = v.trim().parse().unwrap_or(0);
            }
            if low.starts_with("transfer-encoding:") && low.contains("chunked") {
                chunked = true;
            }
        }
        if chunked {
            let mut out = vec![];
            loop {
                let mut size = String::new();
                stream.read_line(&mut size)?;
                let n = usize::from_str_radix(size.trim(), 16).unwrap_or(0);
                let mut part = vec![0u8; n + 2];
                stream.read_exact(&mut part)?;
                if n == 0 {
                    break;
                }
                out.extend_from_slice(&part[..n]);
            }
            return Ok(String::from_utf8_lossy(&out).into_owned());
        }
        let mut body = vec![0u8; len];
        stream.read_exact(&mut body)?;
        Ok(String::from_utf8_lossy(&body).into_owned())
    }

    pub fn call(&self, method: &str, params: Value) -> Result<Value, String> {
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string();
        let mut guard = self.conn.lock().unwrap();
        for attempt in 0..2 {
            if guard.is_none() {
                let a = self.addr.parse().map_err(|e| format!("{}: {e}", self.addr))?;
                let s = TcpStream::connect_timeout(&a, Duration::from_secs(3)).map_err(|e| format!("{method} {}: {e}", self.addr))?;
                s.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
                s.set_nodelay(true).unwrap();
                *guard = Some(BufReader::new(s));
            }
            match Self::post(guard.as_mut().unwrap(), &self.addr, &body) {
                Ok(text) => {
                    let v: Value = serde_json::from_str(&text).map_err(|e| format!("{method}: {e}: {}", &text[..text.len().min(300)]))?;
                    if !v["error"].is_null() {
                        return Err(format!("{method}: {}", v["error"]));
                    }
                    return Ok(v["result"].clone());
                }
                Err(e) => {
                    *guard = None;
                    if attempt == 1 {
                        return Err(format!("{method} {}: {e}", self.addr));
                    }
                }
            }
        }
        unreachable!()
    }

    pub fn slot(&self, commitment: &str) -> Result<u64, String> {
        self.call("getSlot", json!([{"commitment": commitment}])).map(|v| v.as_u64().unwrap_or(0))
    }
    pub fn blockhash(&self) -> Result<Hash, String> {
        let v = self.call("getLatestBlockhash", json!([{"commitment": "confirmed"}]))?;
        v["value"]["blockhash"].as_str().and_then(|s| s.parse().ok()).ok_or("no blockhash".into())
    }
    pub fn account(&self, key: &Pubkey, commitment: &str) -> Option<(Vec<u8>, String)> {
        let v = self.call("getAccountInfo", json!([key.to_string(), {"encoding": "base64", "commitment": commitment}])).ok()?;
        let data = v["value"]["data"][0].as_str()?;
        Some((BASE64_STANDARD.decode(data).ok()?, v["value"]["owner"].as_str()?.to_string()))
    }
    pub fn balance(&self, key: &Pubkey) -> u64 {
        self.call("getBalance", json!([key.to_string(), {"commitment": "confirmed"}])).map(|v| v["value"].as_u64().unwrap_or(0)).unwrap_or(0)
    }
    pub fn epoch_info(&self) -> Result<Value, String> {
        self.call("getEpochInfo", json!([{"commitment": "confirmed"}]))
    }
    /// Slots from `a` to `b` (both included) that have a finalized block.
    pub fn blocks(&self, a: u64, b: u64) -> Result<Vec<u64>, String> {
        let mut out = vec![];
        let mut s = a;
        while s <= b {
            let e = (s + 499_999).min(b);
            let v = self.call("getBlocks", json!([s, e, {"commitment": "finalized"}]))?;
            out.extend(v.as_array().map(|x| x.iter().filter_map(|s| s.as_u64()).collect::<Vec<_>>()).unwrap_or_default());
            s = e + 1;
        }
        Ok(out)
    }
    pub fn send_wire(&self, wire: &[u8]) -> Result<String, String> {
        let v = self.call("sendTransaction", json!([BASE64_STANDARD.encode(wire), {"encoding": "base64", "skipPreflight": true, "maxRetries": 10}]))?;
        v.as_str().map(|s| s.to_string()).ok_or("no signature".into())
    }
    /// For each signature: None until it is confirmed, then Some(slot).
    pub fn landed(&self, sigs: &[String]) -> Result<Vec<Option<u64>>, String> {
        let mut out = vec![];
        for chunk in sigs.chunks(256) {
            let v = self.call("getSignatureStatuses", json!([chunk]))?;
            for s in v["value"].as_array().ok_or("no statuses")? {
                let done = matches!(s["confirmationStatus"].as_str(), Some("confirmed") | Some("finalized"));
                out.push(if done { s["slot"].as_u64() } else { None });
            }
        }
        Ok(out)
    }
    pub fn transaction(&self, sig: &str) -> Option<Landed> {
        let v = self.call("getTransaction", json!([sig, {"encoding": "base64", "commitment": "confirmed", "maxSupportedTransactionVersion": 0}])).ok()?;
        Landed::from_json(sig, v["slot"].as_u64()?, &v["meta"])
    }
    /// Simulate without a signature check, on the node's latest bank.
    pub fn simulate(&self, wire: &[u8]) -> Result<(Option<String>, u64, Vec<String>), String> {
        let v = self.call("simulateTransaction", json!([BASE64_STANDARD.encode(wire), {"encoding": "base64", "sigVerify": false, "replaceRecentBlockhash": true, "commitment": "confirmed"}]))?;
        let r = &v["value"];
        let err = if r["err"].is_null() { None } else { Some(r["err"].to_string()) };
        let logs = r["logs"].as_array().map(|a| a.iter().map(|l| l.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default();
        Ok((err, r["unitsConsumed"].as_u64().unwrap_or(0), logs))
    }
}

/// One transaction as the validator recorded it.
#[derive(Clone, Debug)]
pub struct Landed {
    pub sig: String,
    pub slot: u64,
    pub err: Option<String>,
    pub cu: u64,
    pub fee: u64,
    pub logs: Vec<String>,
    pub ret: Vec<u8>,
}
impl Landed {
    pub fn from_json(sig: &str, slot: u64, m: &Value) -> Option<Landed> {
        Some(Landed {
            sig: sig.to_string(),
            slot,
            err: if m["err"].is_null() { None } else { Some(m["err"].to_string()) },
            cu: m["computeUnitsConsumed"].as_u64().unwrap_or(0),
            fee: m["fee"].as_u64().unwrap_or(0),
            logs: m["logMessages"].as_array().map(|a| a.iter().map(|l| l.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default(),
            ret: m["returnData"]["data"][0].as_str().and_then(|s| BASE64_STANDARD.decode(s).ok()).unwrap_or_default(),
        })
    }
    /// The lines of the log that say why the program failed, without the program id.
    pub fn why(&self) -> String {
        why(&self.logs)
    }
}
pub fn why(logs: &[String]) -> String {
    logs.iter().filter_map(|l| l.split_once(" failed: ").map(|x| x.1.to_string())).collect::<Vec<_>>().join(" / ")
}

// ---------------------------------------------------------------- instructions
fn key(s: &str) -> Pubkey {
    s.parse().unwrap()
}
pub const SYSTEM: &str = "11111111111111111111111111111111";
pub fn ix_cu_limit(units: u32) -> Instruction {
    let mut data = vec![2u8];
    data.extend_from_slice(&units.to_le_bytes());
    Instruction { program_id: key("ComputeBudget111111111111111111111111111111"), accounts: vec![], data }
}
pub fn ix_create_account(from: &Pubkey, new: &Pubkey, lamports: u64, space: u64, owner: &Pubkey) -> Instruction {
    let mut data = 0u32.to_le_bytes().to_vec();
    data.extend_from_slice(&lamports.to_le_bytes());
    data.extend_from_slice(&space.to_le_bytes());
    data.extend_from_slice(owner.as_ref());
    Instruction { program_id: key(SYSTEM), accounts: vec![AccountMeta::new(*from, true), AccountMeta::new(*new, true)], data }
}
pub fn ix_transfer(from: &Pubkey, to: &Pubkey, lamports: u64) -> Instruction {
    let mut data = 2u32.to_le_bytes().to_vec();
    data.extend_from_slice(&lamports.to_le_bytes());
    Instruction { program_id: key(SYSTEM), accounts: vec![AccountMeta::new(*from, true), AccountMeta::new(*to, false)], data }
}
/// What `solana feature activate` sends: fund the feature's address, allocate 9 bytes, assign it to
/// the feature program. The last two need the signature of the feature's own key.
pub fn ixs_activate(payer: &Pubkey, feature: &Pubkey, lamports: u64) -> Vec<Instruction> {
    let mut allocate = 8u32.to_le_bytes().to_vec();
    allocate.extend_from_slice(&9u64.to_le_bytes());
    let mut assign = 1u32.to_le_bytes().to_vec();
    assign.extend_from_slice(key("Feature111111111111111111111111111111111111").as_ref());
    let signer = || vec![AccountMeta::new(*feature, true)];
    vec![
        ix_transfer(payer, feature, lamports),
        Instruction { program_id: key(SYSTEM), accounts: signer(), data: allocate },
        Instruction { program_id: key(SYSTEM), accounts: signer(), data: assign },
    ]
}

pub fn wire(ixs: &[Instruction], payer: &Keypair, extra: &[&Keypair], blockhash: &Hash) -> (Vec<u8>, String) {
    let mut signers = vec![payer];
    signers.extend_from_slice(extra);
    let tx = Transaction::new_signed_with_payer(ixs, Some(&payer.pubkey()), &signers, blockhash.clone());
    (bincode::serialize(&tx).unwrap(), tx.signatures[0].to_string())
}

/// Sign, send, wait until confirmed, read back. Signs again with a new blockhash if it expires.
pub fn send(rpc: &Rpc, payer: &Keypair, ixs: &[Instruction], extra: &[&Keypair]) -> Result<Landed, String> {
    let mut last = String::new();
    for _ in 0..3 {
        let (w, sig) = wire(ixs, payer, extra, &rpc.blockhash()?);
        let t = Instant::now();
        let mut sent = Instant::now() - Duration::from_secs(10);
        while t.elapsed() < Duration::from_secs(30) {
            if sent.elapsed() > Duration::from_millis(1500) {
                if let Err(e) = rpc.send_wire(&w) {
                    last = e;
                }
                sent = Instant::now();
            }
            std::thread::sleep(Duration::from_millis(100));
            if rpc.landed(std::slice::from_ref(&sig))?[0].is_some() {
                for _ in 0..100 {
                    if let Some(l) = rpc.transaction(&sig) {
                        return Ok(l);
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                return Err(format!("{sig} confirmed but getTransaction does not know it"));
            }
        }
    }
    Err(format!("transaction did not land: {last}"))
}
