//! Read classic HFS volumes from raw disks and Apple-partitioned CDs.
//! The supported disks fit each fork in the three inline extent descriptors.

const SECTOR: usize = 512;

pub struct File {
    pub name: String,
    pub parent: u32,
    pub data: Vec<u8>,
    pub resource: Vec<u8>,
}

fn span(bytes: &[u8], offset: usize, len: usize) -> Result<&[u8], String> {
    bytes
        .get(offset..)
        .and_then(|tail| tail.get(..len))
        .ok_or_else(|| "Truncated HFS structure".into())
}

fn word(bytes: &[u8], at: usize) -> Result<usize, String> {
    let b = span(bytes, at, 2)?;
    Ok(u16::from_be_bytes([b[0], b[1]]) as usize)
}

fn long(bytes: &[u8], at: usize) -> Result<u32, String> {
    let b = span(bytes, at, 4)?;
    Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

fn blocks(bytes: &[u8], size: usize, start: usize, count: usize) -> Result<&[u8], String> {
    let end = start.checked_add(count).ok_or("HFS block range overflow")?;
    if end > bytes.len() / size {
        return Err("HFS block outside the volume".into());
    }
    Ok(&bytes[start * size..end * size])
}

fn volume(image: &[u8]) -> Result<&[u8], String> {
    if !image.starts_with(b"ER") {
        return Ok(image);
    }
    let size = word(image, 2)?;
    if size < SECTOR || !size.is_power_of_two() {
        return Err("Invalid Apple partition block size".into());
    }
    let count = long(image, size + 4)? as usize;
    for entry in blocks(image, size, 1, count)?.chunks_exact(size) {
        if !entry.starts_with(b"PM") {
            return Err("Invalid Apple partition map".into());
        }
        if entry[48..].starts_with(b"Apple_HFS\0") {
            return blocks(
                image,
                size,
                long(entry, 8)? as usize,
                long(entry, 12)? as usize,
            );
        }
    }
    Err("No classic HFS partition found".into())
}

struct Allocation<'a> {
    bytes: &'a [u8],
    size: usize,
    remaining: usize,
}

impl Allocation<'_> {
    fn fork(&mut self, record: &[u8], length: usize, extents: usize) -> Result<Vec<u8>, String> {
        let length = long(record, length)? as usize;
        // A corrupt catalogue can reference the same blocks many times.
        self.remaining = self
            .remaining
            .checked_sub(length)
            .ok_or("HFS forks exceed volume size")?;
        let mut output = Vec::new();
        for extent in span(record, extents, 12)?.as_chunks::<4>().0 {
            if output.len() == length {
                return Ok(output);
            }
            let bytes = blocks(self.bytes, self.size, word(extent, 0)?, word(extent, 2)?)?;
            output.extend_from_slice(&bytes[..bytes.len().min(length - output.len())]);
        }
        if output.len() != length {
            return Err("Incomplete HFS fork or unsupported overflow extents".into());
        }
        Ok(output)
    }

    fn file(&mut self, record: &[u8]) -> Result<Option<File>, String> {
        let key = span(record, 0, 7)?;
        let key_len = key[0] as usize;
        let name_len = key[6] as usize;
        if !(6..=37).contains(&key_len) || name_len + 6 > key_len {
            return Err("Invalid HFS catalogue key".into());
        }
        let body_start = (key_len + 1).next_multiple_of(2);
        let body = record.get(body_start..).ok_or("Truncated HFS key")?;
        match body.first() {
            Some(2) => (),
            Some(1 | 3 | 4) => return Ok(None), // Directory or thread record.
            _ => return Err("Invalid HFS catalogue record type".into()),
        }
        // The game's names are ASCII. Never turn catalogue names into host paths.
        let name = span(record, 7, name_len)?;
        Ok(Some(File {
            name: String::from_utf8_lossy(name).into_owned(),
            parent: long(key, 2)?,
            data: self.fork(body, 26, 74)?,
            resource: self.fork(body, 36, 86)?,
        }))
    }
}

