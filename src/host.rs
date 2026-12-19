//! What the window needs from the system: size, aspect, icon, pointer, and a
//! log for errors that have no console to go to.
use crate::{
    overlay::{Overlay, compose},
    tube::{self, Monitor},
};
use pop1mac::{
    preferences::Filter,
    screen::{HEIGHT, WIDTH},
};
use sdl3::video::Window;
use std::{
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub const LOG_NAME: &str = "Errors.log";

/// The window opens at twice the picture's size, as the PoP2 port's does, or
/// at its own size where twice does not fit the desktop beside the title bar
/// and the taskbar.
pub fn initial_scale(usable: (u32, u32)) -> u32 {
    let fit = |space: u32, picture: usize| space * 9 / 10 / picture as u32;
    fit(usable.0, WIDTH).min(fit(usable.1, HEIGHT)).clamp(1, 2)
}

/// Resizing keeps the 16:10 picture, so the window never shows bars.
pub fn keep_aspect(window: &Window) {
    let ratio = WIDTH as f32 / HEIGHT as f32;
    // SAFETY: the window is alive for the duration of the call.
    unsafe {
        sdl3::sys::video::SDL_SetWindowAspectRatio(window.raw(), ratio, ratio);
    }
}

/// Windows takes the icon from the executable's resources. Elsewhere the
/// window is given the same picture.
#[cfg(not(windows))]
pub fn set_icon(window: &Window) {
    use sdl3::sys::{iostream::SDL_IOFromConstMem, surface, video::SDL_SetWindowIcon};
    static ICON: &[u8] = include_bytes!("../icons/pop1.png");
    // SAFETY: SDL reads the static bytes, closes the stream itself and
    // copies the surface into the window before it is destroyed.
    unsafe {
        let stream = SDL_IOFromConstMem(ICON.as_ptr().cast(), ICON.len());
        let icon = surface::SDL_LoadPNG_IO(stream, true);
        if !icon.is_null() {
            SDL_SetWindowIcon(window.raw(), icon);
            surface::SDL_DestroySurface(icon);
        }
    }
}

#[cfg(windows)]
pub fn set_icon(_: &Window) {}

/// Keep a record of errors beside the import. The game has no console on
/// Windows, and a message box may not have been possible.
pub fn log(dir: &Path, message: &str) {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let _ = std::fs::create_dir_all(dir);
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(LOG_NAME))
    {
        let _ = writeln!(file, "[{stamp}] {message}");
    }
    eprintln!("{message}");
}

/// Screenshots go to the player's Pictures folder, or beside the import.
pub fn screenshot_dir(dir: &Path) -> PathBuf {
    dirs::picture_dir().map_or_else(|| dir.join("Screenshots"), |p| p.join("Prince of Persia"))
}

/// A screenshot's name as the PoP2 port gives its own: "PoP1_" and when
/// it was taken (`stamp`), with "_1", "_2" after it when that second already
/// has one.
pub fn screenshot_name<'a>(stamp: &str, existing: impl IntoIterator<Item = &'a str>) -> String {
    let taken: std::collections::HashSet<&str> = existing.into_iter().collect();
    (0..)
        .map(|i| match i {
            0 => format!("PoP1_{stamp}.png"),
            i => format!("PoP1_{stamp}_{i}.png"),
        })
        .find(|name| !taken.contains(name.as_str()))
        .unwrap_or_default()
}

/// A moment as a screenshot's name gives it, "2026-12-18_18.15.37", in the
/// computer's own time zone.
pub fn stamp(time: std::time::SystemTime) -> String {
    let nanos = time
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as i64);
    let mut dt = sdl3::sys::time::SDL_DateTime::default();
    // SAFETY: SDL_TimeToDateTime only writes the structure it is given.
    if !unsafe { sdl3::sys::time::SDL_TimeToDateTime(nanos, &mut dt, true) } {
        return "screenshot".into();
    }
    format!(
        "{:04}-{:02}-{:02}_{:02}.{:02}.{:02}",
        dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second
    )
}

