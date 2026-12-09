//! The patched agave-feature-set: the new feature id reaches the runtime flag the syscall reads.
use agave_feature_set::{enable_poseidon_bls12_381, FeatureSet, FEATURE_NAMES};

#[test]
fn feature_id_reaches_the_runtime_flag() {
    let id = enable_poseidon_bls12_381::id();
    assert!(FEATURE_NAMES.contains_key(&id));
    let mut features = FeatureSet::default();
    assert!(!features.is_active(&id));
    assert!(!features.runtime_features().enable_poseidon_bls12_381);
    assert!(!features.snapshot().enable_poseidon_bls12_381);
    features.activate(&id, 0);
    assert!(features.runtime_features().enable_poseidon_bls12_381);
    assert!(features.snapshot().enable_poseidon_bls12_381);
    features.deactivate(&id);
    assert!(!features.runtime_features().enable_poseidon_bls12_381);
    assert!(FeatureSet::all_enabled().runtime_features().enable_poseidon_bls12_381);
    println!("FEATURE-SET id {id}: `{}`; inactive by default, active after activate(), inactive after deactivate(), active in all_enabled()", FEATURE_NAMES[&id]);
}
