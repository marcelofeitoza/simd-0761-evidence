//! Real validator processes on loopback: genesis, start, stop, and what their logs say.
use crate::rpc::Rpc;
use crate::Run;
use solana_keypair::Keypair;
use solana_pubkey::Pubkey;
use solana_signer::Signer;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

/// Which build a node runs.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    /// Agave 5426d0ee as it is
    U,
    /// Agave 5426d0ee with the three patches
    P,
    /// control, ledger tool only: P without the three lines of the gate
    N,
    /// control, ledger tool only: P with one wrong digit in one of the 6,654 constants
    W,
}
impl Kind {
    pub fn dir(self) -> &'static str {
        match self {
            Kind::U => "u",
            Kind::P => "p",
            Kind::N => "n",
            Kind::W => "w",
        }
    }
}

pub struct Node {
    pub name: String,
    pub kind: Kind,
    pub identity: Pubkey,
    pub ledger: PathBuf,
    pub log: PathBuf,
    pub rpc: Rpc,
    child: Child,
}

pub struct Cluster {
    pub nodes: Vec<Node>,
    pub dir: PathBuf,
    pub payer: Keypair,
}

/// A child never sees the user's home, so no Solana config or key there can be read, and never
/// reports metrics anywhere.
fn command(run: &Run, kind: Kind, program: &str) -> Command {
    let mut c = Command::new(run.work.join("bin").join(kind.dir()).join(program));
    c.env("HOME", run.work.join("home")).env_remove("SOLANA_METRICS_CONFIG").stdin(Stdio::null());
    c
}

pub fn output(run: &Run, kind: Kind, program: &str, args: &[&str]) -> Result<String, String> {
    let o = command(run, kind, program).args(args).output().map_err(|e| format!("{program}: {e}"))?;
    let text = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    if o.status.success() {
        Ok(text)
    } else {
        Err(format!("{program} {}: {text}", args.join(" ")))
    }
}

pub fn write_key(path: &Path, k: &Keypair) {
    fs::write(path, format!("{:?}", k.to_bytes().to_vec())).unwrap();
}
pub fn read_key(path: &Path) -> Option<Keypair> {
    let bytes: Vec<u8> = serde_json::from_str(&fs::read_to_string(path).ok()?).ok()?;
    Keypair::try_from(&bytes[..]).ok()
}

