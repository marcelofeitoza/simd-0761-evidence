//! 256-bit integers and Montgomery arithmetic modulo an odd prime below 2^255.
//! Limb 0 is the least significant.

pub type U = [u64; 4];

pub fn lt(a: &U, b: &U) -> bool {
    for i in (0..4).rev() {
        if a[i] != b[i] {
            return a[i] < b[i];
        }
    }
    false
}

pub fn sub(a: &U, b: &U) -> U {
    let mut r = [0u64; 4];
    let mut borrow = 0u64;
    for i in 0..4 {
        let (d1, b1) = a[i].overflowing_sub(b[i]);
        let (d2, b2) = d1.overflowing_sub(borrow);
        r[i] = d2;
        borrow = (b1 | b2) as u64;
    }
    r
}

pub fn add_raw(a: &U, b: &U) -> (U, bool) {
    let mut r = [0u64; 4];
    let mut carry = 0u64;
    for i in 0..4 {
        let (s1, c1) = a[i].overflowing_add(b[i]);
        let (s2, c2) = s1.overflowing_add(carry);
        r[i] = s2;
        carry = (c1 | c2) as u64;
    }
    (r, carry != 0)
}

pub fn from_be(b: &[u8]) -> U {
    let mut r = [0u64; 4];
    for i in 0..4 {
        let mut w = [0u8; 8];
        w.copy_from_slice(&b[24 - 8 * i..32 - 8 * i]);
        r[i] = u64::from_be_bytes(w);
    }
    r
}

pub fn to_be(a: &U) -> [u8; 32] {
    let mut out = [0u8; 32];
    for i in 0..4 {
        out[24 - 8 * i..32 - 8 * i].copy_from_slice(&a[i].to_be_bytes());
    }
    out
}

pub fn from_hex(s: &str) -> U {
    let s = s.trim_start_matches("0x");
    let mut b = [0u8; 32];
    let s = format!("{:0>64}", s);
    for i in 0..32 {
        b[i] = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap();
    }
    from_be(&b)
}

pub fn hex(a: &U) -> String {
    to_be(a).iter().map(|x| format!("{x:02x}")).collect()
}

#[derive(Clone, Debug)]
pub struct Field {
    pub p: U,
    pub bits: u32,
    ninv: u64, // -p^-1 mod 2^64
    r2: U,     // 2^512 mod p
}

impl Field {
    pub fn new(p: U, bits: u32) -> Self {
        let mut inv = 1u64;
        for _ in 0..7 {
            inv = inv.wrapping_mul(2u64.wrapping_sub(p[0].wrapping_mul(inv)));
        }
        assert_eq!(p[0].wrapping_mul(inv), 1);
        let mut f = Field { p, bits, ninv: inv.wrapping_neg(), r2: [0; 4] };
        let mut r: U = [1, 0, 0, 0];
        for _ in 0..512 {
            r = f.add(&r, &r);
        }
        f.r2 = r;
        f
    }
    pub fn add(&self, a: &U, b: &U) -> U {
        let (s, c) = add_raw(a, b);
        if c || !lt(&s, &self.p) { sub(&s, &self.p) } else { s }
    }
    pub fn reduce_once(&self, a: &U) -> U {
        if lt(a, &self.p) { *a } else { sub(a, &self.p) }
    }
    pub fn mul(&self, a: &U, b: &U) -> U {
        let p = &self.p;
        let mut t = [0u64; 6];
        for i in 0..4 {
            let mut c: u64 = 0;
            for j in 0..4 {
                let uv = t[j] as u128 + (a[j] as u128) * (b[i] as u128) + c as u128;
                t[j] = uv as u64;
                c = (uv >> 64) as u64;
            }
            let uv = t[4] as u128 + c as u128;
            t[4] = uv as u64;
            t[5] = (uv >> 64) as u64;
            let m = t[0].wrapping_mul(self.ninv);
            let uv = t[0] as u128 + (m as u128) * (p[0] as u128);
            let mut c = (uv >> 64) as u64;
            for j in 1..4 {
                let uv = t[j] as u128 + (m as u128) * (p[j] as u128) + c as u128;
                t[j - 1] = uv as u64;
                c = (uv >> 64) as u64;
            }
            let uv = t[4] as u128 + c as u128;
            t[3] = uv as u64;
            t[4] = t[5] + ((uv >> 64) as u64);
        }
        let r = [t[0], t[1], t[2], t[3]];
        if t[4] != 0 || !lt(&r, p) { sub(&r, p) } else { r }
    }
    pub fn to_mont(&self, a: &U) -> U {
        self.mul(a, &self.r2)
    }
    pub fn from_mont(&self, a: &U) -> U {
        self.mul(a, &[1, 0, 0, 0])
    }
    pub fn pow(&self, a: &U, e: &U) -> U {
        let mut r = self.to_mont(&[1, 0, 0, 0]);
        for i in (0..4).rev() {
            for k in (0..64).rev() {
                r = self.mul(&r, &r);
                if (e[i] >> k) & 1 == 1 {
                    r = self.mul(&r, a);
                }
            }
        }
        r
    }
    pub fn inv(&self, a: &U) -> U {
        let e = sub(&self.p, &[2, 0, 0, 0]);
        self.pow(a, &e)
    }
    pub fn pow5(&self, a: &U) -> U {
        let a2 = self.mul(a, a);
        let a4 = self.mul(&a2, &a2);
        self.mul(&a4, a)
    }
}
