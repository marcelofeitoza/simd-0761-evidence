//! Host validation. Run by the runner (xtask) with `cargo test --release -p harness`.
//!
//! The field and permutation sources that run on chain are compiled here a second time (the same
//! files, included by path) and checked against ark-ff on the host, with integer-overflow panics
//! and debug assertions enabled (see the workspace Cargo.toml). The on-chain runs are in xtask.
//! The included files are outside this package; harness/build.rs makes cargo rebuild these tests
//! when one of them changes, also after the folder was moved together with its target directory.
use ark_bls12_381::Fr;
use ark_ff::{Field, One, PrimeField, Zero};
use harness::*;

#[path = "../../program/src/consts.rs"]
#[allow(dead_code)]
mod consts;
#[path = "../../program/src/fe29.rs"]
#[allow(dead_code)]
mod fe29;
#[path = "../../program/src/fe52.rs"]
#[allow(dead_code)]
mod fe52;
#[path = "../../program/src/fe64.rs"]
#[allow(dead_code)]
mod fe64;
#[path = "../../program/src/vol.rs"]
#[allow(dead_code)]
mod vol;

// ------------------------------------------------------------------ host helpers
fn tables64() -> fe64::Tables64<'static> {
    fe64::Tables64 { first: &consts::O64_FIRST, mds: &consts::MDS64, pre: &consts::O64_PRE, part: &consts::O64_PART, last: &consts::O64_LAST }
}
fn tables29() -> fe29::Tables29<'static> {
    fe29::Tables29 {
        init: &consts::C29_INIT[0],
        mds: &consts::MDS29,
        pre: &consts::PRE29,
        add_first: &consts::ADD_FIRST29,
        part_row: &consts::PART_ROW29,
        part_w: &consts::PART_W29,
        c_after: &consts::C_AFTER_29,
        add_last: &consts::ADD_LAST29,
    }
}
fn tables52() -> fe52::Tables52<'static> {
    fe52::Tables52 {
        init: &consts::C52_INIT[0],
        mds: &consts::MDS52S,
        pre: &consts::PRE52S,
        add_first: &consts::ADD_FIRST52,
        part_row: &consts::PART_ROW52S,
        part_w: &consts::PART_W52,
        c_after: &consts::C_AFTER_52,
        add_last: &consts::ADD_LAST52,
        one_s: &consts::ONE52S,
    }
}
/// integer value of a 5x52 limb vector, reduced mod r
fn val52(l: &fe52::Fe) -> Fr {
    let base = Fr::from(1u64 << 52);
    let mut acc = Fr::zero();
    for i in (0..5).rev() {
        acc = acc * base + Fr::from(l[i]);
    }
    acc
}
fn host52<O: fe52::Ops>(a: &Fr, b: &Fr) -> [u8; 32] {
    let (mut x, mut y, mut o) = (fe52::ZERO, fe52::ZERO, fe52::ZERO);
    fe52::from_le_bytes::<O>(&mut x, &le32(a), &consts::R2_52S);
    fe52::from_le_bytes::<O>(&mut y, &le32(b), &consts::R2_52S);
    fe52::poseidon::<O>(&tables52(), &x, &y, &mut o);
    fe52::to_le_bytes(&o)
}
/// integer value of a 9x29 limb vector, reduced mod r
fn val29(l: &fe29::Fe) -> Fr {
    let base = Fr::from(1u64 << 29);
    let mut acc = Fr::zero();
    for i in (0..9).rev() {
        acc = acc * base + Fr::from(l[i]);
    }
    acc
}
fn r261_inv() -> Fr {
    Fr::from(2u64).pow([261u64]).inverse().unwrap()
}
fn host64_dense<F: fe64::Field64>(a: &Fr, b: &Fr) -> [u8; 32] {
    let (mut x, mut y, mut o) = ([0u64; 4], [0u64; 4], [0u64; 4]);
    fe64::from_le_bytes::<F>(&mut x, &le32(a), &consts::R2_64);
    fe64::from_le_bytes::<F>(&mut y, &le32(b), &consts::R2_64);
    fe64::poseidon_dense::<F>(&consts::RC64, &consts::MDS64, &x, &y, &mut o);
    fe64::to_le_bytes::<F>(&o)
}
fn host64_sparse<F: fe64::Field64>(a: &Fr, b: &Fr) -> [u8; 32] {
    let (mut x, mut y, mut o) = ([0u64; 4], [0u64; 4], [0u64; 4]);
    fe64::from_le_bytes::<F>(&mut x, &le32(a), &consts::R2_64);
    fe64::from_le_bytes::<F>(&mut y, &le32(b), &consts::R2_64);
    fe64::poseidon_sparse::<F>(&tables64(), &x, &y, &mut o);
    fe64::to_le_bytes::<F>(&o)
}
fn host29<O: fe29::Ops>(a: &Fr, b: &Fr) -> [u8; 32] {
    let (mut x, mut y, mut o) = (fe29::ZERO, fe29::ZERO, fe29::ZERO);
    fe29::from_le_bytes::<O>(&mut x, &le32(a), &consts::R2_29);
    fe29::from_le_bytes::<O>(&mut y, &le32(b), &consts::R2_29);
    fe29::poseidon::<O>(&tables29(), &x, &y, &mut o);
    fe29::to_le_bytes(&o)
}
fn edge_values() -> Vec<Fr> {
    let mut v = vec![Fr::zero(), Fr::one(), -Fr::one(), Fr::from(2u64), -Fr::from(2u64), Fr::from(u64::MAX)];
    v.push(Fr::from(2u64).pow([254u64]));
    v.push(Fr::from(2u64).pow([255u64])); // reduced
    for i in 0..40 {
        v.push(rnd_fr("edge", i));
    }
    v
}

