//! The circuits, over the scalar field of BLS12-381 (arkworks 0.6).
//!   Batch   one proof that appends 2^k leaves to a tree of 32 levels, at a multiple of 2^k
//!   Path    what a user's own proof needs for one spent note: 32 hashes up to the root
//! The hash is the two-input hash of the proposal, with the constants of assets/simd-0761.
use ark_bls12_381::{Bls12_381, Fr};
use ark_crypto_primitives::crh::sha256::constraints::Sha256Gadget;
use ark_ff::{BigInteger, Field, PrimeField, ToConstraintField, Zero};
use ark_groth16::{Groth16, ProvingKey};
use ark_r1cs_std::{alloc::AllocVar, boolean::Boolean, convert::ToBytesGadget, eq::EqGadget, fields::{fp::FpVar, FieldVar}, select::CondSelectGadget, uint8::UInt8};
use ark_relations::gr1cs::{ConstraintSynthesizer, ConstraintSystem, ConstraintSystemRef, OptimizationGoal, SynthesisError};
use ark_snark::CircuitSpecificSetupSNARK;
use ark_std::rand::{rngs::StdRng, SeedableRng};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, sync::Arc};

pub const DEPTH: usize = 32;
type Cs = ConstraintSystemRef<Fr>;
type R<T> = Result<T, SynthesisError>;

// ---------------------------------------------------------------- the hash
pub struct P {
    rounds: Vec<([Fr; 3], bool)>, // constants, full round or not
    mds: [[Fr; 3]; 3],
}
pub fn params() -> Arc<P> {
    let text = include_str!("../../../../assets/simd-0761/bls12381_x5_params.txt");
    assert!(hex(&Sha256::digest(text)).starts_with("1b3deaa99f1af148"), "not the file of the proposal");
    let mut lines = text.lines().skip_while(|l| *l != "T 3 8 56").skip(1);
    let mut fr = || {
        let l = lines.next().unwrap();
        let b: Vec<u8> = (0..32).map(|i| u8::from_str_radix(&l[2 * i..2 * i + 2], 16).unwrap()).collect();
        Fr::from_be_bytes_mod_order(&b)
    };
    let rounds = (0..64).map(|r| ([fr(), fr(), fr()], !(4..60).contains(&r))).collect();
    let mds = [[fr(), fr(), fr()], [fr(), fr(), fr()], [fr(), fr(), fr()]];
    let p = P { rounds, mds };
    let known = hash2(&p, &Fr::from(1u64), &Fr::from(2u64));
    assert_eq!(hex(&known.into_bigint().to_bytes_be()), "3fb8310b0e962b75bffec5f9cfcbf3f965a7b1d2dcac8d95ccb13d434e08e5fa");
    Arc::new(p)
}
pub fn hash2(p: &P, a: &Fr, b: &Fr) -> Fr {
    let mut s = [Fr::zero(), *a, *b];
    for (c, full) in &p.rounds {
        for i in 0..3 {
            s[i] += c[i];
            if *full || i == 0 {
                s[i] *= s[i].square().square();
            }
        }
        s = std::array::from_fn(|i| p.mds[i][0] * s[0] + p.mds[i][1] * s[1] + p.mds[i][2] * s[2]);
    }
    s[0]
}
fn hash2_var(p: &P, a: &FpVar<Fr>, b: &FpVar<Fr>) -> R<FpVar<Fr>> {
    let mut s = [FpVar::Constant(Fr::zero()), a.clone(), b.clone()];
    for (c, full) in &p.rounds {
        for i in 0..3 {
            s[i] = &s[i] + c[i];
            if *full || i == 0 {
                s[i] = s[i].square()?.square()? * &s[i];
            }
        }
        s = std::array::from_fn(|i| &s[0] * p.mds[i][0] + &s[1] * p.mds[i][1] + &s[2] * p.mds[i][2]);
    }
    Ok(s[0].clone())
}
pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
pub fn le(x: &Fr) -> [u8; 32] {
    x.into_bigint().to_bytes_le().try_into().unwrap()
}

