//! Indexed colour shapes in the Macintosh graphics file.

pub type Palette = [[u8; 3]; 256];

#[derive(Clone, Copy, Debug)]
struct Swatch {
    rgb: [u8; 3],
    source: u8,
}

/// Five colours change together in the 8-bit display mode. The Macintosh
/// uses the same random sequence for these colours and the guards' decisions.
/// Advance once per picture, independently of window redraws.
#[derive(Clone, Copy, Debug, Default)]
pub struct ColourCycle(Option<[Swatch; 5]>);

impl ColourCycle {
    pub fn advance(&mut self, palette: &Palette, seed: &mut u32) {
        use crate::environment::random_step;

        // The five swatches of clut 3500 are also the original entries
        // 196 to 200 in the immutable colour table.
        self.0 = Some(std::array::from_fn(|i| {
            let roll = random_step(seed, 100);
            let index = if i < 3 {
                if roll < 92 {
                    match random_step(seed, 100) {
                        0..10 => 5,
                        10..40 => 6,
                        _ => 7,
                    }
                } else {
                    196 + random_step(seed, 3)
                }
            } else if roll < 99 {
                2
            } else {
                199 + random_step(seed, 2)
            };
            Swatch {
                rgb: palette[usize::from(index)],
                source: index,
            }
        }));
    }

    pub fn apply(&self, palette: &mut Palette) {
        if let Some(colours) = self.0 {
            palette[196..=200].copy_from_slice(&colours.map(|c| c.rgb));
        }
    }

    /// Scale the active palette after cycling. The Mac multiplies each
    /// 16-bit channel by brightness / 256 before taking its high byte.
    pub fn fade(&self, palette: &mut Palette, low: &Palette, brightness: u16) {
        if brightness >= 256 {
            return;
        }
        let brightness = u32::from(brightness);
        for (index, rgb) in palette.iter_mut().enumerate() {
            let source = match self.0 {
                Some(cycle) if (196..=200).contains(&index) => {
                    usize::from(cycle[index - 196].source)
                }
                _ => index,
            };
            for (high, low) in rgb.iter_mut().zip(low[source]) {
                let channel = u16::from_be_bytes([*high, low]);
                *high = ((u32::from(channel) * brightness) >> 16) as u8;
            }
        }
    }
}

/// From version 1.3 the DOS game colours the dungeon of six levels: green
/// for 3 and 7, olive for 8 and 9, sand for 12 and 13. These replace the
/// Mac's stone entries 41 to 47 and 52 to 59, which only scenery uses. The
/// Mac lightness is kept and the hue taken from the DOS palettes.
const LEVEL_COLOURS: [[[u8; 3]; 15]; 3] = [
    [
        [0, 43, 28],
        [15, 62, 48],
        [33, 82, 55],
        [55, 108, 63],
        [103, 137, 90],
        [142, 176, 139],
        [185, 221, 197],
        [0, 42, 27],
        [20, 68, 55],
        [38, 90, 58],
        [59, 110, 66],
        [104, 138, 90],
        [129, 161, 120],
        [162, 196, 166],
        [192, 228, 204],
    ],
    [
        [0, 0, 0],
        [34, 36, 22],
        [60, 60, 36],
        [80, 85, 60],
        [107, 111, 88],
        [126, 128, 110],
        [156, 156, 136],
        [0, 0, 0],
        [51, 55, 31],
        [72, 75, 50],
        [89, 93, 69],
        [107, 111, 88],
        [117, 120, 101],
        [139, 139, 121],
        [162, 162, 142],
    ],
    [
        [75, 51, 11],
        [92, 70, 30],
        [110, 86, 41],
        [143, 115, 48],
        [166, 150, 85],
        [188, 177, 134],
        [213, 205, 185],
        [74, 50, 9],
        [97, 76, 36],
        [115, 91, 46],
        [146, 118, 51],
        [167, 150, 86],
        [181, 169, 117],
        [198, 188, 158],
        [220, 212, 192],
    ],
];

/// Give a level the DOS 1.3 and 1.4 dungeon colours, if it has them. DOS also
/// recolours the final palace room, which the port leaves alone.
pub fn level_colours(number: u8, palette: &mut Palette) {
    let scheme = match number {
        3 | 7 => 0,
        8 | 9 => 1,
        12 | 13 => 2,
        _ => return,
    };
    let colours = &LEVEL_COLOURS[scheme];
    palette[41..48].copy_from_slice(&colours[..7]);
    palette[52..60].copy_from_slice(&colours[7..]);
}

