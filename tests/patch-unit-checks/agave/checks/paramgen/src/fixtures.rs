//! Parsers for the reference files of a folder `ref/` (test fixtures only; the folder is not included).
use crate::hex_to_big;
use num_bigint::BigUint;

/// A published instance file of hadeshash, e.g. `poseidonperm_x5_255_3.sage`.
#[derive(Clone, Debug)]
pub struct SageInstance {
    pub t: usize,
    pub r_f: usize,
    pub r_p: usize,
    pub prime: BigUint,
    pub round_constants: Vec<BigUint>,
    pub mds: Vec<Vec<BigUint>>,
}

fn int_after(src: &str, key: &str) -> usize {
    let line = src.lines().find(|l| l.starts_with(key)).unwrap_or_else(|| panic!("no line starting with {key:?}"));
    line[key.len()..].trim().parse().unwrap_or_else(|_| panic!("bad integer on line {line:?}"))
}

/// All `'0x..'` literals of the line that starts with `key`.
fn hex_list_after(src: &str, key: &str) -> Vec<BigUint> {
    let line = src.lines().find(|l| l.starts_with(key)).unwrap_or_else(|| panic!("no line starting with {key:?}"));
    quoted_hex(line)
}

pub fn quoted_hex(line: &str) -> Vec<BigUint> {
    line.split('\'').filter(|s| s.starts_with("0x")).map(hex_to_big).collect()
}

pub fn parse_sage_instance(src: &str) -> SageInstance {
    let t = int_after(src, "t = ");
    let r_f = int_after(src, "R_F = ");
    let r_p = int_after(src, "R_P = ");
    let prime_line = src.lines().find(|l| l.starts_with("prime = ")).expect("prime line");
    let prime = hex_to_big(prime_line["prime = ".len()..].trim());
    let round_constants = hex_list_after(src, "round_constants = ");
    let flat = hex_list_after(src, "MDS_matrix = ");
    assert_eq!(flat.len(), t * t, "MDS size");
    let mds = flat.chunks(t).map(|c| c.to_vec()).collect();
    SageInstance { t, r_f, r_p, prime, round_constants, mds }
}

/// `(input state, output state)` of the named section of hadeshash `test_vectors.txt`.
pub fn parse_test_vector(src: &str, name: &str) -> (Vec<BigUint>, Vec<BigUint>) {
    let header = format!("# {name}\n");
    let sec = src.split("\n\n").find(|s| s.starts_with(&header)).unwrap_or_else(|| panic!("no section {name}"));
    let input = sec.split("Input:\n").nth(1).unwrap().lines().next().unwrap();
    let output = sec.split("Output:\n").nth(1).unwrap().lines().next().unwrap();
    (quoted_hex(input), quoted_hex(output))
}

/// All `0x` + 64 hex digit literals in a text, in order (circom and Rust constant files).
pub fn bare_hex_literals(src: &str) -> Vec<BigUint> {
    let b = src.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i + 2 <= b.len() {
        if b[i] == b'0' && i + 1 < b.len() && b[i + 1] == b'x' {
            let start = i + 2;
            let mut end = start;
            while end < b.len() && b[end].is_ascii_hexdigit() {
                end += 1;
            }
            if end > start {
                out.push(hex_to_big(&src[start..end]));
            }
            i = end;
        } else {
            i += 1;
        }
    }
    out
}
