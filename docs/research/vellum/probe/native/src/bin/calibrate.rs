// Accept only local hex-encoded timeline rows. Print aggregate sizes, never text.
use std::io::{self, BufRead};
fn main() {
    let mut plain = 0;
    let mut compressed = 0;
    let mut chunk = Vec::new();
    let mut count = 0;
    for line in io::stdin().lock().lines() {
        let row = line.unwrap();
        let len = row.len() / 2;
        plain += len;
        chunk.extend_from_slice(&(len as u32).to_le_bytes());
        for i in (0..row.len()).step_by(2) {
            chunk.push(u8::from_str_radix(&row[i..i + 2], 16).unwrap());
        }
        count += 1;
        if count % 100 == 0 {
            compressed += zstd::bulk::compress(&chunk, 1).unwrap().len();
            chunk.clear();
        }
    }
    assert!(chunk.is_empty() && count > 0);
    println!("rows {count}, JSON bytes {plain}, compressed {compressed}");
}
