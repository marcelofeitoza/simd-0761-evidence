//! Reference permutation, written from `perm` in `poseidonperm_x5_255_3.sage`:
//! per round add the round constants, apply x^5 (to every element in a full round, to element 0
//! in a partial round), then `state = M * state`. R_F/2 full rounds, R_P partial rounds, R_F/2 full
//! rounds. The hash used by the syscall is `permutation([0, in_1, .., in_n])[0]`.
use crate::field::{El, Field};
use crate::linalg::{mat_vec, Matrix};
use num_bigint::BigUint;
use num_traits::Zero;

#[derive(Clone, Debug)]
pub struct Params {
    pub t: usize,
    pub r_f: usize,
    pub r_p: usize,
    /// `(r_f + r_p) * t` constants, round by round.
    pub round_constants: Vec<El>,
    /// Row-major; `new_state[i] = sum_j mds[i][j] * state[j]`.
    pub mds: Matrix,
}

pub fn permutation(f: &Field, p: &Params, input: &[El]) -> Vec<El> {
    assert_eq!(input.len(), p.t);
    assert_eq!(p.round_constants.len(), (p.r_f + p.r_p) * p.t);
    let mut st: Vec<El> = input.to_vec();
    let half = p.r_f / 2;
    let mut k = 0;
    for r in 0..p.r_f + p.r_p {
        for s in st.iter_mut() {
            *s = f.add(s, &p.round_constants[k]);
            k += 1;
        }
        let full = r < half || r >= half + p.r_p;
        if full {
            for s in st.iter_mut() {
                *s = f.pow5(s);
            }
        } else {
            st[0] = f.pow5(&st[0]);
        }
        st = mat_vec(f, &p.mds, &st);
    }
    st
}

/// `hash(in_1..in_n) = permutation([0, in_1, .., in_n])[0]`, width t = n + 1.
pub fn hash(f: &Field, p: &Params, inputs: &[El]) -> El {
    assert_eq!(inputs.len() + 1, p.t);
    let mut st = vec![BigUint::zero()];
    st.extend_from_slice(inputs);
    permutation(f, p, &st).swap_remove(0)
}
