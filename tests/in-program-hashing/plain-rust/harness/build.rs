//! The host tests of this package compile the on-chain sources by path (program/src/*.rs). Those
//! files are outside this package, so cargo records them by the absolute path of the folder the
//! target directory was built in: after the spike folder is moved or copied together with its
//! target, a changed source would not be noticed and the host validation would test old code.
//! This line makes cargo look at the files where they are now (the path is relative to this
//! package) and rebuild this package, its tests and everything that depends on it when any of
//! them changes.
fn main() {
    println!("cargo:rerun-if-changed=../program/src");
    println!("cargo:rerun-if-changed=build.rs");
}