pub fn files(image: &[u8]) -> Result<Vec<File>, String> {
    let volume = volume(image)?;
    let header = span(volume, 2 * SECTOR, 162)?;
    let size = long(header, 20)? as usize;
    if !header.starts_with(b"BD") || size == 0 || !size.is_multiple_of(SECTOR) {
        return Err("Invalid classic HFS volume header".into());
    }
    let start = word(header, 28)? * SECTOR;
    let area = volume.get(start..).ok_or("Missing HFS allocation area")?;
    let bytes = blocks(area, size, 0, word(header, 18)?)?;
    let mut allocation = Allocation {
        bytes,
        size,
        remaining: bytes.len(),
    };
    let catalog = allocation.fork(header, 146, 150)?;

    // The B-tree header record follows the 14-byte node descriptor.
    let node_size = word(&catalog, 14 + 18)?;
    if catalog[8] != 1 || node_size < SECTOR || !node_size.is_power_of_two() {
        return Err("Invalid HFS catalogue header".into());
    }
    let mut records_left = long(&catalog, 14 + 6)? as usize;
    let mut node_id = long(&catalog, 14 + 10)?;
    let last_node = long(&catalog, 14 + 14)?;
    let mut previous = 0;
    let mut files = Vec::new();
    while node_id != 0 {
        let node = blocks(&catalog, node_size, node_id as usize, 1)?;
        // Checking the backward link also rejects cycles in the leaf chain.
        if node[8] != 0xff || long(node, 4)? != previous {
            return Err("Broken HFS catalogue leaf chain".into());
        }
        let count = word(node, 10)?;
        records_left = records_left
            .checked_sub(count)
            .ok_or("Unexpected HFS catalogue records")?;
        let table = node_size
            .checked_sub(2 * (count + 1))
            .ok_or("Invalid HFS record count")?;
        let mut start = word(node, node_size - 2)?;
        for index in 0..count {
            let end = word(node, node_size - 4 - 2 * index)?;
            if start < 14 || start >= end || end > table {
                return Err("Invalid HFS record offsets".into());
            }
            if let Some(file) = allocation.file(&node[start..end])? {
                files.push(file);
            }
            start = end;
        }
        previous = node_id;
        node_id = long(node, 0)?;
    }
    if records_left != 0 || last_node != previous {
        return Err("Incomplete HFS catalogue leaf chain".into());
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADER: usize = 2 * SECTOR;
    const CATALOG: usize = 4 * SECTOR;
    const LEAF: usize = CATALOG + SECTOR;
    const FILE: usize = LEAF + 14 + 10;

    fn put16(bytes: &mut [u8], at: usize, n: u16) {
        bytes[at..at + 2].copy_from_slice(&n.to_be_bytes());
    }

    fn put32(bytes: &mut [u8], at: usize, n: u32) {
        bytes[at..at + 4].copy_from_slice(&n.to_be_bytes());
    }

    fn disk() -> Vec<u8> {
        let mut disk = vec![0; 9 * SECTOR];
        let header = &mut disk[HEADER..];
        header[..2].copy_from_slice(b"BD");
        put16(header, 18, 5);
        put32(header, 20, 512);
        put16(header, 28, 4);
        put32(header, 146, 1024);
        put16(header, 152, 2);

        let catalog = &mut disk[CATALOG..];
        catalog[8] = 1;
        put32(catalog, 20, 1);
        put32(catalog, 24, 1);
        put32(catalog, 28, 1);
        put16(catalog, 32, 512);
        let leaf = &mut disk[LEAF..];
        leaf[8] = 0xff;
        put16(leaf, 10, 1);
        put16(leaf, 510, 14);
        put16(leaf, 508, 126);
        leaf[14..24].copy_from_slice(b"\x09\0\0\0\0\x07\x03Map");

        // The resource occupies block 3, between the two data extents.
        let file = &mut disk[FILE..];
        file[0] = 2;
        put32(file, 26, 513);
        put32(file, 36, 3);
        file[74..82].copy_from_slice(&[0, 2, 0, 1, 0, 4, 0, 1]);
        file[86..90].copy_from_slice(&[0, 3, 0, 1]);
        disk[6 * SECTOR..7 * SECTOR].fill(42);
        disk[7 * SECTOR..7 * SECTOR + 3].copy_from_slice(b"abc");
        disk[8 * SECTOR] = 9;
        disk
    }

    #[test]
    fn reads_fragmented_forks_from_a_disk_and_a_cd_partition() {
        let disk = disk();
        let mut cd = vec![0; 3 * SECTOR];
        cd[..2].copy_from_slice(b"ER");
        put16(&mut cd, 2, 512);
        cd[SECTOR..SECTOR + 2].copy_from_slice(b"PM");
        put32(&mut cd, SECTOR + 4, 1);
        put32(&mut cd, SECTOR + 8, 3);
        put32(&mut cd, SECTOR + 12, 9);
        cd[SECTOR + 48..SECTOR + 57].copy_from_slice(b"Apple_HFS");
        cd.extend_from_slice(&disk);
        for bytes in [&disk, &cd] {
            let entries = files(bytes).unwrap();
            assert_eq!(entries.len(), 1);
            let file = &entries[0];
            assert_eq!(file.parent, 7);
            assert_eq!(file.name, "Map");
            assert_eq!(file.data[..512], [42; 512]);
            assert_eq!(file.data[512..], [9]);
            assert_eq!(file.resource, b"abc");
        }
        put32(&mut cd, SECTOR + 12, 8);
        assert!(files(&cd).is_err());
    }

    #[test]
    fn rejects_truncated_disks_and_corrupt_catalogues() {
        let image = disk();
        for len in 0..image.len() {
            assert!(files(&image[..len]).is_err());
        }
        for (at, value) in [
            (HEADER + 20, 0),
            (CATALOG + 20, 2), // missing leaf
            (CATALOG + 24, u32::MAX),
            (LEAF, 1), // cycle
            (LEAF + 10, u32::MAX),
            (LEAF + 508, 0),
            (FILE + 26, u32::MAX),
            (FILE + 78, 0), // missing second extent
            (FILE + 86, u32::MAX),
        ] {
            let mut damaged = image.clone();
            put32(&mut damaged, at, value);
            assert!(files(&damaged).is_err(), "Corruption at {at}");
        }
    }
}