// ------------------------------------------------------------------ host tests
#[test]
fn host_field_constants() {
    let m = <Fr as PrimeField>::MODULUS.0;
    assert_eq!(m, fe64::MODULUS, "4x64 modulus");
    assert_eq!(fe64::MODULUS[0].wrapping_mul(fe64::INV), u64::MAX, "INV = -r^-1 mod 2^64");
    assert_eq!(val29(&fe29::P), Fr::zero(), "29-bit modulus limbs must sum to r");
    assert_eq!(fe29::P[0], 1);
    assert!(fe29::P.iter().all(|l| *l <= fe29::MASK));
    assert_eq!(val52(&fe52::P), Fr::zero(), "52-bit modulus limbs must sum to r");
    assert_eq!(fe52::P[0].wrapping_mul(fe52::N0) & fe52::MASK, fe52::MASK, "N0 = -r^-1 mod 2^52");
    println!("HOST constants ok: 4x64 modulus equals ark-bls12-381 FrConfig::MODULUS; INV ok; 29-bit modulus limbs ok");
}

#[test]
fn host_field_ops_match_ark() {
    let vals = edge_values();
    let rinv = r261_inv();
    let mut n = 0u64;
    for a in &vals {
        for b in &vals {
            let want = *a * *b;
            // 4x64: operate on ark's own Montgomery limbs
            let (x, y) = (mont64(a), mont64(b));
            let mut o = [0u64; 4];
            fe64::mul_u128(&mut o, &x, &y);
            assert_eq!(o, mont64(&want), "mul_u128");
            fe64::mul_split(&mut o, &x, &y);
            assert_eq!(o, mont64(&want), "mul_split");
            fe64::sqr_u128(&mut o, &x);
            assert_eq!(o, mont64(&a.square()), "sqr_u128");
            fe64::sqr_split(&mut o, &x);
            assert_eq!(o, mont64(&a.square()), "sqr_split");
            let mut s = x;
            fe64::add_assign(&mut s, &y);
            assert_eq!(s, mont64(&(*a + *b)), "add_assign");
            // 9x29
            let (x, y) = (mont29(a), mont29(b));
            let mut o = fe29::ZERO;
            fe29::mul(&mut o, &x, &y);
            assert_eq!(val29(&o) * rinv, want, "fe29 mul");
            fe29::sqr(&mut o, &x);
            assert_eq!(val29(&o) * rinv, a.square(), "fe29 sqr");
            let mut acc = y;
            fe29::mul_acc(&mut acc, &x, &y);
            assert_eq!(val29(&acc) * rinv, want + *b, "fe29 mul_acc");
            let c = rnd_fr("c", n);
            let d3 = [x, y, mont29(&c)];
            fe29::dot3_add(&mut o, &d3, &[y, mont29(&c), x], &mont29(&c));
            assert_eq!(val29(&o) * rinv, *a * *b + *b * c + c * *a + c, "fe29 dot3_add");
            // 5x52: operands plain, constants pre-shifted
            let r260inv = Fr::from(2u64).pow([260u64]).inverse().unwrap();
            let (x5, y5) = (mont52(a), mont52(b));
            let mut o5 = fe52::ZERO;
            fe52::mul(&mut o5, &x5, &y5);
            assert_eq!(val52(&o5) * r260inv, want, "fe52 mul");
            vol::v52::mul_v(&mut o5, &x5, &y5);
            assert_eq!(val52(&o5) * r260inv, want, "fe52 mul_v");
            fe52::sqr(&mut o5, &x5);
            assert_eq!(val52(&o5) * r260inv, a.square(), "fe52 sqr");
            vol::v52::sqr_v(&mut o5, &x5);
            assert_eq!(val52(&o5) * r260inv, a.square(), "fe52 sqr_v");
            let mut acc5 = y5;
            fe52::mul_acc(&mut acc5, &x5, &mont52s(b));
            assert_eq!(val52(&acc5) * r260inv, want + *b, "fe52 mul_acc");
            let mut acc5 = y5;
            vol::v52::mul_acc_v(&mut acc5, &x5, &mont52s(b));
            assert_eq!(val52(&acc5) * r260inv, want + *b, "fe52 mul_acc_v");
            let d5 = [x5, y5, mont52(&c)];
            let c5 = [mont52s(b), mont52s(&c), mont52s(a)];
            fe52::dot3_add(&mut o5, &d5, &c5, &mont52(&c));
            assert_eq!(val52(&o5) * r260inv, *a * *b + *b * c + c * *a + c, "fe52 dot3_add");
            vol::v52::dot3_add_v(&mut o5, &d5, &c5, &mont52(&c));
            assert_eq!(val52(&o5) * r260inv, *a * *b + *b * c + c * *a + c, "fe52 dot3_add_v");
            let mut t5 = fe52::ZERO;
            fe52::from_le_bytes::<vol::v52::OpsVol>(&mut t5, &le32(a), &consts::R2_52S);
            assert_eq!(fe52::to_le_bytes(&t5), le32(a), "fe52 bytes round trip");
            // volatile-mode 9x29 functions
            let mut ov = fe29::ZERO;
            vol::v29::mul_v(&mut ov, &x, &y);
            assert_eq!(val29(&ov) * rinv, want, "fe29 mul_v");
            vol::v29::sqr_v(&mut ov, &x);
            assert_eq!(val29(&ov) * rinv, a.square(), "fe29 sqr_v");
            // byte round trip through the Montgomery domain
            let mut t = fe29::ZERO;
            fe29::from_le_bytes::<vol::v29::OpsVol>(&mut t, &le32(a), &consts::R2_29);
            assert_eq!(fe29::to_le_bytes(&t), le32(a), "fe29 bytes round trip");
            let mut t = [0u64; 4];
            fe64::from_le_bytes::<fe64::FSplit>(&mut t, &le32(a), &consts::R2_64);
            assert_eq!(t, mont64(a));
            assert_eq!(fe64::to_le_bytes::<fe64::FU128>(&t), le32(a), "fe64 bytes round trip");
            n += 1;
        }
    }
    println!("HOST field ops ok: {n} operand pairs; fe64 (u128, split-32), fe29 (safe, volatile) and fe52 (safe, volatile) equal ark-ff");
}

