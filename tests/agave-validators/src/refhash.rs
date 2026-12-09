//! The reference hash for any number of inputs: the pseudocode of the proposal, on arkworks field
//! arithmetic, with the constants of the proposal's normative file. No code of the patch is used.
use ark_bls12_381::Fr;
use ark_ff::{BigInteger, Field, PrimeField, Zero};

struct Width {
    rf: usize,
    rp: usize,
    c: Vec<Fr>,
    m: Vec<Fr>,
}
pub struct Reference(Vec<Width>);

pub fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}
pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
pub fn fr_bytes(x: &Fr, little: bool) -> [u8; 32] {
    let v = if little { x.into_bigint().to_bytes_le() } else { x.into_bigint().to_bytes_be() };
    v.try_into().unwrap()
}

impl Reference {
    pub fn load(text: &str) -> Self {
        let mut lines = text.lines();
        let mut widths = vec![];
        while let Some(h) = lines.next() {
            let f: Vec<usize> = h.split(' ').skip(1).map(|x| x.parse().unwrap()).collect();
            let (t, rf, rp) = (f[0], f[1], f[2]);
            assert_eq!(t, widths.len() + 2);
            let mut take = |n: usize| -> Vec<Fr> { (0..n).map(|_| Fr::from_be_bytes_mod_order(&unhex(lines.next().unwrap()))).collect() };
            let c = take((rf + rp) * t);
            let m = take(t * t);
            widths.push(Width { rf, rp, c, m });
        }
        assert_eq!(widths.len(), 12);
        Reference(widths)
    }

    pub fn hash(&self, inputs: &[Fr]) -> Fr {
        let w = &self.0[inputs.len() - 1];
        let t = inputs.len() + 1;
        let mut s = vec![Fr::zero()];
        s.extend_from_slice(inputs);
        for k in 0..w.rf + w.rp {
            for i in 0..t {
                s[i] += w.c[k * t + i];
            }
            let full = k < w.rf / 2 || k >= w.rf / 2 + w.rp;
            for x in s.iter_mut().take(if full { t } else { 1 }) {
                *x = x.pow([5u64]);
            }
            s = (0..t).map(|i| (0..t).map(|j| w.m[i * t + j] * s[j]).sum()).collect();
        }
        s[0]
    }

    /// x = H(n copies of x), `count` times for every n from first to last
    pub fn chain(&self, mut x: Fr, first: usize, last: usize, count: usize) -> Fr {
        for n in first..=last {
            for _ in 0..count {
                x = self.hash(&vec![x; n]);
            }
        }
        x
    }
}
