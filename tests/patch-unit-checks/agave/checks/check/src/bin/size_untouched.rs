//! Smallest program that reaches every parameter set of the untouched crate (the value is read at run
//! time, so nothing is folded away). Only its file size is of interest.
fn main() {
    let value = std::env::args().count() as u64 - 1;
    let parameters = untouched::Parameters::try_from(value).map_err(u64::from).expect("parameters");
    let hash = untouched::hashv(parameters, untouched::Endianness::BigEndian, &[&[1u8; 32]]).map_err(u64::from).expect("hash");
    println!("{:?}", hash.to_bytes());
}