/// Extreme limb patterns for the unsaturated code. Any u64 overflow in a column panics here
/// (overflow-checks = true for this crate) and the top-limb debug assertion is active.
#[test]
fn host_fe29_extreme_limbs() {
    let rinv = r261_inv();
    let m29 = fe29::MASK;
    let m30 = (1u64 << 30) - 1;
    // tight operand with the largest value the schedule can reach (below 60 r): top limb = floor(60r / 2^232) - 1
    let r_top = fe29::P[8]; // floor(r / 2^232)
    let big_tight: fe29::Fe = [m29, m29, m29, m29, m29, m29, m29, m29, 60 * r_top - 1];
    // "loose" operand (one un-normalised limb-wise addition), value below 61 r
    let big_loose: fe29::Fe = [m30, m30, m30, m30, m30, m30, m30, m30, 60 * r_top - 1];
    // constant-like operand: below r, all low limbs saturated
    let konst: fe29::Fe = [m29, m29, m29, m29, m29, m29, m29, m29, r_top - 1];
    let small_tight: fe29::Fe = [m29, m29, m29, m29, m29, m29, m29, m29, 4 * r_top - 1];
    // raw limb vectors: redc gives val(out) * 2^261 == val(x) * val(y) (+ val(add) * 2^261)
    let rr = Fr::from(2u64).pow([261u64]);
    let _ = rinv;
    let mut o = fe29::ZERO;
    fe29::sqr(&mut o, &big_loose);
    assert_eq!(val29(&o) * rr, val29(&big_loose).square());
    let sq_out = o;
    fe29::mul(&mut o, &sq_out, &big_loose);
    assert_eq!(val29(&o) * rr, val29(&sq_out) * val29(&big_loose));
    fe29::mul(&mut o, &big_tight, &big_loose);
    assert_eq!(val29(&o) * rr, val29(&big_tight) * val29(&big_loose));
    // sparse row 0 at the end of the partial rounds: [x0 (small), s1, s2 (large)] . constants + constant
    let x = [small_tight, big_tight, big_tight];
    fe29::dot3_add(&mut o, &x, &[konst, konst, konst], &konst);
    assert_eq!(val29(&o) * rr, (val29(&small_tight) + val29(&big_tight) + val29(&big_tight)) * val29(&konst) + val29(&konst) * rr);
    // s1 <- w*x0 + s1 with s1 just under the largest value that still leaves room for one more step
    let mut acc: fe29::Fe = [m29, m29, m29, m29, m29, m29, m29, m29, 58 * r_top - 1];
    let before = val29(&acc);
    fe29::mul_acc(&mut acc, &small_tight, &konst);
    assert_eq!(val29(&acc) * rr, val29(&small_tight) * val29(&konst) + before * rr);
    println!("HOST fe29 extreme-limb cases ok (no column overflow, top limb in range)");
}

