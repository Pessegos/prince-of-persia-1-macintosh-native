//! Mac menu commands, drawn above the game when the pointer reaches the top.
//! The Options menu holds the port's own choices.
use pop1mac::{
    font::Font,
    scenery::Fill,
    screen::{FULL, Screen},
    session::{Mode, Session},
};

/// The port's state that the menu shows beside the game's.
#[derive(Default)]
pub struct Host {
    pub fullscreen: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Command {
    About,
    New,
    End,
    Open,
    Save,
    SaveAs,
    Quit,
    Pause,
    Sounds,
    Music,
    Speed,
    Level,
    Time,
    Restart,
    FullScreen,
    Challenge,
}

use Command::*;

impl Command {
    pub fn enabled(self, session: &Session) -> bool {
        if session.in_trial() {
            return matches!(self, Quit | About | FullScreen);
        }
        match self {
            End => session.active(),
            Save | SaveAs | Restart | Level | Time => session.mode == Mode::Playing,
            Pause => session.mode != Mode::EnterName,
            _ => true,
        }
    }

    fn label(self) -> &'static str {
        match self {
            About => "About Prince of Persia...",
            New => "New Game",
            End => "End Game",
            Open => "Open Game...",
            Save => "Save Game",
            SaveAs => "Save Game As...",
            Quit => "Quit",
            Pause => "Pause",
            Sounds => "Sounds",
            Music => "Music",
            Speed => "DOS Speed",
            Level => "Current Level",
            Time => "Time Remaining",
            Restart => "Restart Level",
            FullScreen => "Full Screen",
            Challenge => "Manual Challenge",
        }
    }

    /// The Mac's own command keys, and the port's.
    fn shortcut(self) -> Option<&'static str> {
        let mac = cfg!(target_os = "macos");
        Some(match self {
            New if mac => "Cmd+N",
            New => "Ctrl+N",
            Open if mac => "Cmd+O",
            Open => "Ctrl+O",
            Save if mac => "Cmd+S",
            Save => "Ctrl+S",
            Quit if mac => "Cmd+Q",
            Quit => "Ctrl+Q",
            FullScreen => "Alt+Enter",
            _ => return None,
        })
    }

    fn checked(self, session: &Session, host: &Host) -> bool {
        match self {
            FullScreen => host.fullscreen,
            Challenge => session.challenge,
            Pause => session.paused,
            Sounds => session.sounds,
            Music => session.music,
            Speed => session.speed() == pop1mac::timing::Speed::Dos,
            _ => false,
        }
    }
}

type MenuItems = &'static [Option<Command>];
const GROUPS: [(&str, MenuItems); 4] = [
    ("Prince", &[Some(About)]),
    (
        "File",
        &[
            Some(New),
            Some(End),
            None,
            Some(Open),
            Some(Save),
            Some(SaveAs),
            None,
            Some(Quit),
        ],
    ),
    (
        "Game",
        &[
            Some(Pause),
            Some(Sounds),
            Some(Music),
            Some(Speed),
            None,
            Some(Level),
            Some(Time),
            Some(Restart),
        ],
    ),
    ("Options", &[Some(FullScreen), None, Some(Challenge)]),
];
const ROW: i16 = 23;

#[derive(Default)]
pub struct Menu {
    pinned: bool,
    visible: bool,
    group: Option<usize>,
    item: Option<usize>,
}

impl Menu {
    pub fn active(&self) -> bool {
        self.group.is_some()
    }

    pub fn close(&mut self) {
        self.group = None;
        self.item = None;
        self.visible = false;
    }

    pub fn toggle(&mut self) {
        self.close();
        self.pinned = !self.pinned;
    }

    pub fn select(&mut self) {
        self.group = Some(1);
        self.item = Some(0);
    }

    pub fn current(&self) -> Option<Command> {
        GROUPS[self.group?].1[self.item?]
    }

    pub fn horizontal(&mut self, step: i16) {
        let group = (self.group.unwrap_or(0) as i16 + step).rem_euclid(GROUPS.len() as i16);
        self.group = Some(group as usize);
        self.item = Some(0);
    }

    pub fn vertical(&mut self, step: i16) {
        if let Some(group) = self.group {
            let items = GROUPS[group].1;
            let mut i = self
                .item
                .map_or(if step > 0 { -1 } else { 0 }, |i| i as i16);
            loop {
                i = (i + step).rem_euclid(items.len() as i16);
                if items[i as usize].is_some() {
                    self.item = Some(i as usize);
                    break;
                }
            }
        }
    }