// ---------------------------------------------------------------- the tree, off chain
pub struct Tree {
    p: Arc<P>,
    pub zeros: Vec<Fr>, // zeros[l] = root of an empty tree of l levels
    nodes: HashMap<(usize, u64), Fr>,
    pub len: u64,
}
impl Tree {
    pub fn new(p: &Arc<P>) -> Self {
        let mut zeros = vec![Fr::zero()];
        for l in 0..DEPTH {
            zeros.push(hash2(p, &zeros[l], &zeros[l]));
        }
        Tree { p: p.clone(), zeros, nodes: HashMap::new(), len: 0 }
    }
    fn node(&self, l: usize, i: u64) -> Fr {
        *self.nodes.get(&(l, i)).unwrap_or(&self.zeros[l])
    }
    pub fn root(&self) -> Fr {
        self.node(DEPTH, 0)
    }
    /// Add the leaves, a power of two, and return the circuit that proves it.
    pub fn append(&mut self, leaves: &[Fr], bind: Bind) -> Batch {
        let (n, start) = (leaves.len() as u64, self.len);
        assert!(n.is_power_of_two() && start % n == 0);
        let k = n.trailing_zeros() as usize;
        let old_root = self.root();
        let siblings = (k..DEPTH).map(|l| self.node(l, (start >> l) ^ 1)).collect();
        for (i, x) in leaves.iter().enumerate() {
            self.nodes.insert((0, start + i as u64), *x);
        }
        for l in 0..DEPTH {
            for i in (start >> (l + 1))..=((start + n - 1) >> (l + 1)) {
                let h = hash2(&self.p, &self.node(l, 2 * i), &self.node(l, 2 * i + 1));
                self.nodes.insert((l + 1, i), h);
            }
        }
        self.len += n;
        let chain = leaves[1..].iter().fold(leaves[0], |h, x| hash2(&self.p, &h, x));
        let extra = match bind {
            Bind::Public => leaves.to_vec(),
            Bind::Chain => vec![chain],
            Bind::Point => {
                let mut h = Sha256::new();
                h.update(le(&chain));
                leaves.iter().for_each(|x| h.update(le(x)));
                let z = Fr::from_le_bytes_mod_order(&h.finalize()[..31]);
                vec![chain, z, leaves.iter().fold(Fr::zero(), |y, x| y * z + x)]
            }
            Bind::Sha => digest(leaves).to_field_elements().unwrap(),
        };
        Batch { p: self.p.clone(), bind, old_root, new_root: self.root(), start, leaves: leaves.to_vec(), siblings, empty: self.zeros[k], extra }
    }
}
fn digest(leaves: &[Fr]) -> [u8; 32] {
    let mut h = Sha256::new();
    leaves.iter().for_each(|x| h.update(le(x)));
    h.finalize().into()
}

// ---------------------------------------------------------------- one proof for 2^k new leaves
/// How the proof is tied to the leaves that wait on chain.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Bind {
    /// every leaf is a public input: the program does one G1 multiplication for each
    Public,
    /// a Poseidon hash chain, as in Light Protocol's trees: one `sol_poseidon` for each leaf
    Chain,
    /// SHA-256 of all the leaves, computed on chain with `sol_sha256` and again in the circuit
    Sha,
    /// the circuit commits to its leaves with a hash chain c, the program derives z = SHA-256(c and
    /// the leaves it holds) and both evaluate the polynomial with the leaves as coefficients at z:
    /// one field multiplication in program code for each leaf. Written for this test from the
    /// Schwartz-Zippel lemma; nobody has reviewed it.
    Point,
}
#[derive(Clone)]
pub struct Batch {
    p: Arc<P>,
    pub bind: Bind,
    pub old_root: Fr,
    pub new_root: Fr,
    pub start: u64,
    pub leaves: Vec<Fr>,
    siblings: Vec<Fr>,
    empty: Fr,
    pub extra: Vec<Fr>,
}
impl Batch {
    pub fn publics(&self) -> Vec<Fr> {
        [&[self.old_root, self.new_root, Fr::from(self.start)], &self.extra[..]].concat()
    }
    /// 2^k - 1 hashes join the leaves. Then two go up each level that is left, old and new.
    pub fn hashes(&self) -> usize {
        self.leaves.len() - 1 + 2 * self.siblings.len()
    }
}
impl ConstraintSynthesizer<Fr> for Batch {
    fn generate_constraints(self, cs: Cs) -> R<()> {
        let input = |x: Fr| FpVar::new_input(cs.clone(), || Ok(x));
        let wit = |x: &Fr| FpVar::new_witness(cs.clone(), || Ok(*x));
        let (old_root, new_root, start) = (input(self.old_root)?, input(self.new_root)?, input(Fr::from(self.start))?);
        let leaves: Vec<FpVar<Fr>> = match self.bind {
            Bind::Public => self.leaves.iter().map(|x| input(*x)).collect::<R<_>>()?,
            _ => self.leaves.iter().map(wit).collect::<R<_>>()?,
        };
        let p = &self.p;
        let chain = || leaves[1..].iter().try_fold(leaves[0].clone(), |h, x| hash2_var(p, &h, x));
        match self.bind {
            Bind::Public => {}
            Bind::Chain => chain()?.enforce_equal(&input(self.extra[0])?)?,
            Bind::Point => {
                let (c, z, y) = (input(self.extra[0])?, input(self.extra[1])?, input(self.extra[2])?);
                chain()?.enforce_equal(&c)?;
                leaves.iter().fold(FpVar::zero(), |acc, x| acc * &z + x).enforce_equal(&y)?;
            }
            Bind::Sha => {
                let want = UInt8::new_input_vec(cs.clone(), &digest(&self.leaves))?;
                let mut data = vec![];
                for x in &leaves {
                    data.extend(x.to_bytes_le()?); // canonical: below r
                }
                Sha256Gadget::digest(&data)?.0.enforce_equal(&want)?;
            }
        }
        // the 2^k leaves become one node ...
        let mut level = leaves.clone();
        while level.len() > 1 {
            level = level.chunks(2).map(|c| hash2_var(p, &c[0], &c[1])).collect::<R<_>>()?;
        }
        // ... which replaces an empty node at the position that `start` says
        let k = self.leaves.len().trailing_zeros() as usize;
        let (mut old, mut new) = (FpVar::Constant(self.empty), level.remove(0));
        let mut position = FpVar::zero();
        for (i, s) in self.siblings.iter().enumerate() {
            let bit = Boolean::new_witness(cs.clone(), || Ok(self.start >> (k + i) & 1 == 1))?;
            position = position + FpVar::from(bit.clone()) * Fr::from(1u64 << (k + i));
            let s = wit(s)?;
            for cur in [&mut old, &mut new] {
                let left = FpVar::conditionally_select(&bit, &s, cur)?;
                let right = FpVar::conditionally_select(&bit, cur, &s)?;
                *cur = hash2_var(p, &left, &right)?;
            }
        }
        position.enforce_equal(&start)?;
        old.enforce_equal(&old_root)?;
        new.enforce_equal(&new_root)
    }
}

