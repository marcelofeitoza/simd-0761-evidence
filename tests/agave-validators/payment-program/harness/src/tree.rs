//! Independent reference tree on the host. It does NOT use the incremental "filled subtrees"
//! algorithm of the program: it keeps every leaf and recomputes the root level by level, padding
//! each level with the empty-subtree value. Field arithmetic is arkworks; the hash is
//! `poseidon::hash2` with the constants of the instance.
use crate::poseidon::{hash2, Params};
use ark_ff::PrimeField;

pub const DEPTH: usize = 32;

pub struct RefTree<F: PrimeField> {
    pub p: Params<F>,
    /// zeros[0] = 0 (the empty leaf), zeros[i + 1] = H(zeros[i], zeros[i]); zeros[32] = empty root
    pub zeros: Vec<F>,
    pub leaves: Vec<F>,
}

impl<F: PrimeField> RefTree<F> {
    pub fn new(p: Params<F>) -> Self {
        let mut zeros = vec![F::zero()];
        for i in 0..DEPTH {
            zeros.push(hash2(&p, zeros[i], zeros[i]));
        }
        Self { p, zeros, leaves: vec![] }
    }

    pub fn push(&mut self, leaf: F) {
        self.leaves.push(leaf);
    }

    /// Root of the depth-32 tree holding `leaves` at positions 0.., everything else empty.
    pub fn root(&self) -> F {
        if self.leaves.is_empty() {
            return self.zeros[DEPTH];
        }
        let mut level = self.leaves.clone();
        for l in 0..DEPTH {
            let mut next = Vec::with_capacity(level.len() / 2 + 1);
            for pair in level.chunks(2) {
                let right = if pair.len() == 2 { pair[1] } else { self.zeros[l] };
                next.push(hash2(&self.p, pair[0], right));
            }
            level = next;
        }
        assert_eq!(level.len(), 1);
        level[0]
    }
}
