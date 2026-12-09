//! Grain LFSR (self-shrinking mode), round constants and Cauchy MDS matrix, ported from
//! `generate_params_poseidon.sage` (`grain_sr_generator`, `grain_random_bits`, `init_generator`,
//! `generate_constants`, `create_mds_p`).
use crate::field::{El, Field};
use crate::linalg::Matrix;
use num_bigint::BigUint;
use num_traits::Zero;
use std::collections::VecDeque;

pub struct Grain {
    state: VecDeque<u8>,
    /// Number of bits handed out so far (after shrinking), for reporting.
    pub bits_out: u64,
}

fn push_bits(v: &mut VecDeque<u8>, value: u64, width: u32) {
    // bin(value)[2:].zfill(width): most significant bit first. The reference does not truncate, so
    // a value that needs more than `width` bits would change the layout; refuse it instead.
    assert!(value < (1u64 << width), "value {value} does not fit in {width} bits");
    for i in (0..width).rev() {
        v.push_back(((value >> i) & 1) as u8);
    }
}

impl Grain {
    /// `init_generator(field, sbox, n, t, R_F, R_P)` followed by the 160 discarded updates at the
    /// top of `grain_sr_generator`.
    pub fn new(field: u64, sbox: u64, n: u64, t: u64, r_f: u64, r_p: u64) -> Self {
        let mut state = VecDeque::with_capacity(80);
        push_bits(&mut state, field, 2);
        push_bits(&mut state, sbox, 4);
        push_bits(&mut state, n, 12);
        push_bits(&mut state, t, 12);
        push_bits(&mut state, r_f, 10);
        push_bits(&mut state, r_p, 10);
        for _ in 0..30 {
            state.push_back(1);
        }
        assert_eq!(state.len(), 80);
        let mut g = Grain { state, bits_out: 0 };
        for _ in 0..160 {
            g.update();
        }
        g
    }

    /// new_bit = b[62] ^ b[51] ^ b[38] ^ b[23] ^ b[13] ^ b[0]; pop(0); append(new_bit)
    fn update(&mut self) -> u8 {
        let s = &self.state;
        let new_bit = s[62] ^ s[51] ^ s[38] ^ s[23] ^ s[13] ^ s[0];
        self.state.pop_front();
        self.state.push_back(new_bit);
        new_bit
    }

    /// One `yield` of `grain_sr_generator`: read bits in pairs, keep the second bit of a pair whose
    /// first bit is 1.
    pub fn next_bit(&mut self) -> u8 {
        let mut new_bit = self.update();
        while new_bit == 0 {
            self.update();
            new_bit = self.update();
        }
        self.bits_out += 1;
        self.update()
    }

    /// `grain_random_bits(num_bits)`: most significant bit first.
    pub fn random_bits(&mut self, num_bits: u64) -> BigUint {
        let mut x = BigUint::zero();
        for _ in 0..num_bits {
            x = (x << 1u32) | BigUint::from(self.next_bit());
        }
        x
    }
}

/// `generate_constants(field = 1, n, t, R_F, R_P, prime_number)`: rejection sampling of n-bit integers.
pub fn generate_constants(g: &mut Grain, f: &Field, n: u64, t: u64, r_f: u64, r_p: u64) -> Vec<El> {
    let num_constants = (r_f + r_p) * t;
    let mut out = Vec::with_capacity(num_constants as usize);
    for _ in 0..num_constants {
        let mut x = g.random_bits(n);
        while x >= f.p {
            x = g.random_bits(n);
        }
        out.push(x);
    }
    out
}

/// One accepted sample of `create_mds_p`, with the Cauchy generators kept for the checks.
#[derive(Clone, Debug)]
pub struct CauchySample {
    pub xs: Vec<El>,
    pub ys: Vec<El>,
    pub m: Matrix,
}

/// `create_mds_p(n, t)`: sample 2t field elements (`F(grain_random_bits(n))`, i.e. reduced mod p),
/// resample all of them while there is a duplicate, and retry when some `x_i + y_j` is zero.
/// `M[i][j] = (x_i + y_j)^-1`.
pub fn create_mds_p(g: &mut Grain, f: &Field, n: u64, t: usize) -> CauchySample {
    loop {
        let sample = |g: &mut Grain| -> Vec<El> { (0..2 * t).map(|_| f.reduce(&g.random_bits(n))).collect() };
        let has_dup = |l: &Vec<El>| {
            let mut s = l.clone();
            s.sort();
            s.windows(2).any(|w| w[0] == w[1])
        };
        let mut rand_list = sample(g);
        while has_dup(&rand_list) {
            rand_list = sample(g);
        }
        let xs = rand_list[..t].to_vec();
        let ys = rand_list[t..].to_vec();
        let mut flag = true;
        let mut m = vec![vec![BigUint::zero(); t]; t];
        for i in 0..t {
            for j in 0..t {
                let s = f.add(&xs[i], &ys[j]);
                if !flag || s.is_zero() {
                    flag = false;
                } else {
                    m[i][j] = f.inv(&s);
                }
            }
        }
        if !flag {
            continue;
        }
        return CauchySample { xs, ys, m };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init_sequence_layout() {
        // field=1 (01), sbox=0 (0000), n=255 (000011111111), t=3 (000000000011), RF=8 (0000001000), RP=57 (0000111001), 30 ones
        let mut v = VecDeque::new();
        push_bits(&mut v, 1, 2);
        push_bits(&mut v, 0, 4);
        push_bits(&mut v, 255, 12);
        push_bits(&mut v, 3, 12);
        push_bits(&mut v, 8, 10);
        push_bits(&mut v, 57, 10);
        let s: String = v.iter().map(|b| char::from(b'0' + b)).collect();
        assert_eq!(s, "01000000001111111100000000001100000010000000111001");
    }

    #[test]
    fn deterministic() {
        let mut a = Grain::new(1, 0, 255, 3, 8, 56);
        let mut b = Grain::new(1, 0, 255, 3, 8, 56);
        assert_eq!(a.random_bits(255), b.random_bits(255));
        let mut c = Grain::new(1, 0, 255, 3, 8, 57);
        let mut d = Grain::new(1, 0, 255, 3, 8, 56);
        assert_ne!(c.random_bits(255), d.random_bits(255));
    }
}
