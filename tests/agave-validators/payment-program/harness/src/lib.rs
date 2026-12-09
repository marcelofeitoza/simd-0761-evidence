//! Host side of the payment test program: reference hash and tree (arkworks), the test circuit and
//! the proof and key encodings. The earlier prototype also had a harness on a Bank (`chain`), which
//! is not included.
pub mod circuit;
pub mod kit;
pub mod poseidon;
pub mod tree;

/// Mirror of the constants of program/src/lib.rs (the program is a separate SBF crate).
pub mod layout {
    pub const IX_INIT: u8 = 0;
    pub const IX_TRANSACT: u8 = 1;
    pub const IX_SPLIT_START: u8 = 2;
    pub const IX_SPLIT_STEP: u8 = 3;
    pub const IX_PROBE: u8 = 4;
    pub const FLAG_COMPRESSED: u8 = 1;
    pub const FLAG_TWO_SINGLES: u8 = 2;

    pub const ERR_PENDING: u32 = 0x14;
    pub const ERR_NO_PENDING: u32 = 0x15;
    pub const ERR_NOT_CANONICAL: u32 = 0x20;
    pub const ERR_UNKNOWN_ROOT: u32 = 0x21;
    pub const ERR_CURVE_SYSCALL: u32 = 0x22;
    pub const ERR_PROOF_INVALID: u32 = 0x23;

    pub const DEPTH: usize = 32;
    pub const ROOT_HISTORY: usize = 8;
    pub const O_INIT: usize = 0;
    pub const O_CURVE: usize = 1;
    pub const O_PENDING: usize = 2;
    pub const O_PLEVEL: usize = 3;
    pub const O_ROOT_POS: usize = 4;
    pub const O_NEXT: usize = 8;
    pub const O_ROOT: usize = 16;
    pub const O_FILLED: usize = 48;
    pub const O_HISTORY: usize = O_FILLED + DEPTH * 32;
    pub const O_PNODE: usize = O_HISTORY + ROOT_HISTORY * 32;
    pub const O_PLEAF: usize = O_PNODE + 32;
    pub const O_PINDEX: usize = O_PLEAF + 32;
    pub const ACCOUNT_LEN: usize = O_PINDEX + 8;

    pub const VK_BLS_LEN: usize = 96 + 3 * 192 + 10 * 96;
    pub const VK_BN_LEN: usize = 64 + 3 * 128 + 10 * 64;
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn sha256_hex(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex(&Sha256::digest(b))
}

/// Folder of this program (payment-program), found at run time: E2E_ROOT (set by the runner),
/// else the parent of the directory cargo starts the binary's package in.
pub fn root() -> std::path::PathBuf {
    match std::env::var_os("E2E_ROOT") {
        Some(r) => std::path::PathBuf::from(r),
        None => std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf(),
    }
}
