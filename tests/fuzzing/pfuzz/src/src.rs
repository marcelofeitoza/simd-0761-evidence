//! Sources of choices: a seeded generator for random runs, or the bytes libFuzzer gives.

pub trait Src {
    fn u8(&mut self) -> u8;
    fn u64(&mut self) -> u64 {
        let mut x = 0u64;
        for _ in 0..8 {
            x = (x << 8) | self.u8() as u64;
        }
        x
    }
    /// uniform-ish in [0, n)
    fn below(&mut self, n: u64) -> u64 {
        if n <= 1 {
            return 0;
        }
        let x = if n <= 256 { self.u8() as u64 } else if n <= 65536 { ((self.u8() as u64) << 8) | self.u8() as u64 } else { self.u64() };
        x % n
    }
    fn range(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.below(hi - lo + 1)
    }
    /// true with probability num/den
    fn chance(&mut self, num: u64, den: u64) -> bool {
        self.below(den) < num
    }
    fn fill(&mut self, b: &mut [u8]) {
        for x in b {
            *x = self.u8();
        }
    }
}

pub struct Rng {
    s: [u64; 4],
    buf: u64,
    left: u32,
}

impl Rng {
    pub fn new(seed: u64) -> Rng {
        let mut z = seed;
        let mut next = || {
            z = z.wrapping_add(0x9e3779b97f4a7c15);
            let mut x = z;
            x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
            x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
            x ^ (x >> 31)
        };
        Rng { s: [next(), next(), next(), next()], buf: 0, left: 0 }
    }
    pub fn next_u64(&mut self) -> u64 {
        let r = self.s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = self.s[1] << 17;
        self.s[2] ^= self.s[0];
        self.s[3] ^= self.s[1];
        self.s[1] ^= self.s[2];
        self.s[0] ^= self.s[3];
        self.s[2] ^= t;
        self.s[3] = self.s[3].rotate_left(45);
        r
    }
}

impl Src for Rng {
    fn u8(&mut self) -> u8 {
        if self.left == 0 {
            self.buf = self.next_u64();
            self.left = 8;
        }
        let b = self.buf as u8;
        self.buf >>= 8;
        self.left -= 1;
        b
    }
    fn u64(&mut self) -> u64 {
        self.next_u64()
    }
}

/// libFuzzer bytes; zeros once they run out, so a short input means "the plain case".
pub struct Bytes<'a> {
    pub d: &'a [u8],
    pub i: usize,
}

impl Src for Bytes<'_> {
    fn u8(&mut self) -> u8 {
        let b = self.d.get(self.i).copied().unwrap_or(0);
        self.i += 1;
        b
    }
}

impl dyn Src + '_ {
    pub fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len() as u64) as usize]
    }
}
