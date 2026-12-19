//! Import the Mac 1.0 game into a single, reproducible local file.
use crate::{
    hfs, lettering,
    resource::{self, Resources},
};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const NAMES: [&str; 4] = [
    "Prince of Persia",
    "Persia(COLOR)",
    "Persia(LC)",
    "Persia(BW)",
];
const MAGIC: &[u8] = b"POP1MAC\x01";
// Both supported images have the same data forks and 360 resource payloads.
// Resource attributes, map order and volume-specific headers are deliberately omitted.
const DIGEST: &str = "665ea25abdd7904811c70fb5f1ddd6ca5ff0681528b681c07a4bfa7c054d8fd6";
const SIZE: usize = 1_648_692;
pub const FILE_NAME: &str = "Macintosh.pop1";

pub fn data_dir() -> Result<PathBuf, String> {
    dirs::data_local_dir()
        .map(|p| p.join("PoP1Mac"))
        .ok_or_else(|| "No local data directory".into())
}

fn encode(files: &[hfs::File]) -> Result<Vec<u8>, String> {
    let parent = files
        .iter()
        .find(|f| f.name == NAMES[0])
        .ok_or("This Macintosh disk does not contain Prince of Persia. Choose the image that holds the game itself: the Prince of Persia application with its Persia(COLOR), Persia(LC) and Persia(BW) files.")?
        .parent;
    let mut out = MAGIC.to_vec();
    for name in NAMES {
        let mut matches = files
            .iter()
            .filter(|f| f.parent == parent && f.name == name);
        let file = matches.next().ok_or_else(|| format!("Missing {name}"))?;
        if matches.next().is_some() || file.data.len() + file.resource.len() > SIZE {
            return Err(format!("Unexpected file layout for {name}"));
        }
        let resources = resource::parse(&file.resource)?;
        out.extend((file.data.len() as u32).to_be_bytes());
        out.extend((resources.len() as u32).to_be_bytes());
        out.extend(&file.data);
        for ((kind, id), bytes) in resources {
            out.extend(kind);
            out.extend(id.to_be_bytes());
            out.extend((bytes.len() as u32).to_be_bytes());
            out.extend(bytes);
        }
    }
    Ok(out)
}

fn verify(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() != SIZE || format!("{:x}", Sha256::digest(bytes)) != DIGEST {
        return Err("The data does not match the supported Macintosh 1.0 game".into());
    }
    Ok(())
}

fn read(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(limit as u64 + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if bytes.len() > limit {
        return Err(format!("{} is too large", path.display()));
    }
    Ok(bytes)
}

fn replace(dir: &Path, name: &str, bytes: &[u8]) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    let mut pending = tempfile::NamedTempFile::new_in(dir)?;
    pending.write_all(bytes)?;
    pending.as_file().sync_all()?;
    pending.persist(dir.join(name))?;
    Ok(())
}

/// The largest image read whole. The CD Collection is about 29 MB; a hard
/// disk image of an emulated Mac with the game installed can be larger.
const IMAGE_LIMIT: usize = 1024 * 1024 * 1024;

pub fn import(image: &Path, dir: &Path) -> Result<(), String> {
    let bytes = read_image(image)?;
    let tail = &bytes[bytes.len().saturating_sub(512)..];
    let files = hfs::files(&bytes).map_err(|e| hfs::explain(&bytes, tail, &e))?;
    let game = encode(&files)?;
    verify(&game).map_err(|_| {
        "This copy of Prince of Persia is not the supported Macintosh 1.0 version. It may be another edition, a demo or a changed copy.".to_string()
    })?;
    replace(dir, FILE_NAME, &game).map_err(|e| format!("{}: {e}", dir.display()))?;
    // The CD Collection also holds the second game, whose lettering the
    // menus use. They have a face of their own, so the game never needs it.
    if let Some(strike) = menu_font(&files) {
        let _ = replace(dir, lettering::FILE_NAME, strike);
    }
    Ok(())
}

/// The second game's menu font, if it is on the disk too.
fn menu_font(files: &[hfs::File]) -> Option<&[u8]> {
    files.iter().find_map(|file| {
        let strike = *resource::parse(&file.resource)
            .ok()?
            .get(&lettering::POP2)?;
        lettering::pop2_face(strike).is_ok().then_some(strike)
    })
}

/// The whole image, or what is wrong with one too large to hold the game.
fn read_image(path: &Path) -> Result<Vec<u8>, String> {
    let fail = |e: std::io::Error| format!("{}: {e}", path.display());
    let mut file = fs::File::open(path).map_err(fail)?;
    let size = file.metadata().map_err(fail)?.len();
    if size <= IMAGE_LIMIT as u64 {
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).map_err(fail)?;
        return Ok(bytes);
    }
    use std::io::{Seek, SeekFrom};
    let mut head = vec![0; 1024 * 1024 + 4096];
    file.read_exact(&mut head).map_err(fail)?;
    let mut tail = vec![0; 512];
    file.seek(SeekFrom::End(-512)).map_err(fail)?;
    file.read_exact(&mut tail).map_err(fail)?;
    if hfs::has_volume(&head) {
        return Err(format!(
            "{} is larger than 1 GB, too large to import. Copy the Prince of Persia folder onto a smaller disk image, then choose that.",
            path.display()
        ));
    }
    Err(hfs::explain(&head, &tail, "the image is too large"))
}

