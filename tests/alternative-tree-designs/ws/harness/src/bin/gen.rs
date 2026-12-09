//! Writes the files the program embeds: artifacts/vk_<mode>.bin for the five circuit modes and
//! artifacts/zeros.bin (empty-subtree values of the standard tree). Run before `cargo build-sbf`.
use forest_harness::{circuit::MODES, kit, poseidon::Params, root, sha256_hex};
use std::sync::Arc;

fn main() {
    let p = Arc::new(Params::load());
    let dir = root().join("artifacts");
    std::fs::create_dir_all(&dir).unwrap();
    let mut zeros = vec![ark_ff::Zero::zero()];
    for i in 0..32 {
        let z = p.h2(zeros[i], zeros[i]);
        zeros.push(z);
    }
    let zb: Vec<u8> = zeros.iter().flat_map(forest_harness::poseidon::le).collect();
    std::fs::write(dir.join("zeros.bin"), &zb).unwrap();
    println!("GEN zeros.bin {} bytes sha256 {}", zb.len(), sha256_hex(&zb));
    {
        let (_pk, vk) = kit::settle_setup(p.clone());
        let b = kit::vk_bytes(&vk);
        assert_eq!(vk.gamma_abc_g1.len(), 7);
        std::fs::write(dir.join("vk_settle.bin"), &b).unwrap();
        println!("GEN vk_settle.bin 6 public inputs, {} bytes, sha256 {} (design C: settle 16 queued leaves)", b.len(), sha256_hex(&b));
    }
    for mode in MODES {
        let (_pk, vk) = kit::setup(p.clone(), mode);
        let b = kit::vk_bytes(&vk);
        assert_eq!(vk.gamma_abc_g1.len(), mode.n_public() + 1);
        let name = format!("vk_{}.bin", mode.stem());
        std::fs::write(dir.join(&name), &b).unwrap();
        println!("GEN {name} {} public inputs, {} bytes, sha256 {} ({})", mode.n_public(), b.len(), sha256_hex(&b), mode.describe());
    }
}