/// A skipped pixel. The colour file uses indices 0 through 200, including
/// opaque black, so the mask can travel with the palette indices.
pub const TRANSPARENT: u8 = 255;

#[derive(Clone, Debug)]
pub struct Sprite {
    pub width: usize,
    pub height: usize,
    /// Signed registration point from the shape header.
    pub x: i16,
    pub y: i16,
    /// Row-major indices into the active colour table.
    pub pixels: Vec<u8>,
}

impl Sprite {
    /// The shape at three fifths of its size, rounded up, in its own
    /// colours. Its darkest colour is the outline, too thin to survive: the
    /// rest shrinks alone and gets a new outline, one pixel wide. The
    /// registration point stays as it was.
    pub(crate) fn reduced(&self, palette: &Palette) -> Self {
        const SAMPLES: usize = 16;
        let rgb = |index: u8| palette[usize::from(index)].map(i32::from);
        let mut colours = self.pixels.clone();
        colours.sort_unstable();
        colours.dedup();
        colours.retain(|&c| c != TRANSPARENT);
        let outline = colours
            .iter()
            .copied()
            .min_by_key(|&c| rgb(c).iter().sum::<i32>());
        let Some(outline) = outline.filter(|_| self.width > 2 && self.height > 2) else {
            return self.clone();
        };
        colours.retain(|&c| c != outline);

        let (width, height) = ((self.width * 3).div_ceil(5), (self.height * 3).div_ceil(5));
        // Where the middle of a sample falls in the original, inside both outlines.
        let source = |pixel: usize, sample: usize, small: usize, large: usize| {
            1 + (2 * (pixel * SAMPLES + sample) + 1) * (large - 2) / (2 * SAMPLES * (small - 2))
        };
        let mut pixels = vec![TRANSPARENT; width * height];
        for y in 1..height - 1 {
            for x in 1..width - 1 {
                let (mut count, mut total) = (0, [0; 3]);
                for sample in 0..SAMPLES * SAMPLES {
                    let row = source(y - 1, sample / SAMPLES, height, self.height);
                    let col = source(x - 1, sample % SAMPLES, width, self.width);
                    let colour = self.pixels[row * self.width + col];
                    if colour != TRANSPARENT && colour != outline {
                        count += 1;
                        for (sum, part) in total.iter_mut().zip(rgb(colour)) {
                            *sum += part;
                        }
                    }
                }
                // A little under half keeps the thin neck of a bottle.
                if count as usize * 20 < SAMPLES * SAMPLES * 9 {
                    continue;
                }
                let distance = |c: u8| -> i64 {
                    rgb(c)
                        .iter()
                        .zip(total)
                        .map(|(part, sum)| i64::from(part * count - sum).pow(2))
                        .sum()
                };
                if let Some(nearest) = colours.iter().copied().min_by_key(|&c| distance(c)) {
                    pixels[y * width + x] = nearest;
                }
            }
        }
        let filled: Vec<usize> = (0..pixels.len())
            .filter(|&i| pixels[i] != TRANSPARENT)
            .collect();
        for i in filled {
            for beside in [i - 1, i + 1, i - width, i + width] {
                if pixels[beside] == TRANSPARENT {
                    pixels[beside] = outline;
                }
            }
        }
        Self {
            width,
            height,
            x: self.x,
            y: self.y,
            pixels,
        }
    }
}

/// Read a QuickDraw colour table, keeping the high byte of each RGB component.
pub fn palette(clut: &[u8]) -> Result<Palette, String> {
    palette_bytes(clut).map(|(high, _)| high)
}

/// Keep the low bytes of the base table for fades. Full brightness and
/// guard colour substitutions only need the high bytes.
pub(crate) fn palette_bytes(clut: &[u8]) -> Result<(Palette, Palette), String> {
    let (header, entries) = clut.split_at_checked(8).ok_or("Missing clut header")?;
    let count = usize::from(u16::from_be_bytes([header[6], header[7]])) + 1;
    if count > 256 || entries.len() != count * 8 {
        return Err("Invalid clut length".into());
    }
    let mut high = [[0; 3]; 256];
    let mut low = [[0; 3]; 256];
    for entry in entries.as_chunks::<8>().0 {
        let index = usize::from(u16::from_be_bytes([entry[0], entry[1]]));
        *high.get_mut(index).ok_or("Invalid clut index")? = [entry[2], entry[4], entry[6]];
        low[index] = [entry[3], entry[5], entry[7]];
    }
    Ok((high, low))
}

