//! Rust port of the Poseidon authors' reference parameter scripts (repository "hadeshash",
//! commit 208b5a164c6a252b137997694d90931b2bb851c5, files `code/generate_params_poseidon.sage`
//! and `code/calc_round_numbers.py`). The two scripts are not kept in this folder and were not run
//! for this port. They were run later (tests/authors-script). The tests of this crate parse published
//! instance files and test vectors of that repository from a folder `ref/hadeshash/code`, which is not
//! included.
//!
//! What is ported, function by function:
//!
//! | reference (sage / python)                         | here                                   |
//! |----------------------------------------------------|----------------------------------------|
//! | `sat_inequiv_alpha` (current, generate_params)     | `rounds::current::sat_inequiv_alpha`   |
//! | `find_FD_round_numbers`, `calc_final_numbers_fixed` | `rounds::current::*`                   |
//! | `sat_inequiv_alpha` (deprecated calc_round_numbers) | `rounds::deprecated::sat_inequiv_alpha` |
//! | `grain_sr_generator`, `grain_random_bits`, `init_generator` | `grain::Grain`                 |
//! | `generate_constants` (GF(p) branch)                | `grain::generate_constants`            |
//! | `create_mds_p`                                     | `grain::create_mds_p`                  |
//! | `generate_vectorspace`, `subspace_times_matrix`    | `mds_checks::*`                        |
//! | `algorithm_1`, `algorithm_2`, `algorithm_3`        | `mds_checks::algorithm_{1,2,3}`        |
//! | `generate_matrix` (GF(p) branch, resample loop)    | `mds_checks::generate_matrix`          |
//! | `perm` of `poseidonperm_x5_255_3.sage`             | `perm::permutation`                    |
//!
//! Not ported: the GF(2^n) branches and the `alpha == -1` (inverse S-box) branch of the deprecated
//! script. Neither is reachable for a prime field with the x^5 S-box.
//!
//! All field arithmetic is plain `num-bigint` modular arithmetic, so this crate shares no code
//! with arkworks, light-poseidon or the vendored `solana-poseidon`.

pub mod field;
pub mod fixtures;
pub mod grain;
pub mod linalg;
pub mod mds_checks;
pub mod perm;
pub mod report;
pub mod rounds;
pub mod table;

pub use num_bigint::BigUint;

/// BLS12-381 scalar field modulus r (255 bits).
pub const BLS12_381_R_HEX: &str = "73eda753299d7d483339d80809a1d80553bda402fffe5bfeffffffff00000001";
/// BN254 scalar field modulus (254 bits), used only to validate the port against parameters that
/// are already deployed (`Parameters::Bn254X5`).
pub const BN254_R_HEX: &str = "30644e72e131a029b85045b68181585d2833e84879b9709143e1f593f0000001";

pub fn hex_to_big(s: &str) -> BigUint {
    let s = s.strip_prefix("0x").unwrap_or(s);
    BigUint::parse_bytes(s.as_bytes(), 16).expect("hex")
}

pub fn big_to_hex64(x: &BigUint) -> String {
    format!("{:064x}", x)
}
