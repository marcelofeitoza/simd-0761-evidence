//! Host side of this test: the proposal's Poseidon (all widths), the payment
//! circuit in its six modes, Groth16 keys and encodings, the host model of the forest, and the
//! Bank harness copied from an earlier prototype.
pub mod chain;
pub mod circuit;
pub mod forest;
pub mod kit;
pub mod poseidon;

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
pub fn sha256_hex(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex(&Sha256::digest(b))
}
/// Folder of this test: TRICKS_ROOT, else two levels above this crate.
pub fn root() -> std::path::PathBuf {
    match std::env::var_os("TRICKS_ROOT") {
        Some(r) => std::path::PathBuf::from(r),
        None => std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap().to_path_buf(),
    }
}
/// The features active on mainnet (one base58 id per line, '#' comments), intersected with what
/// this Agave knows. Returns (known active ids, ids this Agave does not know).
pub fn mainnet_features() -> (Vec<solana_pubkey::Pubkey>, Vec<String>) {
    let path = root().join("logs/mainnet-active-features.txt");
    let txt = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e} (run tools/mainnet-all-features.sh first)", path.display()));
    let mut known = Vec::new();
    let mut unknown = Vec::new();
    for l in txt.lines() {
        let id = l.split_whitespace().next().unwrap_or("");
        if id.is_empty() || id.starts_with('#') {
            continue;
        }
        let pk: solana_pubkey::Pubkey = id.parse().unwrap();
        if agave_feature_set::FEATURE_NAMES.contains_key(&pk) {
            known.push(pk);
        } else {
            unknown.push(id.to_string());
        }
    }
    (known, unknown)
}
pub mod wallet;
