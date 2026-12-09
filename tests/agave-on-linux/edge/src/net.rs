//! Validators in network namespaces of their own: one bridge per test, one namespace per node, each with
//! its own address, so that tc netem can delay and drop packets between them, and so that no port of
//! this test can meet one of another test. The harness stays in the root namespace and reaches every
//! node through the bridge. Traffic to the harness (10.187.X.1) bypasses netem.
use crate::{rpc::Rpc, Env};
use solana_keypair::Keypair;
use solana_pubkey::Pubkey;
use solana_signer::Signer;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

pub fn sh(cmd: &str) -> Result<String, String> {
    let o = Command::new("bash").arg("-c").arg(cmd).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    if o.status.success() {
        Ok(String::from_utf8_lossy(&o.stdout).into_owned())
    } else {
        Err(format!("{cmd}: {}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
    }
}

/// One bridge and `n` namespaces: <p>-br with 10.187.<subnet>.1, namespace <p><i> with 10.187.<subnet>.(10 + i).
pub struct Net {
    pub prefix: String,
    pub subnet: u8,
    pub n: usize,
}
impl Net {
    pub fn up(prefix: &str, subnet: u8, n: usize) -> Result<Net, String> {
        let net = Net { prefix: prefix.into(), subnet, n };
        net.down();
        let br = format!("{prefix}-br");
        sh(&format!("sudo -n ip link add {br} type bridge && sudo -n ip addr add 10.187.{subnet}.1/24 dev {br} && sudo -n ip link set {br} up"))?;
        for i in 0..n {
            let ns = net.ns(i);
            sh(&format!(
                "sudo -n ip netns add {ns} && sudo -n ip link add {ns}h type veth peer name {ns}n && sudo -n ip link set {ns}n netns {ns} \
                 && sudo -n ip link set {ns}h master {br} && sudo -n ip link set {ns}h up \
                 && sudo -n ip netns exec {ns} ip addr add {}/24 dev {ns}n && sudo -n ip netns exec {ns} ip link set {ns}n up \
                 && sudo -n ip netns exec {ns} ip link set lo up",
                net.ip(i)
            ))?;
        }
        Ok(net)
    }
    pub fn ns(&self, i: usize) -> String {
        format!("{}{i}", self.prefix)
    }
    pub fn ip(&self, i: usize) -> String {
        format!("10.187.{}.{}", self.subnet, 10 + i)
    }
    /// Delay and loss for everything node i sends to the other nodes (not to the harness). None removes it.
    pub fn netem(&self, i: usize, spec: Option<&str>) -> Result<(), String> {
        let (ns, dev) = (self.ns(i), format!("{}n", self.ns(i)));
        let _ = sh(&format!("sudo -n ip netns exec {ns} tc qdisc del dev {dev} root"));
        if let Some(spec) = spec {
            sh(&format!(
                "sudo -n ip netns exec {ns} tc qdisc add dev {dev} root handle 1: prio bands 3 priomap 2 2 2 2 2 2 2 2 2 2 2 2 2 2 2 2 \
                 && sudo -n ip netns exec {ns} tc qdisc add dev {dev} parent 1:3 handle 30: netem {spec} limit 1000000 \
                 && sudo -n ip netns exec {ns} tc filter add dev {dev} parent 1: protocol ip prio 1 u32 match ip dst 10.187.{}.1/32 flowid 1:1",
                self.subnet
            ))?;
        }
        Ok(())
    }
    pub fn qdisc(&self, i: usize) -> String {
        sh(&format!("sudo -n ip netns exec {} tc -s qdisc show dev {}n", self.ns(i), self.ns(i))).unwrap_or_default()
    }
    pub fn down(&self) {
        for i in 0..self.n.max(16) {
            let _ = sh(&format!("sudo -n ip netns del {} 2>/dev/null", self.ns(i)));
        }
        let _ = sh(&format!("sudo -n ip link del {}-br 2>/dev/null", self.prefix));
    }
}

/// A build: a folder with agave-validator, agave-ledger-tool, solana-genesis, solana-keygen and solana.
#[derive(Clone)]
pub struct Build {
    pub name: String,
    pub dir: PathBuf,
}
impl Build {
    pub fn bin(&self, b: &str) -> PathBuf {
        self.dir.join(b)
    }
}

pub fn write_key(path: &Path, k: &Keypair) {
    fs::write(path, format!("{:?}", k.to_bytes().to_vec())).unwrap();
}
pub fn read_key(path: &Path) -> Option<Keypair> {
    let bytes: Vec<u8> = serde_json::from_str(&fs::read_to_string(path).ok()?).ok()?;
    Keypair::try_from(&bytes[..]).ok()
}

pub struct Node {
    pub name: String,
    pub build: Build,
    pub slot: usize,
    pub ip: String,
    pub ns: String,
    pub id_file: PathBuf,
    pub identity: Pubkey,
    pub vote: Pubkey,
    pub ledger: PathBuf,
    pub dir: PathBuf,
    pub logs: Vec<PathBuf>,
    pub rpc: Rpc,
    /// set when the process ends: its exit status
    pub ended: Arc<Mutex<Option<String>>>,
    pub starts: u32,
}

impl Node {
    /// Start the validator. `extra` comes after the common arguments.
    pub fn start(&mut self, env: &Env, extra: &[String]) -> Result<(), String> {
        self.starts += 1;
        let log = self.dir.join(format!("{}.{}.log", self.name, self.starts));
        let out = fs::File::create(self.dir.join(format!("{}.{}.out", self.name, self.starts))).unwrap();
        let mut a: Vec<String> = [
            ("--identity", self.id_file.display().to_string()),
            ("--vote-account", self.vote.to_string()),
            ("--ledger", self.ledger.display().to_string()),
            ("--bind-address", self.ip.clone()),
            ("--rpc-bind-address", self.ip.clone()),
            ("--gossip-port", "8001".into()),
            ("--dynamic-port-range", "8100-8400".into()),
            ("--rpc-port", "8899".into()),
            ("--log", log.display().to_string()),
        ]
        .into_iter()
        .flat_map(|(k, v)| [k.to_string(), v])
        .collect();
        for flag in ["--full-rpc-api", "--enable-rpc-transaction-history", "--enable-extended-tx-metadata-storage", "--allow-private-addr", "--no-os-network-limits-test", "--no-os-network-stats-reporting", "--no-os-memory-stats-reporting", "--no-os-cpu-stats-reporting", "--no-os-disk-stats-reporting", "--no-xdp", "--no-port-check"] {
            a.push(flag.into());
        }
        if extra.iter().any(|x| x == "--no-voting") {
            // a node without a vote account: drop --vote-account and its value
            let k = a.iter().position(|x| x == "--vote-account").unwrap();
            a.drain(k..k + 2);
        }
        a.extend(extra.iter().cloned());
        let (uid, gid) = (sh("id -u")?.trim().to_string(), sh("id -g")?.trim().to_string());
        let mut c = Command::new("sudo");
        c.args(["-n", "prlimit", "--nofile=1000000:1000000", "--memlock=unlimited:unlimited", "ip", "netns", "exec", &self.ns, "setpriv"])
            .args([format!("--reuid={uid}"), format!("--regid={gid}"), "--init-groups".into(), "env".into(), "-i".into()])
            .arg(format!("HOME={}", env.work.join("home").display()))
            .arg("PATH=/usr/bin:/bin")
            // the program cache's own statistics, one line a bank (Prunes-Environment shows a rebuild for a new
            // program runtime environment); the module is program_cache::metrics on master, program_metrics on v4.5
            .arg("RUST_LOG=info,solana_metrics=warn,solana_program_runtime::program_cache::metrics=debug,solana_program_runtime::program_metrics=debug")
            .arg("RUST_BACKTRACE=1")
            .arg(self.build.bin("agave-validator"))
            .args(&a)
            .current_dir(&self.dir)
            .stdin(Stdio::null())
            .stdout(out.try_clone().unwrap())
            .stderr(out);
        let mut child = c.spawn().map_err(|e| e.to_string())?;
        self.logs.push(log);
        let ended = Arc::new(Mutex::new(None));
        self.ended = ended.clone();
        std::thread::spawn(move || {
            let s = child.wait().map(|s| s.to_string()).unwrap_or_else(|e| e.to_string());
            *ended.lock().unwrap() = Some(s);
        });
        env.say(&format!("{} ({}) started{}", self.name, self.build.name, if extra.is_empty() { String::new() } else { format!(" with {}", extra.join(" ")) }));
        Ok(())
    }
    pub fn pid(&self) -> Option<u32> {
        let pat = format!("agave-validator .*--ledger {} ", self.ledger.display());
        sh(&format!("pgrep -u $(id -u) -f -- '{pat}'")).ok()?.lines().next()?.trim().parse().ok()
    }
    pub fn alive(&self) -> bool {
        self.ended.lock().unwrap().is_none()
    }
    pub fn exit_status(&self) -> Option<String> {
        self.ended.lock().unwrap().clone()
    }
    fn wait_gone(&self, secs: u64) -> bool {
        let t = Instant::now();
        while self.alive() && t.elapsed() < Duration::from_secs(secs) {
            std::thread::sleep(Duration::from_millis(200));
        }
        !self.alive()
    }
    /// SIGKILL: as a crash
    pub fn kill(&self) {
        if let Some(p) = self.pid() {
            let _ = sh(&format!("kill -9 {p}"));
        }
        self.wait_gone(60);
    }
    /// The validator's own exit request, as an operator restarts it
    pub fn exit(&self, env: &Env) -> bool {
        let o = Command::new(self.build.bin("agave-validator"))
            .env("HOME", env.work.join("home"))
            .args(["--ledger", &self.ledger.display().to_string(), "exit", "--force", "--skip-new-snapshot-check", "--skip-health-check"])
            .output();
        let ok = self.wait_gone(180);
        if !ok {
            env.say(&format!("{} did not exit by itself ({:?}); killed", self.name, o.map(|o| String::from_utf8_lossy(&o.stderr).into_owned())));
            self.kill();
        }
        ok
    }
    /// slot -> the bank hashes this node froze it with, from all its logs
    pub fn frozen(&self) -> BTreeMap<u64, Vec<String>> {
        let mut out: BTreeMap<u64, Vec<String>> = BTreeMap::new();
        for log in &self.logs {
            for (s, hs) in frozen(log) {
                let e = out.entry(s).or_default();
                for h in hs {
                    if !e.contains(&h) {
                        e.push(h);
                    }
                }
            }
        }
        out
    }
    pub fn grep(&self, what: &[&str]) -> Vec<String> {
        let mut v: Vec<String> = self.logs.iter().flat_map(|l| grep(l, what)).collect();
        for k in 1..=self.starts {
            v.extend(grep(&self.dir.join(format!("{}.{k}.out", self.name)), what));
        }
        v
    }
    /// the bank hash mismatches, panics and errors that a node of another build reports
    pub fn refusals(&self) -> Vec<String> {
        self.grep(&["leader said the bank hash should be", "bank hash mismatch", "has been finalized, however"])
    }
}

/// The program cache statistics a node logged, one line a new bank (see Node::start): (number of lines, the sum of
/// Prunes-Environment, the slot of the last bank frozen before the first line where it is not 0, the sum of
/// Insertions in the lines logged while the last frozen bank was in [from, to)).
pub fn cache_stats(log: &Path, from: u64, to: u64) -> (u64, u64, Option<u64>, u64) {
    let (mut lines, mut prunes, mut first, mut inserts, mut last_frozen) = (0u64, 0u64, None, 0u64, 0u64);
    let field = |l: &str, k: &str| -> u64 { l.split(&format!("{k}: ")).nth(1).and_then(|x| x.split(',').next()).and_then(|x| x.trim().parse().ok()).unwrap_or(0) };
    for l in String::from_utf8_lossy(&fs::read(log).unwrap_or_default()).lines() {
        if let Some((_, rest)) = l.split_once("bank frozen: ") {
            if let Ok(s) = rest.split(' ').next().unwrap_or("").parse::<u64>() {
                last_frozen = s;
            }
        } else if l.contains("Loaded Programs Cache Stats") {
            lines += 1;
            let p = field(l, "Prunes-Environment");
            if p > 0 && first.is_none() {
                first = Some(last_frozen);
            }
            prunes += p;
            if last_frozen >= from && last_frozen < to {
                inserts += field(l, "Insertions");
            }
        }
    }
    (lines, prunes, first, inserts)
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
pub fn grep(log: &Path, what: &[&str]) -> Vec<String> {
    let text = String::from_utf8_lossy(&fs::read(log).unwrap_or_default()).into_owned();
    text.lines().filter(|l| what.iter().any(|w| l.contains(w))).map(|l| l.to_string()).collect()
}

/// A validator of the cluster.
pub struct Member {
    pub name: String,
    pub build: Build,
    /// in genesis, with the same stake as the others
    pub staked: bool,
}

pub struct Cluster {
    pub dir: PathBuf,
    pub genesis: PathBuf,
    pub nodes: Vec<Node>,
    pub payer: Keypair,
    pub net: Net,
}

pub struct GenesisOpts {
    pub slots_per_epoch: u64,
    pub extra: Vec<String>,
}

impl Cluster {
    /// Genesis by the UNPATCHED solana-genesis of `env.u` (as on a live cluster, the new feature does not exist
    /// there); every feature it knows is active except SIMD-0500 and those in `opts.extra`.
    pub fn new(env: &Env, name: &str, subnet: u8, members: &[Member], opts: &GenesisOpts) -> Result<Cluster, String> {
        let dir = env.work.join("run").join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir_all(env.work.join("home")).unwrap();
        // EDGE_SUBNET_OFFSET lets a second build run beside the first, in other namespaces
        let subnet = subnet + std::env::var("EDGE_SUBNET_OFFSET").ok().and_then(|s| s.parse::<u8>().ok()).unwrap_or(0);
        let net = Net::up(&format!("x{subnet:02}"), subnet, members.len())?;
        let payer = Keypair::new();
        write_key(&dir.join("payer.json"), &payer);
        let mut args: Vec<String> = vec![];
        let mut nodes = vec![];
        for (i, m) in members.iter().enumerate() {
            let keys = [Keypair::new(), Keypair::new(), Keypair::new()];
            let id = dir.join(format!("{}-id.json", m.name));
            write_key(&id, &keys[0]);
            if m.staked {
                args.push("--bootstrap-validator".into());
                args.extend(keys.iter().map(|k| k.pubkey().to_string()));
                args.push("--bootstrap-validator-bls-pubkey".into());
                args.push(env.run(&env.p.bin("solana-keygen"), &["bls-pubkey", id.to_str().unwrap()])?.trim().to_string());
            }
            nodes.push(Node {
                name: m.name.clone(),
                build: m.build.clone(),
                slot: i,
                ip: net.ip(i),
                ns: net.ns(i),
                id_file: id,
                identity: keys[0].pubkey(),
                vote: keys[1].pubkey(),
                ledger: dir.join(format!("ledger-{}", m.name)),
                dir: dir.clone(),
                logs: vec![],
                rpc: Rpc::at(&net.ip(i), 8899),
                ended: Arc::new(Mutex::new(Some("not started".into()))),
                starts: 0,
            });
        }
        let genesis = dir.join("genesis");
        for (k, v) in [
            ("--ledger", genesis.display().to_string()),
            ("--cluster-type", "development".into()),
            ("--hashes-per-tick", "sleep".into()),
            ("--slots-per-epoch", opts.slots_per_epoch.to_string()),
            ("--faucet-pubkey", payer.pubkey().to_string()),
            ("--faucet-lamports", "1000000000000000".into()),
            ("--bootstrap-validator-stake-lamports", "1000000000000".into()),
            ("--deactivate-feature", env.simd_0500.clone()),
        ] {
            args.push(k.into());
            args.push(v);
        }
        args.extend(opts.extra.iter().cloned());
        // EDGE_GENESIS_EXTRA: more genesis arguments, as --deactivate-feature for the features mainnet does not have
        args.extend(std::env::var("EDGE_GENESIS_EXTRA").unwrap_or_default().split_whitespace().map(String::from));
        let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        let text = env.run(&env.u.bin("solana-genesis"), &refs)?;
        for l in text.lines().filter(|l| l.starts_with("Genesis hash") || l.starts_with("Slots per epoch")) {
            env.say(&format!("{name}: {l}"));
        }
        Ok(Cluster { dir, genesis, nodes, payer, net })
    }

    pub fn node(&self, name: &str) -> &Node {
        self.nodes.iter().find(|n| n.name == name).unwrap()
    }
    pub fn node_mut(&mut self, name: &str) -> &mut Node {
        self.nodes.iter_mut().find(|n| n.name == name).unwrap()
    }
    pub fn index(&self, name: &str) -> usize {
        self.nodes.iter().position(|n| n.name == name).unwrap()
    }

    /// Start a node of genesis with its own copy of the genesis ledger. The first one started has no entrypoint.
    pub fn start_from_genesis(&mut self, env: &Env, name: &str, entry: Option<&str>, extra: &[String]) -> Result<(), String> {
        let i = self.index(name);
        let ledger = self.nodes[i].ledger.clone();
        if !ledger.exists() {
            sh(&format!("cp -r {} {}", self.genesis.display(), ledger.display()))?;
        }
        let mut a: Vec<String> = vec!["--no-genesis-fetch".into(), "--no-snapshot-fetch".into()];
        if let Some(e) = entry {
            let ip = self.node(e).ip.clone();
            a.extend(["--entrypoint".into(), format!("{ip}:8001")]);
        }
        a.extend(extra.iter().cloned());
        self.nodes[i].start(env, &a)
    }

    /// Wait until every running node has a finalized slot past `min`.
    pub fn wait_finalized(&self, env: &Env, min: u64, secs: u64) -> Result<(), String> {
        let t = Instant::now();
        loop {
            let slots: Vec<(String, u64)> = self.nodes.iter().filter(|n| n.alive()).map(|n| (n.name.clone(), n.rpc.slot("finalized").unwrap_or(0))).collect();
            if slots.iter().all(|s| s.1 > min) {
                env.say(&format!("finalized slots {slots:?}"));
                return Ok(());
            }
            if t.elapsed() > Duration::from_secs(secs) {
                return Err(format!("the cluster does not finalize past {min}: {slots:?}"));
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }

    pub fn stop_all(&mut self) {
        for n in &self.nodes {
            if n.alive() {
                n.kill();
            }
        }
    }
}

impl Drop for Cluster {
    fn drop(&mut self) {
        self.stop_all();
        self.net.down();
    }
}

/// Replay a copy of a stopped node's ledger with `agave-ledger-tool verify`. Returns (exit status, log).
pub fn verify_ledger(env: &Env, build: &Build, ledger: &Path, log: &Path, extra: &[&str]) -> Result<String, String> {
    let copy = log.with_extension("ledger");
    let _ = fs::remove_dir_all(&copy);
    sh(&format!("cp -r {} {}", ledger.display(), copy.display()))?;
    let f = fs::File::create(log).unwrap();
    let status = Command::new(build.bin("agave-ledger-tool"))
        .env("HOME", env.work.join("home"))
        .env("RUST_LOG", "info,solana_metrics=warn")
        .args(["--ledger", copy.to_str().unwrap(), "verify"])
        .args(extra)
        .stdout(f.try_clone().unwrap())
        .stderr(f)
        .status()
        .map_err(|e| format!("agave-ledger-tool: {e}"))?;
    let _ = fs::remove_dir_all(&copy);
    Ok(status.to_string())
}

/// For slots from..=to: (slots frozen by at least two of these maps, slots where they differ, the first such slot)
pub fn agree(maps: &[&BTreeMap<u64, Vec<String>>], from: u64, to: u64) -> (u64, u64, Option<u64>) {
    let (mut common, mut differ, mut first) = (0, 0, None);
    for s in from..=to {
        let have: Vec<&Vec<String>> = maps.iter().filter_map(|m| m.get(&s)).collect();
        if have.len() < 2 {
            continue;
        }
        common += 1;
        let mut all: Vec<&String> = have.iter().flat_map(|v| v.iter()).collect();
        all.sort();
        all.dedup();
        if all.len() > 1 {
            differ += 1;
            first = first.or(Some(s));
        }
    }
    (common, differ, first)
}

/// The snapshot a start loaded, from the validator's log: (full snapshot slot, incremental snapshot slot), or
/// for a local bank snapshot (fastboot) its slot as the full one. None if it started from genesis.
pub fn loaded_snapshot(log: &Path) -> Option<(u64, Option<u64>, String)> {
    let l = grep(log, &["Loading bank from"]).into_iter().next()?;
    let num = |s: &str, pre: &str| -> Option<u64> { s.split(pre).nth(1)?.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok() };
    if l.contains("snapshot dir") {
        // .../snapshot/<slot>
        let slot = l.trim_end().rsplit('/').find_map(|p| p.parse::<u64>().ok());
        return slot.map(|s| (s, None, l.clone()));
    }
    let full = num(&l, "/snapshot-")?;
    let inc = l.split("incremental-snapshot-").nth(1).and_then(|r| r.split('-').nth(1)).and_then(|s| s.parse().ok());
    Some((full, inc, l.clone()))
}