/// The 640 x 400 picture `scale` times larger, each pixel a square.
pub fn enlarged(rgb: &[u8], width: usize, scale: usize) -> Vec<u8> {
    let scale = scale.max(1);
    let mut out = Vec::with_capacity(rgb.len() * scale * scale);
    for line in rgb.chunks_exact(width * 3) {
        let mut wide = Vec::with_capacity(line.len() * scale);
        for pixel in line.as_chunks::<3>().0 {
            for _ in 0..scale {
                wide.extend_from_slice(pixel);
            }
        }
        for _ in 0..scale {
            out.extend_from_slice(&wide);
        }
    }
    out
}

/// Save a picture as tall as the game's and `width` wide (640, or a wide
/// page's) as a PNG, `scale` times larger with what the window shows over
/// it, and return its file name. A tube is worked out for that size, so a
/// larger one shows more of it.
pub fn save_screenshot(
    folder: &Path,
    rgb: &[u8],
    width: usize,
    overlays: &[Overlay],
    scale: usize,
    filter: Filter,
) -> Result<String, String> {
    use sdl3::sys::{pixels::SDL_PIXELFORMAT_RGB24, surface};
    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let names: Vec<String> = std::fs::read_dir(folder)
        .map_err(|e| format!("{}: {e}", folder.display()))?
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .collect();
    let name = screenshot_name(
        &stamp(std::time::SystemTime::now()),
        names.iter().map(String::as_str),
    );
    let path = folder.join(&name);
    let c_path =
        std::ffi::CString::new(path.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
    let scale = scale.clamp(1, 4);
    let mut picture = if let Some(tube) = tube::of(filter) {
        let mut monitor = Monitor::default();
        let page = compose(rgb, width, overlays, 1);
        monitor.show(&page, tube, (width * scale, HEIGHT * scale));
        let pixels = monitor.pixels.as_chunks::<4>().0;
        pixels.iter().flat_map(|&[r, g, b, _]| [r, g, b]).collect()
    } else {
        compose(rgb, width, overlays, scale)
    };
    let (width, height) = ((width * scale) as i32, (HEIGHT * scale) as i32);
    // SAFETY: the surface borrows `picture`, which outlives it, and is
    // destroyed before returning.
    let saved = unsafe {
        let surface = surface::SDL_CreateSurfaceFrom(
            width,
            height,
            SDL_PIXELFORMAT_RGB24,
            picture.as_mut_ptr().cast(),
            width * 3,
        );
        if surface.is_null() {
            false
        } else {
            let saved = surface::SDL_SavePNG(surface, c_path.as_ptr());
            surface::SDL_DestroySurface(surface);
            saved
        }
    };
    if saved {
        Ok(name)
    } else {
        Err(format!("{}: {}", path.display(), sdl3::get_error()))
    }
}

/// A PNG file as RGB, with its width and height. Pictures taller than a
/// 4x screenshot, or three times as wide, are left out.
pub fn load_png(path: &Path) -> Option<(usize, usize, Vec<u8>)> {
    use sdl3::sys::{pixels::SDL_PIXELFORMAT_RGB24, surface};
    let c_path = std::ffi::CString::new(path.to_string_lossy().as_bytes()).ok()?;
    // SAFETY: each surface is checked before use and destroyed once read.
    unsafe {
        let loaded = surface::SDL_LoadPNG(c_path.as_ptr());
        if loaded.is_null() {
            return None;
        }
        let rgb = surface::SDL_ConvertSurface(loaded, SDL_PIXELFORMAT_RGB24);
        surface::SDL_DestroySurface(loaded);
        if rgb.is_null() {
            return None;
        }
        let (width, height, pitch) = ((*rgb).w, (*rgb).h, (*rgb).pitch);
        // A wide page's screenshot is as wide as the window was.
        let fits = (1..=WIDTH as i32 * 4 * 3).contains(&width)
            && (1..=HEIGHT as i32 * 4).contains(&height);
        let mut out = None;
        if fits && !(*rgb).pixels.is_null() {
            let (width, height, pitch) = (width as usize, height as usize, pitch as usize);
            let bytes = std::slice::from_raw_parts((*rgb).pixels.cast::<u8>(), pitch * height);
            let mut pixels = Vec::with_capacity(width * height * 3);
            for row in bytes.chunks_exact(pitch) {
                pixels.extend_from_slice(&row[..width * 3]);
            }
            out = Some((width, height, pixels));
        }
        surface::SDL_DestroySurface(rgb);
        out
    }
}

/// A file URL the system can open, with anything unusual percent-encoded.
pub fn file_url(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let mut url = String::from(if text.starts_with('/') {
        "file://"
    } else {
        "file:///"
    });
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.~:".contains(&byte) {
            url.push(byte as char);
        } else {
            url += &format!("%{byte:02X}");
        }
    }
    url
}

