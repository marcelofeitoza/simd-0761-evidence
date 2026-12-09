//! Step 1 of the run, before the program is built: write the files the program embeds.
//!   artifacts/vk_<curve>.bin     Groth16 verifying key of the test circuit (deterministic setup)
//!   artifacts/zeros_<curve>.bin  33 empty-subtree values of the depth-32 tree
//! Also checks, on the host, that the reference hash (arkworks arithmetic, constants from the
//! tables) equals the validator's `sol_poseidon` host function for both instances.
use e2e_harness::{
    kit::{setup, test_scalar, Bls, Bn, Fr, Kit},
    layout, poseidon, root, sha256_hex,
    tree::RefTree,
};

fn one<K: Kit>(expected_vk_len: usize) {
    let p = K::params();
    // reference hash against the syscall's host function, 64 input pairs
    for i in 0..64u64 {
        let (a, b): (Fr<K>, Fr<K>) = (test_scalar("gen-a", i), test_scalar("gen-b", i));
        let want = K::syscall_host_hash(&K::fr_bytes(&a), &K::fr_bytes(&b));
        assert_eq!(K::fr_bytes(&poseidon::hash2(&p, a, b)), want, "{}: reference hash differs from the syscall host function", K::NAME);
    }
    println!("GEN {}: Poseidon width 3, {} full + {} partial rounds; reference hash (arkworks arithmetic) equals the sol_poseidon host function on 64 input pairs", K::NAME, p.rf, p.rp);
    let tree = RefTree::new(p);
    let zeros: Vec<u8> = tree.zeros.iter().flat_map(|z| K::fr_bytes(z)).collect();
    assert_eq!(zeros.len(), 33 * 32);
    let (_pk, vk) = setup::<K>();
    let vkb = K::vk_bytes(&vk);
    assert_eq!(vkb.len(), expected_vk_len);
    let dir = root().join("artifacts");
    std::fs::create_dir_all(&dir).unwrap();
    for (name, bytes) in [(format!("vk_{}.bin", K::STEM), &vkb), (format!("zeros_{}.bin", K::STEM), &zeros)] {
        std::fs::write(dir.join(&name), bytes).unwrap();
        println!("GEN artifacts/{name}: {} bytes, sha256 {}", bytes.len(), sha256_hex(bytes));
    }
    println!("GEN {}: verifying key has {} IC points (9 public inputs); empty root = {}", K::NAME, vk.gamma_abc_g1.len(), e2e_harness::hex(&K::fr_bytes(&tree.zeros[32])));
}

fn main() {
    one::<Bls>(layout::VK_BLS_LEN);
    one::<Bn>(layout::VK_BN_LEN);
}
