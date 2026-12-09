//! Reads the Agave-side prototype's test-vectors.json. The patch has no
//! generated vectors file; fdhash checks the one expected value of Firedancer's
//! unit test (group h).

use serde_json::Value;

#[allow(dead_code)]
pub struct Vector {
    pub n_inputs: usize,
    pub big_endian: bool,
    pub label: String,
    pub inputs: Vec<[u8; 32]>,
    pub output: [u8; 32],
}

fn hex32(s: &str) -> Result<[u8; 32], String> {
    if s.len() != 64 {
        return Err(format!("expected 64 hex digits, got {}", s.len()));
    }
    let mut out = [0u8; 32];
    for i in 0..32 {
        out[i] = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

pub fn parse(json: &str) -> Result<Vec<Vector>, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let list = v.get("vectors").and_then(Value::as_array).ok_or("no vectors array")?;
    let declared = v.get("vector_count").and_then(Value::as_u64).ok_or("no vector_count")? as usize;
    if declared != list.len() {
        return Err(format!("vector_count {declared} but {} vectors", list.len()));
    }
    let mut out = Vec::with_capacity(list.len());
    for item in list {
        let n_inputs = item.get("n_inputs").and_then(Value::as_u64).ok_or("n_inputs")? as usize;
        let width = item.get("width_t").and_then(Value::as_u64).ok_or("width_t")? as usize;
        let big_endian = match item.get("endianness").and_then(Value::as_str).ok_or("endianness")? {
            "big" => true,
            "little" => false,
            other => return Err(format!("endianness {other}")),
        };
        let label = item.get("label").and_then(Value::as_str).ok_or("label")?.to_string();
        let inputs: Result<Vec<[u8; 32]>, String> = item
            .get("inputs")
            .and_then(Value::as_array)
            .ok_or("inputs")?
            .iter()
            .map(|x| hex32(x.as_str().ok_or("input is not a string")?))
            .collect();
        let inputs = inputs?;
        let output = hex32(item.get("output").and_then(Value::as_str).ok_or("output")?)?;
        if inputs.len() != n_inputs || width != n_inputs + 1 || !(1..=12).contains(&n_inputs) {
            return Err("inconsistent vector".to_string());
        }
        if label.contains("*/") {
            return Err("label would close a C comment".to_string());
        }
        out.push(Vector { n_inputs, big_endian, label, inputs, output });
    }
    Ok(out)
}