/// Extreme limb patterns for the 5x52 code (sBPF v2 variant), same idea as above.
#[test]
fn host_fe52_extreme_limbs() {
    let rr = Fr::from(2u64).pow([260u64]);
    let m52 = fe52::MASK;
    let r_top = fe52::P[4]; // floor(r / 2^208)
    let sh = |l: fe52::Fe| -> fe52::Fe { l.map(|x| x << 12) };
    // largest state[1] / state[2] the schedule can reach (below 62 r); only ever the un-shifted operand
    let big: fe52::Fe = [m52, m52, m52, m52, 61 * r_top - 1];
    // S-box input bound (below 6 r), tight
    let small: fe52::Fe = [m52, m52, m52, m52, 5 * r_top - 1];
    // constant-like operand: below r, low limbs saturated
    let konst: fe52::Fe = [m52, m52, m52, m52, r_top - 1];
    for vol in [false, true] {
        let mut o = fe52::ZERO;
        if vol { vol::v52::sqr_v(&mut o, &small) } else { fe52::sqr(&mut o, &small) };
        assert_eq!(val52(&o) * rr, val52(&small).square());
        if vol { vol::v52::mul_v(&mut o, &big, &small) } else { fe52::mul(&mut o, &big, &small) };
        assert_eq!(val52(&o) * rr, val52(&big) * val52(&small));
        let x = [small, big, big];
        let cs = [sh(konst), sh(konst), sh(konst)];
        if vol { vol::v52::dot3_add_v(&mut o, &x, &cs, &konst) } else { fe52::dot3_add(&mut o, &x, &cs, &konst) };
        assert_eq!(val52(&o) * rr, (val52(&small) + val52(&big) + val52(&big)) * val52(&konst) + val52(&konst) * rr);
        assert!(o[4] <= m52, "dot product output must be tight");
        let mut acc: fe52::Fe = [m52, m52, m52, m52, 60 * r_top - 1];
        let before = val52(&acc);
        if vol { vol::v52::mul_acc_v(&mut acc, &small, &sh(konst)) } else { fe52::mul_acc(&mut acc, &small, &sh(konst)) };
        assert_eq!(val52(&acc) * rr, val52(&small) * val52(&konst) + before * rr);
        // the refresh step after the partial rounds: big * 1 + constant must come out tight
        let mut s1 = konst;
        if vol { vol::v52::mul_acc_v(&mut s1, &big, &consts::ONE52S) } else { fe52::mul_acc(&mut s1, &big, &consts::ONE52S) };
        assert_eq!(val52(&s1), val52(&big) + val52(&konst));
        assert!(s1[4] <= m52, "refreshed state must be tight");
    }
    println!("HOST fe52 extreme-limb cases ok (no column overflow, shifted operands tight)");
}

#[test]
fn host_forms_agree() {
    let d = dense_params();
    let o = optimise(&d);
    let vals = edge_values();
    let mut n = 0;
    for (i, a) in vals.iter().enumerate() {
        for b in vals.iter().skip(i % 5).step_by(5) {
            let want = hash_dense(&d, *a, *b);
            assert_eq!(hash_opt(&d, &o, *a, *b), want, "ark optimised != ark dense");
            let w = le32(&want);
            assert_eq!(host64_dense::<fe64::FU128>(a, b), w, "V1 (u128) != ark dense");
            assert_eq!(host64_dense::<fe64::FSplit>(a, b), w, "V1 (split) != ark dense");
            assert_eq!(host64_sparse::<fe64::FU128>(a, b), w, "V2 (u128) != ark dense");
            assert_eq!(host64_sparse::<fe64::FSplit>(a, b), w, "V2 (split) != ark dense");
            assert_eq!(host29::<fe29::OpsSafe>(a, b), w, "V3 != ark dense");
            assert_eq!(host29::<vol::v29::OpsVol>(a, b), w, "V4 != ark dense");
            assert_eq!(host52::<fe52::OpsSafe>(a, b), w, "V5s != ark dense");
            assert_eq!(host52::<vol::v52::OpsVol>(a, b), w, "V5 != ark dense");
            n += 1;
        }
    }
    println!("HOST dense == optimised: {n} input pairs; ark dense == ark optimised == V1a == V1b == V2a == V2b == V3 == V4 == V5s == V5 (same source files as on chain)");
}


