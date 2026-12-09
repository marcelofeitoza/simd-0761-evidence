//! Compares two text files line by line and says exactly which lines differ. Used to compare the
//! results.log of two runs of `run.sh`: the runner cannot do it itself, because a log cannot
//! hold the comparison of its own last lines.
//!
//! Usage: cargo +1.98.1 run --release -p xtask --bin logdiff -- <first file> <second file>
//! Exit code 0 in every case that both files could be read; the outcome is in the printed lines.
use harness::sha256_hex;
use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 2 {
        eprintln!("usage: logdiff <first file> <second file>");
        std::process::exit(2);
    }
    let read = |p: &str| -> (String, String) {
        let text = std::fs::read_to_string(p).unwrap_or_else(|e| {
            eprintln!("cannot read the file given as `{p}`: {e}");
            std::process::exit(2);
        });
        // only the file name is printed, never the folder it was read from
        let name = Path::new(p).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        (name, text)
    };
    let (name_a, a) = read(&args[0]);
    let (name_b, b) = read(&args[1]);
    let (la, lb): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
    println!("LOGDIFF first:  {name_a}: {} lines, {} bytes, sha256 {}", la.len(), a.len(), sha256_hex(a.as_bytes()));
    println!("LOGDIFF second: {name_b}: {} lines, {} bytes, sha256 {}", lb.len(), b.len(), sha256_hex(b.as_bytes()));
    if a == b {
        println!("LOGDIFF result: the two files are byte-identical");
        return;
    }
    let common = la.len().min(lb.len());
    let differing: Vec<usize> = (0..common).filter(|i| la[*i] != lb[*i]).collect();
    println!(
        "LOGDIFF result: NOT byte-identical: {} of the {common} line positions both files have differ, {} are identical; the first file has {} lines the second lacks, the second has {} lines the first lacks",
        differing.len(),
        common - differing.len(),
        la.len() - common,
        lb.len() - common
    );
    let cut = |s: &str| s.chars().take(160).collect::<String>();
    for i in &differing {
        println!("LOGDIFF line {} first:  {}", i + 1, cut(la[*i]));
        println!("LOGDIFF line {} second: {}", i + 1, cut(lb[*i]));
    }
    for (i, l) in la.iter().enumerate().skip(common) {
        println!("LOGDIFF line {} only in first:  {}", i + 1, cut(l));
    }
    for (i, l) in lb.iter().enumerate().skip(common) {
        println!("LOGDIFF line {} only in second: {}", i + 1, cut(l));
    }
}