/// SHPD describes one compressed region of the graphics data fork. The
/// corresponding SHPT contains offsets into the unpacked region. Preserve
/// unused slots so the game can refer to each shape by its original number.
pub fn decode_bank(data: &[u8], shpd: &[u8], shpt: &[u8]) -> Result<Vec<Option<Sprite>>, String> {
    if shpd.len() != 12 || shpt.is_empty() || shpt.len() > 4 * 256 || !shpt.len().is_multiple_of(4)
    {
        return Err("Invalid shape table length".into());
    }
    let word = |bytes: &[u8]| u32::from_be_bytes(bytes.try_into().unwrap()) as usize;
    let start = word(&shpd[..4]);
    let size = word(&shpd[4..8]);
    let packed = data
        .get(start..)
        .and_then(|d| d.get(..size))
        .ok_or("Missing shape data")?;
    let unpacked = expand(packed, word(&shpd[8..]))?;

    // Read backwards so each shape is bounded by the next occupied slot.
    let mut end = unpacked.len();
    let mut sprites = vec![None; shpt.len() / 4];
    let mut remaining_pixels = 1024 * 1024;
    for (index, offset) in shpt.as_chunks::<4>().0.iter().enumerate().rev() {
        if *offset == [0xff; 4] {
            continue;
        }
        let start = word(offset);
        let shape = unpacked.get(start..end).ok_or("Invalid shape offset")?;
        sprites[index] = Some(
            decode_shape(shape, &mut remaining_pixels)
                .map_err(|error| format!("Shape {index}: {error}"))?,
        );
        end = start;
    }
    if end != 0 {
        return Err("Missing initial shape".into());
    }
    Ok(sprites)
}

fn byte(input: &mut &[u8]) -> Result<u8, &'static str> {
    let (&value, rest) = input.split_first().ok_or("Truncated shape data")?;
    *input = rest;
    Ok(value)
}

// Each flag byte describes up to eight LZSS tokens, low bit first. Matches
// store a 12-bit backwards distance minus one and a 4-bit length minus three.
fn expand(mut input: &[u8], size: usize) -> Result<Vec<u8>, &'static str> {
    if !(1..=512 * 1024).contains(&size) {
        return Err("Invalid unpacked bank size");
    }
    let mut out = Vec::with_capacity(size);
    while !input.is_empty() {
        let flags = byte(&mut input)?;
        for bit in 0..8 {
            let first = byte(&mut input)?;
            if flags & (1 << bit) == 0 {
                out.push(first);
            } else {
                let distance = usize::from(u16::from_be_bytes([first & 15, byte(&mut input)?])) + 1;
                let from = out
                    .len()
                    .checked_sub(distance)
                    .ok_or("Invalid shape match")?;
                // A match can extend into the bytes it has just produced.
                for i in 0..usize::from(first >> 4) + 3 {
                    out.push(out[from + i]);
                }
            }
            if out.len() > size {
                return Err("Shape bank exceeds declared size");
            }
            if input.is_empty() {
                break;
            }
        }
    }
    if out.len() != size {
        return Err("Incomplete shape bank");
    }
    Ok(out)
}

