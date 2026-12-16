//! Sampled sound effects and instruments from Macintosh `snd ` and `csnd` resources.

use std::ops::Range;

#[derive(Debug)]
pub struct Sound {
    /// Original 16.16 sample rate in Hz.
    pub rate: f64,
    /// Unsigned 8-bit mono PCM, centred at 128.
    pub samples: Vec<u8>,
    pub loop_range: Option<Range<usize>>,
    pub base_note: u8,
}

pub fn decode(kind: [u8; 4], data: &[u8]) -> Result<Sound, String> {
    match &kind {
        b"snd " => sampled_sound(data),
        b"csnd" => sampled_sound(&expand(data)?),
        _ => Err("Expected a sampled sound resource".into()),
    }
}

fn sampled_sound(data: &[u8]) -> Result<Sound, String> {
    // Format 2, one buffer command, standard sound header at offset 14.
    let (header, samples) = data.split_at_checked(36).ok_or("Truncated sound header")?;
    if header[..14] != [0, 2, 0, 0, 0, 1, 0x80, 0x50, 0, 0, 0, 0, 0, 14] || header[34] != 0 {
        return Err("Unsupported sound format".into());
    }
    let [length, rate, start, end] = [18, 22, 26, 30]
        .map(|i| u32::from_be_bytes([header[i], header[i + 1], header[i + 2], header[i + 3]]));
    if samples.len() != length as usize || rate == 0 {
        return Err("Invalid sample count or rate".into());
    }

    // One-shot sounds use the final two positions, even for the empty instrument.
    let loop_range = if (start, end) == (length.wrapping_sub(2), length.wrapping_sub(1)) {
        None
    } else if start < end && end <= length {
        Some(start as usize..end as usize)
    } else {
        return Err("Invalid sound loop".into());
    };
    Ok(Sound {
        rate: f64::from(rate) / 65536.0,
        samples: samples.to_vec(),
        loop_range,
        base_note: header[35],
    })
}

// The LZSS stream holds differences across the entire resource, including
// the header. Reconstruct the bytes only after copying all back-references.
fn expand(data: &[u8]) -> Result<Vec<u8>, String> {
    let (size, packed) = data.split_first_chunk::<4>().ok_or("Missing csnd length")?;
    let size = u32::from_be_bytes(*size) as usize;
    let mut output = Vec::new();
    let mut input = packed.iter().copied();
    while output.len() < size {
        let flags = input.next().ok_or("Missing csnd flags")?;
        for bit in 0..8 {
            if output.len() == size {
                break;
            }
            let first = input.next().ok_or("Missing csnd token")?;
            if flags & (1 << bit) != 0 {
                output.push(first);
            } else {
                let second = input.next().ok_or("Truncated csnd reference")?;
                let token = u16::from_be_bytes([first, second]) as usize;
                let count = 3 + (token >> 12);
                let distance = 4096 - (token & 0x0fff);
                if distance > output.len() || count > size - output.len() {
                    return Err("Invalid csnd reference".into());
                }
                for _ in 0..count {
                    output.push(output[output.len() - distance]);
                }
            }
        }
    }
    if input.len() != 0 {
        return Err("Unexpected data after csnd stream".into());
    }
    let mut value = 0u8;
    for delta in &mut output {
        value = value.wrapping_add(*delta);
        *delta = value;
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Vec<u8> {
        let mut bytes = vec![0, 2, 0, 0, 0, 1, 0x80, 0x50, 0, 0, 0, 0, 0, 14];
        for field in [0u32, 5, (11025 << 16) + 32768, 1, 4] {
            bytes.extend(field.to_be_bytes());
        }
        bytes.extend([0, 72, 128, 200, 1, 254, 128]);
        bytes
    }

    #[test]
    fn raw_and_compressed_sounds_preserve_fractional_rates_and_loops() {
        let raw = fixture();
        let mut packed = (raw.len() as u32).to_be_bytes().to_vec();
        let mut last = 0;
        for (i, &b) in raw.iter().enumerate() {
            if i % 8 == 0 {
                packed.push(0xff);
            }
            packed.push(b.wrapping_sub(last));
            last = b;
        }
        for (kind, bytes) in [(*b"snd ", raw), (*b"csnd", packed)] {
            let sound = decode(kind, &bytes).unwrap();
            assert_eq!(sound.rate, 11025.5);
            assert_eq!(sound.base_note, 72);
            assert_eq!(sound.loop_range, Some(1..4));
            assert_eq!(sound.samples, [128, 200, 1, 254, 128]);
            for n in 0..bytes.len() {
                assert!(decode(kind, &bytes[..n]).is_err());
            }
        }
    }

    #[test]
    fn rejects_bad_commands_rates_lengths_loops_and_encodings() {
        for field in [6..8, 18..22, 22..26, 30..34] {
            let mut raw = fixture();
            raw[field].fill(0);
            assert!(decode(*b"snd ", &raw).is_err());
        }
        let mut raw = fixture();
        raw[34] = 0xff;
        assert!(decode(*b"snd ", &raw).is_err());
    }

    #[test]
    fn one_shot_and_empty_sounds_do_not_loop() {
        for len in [5u32, 0] {
            let mut raw = fixture();
            raw.truncate(36 + len as usize);
            raw[18..22].copy_from_slice(&len.to_be_bytes());
            raw[26..30].copy_from_slice(&len.wrapping_sub(2).to_be_bytes());
            raw[30..34].copy_from_slice(&len.wrapping_sub(1).to_be_bytes());
            assert!(decode(*b"snd ", &raw).unwrap().loop_range.is_none());
        }
    }

    #[test]
    fn copies_deltas_before_accumulating_and_checks_bounds() {
        let mut data = [0, 0, 0, 6, 3, 255, 2, 0x1f, 0xfe];
        assert_eq!(expand(&data).unwrap(), [255, 1, 0, 2, 1, 3]);
        data[8] = 0xfd;
        assert!(expand(&data).is_err());
        data[8] = 0xfe;
        data[3] = 5;
        assert!(expand(&data).is_err());
    }
}
