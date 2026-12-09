//! The TEST circuit. Nine public inputs, two private ones.
//!
//!   public:  root, n0, n1, leaf0, leaf1, ext0, ext1, ext2, ext3
//!   private: k0, k1
//!   n0    = Poseidon(k0, root)        n1    = Poseidon(k1, root)
//!   leaf0 = Poseidon(k0, ext0)        leaf1 = Poseidon(k1, ext1)
//!   ext3  = (ext0 + ext1) * ext2
//!
//! So the two leaves the program appends are bound by the proof as Poseidon outputs of the same
//! hash the tree uses, every public input takes part in a constraint, and `root` is the value the
//! program checks against its root history. What it does NOT prove: membership of anything in the
//! tree, value conservation, or nullifier uniqueness. It only has the shape of a payment statement.
use crate::poseidon::{hash2, hash2_var, Params};
use ark_ff::PrimeField;
use ark_r1cs_std::{alloc::AllocVar, eq::EqGadget, fields::fp::FpVar};
use ark_relations::gr1cs::{ConstraintSynthesizer, ConstraintSystemRef, SynthesisError};
use std::sync::Arc;

pub const N_PUBLIC: usize = 9;
pub const PUB_ROOT: usize = 0;
pub const PUB_LEAF0: usize = 3;
pub const PUB_LEAF1: usize = 4;
pub const PUB_EXT3: usize = 8;

#[derive(Clone)]
pub struct TestCircuit<F: PrimeField> {
    pub p: Arc<Params<F>>,
    pub publics: [F; N_PUBLIC],
    pub k0: F,
    pub k1: F,
}

impl<F: PrimeField> TestCircuit<F> {
    /// An honest assignment for the given root and secrets.
    pub fn honest(p: Arc<Params<F>>, root: F, k0: F, k1: F, ext0: F, ext1: F, ext2: F) -> Self {
        let publics = [root, hash2(&p, k0, root), hash2(&p, k1, root), hash2(&p, k0, ext0), hash2(&p, k1, ext1), ext0, ext1, ext2, (ext0 + ext1) * ext2];
        Self { p, publics, k0, k1 }
    }
}

impl<F: PrimeField> ConstraintSynthesizer<F> for TestCircuit<F> {
    fn generate_constraints(self, cs: ConstraintSystemRef<F>) -> Result<(), SynthesisError> {
        let v: Vec<FpVar<F>> = self.publics.iter().map(|x| FpVar::new_input(cs.clone(), || Ok(*x))).collect::<Result<_, _>>()?;
        let k0 = FpVar::new_witness(cs.clone(), || Ok(self.k0))?;
        let k1 = FpVar::new_witness(cs.clone(), || Ok(self.k1))?;
        let (root, n0, n1, leaf0, leaf1, ext0, ext1, ext2, ext3) = (&v[0], &v[1], &v[2], &v[3], &v[4], &v[5], &v[6], &v[7], &v[8]);
        hash2_var(&self.p, &k0, root)?.enforce_equal(n0)?;
        hash2_var(&self.p, &k1, root)?.enforce_equal(n1)?;
        hash2_var(&self.p, &k0, ext0)?.enforce_equal(leaf0)?;
        hash2_var(&self.p, &k1, ext1)?.enforce_equal(leaf1)?;
        ((ext0 + ext1) * ext2).enforce_equal(ext3)
    }
}
