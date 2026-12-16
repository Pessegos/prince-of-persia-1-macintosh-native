//! Mac menu commands, drawn above the game when the pointer reaches the top.
//! The Options and Controls menus hold the port's own choices.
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
    pub level_colours: bool,
    pub controller: bool,
    /// The Mac's letter keys (SDF, JKL and around them) also move the Prince.
    pub letter_keys: bool,
    pub muted: bool,
    /// Master, music and sound volumes in percent.
    pub volumes: [u8; 3],
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Slider {
    Master,
    Music,
    Sound,
}

impl Slider {
    pub fn index(self) -> usize {
        self as usize
    }
}

// Ten steps of ten percent, drawn where a shortcut would be.
const CELL: i16 = 8;
const BAR: i16 = 10 * CELL;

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
    Mute,
    /// A volume row in the menu.
    Volume(Slider),
    /// A new level for a volume row, chosen in the open menu.
    SetVolume(Slider, u8),
    Screenshot,
    Screenshots,
    Controller,
    LevelColours,
    HeldJumps,
    EarlyJump,
    QuietSheathe,
    FreeSword,
    LetterKeys,
}

use Command::*;

impl Command {
    pub fn enabled(self, session: &Session) -> bool {
        if session.in_trial() {
            return matches!(
                self,
                Quit | About
                    | FullScreen
                    | Mute
                    | Volume(_)
                    | SetVolume(..)
                    | Screenshot
                    | Screenshots
                    | Controller
                    | LevelColours
                    | HeldJumps
                    | EarlyJump
                    | QuietSheathe
                    | FreeSword
                    | LetterKeys
            );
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
            Mute => "Mute",
            Volume(Slider::Master) | SetVolume(Slider::Master, _) => "Master Volume",
            Volume(Slider::Music) | SetVolume(Slider::Music, _) => "Music Volume",
            Volume(Slider::Sound) | SetVolume(Slider::Sound, _) => "Sound Volume",
            Screenshot => "Take Screenshot",
            Screenshots => "Show Screenshots",
            Controller => "Use Controller",
            LevelColours => "DOS Level Colours",
            HeldJumps => "Hold Up to Keep Jumping",
            EarlyJump => "Early Running Jump",
            QuietSheathe => "No Crouch After Sheathing",
            FreeSword => "Draw Sword with Ctrl",
            LetterKeys => "Move with Letter Keys",
        }
    }

    /// The port's command keys, the same as in the PoP2 port.
    fn shortcut(self) -> Option<&'static str> {
        Some(match self {
            About => "Alt+V",
            New => "Alt+N",
            Open => "Alt+O",
            Save => "Alt+S",
            Quit => "Alt+Q",
            Music => "Alt+M",
            Restart => "Alt+R",
            FullScreen => "Alt+Enter",
            Mute => "Alt+T",
            Screenshot => "F8",
            _ => return None,
        })
    }

    fn checked(self, session: &Session, host: &Host) -> bool {
        match self {
            FullScreen => host.fullscreen,
            Challenge => session.challenge,
            Mute => host.muted,
            Controller => host.controller,
            LevelColours => host.level_colours,
            HeldJumps => session.game.extras.held_jumps,
            EarlyJump => session.game.extras.early_run_jump,
            QuietSheathe => session.game.extras.quiet_sheathe,
            FreeSword => session.game.extras.free_sword,
            LetterKeys => host.letter_keys,
            Pause => session.paused,
            Sounds => session.sounds,
            Music => session.music,
            Speed => session.speed() == pop1mac::timing::Speed::Dos,
            _ => false,
        }
    }
}

