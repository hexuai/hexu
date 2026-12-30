use base64::{Engine as _, engine::general_purpose::STANDARD};

// Synthetic fixture codec. Each row stores its own id, page and nine text bytes.
// The remaining 1015 padding bytes are identical and stored once per block.
pub const ROWS: u32 = 100_000;
const N: usize = ROWS as usize;
const TAIL: usize = 1024 - 9;
const SIZE: usize = 17 * N + TAIL;

pub fn encode(block: u32) -> String {
    let mut columns = vec![b'x'; SIZE];
    for i in 0..N {
        let id = block * ROWS + i as u32;
        let mut decimal = itoa::Buffer::new();
        let digits = decimal.format(id).as_bytes();
        assert!(digits.len() <= 9);
        for (k, byte) in id
            .to_le_bytes()
            .into_iter()
            .chain((id / 100).to_le_bytes())
            .chain(digits.iter().copied())
            .enumerate()
        {
            columns[k * N + i] = byte;
        }
    }
    STANDARD.encode(zstd::bulk::compress(&columns, 1).unwrap())
}

pub fn verify(block: u32, encoded: &str) {
    let bytes = STANDARD.decode(encoded).unwrap();
    let columns = zstd::bulk::decompress(&bytes, SIZE).unwrap();
    assert_eq!(columns.len(), SIZE);
    assert_eq!(&columns[N * 17..], &[b'x'; TAIL]);
    for i in 0..N {
        let row: [u8; 17] = std::array::from_fn(|k| columns[k * N + i]);
        let id = u32::from_le_bytes(row[..4].try_into().unwrap());
        assert_eq!(id, block * ROWS + i as u32);
        assert_eq!(u32::from_le_bytes(row[4..8].try_into().unwrap()), id / 100);
        let mut b = itoa::Buffer::new();
        let expected = b.format(id).as_bytes();
        assert_eq!(&row[8..8 + expected.len()], expected);
        assert!(row[8 + expected.len()..].iter().all(|&c| c == b'x'));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn endpoints() {
        for block in [0, 9999] {
            let data = encode(block);
            verify(block, &data);
            println!("{block} {}", data.len());
        }
    }
    #[test]
    #[should_panic]
    fn swapped_blocks() {
        verify(1, &encode(0));
    }
}
