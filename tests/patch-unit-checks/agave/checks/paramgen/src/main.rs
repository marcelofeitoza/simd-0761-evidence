//! `paramgen`: the Poseidon reference parameter scripts, in Rust.
//!
//!   paramgen rounds                      print the round-number table (BLS12-381 Fr, t = 2..13)
//!   paramgen table <out.txt>             generate the proposal's table, run every MDS check, write it
//!   paramgen script <n> <t> <prime_hex>  the port's result, laid out like the output of
//!                                        `sage generate_params_poseidon.sage 1 0 <n> <t> 5 128 <prime>`
//!                                        (the Sage script itself is never run)
use paramgen::field::Field;
use paramgen::report;
use paramgen::table;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(|s| s.as_str()) {
        Some("rounds") => {
            print!("{}", report::round_numbers_txt(&report::round_rows()));
        }
        Some("table") => {
            let out = a.get(2).expect("output path");
            let (f, t) = table::bls12_381_table();
            let (rep, ok) = report::table_report(&f, &t, 13, std::thread::available_parallelism().map(|n| n.get() as u32).unwrap_or(4));
            print!("{rep}");
            assert!(ok, "a check failed");
            let params: Vec<_> = t.iter().map(|g| &g.params).collect();
            std::fs::write(out, table::encode(&params)).unwrap();
            println!("wrote {out}");
        }
        Some("script") => {
            let n: u64 = a[2].parse().unwrap();
            let t: usize = a[3].parse().unwrap();
            let f = Field::from_hex(&a[4]);
            let r = table::current_rounds(&f, n, t);
            let g = table::generate_with_rounds(&f, n, t, r.r_f as usize, r.r_p as usize);
            println!("Params: n={n}, t={t}, alpha=5, M=128, R_F={}, R_P={}", r.r_f, r.r_p);
            println!("Modulus = {}", f.p);
            println!("Number of S-boxes: {}", r.sbox_cost);
            println!("Number of round constants: {}", g.params.round_constants.len());
            println!("Round constants for GF(p):");
            let rc: Vec<String> = g.params.round_constants.iter().map(|x| format!("'0x{:064x}'", x)).collect();
            println!("[{}]", rc.join(", "));
            println!("n: {n}\nt: {t}\nN: {}", n * t as u64);
            println!("Result Algorithm 1:\n {:?}", g.matrix.algorithm_1);
            println!("Result Algorithm 2:\n {:?}", g.matrix.algorithm_2);
            println!("Result Algorithm 3:\n {:?}", g.matrix.algorithm_3);
            println!("Prime number: 0x{:x}", f.p);
            let rows: Vec<String> = g.params.mds.iter().map(|row| format!("[{}]", row.iter().map(|x| format!("'0x{:064x}'", x)).collect::<Vec<_>>().join(", "))).collect();
            println!("MDS matrix:\n [{}]", rows.join(","));
        }
        _ => {
            eprintln!("usage: paramgen rounds | table <out.txt> | script <n> <t> <prime_hex>");
            std::process::exit(2);
        }
    }
}
