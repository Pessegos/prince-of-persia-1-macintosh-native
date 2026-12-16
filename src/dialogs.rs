//! File dialogs and menu actions. Only commit a new session or save path on success.
use crate::menu::Command;
use pop1mac::{data::GameData, save::SaveGame, session::Session};
use sdl3::{
    EventPump,
    dialog::{
        DialogCallback, DialogError, DialogFileFilter, show_open_file_dialog, show_save_file_dialog,
    },
    event::Event,
    messagebox::{
        ButtonData, ClickedButton, MessageBoxButtonFlag as Flag, MessageBoxFlag, show_message_box,
        show_simple_message_box,
    },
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

pub enum Pick<'a> {
    Image,
    Open(&'a Path),
    Save(&'a Path),
}

pub fn choose(
    window: &Window,
    pump: &mut EventPump,
    pick: Pick<'_>,
) -> Result<Option<PathBuf>, String> {
    let (tx, rx) = mpsc::channel();
    let callback: DialogCallback = Box::new(move |files, _| {
        let _ = tx.send(match files {
            Ok(paths) => Ok(paths.into_iter().next()),
            Err(DialogError::Canceled) => Ok(None),
            Err(error) => Err(error.to_string()),
        });
    });
    let all = DialogFileFilter {
        name: "All files",
        pattern: "*",
    };
    match pick {
        Pick::Image => show_open_file_dialog(
            &[
                DialogFileFilter {
                    name: "Prince of Persia 1.0 for Macintosh",
                    pattern: "hfs;iso;HFS;ISO",
                },
                all,
            ],
            None::<PathBuf>,
            false,
            window,
            callback,
        ),
        Pick::Open(dir) => show_open_file_dialog(&[all], Some(dir), false, window, callback),
        Pick::Save(path) => show_save_file_dialog(&[all], Some(path), window, callback),
    }
    .map_err(|error| error.to_string())?;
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
    pub current: Option<PathBuf>,
}

pub enum Outcome {
    Continue,
    ResetAudio,
    Quit,
}

impl Files<'_> {
    fn save(
        &mut self,
        session: &mut Session,
        window: &Window,
        pump: &mut EventPump,
        ask: bool,
    ) -> Result<bool, String> {
        let path = match &self.current {
            Some(path) if !ask => path.clone(),
            hint => {
                let default = self.dir.join("Future Prince");
                let Some(path) =
                    choose(window, pump, Pick::Save(hint.as_ref().unwrap_or(&default)))?
                else {
                    return Ok(false);
                };
                path
            }
        };
        session.game.snapshot().write(&path)?;
        self.current = Some(path);
        session.saved = true;
        session.hud.saved();
        session.resume();
        Ok(true)
    }

    fn confirm(
        &mut self,
        session: &mut Session,
        window: &Window,
        pump: &mut EventPump,
    ) -> Result<bool, String> {
        if !session.needs_save() {
            return Ok(true);
        }
        let buttons = [
            ButtonData {
                flags: Flag::RETURNKEY_DEFAULT,
                button_id: 1,
                text: "Save",
            },
            ButtonData {
                flags: Flag::NOTHING,
                button_id: 2,
                text: "Don't Save",
            },
            ButtonData {
                flags: Flag::ESCAPEKEY_DEFAULT,
                button_id: 3,
                text: "Cancel",
            },
        ];
        match show_message_box(
            MessageBoxFlag::INFORMATION,
            &buttons,
            TITLE,
            "Save your game before continuing?",
            window,
            None,
        )
        .map_err(|e| e.to_string())?
        {
            ClickedButton::CustomButton(button) if button.button_id == 1 => {
                self.save(session, window, pump, false)
            }
            ClickedButton::CustomButton(button) if button.button_id == 2 => Ok(true),
            _ => Ok(false),
        }
    }

    /// The caller exits only on a confirmed Quit.
    pub fn command(
        &mut self,
        action: Command,
        data: &GameData,
        session: &mut Session,
        window: &Window,
        pump: &mut EventPump,
    ) -> Result<Outcome, String> {
        use Command::*;
        if !action.enabled(session) {
            return Ok(Outcome::Continue);
        }
        if matches!(action, New | End | Open | Quit) && !self.confirm(session, window, pump)? {
            return Ok(Outcome::Continue);
        }
        match action {
            About => show_simple_message_box(MessageBoxFlag::INFORMATION, TITLE, concat!(
                "Prince of Persia Macintosh Native ", env!("CARGO_PKG_VERSION"),
                "\n\nA native Rust implementation of the Macintosh game by Jordan Mechner.\n\nUse the arrow keys to move and Shift to step carefully, grab, pick up items or strike."
            ), window).map_err(|e| e.to_string())?,
            New => {
                session.new_game(data)?;
                self.current = None;
                return Ok(Outcome::ResetAudio);
            }
            End => {
                session.title();
                self.current = None;
                return Ok(Outcome::ResetAudio);
            }
            Open => {
                if let Some(path) = choose(window, pump, Pick::Open(self.dir))? {
                    let save = SaveGame::read(&path)?;
                    session.open(data, save)?;
                    self.current = Some(path);
                    return Ok(Outcome::ResetAudio);
                }
            }
            Save | SaveAs => {
                self.save(session, window, pump, action == SaveAs)?;
            }
            Quit => return Ok(Outcome::Quit),
            Pause => {
                if session.toggle_pause() {
                    return Ok(Outcome::ResetAudio);
                }
            }
            Sounds | Music => {
                let options = pop1mac::save::Options {
                    sounds: session.sounds ^ (action == Sounds),
                    music: session.music ^ (action == Music),
                };
                options.write(&self.dir.join("OPTS"))?;
                session.audio(options.sounds, options.music);
                return Ok(Outcome::ResetAudio);
            }
            Speed => {
                let speed = session.speed().toggled();
                pop1mac::save::write_speed(&self.dir.join("SPEED"), speed)?;
                session.set_speed(speed);
            }
            Level | Time => {
                if action == Level {
                    session.hud.show_level(&session.game);
                } else {
                    session.hud.show_time(&session.game);
                }
                session.resume();
            }
            Restart => {
                session.retry(data)?;
                return Ok(Outcome::ResetAudio);
            }
            // The window handles the port's own choices.
            FullScreen | Challenge | Mute | Volume(_) | SetVolume(..) | Screenshot
            | Screenshots | Controller | LevelColours | HeldJumps | EarlyJump | QuietSheathe
            | FreeSword | LetterKeys => (),
        }
        Ok(Outcome::Continue)
    }
}