type MenuItems = &'static [Option<Command>];
const GROUPS: [(&str, MenuItems); 5] = [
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
    (
        "Options",
        &[
            Some(FullScreen),
            Some(LevelColours),
            None,
            Some(Mute),
            Some(Volume(Slider::Master)),
            Some(Volume(Slider::Music)),
            Some(Volume(Slider::Sound)),
            None,
            Some(Screenshot),
            Some(Screenshots),
            None,
            Some(Controller),
            Some(Challenge),
        ],
    ),
    (
        "Controls",
        &[
            Some(HeldJumps),
            Some(EarlyJump),
            Some(QuietSheathe),
            Some(FreeSword),
            None,
            Some(LetterKeys),
        ],
    ),
];
/// The height of the menu bar and of each menu item.
pub const ROW: i16 = 23;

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

    /// Opens the menu with this title, for Alt+P and Alt+K.
    pub fn open(&mut self, title: &str) {
        self.group = GROUPS.iter().position(|(t, _)| *t == title);
        self.item = self.group.map(|_| 0);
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

    fn columns(font: &Font) -> [(i16, i16); GROUPS.len()] {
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
                let extra = match cmd {
                    Volume(_) => BAR + 24,
                    _ => cmd.shortcut().map_or(0, |keys| font.width(keys) + 24),
                };
                font.width(cmd.label()) + extra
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
            // A volume row takes the level under the pointer and stays open.
            if let Some(Volume(slider)) = self.current() {
                let bar = left + Self::width(font, items) - 12 - BAR;
                return (bar - CELL..bar + BAR).contains(&x).then(|| {
                    let level = ((x - bar).div_euclid(CELL) + 1).clamp(0, 10);
                    SetVolume(slider, level as u8 * 10)
                });
            }
            let command = self.current();
            self.close();
            return command;
        }
        None
    }

    /// Left and Right change the volume of a selected volume row.
    pub fn adjust(&self, step: i16, host: &Host) -> Option<Command> {
        let Some(Volume(slider)) = self.current() else {
            return None;
        };
        let level = (i16::from(host.volumes[slider.index()]) / 10 + step).clamp(0, 10);
        Some(SetVolume(slider, level as u8 * 10))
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
                if let Volume(slider) = cmd {
                    let bar = x + w - 12 - BAR;
                    let filled = host.volumes[slider.index()].div_ceil(10) as i16;
                    for cell in 0..10 {
                        let left = bar + cell * CELL;
                        if cell < filled {
                            rect(screen, left, y + 7, CELL - 2, 10, foreground);
                        } else {
                            rect(screen, left, y + 16, CELL - 2, 1, foreground);
                        }
                    }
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

/// A short message in a box below the menu bar.
pub fn notice(screen: &mut Screen, font: &Font, text: &str) {
    let width = font.width(text) + 24;
    let x = (640 - width) / 2;
    screen.palette[0] = [255; 3];
    screen.palette[1] = [0; 3];
    for (inset, colour) in [(0, 1), (1, 0)] {
        screen.fill(
            Fill {
                x: x + inset,
                y: ROW + 6 + inset,
                width: width - 2 * inset,
                height: ROW - 2 * inset,
                colour,
            },
            FULL,
        );
    }
    font.draw(screen, x + 12, ROW * 2 + 1, text, 1);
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
        assert_eq!(menu.current(), Some(HeldJumps));
        menu.horizontal(1);
        assert_eq!(menu.current(), Some(About));
    }

    #[test]
    fn volume_rows_follow_the_pointer_and_the_arrow_keys() {
        let mut menu = Menu::default();
        let font = Font::default();
        let options = Menu::columns(&font)[3].0;
        let bar = options + Menu::width(&font, GROUPS[3].1) - 12 - BAR;
        let host = Host {
            volumes: [100, 30, 0],
            ..Host::default()
        };
        menu.pointer(&font, options + 2, 5, true);
        let music = ROW * 6 + 3;
        assert_eq!(
            menu.pointer(&font, bar + 3 * CELL + 1, music, true),
            Some(SetVolume(Slider::Music, 40))
        );
        assert!(menu.active());
        assert_eq!(
            menu.pointer(&font, bar - 2, music, true),
            Some(SetVolume(Slider::Music, 0))
        );
        assert_eq!(menu.pointer(&font, options + 4, music, true), None);
        assert!(menu.active());
        assert_eq!(menu.adjust(1, &host), Some(SetVolume(Slider::Music, 40)));
        assert_eq!(menu.adjust(-1, &host), Some(SetVolume(Slider::Music, 20)));
        menu.vertical(1);
        assert_eq!(menu.adjust(-1, &host), Some(SetVolume(Slider::Sound, 0)));
        menu.vertical(1);
        assert_eq!(menu.adjust(1, &host), None);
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