    fn columns(font: &Font) -> [(i16, i16); 4] {
        let mut x = 6;
        GROUPS.map(|(title, _)| {
            let left = x;
            x += font.width(title) + 22;
            (left, x)
        })
    }

    fn width(font: &Font, items: MenuItems) -> i16 {
        items
            .iter()
            .flatten()
            .map(|cmd| {
                font.width(cmd.label()) + cmd.shortcut().map_or(0, |keys| font.width(keys) + 24)
            })
            .max()
            .unwrap_or(0)
            + 48
    }

    /// Convert a click or a drag into a command. An open menu holds the
    /// simulation until a choice is made or the pointer clicks outside.
    pub fn pointer(&mut self, font: &Font, x: i16, y: i16, click: bool) -> Option<Command> {
        self.visible = (0..640).contains(&x) && (0..ROW).contains(&y);
        self.item = None;
        let columns = Self::columns(font);
        if self.visible
            && (click || self.active())
            && let Some(group) = columns.iter().position(|&(l, r)| (l..r).contains(&x))
        {
            self.group = Some(group);
            return None;
        }
        let group = self.group?;
        let left = columns[group].0;
        let items = GROUPS[group].1;
        if y >= ROW && (left..left + Self::width(font, items)).contains(&x) {
            let i = ((y - ROW) / ROW) as usize;
            if i < items.len() {
                self.item = Some(i);
            }
        }
        if click {
            let command = self.current();
            self.close();
            return command;
        }
        None
    }

    pub fn render(&self, screen: &mut Screen, font: &Font, session: &Session, host: &Host) {
        if !self.pinned && !self.visible && !self.active() {
            return;
        }
        let rect = |s: &mut Screen, x, y, width, height, colour| {
            s.fill(
                Fill {
                    x,
                    y,
                    width,
                    height,
                    colour,
                },
                FULL,
            );
        };
        screen.palette[0] = [255; 3];
        screen.palette[1] = [0; 3];
        rect(screen, 0, 0, 640, ROW, 0);
        rect(screen, 0, ROW - 1, 640, 1, 1);
        let columns = Self::columns(font);
        for (i, (title, _)) in GROUPS.iter().enumerate() {
            let (left, right) = columns[i];
            let selected = self.group == Some(i);
            if selected {
                rect(screen, left, 0, right - left, ROW, 1);
            }
            font.draw(screen, left + 11, 18, title, u8::from(!selected));
        }
        if let Some(group) = self.group {
            let items = GROUPS[group].1;
            let x = columns[group].0;
            let w = Self::width(font, items);
            let h = ROW * items.len() as i16;
            rect(screen, x - 1, ROW, w + 4, h + 3, 1);
            rect(screen, x, ROW, w, h, 0);
            for (i, item) in items.iter().enumerate() {
                let y = ROW * (i as i16 + 1);
                let Some(cmd) = item else {
                    rect(screen, x, y + ROW / 2, w, 1, 1);
                    continue;
                };
                let selected = self.item == Some(i) && cmd.enabled(session);
                if selected {
                    rect(screen, x, y, w, ROW, 1);
                }
                let foreground = u8::from(!selected);
                if cmd.checked(session, host) {
                    rect(screen, x + 9, y + 9, 6, 6, foreground);
                }
                font.draw(screen, x + 26, y + 18, cmd.label(), foreground);
                if let Some(keys) = cmd.shortcut() {
                    let right = x + w - 12 - font.width(keys);
                    font.draw(screen, right, y + 18, keys, foreground);
                }
                if !cmd.enabled(session) {
                    for yy in y..y + ROW {
                        for xx in (x + (yy & 1)..x + w).step_by(2) {
                            screen.pixels[yy as usize * 640 + xx as usize] = 0;
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cursor_keys_wrap_and_skip_separators() {
        let mut menu = Menu::default();
        menu.select();
        assert_eq!(menu.current(), Some(New));
        menu.vertical(-1);
        assert_eq!(menu.current(), Some(Quit));
        menu.vertical(-1);
        assert_eq!(menu.current(), Some(SaveAs));
        menu.horizontal(1);
        assert_eq!(menu.current(), Some(Pause));
        menu.horizontal(1);
        assert_eq!(menu.current(), Some(FullScreen));
        menu.horizontal(1);
        assert_eq!(menu.current(), Some(About));
    }

    #[test]
    fn clicks_outside_the_open_menu_cancel_the_selection() {
        let mut menu = Menu::default();
        let font = Font::default();
        assert_eq!(menu.pointer(&font, 33, 5, true), None);
        assert!(menu.active());
        assert_eq!(menu.pointer(&font, 600, 220, true), None);
        assert!(!menu.active());
    }
}
