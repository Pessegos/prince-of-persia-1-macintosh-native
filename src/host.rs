//! What the window needs from the system: size, aspect, icon, pointer, and a
//! log for errors that have no console to go to.
use pop1mac::screen::{HEIGHT, WIDTH};
use sdl3::video::Window;
use std::{
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub const LOG_NAME: &str = "Errors.log";

/// The largest whole multiple of the picture that fits the desktop, leaving
/// room for the title bar and the taskbar.
pub fn initial_scale(usable: (u32, u32)) -> u32 {
    let fit = |space: u32, picture: usize| space * 9 / 10 / picture as u32;
    fit(usable.0, WIDTH).min(fit(usable.1, HEIGHT)).max(1)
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

/// One more than the highest number already used, so the newest picture
/// always sorts last.
pub fn next_screenshot<'a>(existing: impl IntoIterator<Item = &'a str>) -> String {
    let last = existing
        .into_iter()
        .filter_map(|name| {
            name.strip_prefix("Prince of Persia ")?
                .strip_suffix(".png")?
                .parse::<u32>()
                .ok()
        })
        .max()
        .unwrap_or(0);
    format!("Prince of Persia {}.png", last + 1)
}

/// Save the 640 x 400 picture as a PNG and return its file name.
pub fn save_screenshot(folder: &Path, rgb: &mut [u8]) -> Result<String, String> {
    use sdl3::sys::{pixels::SDL_PIXELFORMAT_RGB24, surface};
    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let names: Vec<String> = std::fs::read_dir(folder)
        .map_err(|e| format!("{}: {e}", folder.display()))?
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .collect();
    let name = next_screenshot(names.iter().map(String::as_str));
    let path = folder.join(&name);
    let c_path =
        std::ffi::CString::new(path.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
    // SAFETY: the surface borrows `rgb`, which outlives it, and is
    // destroyed before returning.
    let saved = unsafe {
        let picture = surface::SDL_CreateSurfaceFrom(
            WIDTH as i32,
            HEIGHT as i32,
            SDL_PIXELFORMAT_RGB24,
            rgb.as_mut_ptr().cast(),
            WIDTH as i32 * 3,
        );
        if picture.is_null() {
            false
        } else {
            let saved = surface::SDL_SavePNG(picture, c_path.as_ptr());
            surface::SDL_DestroySurface(picture);
            saved
        }
    };
    if saved {
        Ok(name)
    } else {
        Err(format!("{}: {}", path.display(), sdl3::get_error()))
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
    until: Instant,
}

impl Notice {
    pub fn new(text: String) -> Self {
        Self {
            text,
            until: Instant::now() + Duration::from_millis(2500),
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
    fn the_window_opens_at_the_largest_whole_scale_that_fits() {
        assert_eq!(initial_scale((1920, 1040)), 2);
        assert_eq!(initial_scale((2560, 1400)), 3);
        assert_eq!(initial_scale((3840, 2080)), 4);
        assert_eq!(initial_scale((1366, 728)), 1);
        assert_eq!(initial_scale((640, 400)), 1);
    }

    #[test]
    fn screenshots_are_numbered_after_the_newest() {
        assert_eq!(next_screenshot([]), "Prince of Persia 1.png");
        assert_eq!(
            next_screenshot([
                "Prince of Persia 2.png",
                "Prince of Persia 10.png",
                "Prince of Persia x.png",
                "notes.txt",
            ]),
            "Prince of Persia 11.png"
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
