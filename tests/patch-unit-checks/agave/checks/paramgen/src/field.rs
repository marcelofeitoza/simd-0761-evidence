//! Prime field GF(p) on `num-bigint`. Elements are canonical `BigUint` values in `[0, p)`.
use num_bigint::BigUint;
use num_traits::{One, Zero};

pub type El = BigUint;

#[derive(Clone, Debug)]
pub struct Field {
    pub p: BigUint,
    p_minus_2: BigUint,
}

impl Field {
    pub fn new(p: BigUint) -> Self {
        let p_minus_2 = &p - BigUint::from(2u32);
        Field { p, p_minus_2 }
    }
    pub fn from_hex(h: &str) -> Self {
        Self::new(crate::hex_to_big(h))
    }
    pub fn el(&self, x: u64) -> El {
        BigUint::from(x) % &self.p
    }
    pub fn reduce(&self, x: &BigUint) -> El {
        x % &self.p
    }
    pub fn zero(&self) -> El {
        BigUint::zero()
    }
    pub fn one(&self) -> El {
        BigUint::one()
    }
    pub fn add(&self, a: &El, b: &El) -> El {
        let s = a + b;
        if s >= self.p {
            s - &self.p
        } else {
            s
        }
    }
    pub fn sub(&self, a: &El, b: &El) -> El {
        if a >= b {
            a - b
        } else {
            &self.p - b + a
        }
    }
    pub fn neg(&self, a: &El) -> El {
        if a.is_zero() {
            BigUint::zero()
        } else {
            &self.p - a
        }
    }
    pub fn mul(&self, a: &El, b: &El) -> El {
        (a * b) % &self.p
    }
    /// Multiplicative inverse by Fermat (p prime). Panics on zero.
    pub fn inv(&self, a: &El) -> El {
        assert!(!a.is_zero(), "inverse of zero");
        a.modpow(&self.p_minus_2, &self.p)
    }
    pub fn pow(&self, a: &El, e: &BigUint) -> El {
        a.modpow(e, &self.p)
    }
    pub fn pow5(&self, a: &El) -> El {
        let a2 = self.mul(a, a);
        let a4 = self.mul(&a2, &a2);
        self.mul(&a4, a)
    }
    pub fn bits(&self) -> u64 {
        self.p.bits()
    }
}
