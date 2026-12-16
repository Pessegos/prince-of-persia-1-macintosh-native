//! Macintosh resource maps. Keep type codes as bytes, including spaces and Mac Roman.
use std::collections::BTreeMap;

pub type Resources<'a> = BTreeMap<([u8; 4], i16), &'a [u8]>;

fn span(bytes: &[u8], at: usize, len: usize) -> Result<&[u8], String> {
    bytes
        .get(at..)
        .and_then(|b| b.get(..len))
        .ok_or_else(|| "Truncated resource fork".into())
}

fn word(bytes: &[u8], at: usize) -> Result<u16, String> {
    let b = span(bytes, at, 2)?;
    Ok(u16::from_be_bytes([b[0], b[1]]))
}

fn long(bytes: &[u8], at: usize) -> Result<usize, String> {
    let b = span(bytes, at, 4)?;
    Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

pub fn parse(fork: &[u8]) -> Result<Resources<'_>, String> {
    let data = span(fork, long(fork, 0)?, long(fork, 8)?)?;
    let map = span(fork, long(fork, 4)?, long(fork, 12)?)?;
    let types = map
        .get(word(map, 24)? as usize..)
        .ok_or("Missing type list")?;
    let names = map
        .get(word(map, 26)? as usize..)
        .ok_or("Missing name list")?;
    let mut result = Resources::new();
    let mut remaining = data.len();
    // Both counts are stored minus one, including 0xffff for an empty list.
    let count = word(types, 0)?.wrapping_add(1) as usize;
    for entry in span(types, 2, count * 8)?.as_chunks::<8>().0 {
        let kind = [entry[0], entry[1], entry[2], entry[3]];
        let n = word(entry, 4)?.wrapping_add(1) as usize;
        let refs = span(types, word(entry, 6)? as usize, n * 12)?;
        for item in refs.as_chunks::<12>().0 {
            let id = word(item, 0)? as i16;
            let name = word(item, 2)?;
            if name != u16::MAX {
                let at = name as usize;
                let len = *names.get(at).ok_or("Missing resource name")? as usize;
                span(names, at + 1, len)?;
            }
            // The high byte contains the resource attributes.
            let at = long(item, 4)? & 0x00ff_ffff;
            let len = long(data, at)?;
            let payload = span(data, at + 4, len)?;
            remaining = remaining
                .checked_sub(len + 4)
                .ok_or("Overlapping resources")?;
            if result.insert((kind, id), payload).is_some() {
                return Err("Duplicate resource ID within a type".into());
            }
        }
    }
    Ok(result)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn fixture() -> Vec<u8> {
        let mut bytes = vec![0; 16 + 7 + 50];
        bytes[..16].copy_from_slice(&[0, 0, 0, 16, 0, 0, 0, 23, 0, 0, 0, 7, 0, 0, 0, 50]);
        bytes[16..23].copy_from_slice(&[0, 0, 0, 3, 1, 2, 3]);
        bytes[23 + 24..].copy_from_slice(&[
            0, 28, 0, 50, 0, 0, b's', b'n', b'd', b' ', 0, 0, 0, 10, 255, 254, 255, 255, 40, 0, 0,
            0, 0, 0, 0, 0,
        ]);
        bytes
    }

    #[test]
    fn reads_signed_ids_and_masks_attributes() {
        let fork = fixture();
        assert_eq!(parse(&fork).unwrap()[&(*b"snd ", -2)], [1, 2, 3]);
    }

    #[test]
    fn rejects_truncation_and_invalid_references() {
        let mut fork = fixture();
        for n in 0..fork.len() {
            assert!(parse(&fork[..n]).is_err());
        }
        for index in [0, 4, 8, 12, 16, 47, 49, 59, 64, 68] {
            let old = fork[index];
            fork[index] = if old == 255 { 0 } else { 255 };
            assert!(parse(&fork).is_err(), "offset {index}");
            fork[index] = old;
        }
    }
}
