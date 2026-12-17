//! The disk image dialog, error messages and the game's own commands.
//! Only commit a new session or save path on success.
use crate::menu::Command;
use pop1mac::{data::GameData, save::SaveGame, session::Session};
use sdl3::{
    EventPump,
    dialog::{
        DialogCallback, DialogError, DialogFileFilter, show_open_file_dialog,
        show_open_folder_dialog,
    },
    event::Event,
    messagebox::{MessageBoxFlag, show_simple_message_box},
    video::Window,
};
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
    time::Duration,
};

pub const TITLE: &str = "Prince of Persia";

pub fn report(window: &Window, message: &str) {
    if show_simple_message_box(MessageBoxFlag::ERROR, TITLE, message, window).is_err() {
        eprintln!("{message}");
    }
}

/// Ask for the Macintosh disk image the game imports its files from.
pub fn choose(window: &Window, pump: &mut EventPump) -> Result<Option<PathBuf>, String> {
    let (tx, rx) = mpsc::channel();
    let callback: DialogCallback = Box::new(move |files, _| {
        let _ = tx.send(match files {
            Ok(paths) => Ok(paths.into_iter().next()),
            Err(DialogError::Canceled) => Ok(None),
            Err(error) => Err(error.to_string()),
        });
    });
    show_open_file_dialog(
        &[
            DialogFileFilter {
                name: "Prince of Persia 1.0 for Macintosh",
                pattern: "hfs;hfv;dsk;img;image;iso;dmg;toast;cdr;dc42;bin;HFS;HFV;DSK;IMG;IMAGE;ISO;DMG;TOAST;CDR;DC42;BIN",
            },
            DialogFileFilter {
                name: "All files",
                pattern: "*",
            },
        ],
        None::<PathBuf>,
        false,
        window,
        callback,
    )
    .map_err(|error| error.to_string())?;
    wait(pump, &rx)
}

/// Ask for a folder, starting in `start`.
pub fn choose_folder(
    window: &Window,
    pump: &mut EventPump,
    start: &Path,
) -> Result<Option<PathBuf>, String> {
    let (tx, rx) = mpsc::channel();
    let callback: DialogCallback = Box::new(move |files, _| {
        let _ = tx.send(match files {
            Ok(paths) => Ok(paths.into_iter().next()),
            Err(DialogError::Canceled) => Ok(None),
            Err(error) => Err(error.to_string()),
        });
    });
    show_open_folder_dialog(Some(start), false, window, callback);
    wait(pump, &rx)
}

/// The dialog's answer, or nothing if the window is closed meanwhile.
fn wait(
    pump: &mut EventPump,
    rx: &mpsc::Receiver<Result<Option<PathBuf>, String>>,
) -> Result<Option<PathBuf>, String> {
    loop {
        if let Some(Event::Quit { .. }) = pump.wait_event_timeout(Duration::from_millis(20)) {
            return Ok(None);
        }
        match rx.try_recv() {
            Ok(paths) => return paths,
            Err(mpsc::TryRecvError::Empty) => (),
            Err(e) => return Err(e.to_string()),
        }
    }
}

pub struct Files<'a> {
    pub dir: &'a Path,
    /// The save the game in progress came from or went to last.
    pub current: Option<PathBuf>,
}

pub enum Outcome {
    Continue,
    ResetAudio,
    Quit,
}

impl Files<'_> {
    /// Write the game in progress to `path`, in the saves folder.
    pub fn save(&mut self, session: &mut Session, path: &Path) -> Result<(), String> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        }
        session.game.snapshot().write(path)?;
        self.current = Some(path.to_path_buf());
        session.saved = true;
        session.hud.saved();
        session.resume();
        Ok(())
    }

    pub fn load(
        &mut self,
        data: &GameData,
        session: &mut Session,
        path: &Path,
    ) -> Result<(), String> {
        let save = SaveGame::read(path)?;
        session.open(data, save)?;
        self.current = Some(path.to_path_buf());
        Ok(())
    }

    pub fn delete(&mut self, path: &Path) -> Result<(), String> {
        std::fs::remove_file(path).map_err(|e| format!("{}: {e}", path.display()))?;
        if self.current.as_deref() == Some(path) {
            self.current = None;
        }
        Ok(())
    }

    /// The game's own commands. The window handles the port's.
    pub fn command(
        &mut self,
        action: &Command,
        data: &GameData,
        session: &mut Session,
    ) -> Result<Outcome, String> {
        use Command::*;
        if !action.enabled(session) {
            return Ok(Outcome::Continue);
        }
        match *action {
            New => {
                session.new_game(data)?;
                self.current = None;
                return Ok(Outcome::ResetAudio);
            }
            Quit => return Ok(Outcome::Quit),
            Pause => {
                if session.toggle_pause() {
                    return Ok(Outcome::ResetAudio);
                }
            }
            Sounds | Music => {
                let options = pop1mac::save::Options {
                    sounds: session.sounds ^ (*action == Sounds),
                    music: session.music ^ (*action == Music),
                };
                options.write(&self.dir.join("OPTS"))?;
                session.audio(options.sounds, options.music);
                return Ok(Outcome::ResetAudio);
            }
            SetSpeed(speed) => {
                if speed != session.speed() {
                    pop1mac::save::write_speed(&self.dir.join("SPEED"), speed)?;
                    session.set_speed(speed);
                }
            }
            Time => {
                session.hud.show_time(&session.game);
                session.resume();
            }
            Restart => {
                session.retry(data)?;
                return Ok(Outcome::ResetAudio);
            }
            _ => (),
        }
        Ok(Outcome::Continue)
    }
}