pub fn load(dir: &Path) -> Result<Vec<u8>, String> {
    let bytes = read(&dir.join(FILE_NAME), SIZE)?;
    verify(&bytes)?;
    Ok(bytes)
}

pub struct Forks<'a> {
    pub data: &'a [u8],
    pub resources: Resources<'a>,
}

impl<'a> Forks<'a> {
    pub fn get(&self, kind: &[u8; 4], id: i16) -> Result<&'a [u8], String> {
        self.resources
            .get(&(*kind, id))
            .copied()
            .ok_or_else(|| format!("Missing {} {id}", String::from_utf8_lossy(kind)))
    }

    fn unpack(bytes: &mut &'a [u8]) -> Result<Self, String> {
        fn take<const N: usize>(bytes: &mut &[u8]) -> Result<[u8; N], String> {
            let mut value = [0; N];
            bytes
                .read_exact(&mut value)
                .map_err(|_| "Truncated import")?;
            Ok(value)
        }
        fn number(b: &mut &[u8]) -> Result<usize, String> {
            Ok(u32::from_be_bytes(take(b)?) as usize)
        }
        let len = number(bytes)?;
        let count = number(bytes)?;
        let data = bytes.split_off(..len).ok_or("Short data fork")?;
        let mut resources = Resources::new();
        for _ in 0..count {
            let kind = take(bytes)?;
            let id = i16::from_be_bytes(take(bytes)?);
            let len = number(bytes)?;
            let payload = bytes.split_off(..len).ok_or("Short resource data")?;
            resources.insert((kind, id), payload);
        }
        Ok(Self { data, resources })
    }
}

pub struct Assets<'a> {
    pub app: Forks<'a>,
    pub color: Forks<'a>,
    pub lc: Forks<'a>,
    pub monochrome: Forks<'a>,
}

impl<'a> Assets<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<Self, String> {
        let mut b = bytes.strip_prefix(MAGIC).ok_or("Unknown import version")?;
        let assets = Self {
            app: Forks::unpack(&mut b)?,
            color: Forks::unpack(&mut b)?,
            lc: Forks::unpack(&mut b)?,
            monochrome: Forks::unpack(&mut b)?,
        };
        if !b.is_empty() {
            return Err("Unexpected trailing data".into());
        }
        Ok(assets)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_an_existing_import_on_failure() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("Jogos de ação").join("PoP1Mac");
        replace(&dir, FILE_NAME, b"first").unwrap();
        replace(&dir, FILE_NAME, b"second").unwrap();
        let invalid = root.path().join("Wrong.ISO");
        fs::write(&invalid, [0; 2048]).unwrap();
        assert!(import(&invalid, &dir).is_err());
        assert_eq!(fs::read(dir.join(FILE_NAME)).unwrap(), b"second");
        assert!(load(&dir).is_err());
        assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
    }

    /// A resource fork with one font in it.
    fn font_fork(strike: &[u8]) -> Vec<u8> {
        let size = strike.len() as u32;
        let mut fork = Vec::new();
        for n in [16, 20 + size, 4 + size, 50, size] {
            fork.extend(n.to_be_bytes());
        }
        fork.extend(strike);
        fork.extend([0; 24]);
        fork.extend([0, 28, 0, 50, 0, 0]);
        fork.extend(lettering::POP2.0);
        fork.extend([0, 0, 0, 10]);
        fork.extend(lettering::POP2.1.to_be_bytes());
        fork.extend([255, 255, 0, 0, 0, 0, 0, 0, 0, 0]);
        fork
    }

    #[test]
    fn finds_the_second_games_menu_font_wherever_it_is() {
        let file = |resource| hfs::File {
            parent: 8,
            name: "Prince".into(),
            data: Vec::new(),
            resource,
        };
        let strike = lettering::tests::strike(16);
        let plain = || file(crate::resource::tests::fixture());
        let other = || file(font_fork(&lettering::tests::strike(12)));
        let files = [file(b"broken".to_vec()), plain(), other()];
        assert!(menu_font(&files).is_none());
        let files = [plain(), other(), file(font_fork(&strike))];
        assert_eq!(menu_font(&files), Some(&strike[..]));
    }

    #[test]
    fn groups_forks_only_from_the_same_folder() {
        let mut files = NAMES.map(|name| hfs::File {
            parent: 8,
            name: name.into(),
            data: name.as_bytes().into(),
            resource: crate::resource::tests::fixture(),
        });
        let bytes = encode(&files).unwrap();
        let a = Assets::parse(&bytes).unwrap();
        assert_eq!(a.color.data, b"Persia(COLOR)");
        assert_eq!(a.app.get(b"snd ", -2).unwrap(), [1, 2, 3]);
        assert!(verify(&bytes).is_err());
        for len in 0..bytes.len() {
            assert!(Assets::parse(&bytes[..len]).is_err());
        }
        files[2].parent = 9;
        assert!(encode(&files).is_err());
        files[2].parent = 8;
        files[2].name = "persia(lc)".into();
        assert!(encode(&files).is_err());
    }
}