/// SIMD-0500 stops deploying sBPF v0 programs. It is left out of genesis so that both builds of the
/// test program, sBPF v0 and v3, can be deployed by ordinary transactions.
pub const SIMD_0500: &str = "disable_sbpf_v0_v1_v2_deployment";
impl Cluster {
    /// A fresh chain. Genesis is made by the UNPATCHED solana-genesis, which activates every feature
    /// it knows (except SIMD-0500), so the new feature is absent as on a live cluster. All nodes are
    /// in genesis with the same stake.
    pub fn start(run: &Run, name: &str, kinds: &[Kind], slots_per_epoch: u64) -> Result<Cluster, String> {
        let dir = run.work.join("run").join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(run.work.join("home")).unwrap();
        fs::create_dir_all(&dir).unwrap();
        let payer = Keypair::new();
        write_key(&dir.join("payer.json"), &payer);
        let mut ids = vec![];
        let mut args: Vec<String> = vec![];
        for i in 0..kinds.len() {
            let keys = [Keypair::new(), Keypair::new(), Keypair::new()];
            let id = dir.join(format!("id{i}.json"));
            write_key(&id, &keys[0]);
            args.push("--bootstrap-validator".into());
            args.extend(keys.iter().map(|k| k.pubkey().to_string()));
            args.push("--bootstrap-validator-bls-pubkey".into());
            args.push(output(run, Kind::P, "solana-keygen", &["bls-pubkey", id.to_str().unwrap()])?.trim().to_string());
            ids.push((keys[0].pubkey(), keys[1].pubkey(), id));
        }
        let genesis = dir.join("genesis");
        let more = [
            ("--ledger", genesis.display().to_string()),
            ("--cluster-type", "development".into()),
            ("--hashes-per-tick", "sleep".into()),
            ("--slots-per-epoch", slots_per_epoch.to_string()),
            ("--faucet-pubkey", payer.pubkey().to_string()),
            ("--faucet-lamports", "1000000000000000".into()),
            ("--bootstrap-validator-stake-lamports", "1000000000000".into()),
            ("--deactivate-feature", run.simd_0500.clone()),
        ];
        for (k, v) in more {
            args.push(k.into());
            args.push(v);
        }
        let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        let text = output(run, Kind::U, "solana-genesis", &refs)?;
        for l in text.lines().filter(|l| l.starts_with("Genesis hash") || l.starts_with("Slots per epoch")) {
            run.say(&format!("{name}: {l}"));
        }
        let mut cluster = Cluster { nodes: vec![], dir: dir.clone(), payer };
        for (i, kind) in kinds.iter().enumerate() {
            let label = format!("{:?}{i}", kind);
            let ledger = dir.join(format!("ledger-{label}"));
            copy_dir(&genesis, &ledger);
            let log = dir.join(format!("{label}.log"));
            let i16 = i as u16;
            let rpc_port = 28899 + 10 * i16;
            let (lo, hi) = (28100 + 100 * i16, 28190 + 100 * i16);
            let mut a: Vec<String> = [
                ("--identity", ids[i].2.display().to_string()),
                ("--vote-account", ids[i].1.to_string()),
                ("--ledger", ledger.display().to_string()),
                ("--bind-address", "127.0.0.1".into()),
                ("--rpc-bind-address", "127.0.0.1".into()),
                ("--gossip-port", (28001 + i16).to_string()),
                ("--dynamic-port-range", format!("{lo}-{hi}")),
                ("--rpc-port", rpc_port.to_string()),
                ("--log", log.display().to_string()),
            ]
            .into_iter()
            .flat_map(|(k, v)| [k.to_string(), v])
            .collect();
            for flag in ["--full-rpc-api", "--private-rpc", "--enable-rpc-transaction-history", "--enable-extended-tx-metadata-storage", "--allow-private-addr", "--no-os-network-limits-test", "--no-os-network-stats-reporting", "--no-os-memory-stats-reporting", "--no-os-cpu-stats-reporting", "--no-os-disk-stats-reporting", "--no-snapshots", "--no-xdp", "--no-genesis-fetch", "--no-snapshot-fetch"] {
                a.push(flag.into());
            }
            if i > 0 {
                a.extend(["--entrypoint".to_string(), "127.0.0.1:28001".to_string(), "--no-port-check".to_string()]);
            }
            let out = fs::File::create(dir.join(format!("{label}.out"))).unwrap();
            let child = command(run, *kind, "agave-validator")
                .args(&a)
                .env("RUST_LOG", "info,solana_metrics=warn")
                .current_dir(&dir)
                .stdout(out.try_clone().unwrap())
                .stderr(out)
                .spawn()
                .map_err(|e| e.to_string())?;
            run.remember_pid(child.id());
            let node = Node { name: label.clone(), kind: *kind, identity: ids[i].0, ledger, log, rpc: Rpc::new(rpc_port), child };
            cluster.nodes.push(node);
            // the others ask node 0 for their address and the shred version, so it must answer first
            let t = Instant::now();
            while i == 0 && cluster.nodes[0].rpc.call("getHealth", serde_json::json!([])).is_err() && cluster.nodes[0].rpc.slot("processed").is_err() {
                if t.elapsed() > Duration::from_secs(60) || cluster.nodes[0].exited().is_some() {
                    return Err(format!("{label} did not start:\n{}", tail(&cluster.nodes[0].log, 10)));
                }
                std::thread::sleep(Duration::from_millis(300));
            }
        }
        // ready when every node has a confirmed slot past 8
        let t = Instant::now();
        loop {
            let slots: Vec<u64> = cluster.nodes.iter().map(|n| n.rpc.slot("finalized").unwrap_or(0)).collect();
            if slots.iter().all(|s| *s > 8) {
                run.say(&format!("{name}: nodes {} running, finalized slots {slots:?}", cluster.nodes.iter().map(|n| n.name.clone()).collect::<Vec<_>>().join(" ")));
                return Ok(cluster);
            }
            if t.elapsed() > Duration::from_secs(120) {
                return Err(format!("the cluster does not finalize: {slots:?}"));
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }

    pub fn stop(&mut self) {
        for n in &mut self.nodes {
            n.stop();
        }
    }
}

impl Drop for Cluster {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Node {
    /// The exit status, if the process has ended by itself.
    pub fn exited(&mut self) -> Option<String> {
        self.child.try_wait().ok().flatten().map(|s| s.to_string())
    }
    pub fn stop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
    /// slot -> every bank hash this node froze it with, from its own log.
    pub fn frozen(&self) -> BTreeMap<u64, Vec<String>> {
        frozen(&self.log)
    }
    pub fn grep(&self, what: &[&str]) -> Vec<String> {
        grep(&self.log, what)
    }
}

/// Replay a copy of a stopped node's ledger from genesis with `agave-ledger-tool verify`.
pub fn verify_ledger(run: &Run, kind: Kind, ledger: &Path, log: &Path) -> Result<String, String> {
    let copy = log.with_extension("ledger");
    copy_dir(ledger, &copy);
    let f = fs::File::create(log).unwrap();
    let status = command(run, kind, "agave-ledger-tool")
        .env("RUST_LOG", "info,solana_metrics=warn")
        .args(["--ledger", copy.to_str().unwrap(), "verify"])
        .stdout(f.try_clone().unwrap())
        .stderr(f)
        .status()
        .map_err(|e| format!("agave-ledger-tool: {e}"))?;
    // nothing in it that the original does not have
    let _ = fs::remove_dir_all(&copy);
    Ok(status.to_string())
}

/// `bank frozen: <slot> hash: <hash> ...` is what Agave logs when a bank is frozen.
pub fn frozen(log: &Path) -> BTreeMap<u64, Vec<String>> {
    let mut out: BTreeMap<u64, Vec<String>> = BTreeMap::new();
    for l in String::from_utf8_lossy(&fs::read(log).unwrap_or_default()).lines() {
        if let Some((_, rest)) = l.split_once("bank frozen: ") {
            let w: Vec<&str> = rest.split(' ').collect();
            if let (Ok(slot), Some(hash)) = (w[0].parse::<u64>(), w.get(2)) {
                let e = out.entry(slot).or_default();
                if !e.iter().any(|h| h == hash) {
                    e.push(hash.to_string());
                }
            }
        }
    }
    out
}
/// slot -> second of the day at which it was frozen, from the time stamp of the same line
pub fn frozen_at(log: &Path) -> BTreeMap<u64, f64> {
    let mut out = BTreeMap::new();
    for l in grep(log, &["bank frozen: "]) {
        let slot = l.split("bank frozen: ").nth(1).and_then(|r| r.split(' ').next()).and_then(|s| s.parse::<u64>().ok());
        let time: Vec<f64> = l.split('T').nth(1).unwrap_or("").split('Z').next().unwrap_or("").split(':').filter_map(|x| x.parse().ok()).collect();
        if let (Some(s), [h, m, sec]) = (slot, &time[..]) {
            out.insert(s, h * 3600.0 + m * 60.0 + sec);
        }
    }
    out
}
pub fn grep(log: &Path, what: &[&str]) -> Vec<String> {
    let text = String::from_utf8_lossy(&fs::read(log).unwrap_or_default()).into_owned();
    text.lines().filter(|l| what.iter().any(|w| l.contains(w))).map(|l| l.to_string()).collect()
}
pub fn tail(log: &Path, n: usize) -> String {
    let text = String::from_utf8_lossy(&fs::read(log).unwrap_or_default()).into_owned();
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}
pub fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap().flatten() {
        let (a, b) = (e.path(), to.join(e.file_name()));
        match e.file_type().map(|t| (t.is_dir(), t.is_file())) {
            Ok((true, _)) => copy_dir(&a, &b),
            Ok((_, true)) => {
                fs::copy(&a, &b).unwrap();
            }
            _ => {}
        }
    }
}