/// Every variant, compiled from the on-chain source files, reproduces the known answers of the
/// proposal's 2-input hash: 1 value published by third parties, hash(1, 2), and 3 vectors that
/// are the prototype's own (see `KNOWN_ANSWERS`).
#[test]
fn host_known_answers() {
    let d = dense_params();
    let o = optimise(&d);
    for (a, b, want, _third_party) in KNOWN_ANSWERS {
        let (a, b) = (fr_from_be_hex(a), fr_from_be_hex(b));
        let w = fr_from_be_hex(want);
        assert_eq!(hash_dense(&d, a, b), w, "ark textbook form");
        assert_eq!(hash_opt(&d, &o, a, b), w, "ark optimised form");
        let w = le32(&w);
        assert_eq!(host64_dense::<fe64::FU128>(&a, &b), w, "v1a");
        assert_eq!(host64_dense::<fe64::FSplit>(&a, &b), w, "v1b");
        assert_eq!(host64_sparse::<fe64::FU128>(&a, &b), w, "v2a");
        assert_eq!(host64_sparse::<fe64::FSplit>(&a, &b), w, "v2b");
        assert_eq!(host29::<fe29::OpsSafe>(&a, &b), w, "v3");
        assert_eq!(host29::<vol::v29::OpsVol>(&a, &b), w, "v4");
        assert_eq!(host52::<fe52::OpsSafe>(&a, &b), w, "v5s");
        assert_eq!(host52::<vol::v52::OpsVol>(&a, &b), w, "v5");
    }
    println!("HOST known answers ok: the ark-ff textbook form, the ark-ff optimised form and all eight hand-written variants reproduce {}", known_answers_wording());
}

/// Field operations per hash, counted on the host. These are the numbers quoted in the source
/// comments and in the runner's notes.
#[test]
fn host_operation_counts() {
    let d = dense_params();
    let o = optimise(&d);
    let (a, b) = (rnd_fr("in", 0), rnd_fr("in", 1));
    reset_counts();
    let h1 = hash_dense(&d, a, b);
    let dense = counts();
    reset_counts();
    assert_eq!(hash_opt(&d, &o, a, b), h1);
    let opt = counts();
    assert_eq!((dense, opt), ((656, 160), (432, 160)));
    println!("HOST op count per hash, ark-ff: textbook form mul={} sqr={}; optimised form mul={} sqr={}", dense.0, dense.1, opt.0, opt.1);
    fe64::count::reset();
    assert_eq!(host64_dense::<fe64::FU128>(&a, &b), le32(&h1));
    let c = fe64::count::get();
    assert_eq!(c, (656 + 3, 160));
    println!("HOST op count per hash, 4x64 textbook form (incl. 2 input + 1 output conversions): mul={} sqr={}", c.0, c.1);
    fe64::count::reset();
    assert_eq!(host64_sparse::<fe64::FU128>(&a, &b), le32(&h1));
    let c = fe64::count::get();
    assert_eq!(c, (432 + 3, 160));
    println!("HOST op count per hash, 4x64 optimised form (incl. 2 input + 1 output conversions): mul={} sqr={}", c.0, c.1);
    fe29::count::reset();
    assert_eq!(host29::<fe29::OpsSafe>(&a, &b), le32(&h1));
    let c = fe29::count::get();
    assert_eq!(c, (426 + 2, 160, 430 + 3));
    println!("HOST op count per hash, 9x29 (incl. 2 input + 1 output conversions): limb-products={} sqr={} reductions={}", c.0, c.1, c.2);
    fe52::count::reset();
    assert_eq!(host52::<fe52::OpsSafe>(&a, &b), le32(&h1));
    let c = fe52::count::get();
    assert_eq!(c, (428 + 2, 160, 432 + 3));
    println!("HOST op count per hash, 5x52 (incl. 2 input + 1 output conversions): limb-products={} sqr={} reductions={}", c.0, c.1, c.2);
}
