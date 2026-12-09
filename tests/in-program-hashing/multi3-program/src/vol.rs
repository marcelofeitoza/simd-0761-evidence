//! The volatile-load variants V4 (9 limbs of 29 bits) and V5 (5 limbs of 52 bits).
//!
//! This is the ONLY hash source file that contains `unsafe`. The arithmetic itself is the
//! generic code of fe29.rs and fe52.rs, which are compiled under `#![forbid(unsafe_code)]`; here
//! it is instantiated with a limb load and store that use `read_volatile` and `write_volatile`,
//! so each use of a limb is one load straight from the operand, in source order, and nothing is
//! spilled. The generic code picks the load by the constant `Mode::VOL`: true here, false for
//! the safe modes, whose programs therefore contain only ordinary reads and writes.
//!
//! The program files of the variants marked `safe` are built without this file: lib.rs declares
//! `mod vol` only under the cargo features `v4` and `v5`. The harness compiles it on the host
//! (included by path) to validate V4 and V5 against ark-ff.
use crate::fe29::Mode;

#[inline(always)]
fn ld_volatile(p: &u64) -> u64 {
    // SAFETY: `p` is a valid, aligned, initialised reference.
    unsafe { core::ptr::read_volatile(p) }
}
#[inline(always)]
fn st_volatile(p: &mut u64, v: u64) {
    // SAFETY: `p` is a valid, aligned, exclusive reference.
    unsafe { core::ptr::write_volatile(p, v) }
}

/// volatile loads for the 9x29 representation; the 6 low limbs of the second operand are cached
pub struct Vol;
impl Mode for Vol {
    const VOL: bool = true;
    const NC: usize = 6;
    #[inline(always)]
    fn ld_vol(p: &u64) -> u64 {
        ld_volatile(p)
    }
    #[inline(always)]
    fn st_vol(p: &mut u64, v: u64) {
        st_volatile(p, v)
    }
}
/// volatile loads for the 5x52 representation; all 5 limbs of the first operand are cached
pub struct Vol52;
impl Mode for Vol52 {
    const VOL: bool = true;
    const NC: usize = 5;
    #[inline(always)]
    fn ld_vol(p: &u64) -> u64 {
        ld_volatile(p)
    }
    #[inline(always)]
    fn st_vol(p: &mut u64, v: u64) {
        st_volatile(p, v)
    }
}

/// V4: the four out-of-line field operations of fe29.rs with volatile loads
pub mod v29 {
    use super::Vol;
    use crate::fe29::{dot3_add_impl, mul_acc_impl, mul_impl, sqr_impl, Fe, Ops};
    crate::fe29::ops_impl!(OpsVol, Vol, mul_v, sqr_v, dot3_add_v, mul_acc_v);
}
/// V5: the four out-of-line field operations of fe52.rs with volatile loads
pub mod v52 {
    use super::Vol52;
    use crate::fe52::{dot3_add_impl, mul_acc_impl, mul_impl, sqr_impl, Fe, Ops};
    crate::fe52::ops_impl!(OpsVol, Vol52, mul_v, sqr_v, dot3_add_v, mul_acc_v);
}