// ---------------------------------------------------------------- the tree hash inside a user's proof
/// The path of one note up to the root. `levels` hashes.
#[derive(Clone)]
pub struct Path {
    p: Arc<P>,
    sha: bool,
    levels: usize,
}
impl Path {
    pub fn new(p: &Arc<P>, sha: bool, levels: usize) -> Self {
        Path { p: p.clone(), sha, levels }
    }
    fn sibling(i: usize) -> Fr {
        Fr::from(1000 + i as u64)
    }
    fn right(i: usize) -> bool {
        i % 3 == 1
    }
    pub fn publics(&self) -> Vec<Fr> {
        let mut f = Fr::from(7u64);
        let mut s = le(&f);
        for i in 0..self.levels {
            let x = Self::sibling(i);
            let (l, r) = if Self::right(i) { (x, f) } else { (f, x) };
            f = if self.sha { f } else { hash2(&self.p, &l, &r) };
            let (l, r) = if Self::right(i) { (le(&x), s) } else { (s, le(&x)) };
            s = Sha256::digest([l, r].concat()).into();
        }
        if self.sha {
            s.to_field_elements().unwrap()
        } else {
            vec![f]
        }
    }
}
impl ConstraintSynthesizer<Fr> for Path {
    fn generate_constraints(self, cs: Cs) -> R<()> {
        let publics = self.publics();
        let bits: Vec<Boolean<Fr>> = (0..self.levels).map(|i| Boolean::new_witness(cs.clone(), || Ok(Self::right(i)))).collect::<R<_>>()?;
        if !self.sha {
            let root = FpVar::new_input(cs.clone(), || Ok(publics[0]))?;
            let mut cur = FpVar::new_witness(cs.clone(), || Ok(Fr::from(7u64)))?;
            for (i, b) in bits.iter().enumerate() {
                let s = FpVar::new_witness(cs.clone(), || Ok(Self::sibling(i)))?;
                let l = FpVar::conditionally_select(b, &s, &cur)?;
                let r = FpVar::conditionally_select(b, &cur, &s)?;
                cur = hash2_var(&self.p, &l, &r)?;
            }
            return cur.enforce_equal(&root);
        }
        let mut root = vec![];
        publics.iter().for_each(|x| root.extend_from_slice(&le(x)[..31]));
        let root = UInt8::new_input_vec(cs.clone(), &root[..32])?;
        let mut cur = UInt8::new_witness_vec(cs.clone(), &le(&Fr::from(7u64)))?;
        for (i, b) in bits.iter().enumerate() {
            let s = UInt8::new_witness_vec(cs.clone(), &le(&Self::sibling(i)))?;
            let mut data = vec![];
            for j in 0..32 {
                data.push(UInt8::conditionally_select(b, &s[j], &cur[j])?);
            }
            for j in 0..32 {
                data.push(UInt8::conditionally_select(b, &cur[j], &s[j])?);
            }
            cur = Sha256Gadget::digest(&data)?.0;
        }
        cur.enforce_equal(&root)
    }
}

// ---------------------------------------------------------------- helpers
/// Constraints, and whether the assignment satisfies them.
pub fn count<C: ConstraintSynthesizer<Fr>>(c: C) -> (usize, bool) {
    let cs = ConstraintSystem::<Fr>::new_ref();
    cs.set_optimization_goal(OptimizationGoal::Constraints);
    c.generate_constraints(cs.clone()).unwrap();
    cs.finalize();
    (cs.num_constraints(), cs.is_satisfied().unwrap())
}
/// A test setup from a fixed seed. Never do this with real keys.
pub fn setup<C: ConstraintSynthesizer<Fr>>(c: C) -> ProvingKey<Bls12_381> {
    Groth16::<Bls12_381>::setup(c, &mut StdRng::seed_from_u64(381)).unwrap().0
}
