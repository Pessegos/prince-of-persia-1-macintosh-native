//! What the window needs from the system: size, aspect, icon, pointer, and a
//! log for errors that have no console to go to.
use pop1mac::screen::{HEIGHT, WIDTH};
use sdl3::video::Window;
use std::{
    io::Write,
    path::Path,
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