fn decode_shape(data: &[u8], budget: &mut usize) -> Result<Sprite, &'static str> {
    let (header, mut input) = data.split_at_checked(8).ok_or("Missing shape header")?;
    let width = usize::from(u16::from_be_bytes([header[0], header[1]]));
    let height = usize::from(u16::from_be_bytes([header[2], header[3]]));
    if !(1..=640).contains(&width) || !(1..=400).contains(&height) {
        return Err("Invalid shape dimensions");
    }
    *budget = budget
        .checked_sub(width * height)
        .ok_or("Too many pixels in bank")?;
    let mut pixels = vec![TRANSPARENT; width * height];
    let (mut row, mut column) = (0, 0);
    let mut loops = Vec::new();
    loop {
        let command = byte(&mut input)?;
        if command == 0 {
            break;
        }
        // The high bit starts a new row *before* executing the command.
        // Closing a loop this way can step just past the final scanline.
        if command & 0x80 != 0 {
            row += 1;
            column = 0;
            if row > height {
                return Err("Too many rows");
            }
        }
        let mut count = usize::from(command & 31) + 1;
        if count == 32 {
            count += usize::from(byte(&mut input)?);
        }
        let kind = (command >> 5) & 3;
        if kind == 3 {
            // Repeat a group of commands. Groups may span multiple rows
            // and nest, e.g. a repeated border inside a repeated scanline.
            if count > 1 {
                if loops.len() >= 2 {
                    return Err("Excessive shape nesting");
                }
                loops.push((input, count, (row, column)));
            } else {
                let (start, remaining, position) = loops.pop().ok_or("Unexpected loop end")?;
                if position == (row, column) {
                    return Err("Empty shape loop");
                }
                if remaining > 1 {
                    input = start;
                    loops.push((start, remaining - 1, (row, column)));
                }
            }
            continue;
        }
        if row >= height || column + count > width {
            return Err("Run outside shape");
        }
        let start = row * width + column;
        let run = &mut pixels[start..start + count];
        match kind {
            0 => run.fill(byte(&mut input)?),
            1 => {
                let (values, rest) = input
                    .split_at_checked(count)
                    .ok_or("Incomplete literal run")?;
                run.copy_from_slice(values);
                input = rest;
            }
            2 => {} // Leave skipped pixels transparent.
            _ => unreachable!(),
        }
        column += count;
    }
    if !loops.is_empty() || row + 1 < height {
        return Err("Incomplete shape");
    }
    Ok(Sprite {
        width,
        height,
        x: i16::from_be_bytes([header[4], header[5]]),
        y: i16::from_be_bytes([header[6], header[7]]),
        pixels,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reduced_shape_keeps_its_colours_and_a_thin_outline() {
        let mut palette = [[0; 3]; 256];
        palette[3] = [200, 0, 0];
        palette[4] = [0, 200, 0];
        // Ten by ten: a black outline around a red half and a green half.
        let pixels = (0..100).map(|i| match (i % 10, i / 10) {
            (0 | 9, _) | (_, 0 | 9) => 2,
            (1..=4, _) => 3,
            _ => 4,
        });
        let sprite = Sprite {
            width: 10,
            height: 10,
            x: 4,
            y: 7,
            pixels: pixels.collect(),
        };
        let small = sprite.reduced(&palette);
        assert_eq!((small.width, small.height, small.x, small.y), (6, 6, 4, 7));
        // The outline meets only at the sides, so the corners stay clear.
        let edge = [255, 2, 2, 2, 2, 255];
        let middle = [2, 3, 3, 4, 4, 2];
        assert_eq!(
            small.pixels,
            [edge, middle, middle, middle, middle, edge].concat()
        );
        // Nothing to shrink.
        let blank = Sprite {
            pixels: vec![TRANSPARENT; 100],
            ..sprite
        };
        assert_eq!(blank.reduced(&palette).width, 10);
    }

    #[test]
    fn dos_level_colours_change_only_the_stone_of_six_levels() {
        let base: Palette = std::array::from_fn(|i| [i as u8; 3]);
        for number in 0..=15 {
            let mut colours = base;
            level_colours(number, &mut colours);
            let changed: Vec<usize> = (0..256).filter(|&i| colours[i] != base[i]).collect();
            if [3, 7, 8, 9, 12, 13].contains(&number) {
                let stone: Vec<usize> = (41..48).chain(52..60).collect();
                assert_eq!(changed, stone, "level {number}");
            } else {
                assert!(changed.is_empty(), "level {number}");
            }
        }
    }

    #[test]
    fn palette_animation_uses_the_same_draws_as_the_macintosh() {
        let palette = std::array::from_fn(|i| [i as u8; 3]);
        let mut cycle = ColourCycle::default();
        let mut current = palette;
        cycle.apply(&mut current);
        assert_eq!(current, palette);
        for (mut seed, after, indices) in [
            (0x5938_3c7d, 0x2d33_f450, [7, 7, 7, 2, 2]),
            (0x4127_2266, 0x51d6_12a7, [196, 7, 6, 2, 2]),
            (0x401e_82f1, 0x0e8b_6a0b, [7, 5, 6, 2, 2]),
            (0x2c5b_852f, 0x6406_1b2f, [7, 6, 7, 2, 200]),
            (0x5ec3_ba6e, 0x0818_1e1c, [6, 7, 7, 200, 2]),
        ] {
            cycle.advance(&palette, &mut seed);
            cycle.apply(&mut current);
            assert_eq!(seed, after);
            assert_eq!(current[196..=200], indices.map(|i| [i; 3]));
            assert_eq!(current[..196], palette[..196]);
            assert_eq!(current[201..], palette[201..]);
        }
    }

    #[test]
    fn colour_table_uses_explicit_indices_and_high_bytes() {
        let mut table = vec![0; 8];
        table.extend([0, 5, 0x11, 0xfe, 0x22, 0, 0x33, 1]);
        let colours = palette(&table).unwrap();
        assert_eq!(colours[5], [0x11, 0x22, 0x33]);
        assert_eq!(colours[0], [0; 3]);
        table[8] = 1;
        assert!(palette(&table).is_err());
        assert!(palette(&table[..15]).is_err());
    }

    #[test]
    fn fades_keep_the_low_byte_until_after_scaling() {
        let mut table = vec![0; 8];
        table.extend([0, 5, 0xfa, 0xe0, 0x99, 0x99, 0xff, 0xff]);
        let (base, low) = palette_bytes(&table).unwrap();
        let cycle = ColourCycle::default();
        for (brightness, expected) in [
            (0, [0, 0, 0]),
            (192, [188, 115, 191]),
            (256, [250, 153, 255]),
        ] {
            let mut active = base;
            cycle.fade(&mut active, &low, brightness);
            assert_eq!(active[5], expected);
            assert_eq!(active[0], [0; 3]);
        }
    }

    #[test]
    fn a_cycled_colour_fades_with_its_source_entry() {
        let mut base = [[0; 3]; 256];
        let mut low = [[0; 3]; 256];
        base[7] = [250; 3];
        low[7] = [224; 3];
        let mut cycle = ColourCycle::default();
        cycle.advance(&base, &mut 0x5938_3c7d);
        cycle.apply(&mut base);
        cycle.fade(&mut base, &low, 192);
        assert_eq!(base[7], [188; 3]);
        assert_eq!(base[196..199], [[188; 3]; 3]);
        assert_eq!(base[199..201], [[0; 3]; 2]);
    }

    #[test]
    fn lz_matches_can_overlap_but_must_start_in_existing_data() {
        assert_eq!(
            expand(&[4, 3, 5, 0x20, 1], 7).unwrap(),
            [3, 5, 3, 5, 3, 5, 3]
        );
        assert!(expand(&[1, 0, 0], 3).is_err());
        assert!(expand(&[2, 1, 0], 4).is_err());
        assert!(expand(&[2, 1, 0, 0], 3).is_err());
    }

    #[test]
    fn missing_slots_masks_and_signed_registration_survive_decoding() {
        // A transparent pixel, two literal colours and a two-pixel solid run.
        let data = [
            42, 0, 0, 5, 0, 1, 255, 254, 0, 4, 0, 0x40, 0x21, 2, 7, 1, 3, 0,
        ];
        let descriptor = [0, 0, 0, 1, 0, 0, 0, 17, 0, 0, 0, 15];
        let table = [255, 255, 255, 255, 0, 0, 0, 0];
        let bank = decode_bank(&data, &descriptor, &table).unwrap();
        assert!(bank[0].is_none());
        let sprite = bank[1].as_ref().unwrap();
        assert_eq!((sprite.width, sprite.height), (5, 1));
        assert_eq!((sprite.x, sprite.y), (-2, 4));
        assert_eq!(sprite.pixels, [TRANSPARENT, 2, 7, 3, 3]);
        assert!(decode_bank(&data[..17], &descriptor, &table).is_err());
        assert!(decode_bank(&data, &descriptor, &[0; 8]).is_err());
    }

    #[test]
    fn nested_runs_can_repeat_a_whole_scanline() {
        let shape = [
            0, 4, 0, 3, 0, 0, 0, 0, 0x62, 0x61, 0x21, 1, 7, 0x60, 0xe0, 0,
        ];
        let sprite = decode_shape(&shape, &mut 12).unwrap();
        assert_eq!(sprite.pixels, [1, 7].repeat(6));
    }

    #[test]
    fn extended_counts_and_short_rows_preserve_transparency() {
        let shape = [0, 34, 0, 2, 0, 0, 0, 0, 0x5f, 1, 0x20, 7, 0x81, 4, 0];
        let sprite = decode_shape(&shape, &mut 68).unwrap();
        assert_eq!(&sprite.pixels[..33], &[TRANSPARENT; 33]);
        assert_eq!(&sprite.pixels[33..37], &[7, 4, 4, TRANSPARENT]);
    }

    #[test]
    fn malformed_runs_cannot_loop_forever_or_cross_shape_bounds() {
        for commands in [
            &[0x61, 0x60, 0][..],
            &[0x60, 0],
            &[0x61, 0],
            &[0x21, 2],
            &[2, 7, 0],
            &[0x81, 5, 0],
        ] {
            let mut shape = vec![0, 2, 0, 1, 0, 0, 0, 0];
            shape.extend(commands);
            assert!(decode_shape(&shape, &mut 2).is_err());
        }
    }
}