/// A short message over the picture, such as a saved screenshot. It is
/// never part of a clean screenshot.
pub struct Notice {
    pub text: String,
    /// A capture's toast at the foot of the room, as the PoP2 port shows
    /// it, rather than a panel at the top.
    pub toast: bool,
    until: Instant,
}

impl Notice {
    pub fn new(text: String) -> Self {
        Self {
            text,
            toast: false,
            until: Instant::now() + Duration::from_millis(2500),
        }
    }

    /// A capture's toast, shown for four seconds as in the PoP2 port.
    pub fn toast(text: String) -> Self {
        Self {
            text,
            toast: true,
            until: Instant::now() + Duration::from_secs(4),
        }
    }

    pub fn expired(&self, now: Instant) -> bool {
        now >= self.until
    }
}

/// The pointer stays out of the picture while nothing needs it, and comes
/// back as soon as the mouse moves.
pub struct Pointer {
    moved: Instant,
    shown: bool,
}

impl Pointer {
    const REST: Duration = Duration::from_secs(2);

    pub fn new() -> Self {
        Self {
            moved: Instant::now(),
            shown: true,
        }
    }

    pub fn moved(&mut self) {
        self.moved = Instant::now();
    }

    /// Playing with a controller puts the pointer away at once.
    pub fn hide(&mut self) {
        self.moved = Instant::now() - Self::REST;
    }

    /// Return the new state when it changes.
    pub fn update(&mut self, needed: bool, now: Instant) -> Option<bool> {
        let shown = needed || now.duration_since(self.moved) < Self::REST;
        (shown != self.shown).then(|| {
            self.shown = shown;
            shown
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_opens_at_twice_the_picture_where_it_fits() {
        assert_eq!(initial_scale((1920, 1040)), 2);
        assert_eq!(initial_scale((3440, 1392)), 2);
        assert_eq!(initial_scale((3840, 2080)), 2);
        assert_eq!(initial_scale((1366, 728)), 1);
        assert_eq!(initial_scale((640, 400)), 1);
    }

    #[test]
    fn screenshots_are_named_by_when_they_were_taken_as_in_the_pop2_port() {
        let at = "2026-12-18_18.15.37";
        assert_eq!(screenshot_name(at, []), "PoP1_2026-12-18_18.15.37.png");
        assert_eq!(
            screenshot_name(
                at,
                [
                    "PoP1_2026-12-18_18.15.37.png",
                    "PoP1_2026-12-18_18.15.37_1.png",
                    "notes.txt",
                ]
            ),
            "PoP1_2026-12-18_18.15.37_2.png"
        );
        let stamp = stamp(std::time::SystemTime::now());
        assert_eq!(stamp.len(), at.len());
        assert_eq!(
            (&stamp[4..5], &stamp[10..11], &stamp[13..14]),
            ("-", "_", ".")
        );
    }

    #[test]
    fn folder_urls_escape_spaces_and_accents() {
        assert_eq!(
            file_url(Path::new("/home/ana/Imagens/Prince of Persia")),
            "file:///home/ana/Imagens/Prince%20of%20Persia"
        );
        assert_eq!(
            file_url(Path::new(r"C:\Users\Zé\Pictures")),
            "file:///C:/Users/Z%C3%A9/Pictures"
        );
    }

    #[test]
    fn the_pointer_hides_after_a_rest_unless_it_is_needed() {
        let mut pointer = Pointer::new();
        let start = pointer.moved;
        assert_eq!(pointer.update(false, start), None);
        assert_eq!(
            pointer.update(false, start + Duration::from_secs(3)),
            Some(false)
        );
        assert_eq!(
            pointer.update(true, start + Duration::from_secs(3)),
            Some(true)
        );
        assert_eq!(
            pointer.update(false, start + Duration::from_secs(3)),
            Some(false)
        );
        pointer.moved();
        assert_eq!(pointer.update(false, Instant::now()), Some(true));
    }
}
