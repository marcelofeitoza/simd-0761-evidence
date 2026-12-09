//! The 64 x 64 -> 128 limb product. With the feature `m3` on an sBPF target it is one static call of
//! sol_multi3 (SIMD-0645: r0, r2 = low, high 64 bits of (r1 + r2 2^64)(r3 + r4 2^64) mod 2^128, 1 unit).
//! Elsewhere it is the u128 multiply (on sBPF v3 that is the compiler's software __multi3).
#[cfg(all(feature = "m3", target_os = "solana"))]
solana_define_syscall::define_syscall!(fn sol_multi3(a_lo: u64, a_hi: u64, b_lo: u64, b_hi: u64) -> u128);

#[inline(always)]
pub fn mul(a: u64, b: u64) -> (u64, u64) {
    #[cfg(all(feature = "m3", target_os = "solana"))]
    let p = unsafe { sol_multi3(a, 0, b, 0) };
    #[cfg(not(all(feature = "m3", target_os = "solana")))]
    let p = (a as u128) * (b as u128);
    (p as u64, (p >> 64) as u64)
}
