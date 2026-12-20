//! Window, keyboard and audio device. The game itself has no SDL dependencies.
use pop1mac::{
    assets::{self, Assets},
    control::{Input, Jump},
    data::GameData,
    game::Status,
    mixer::RATE,
    preferences::{Filter, Preferences},
    save::{HighScores, Options},
    screen::{HEIGHT, Screen, WIDTH},
    session::{Mode, Session},
    trial::Trial,
};
use sdl3::{
    audio::{AudioFormat, AudioSpec, AudioStreamOwner},
    event::{Event, WindowEvent},
    gamepad::Button,
    keyboard::{Keycode, Mod, Scancode},
    messagebox::{MessageBoxFlag, show_simple_message_box},
    mouse::MouseButton,
    pixels::PixelFormat,
    render::{Texture, TextureCreator, WindowCanvas},
    sys::surface::SDL_ScaleMode,
    video::WindowContext,
};
use std::{
    error::Error,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use crate::{
    bindings::{Act, Buttons, Keys, Pad},
    controls::Held,
    devmap::{self, DevMap},
    dialogs::{Files, Outcome, TITLE, choose, choose_folder, report},
    display::Frame,
    gallery::{Gallery, ShotSettings},
    host::{Notice, Pointer, file_url, initial_scale, keep_aspect, log, screenshot_dir, set_icon},
    keypad::HeldShift,
    menu::{self, Command, GameMenu, Host, Page, Slider, View},
    menu_sound::{self, MenuSound, Note},
    overlay::{Layer, Overlay},
    pad::{self, Pads},
    pictures::{Job, Shot, Writer},
    saves::{self, SaveBrowser},
    scene::{Area, BACKDROP, Glass, Layout, Scene, Sheet},
    tube,
    ui::{Answers, Canvas, Photo, Target},
    viewer::{self, Replay},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const SAMPLES_PER_TICK: usize = RATE as usize / 60;
const SHORT_TICK: usize = SAMPLES_PER_TICK - SAMPLES_PER_TICK / 100;

/// The sound card and the 60 Hz clock drift apart by a few parts per
/// million, and a stalled device leaves a backlog behind. Either delays the
/// sound until it trails the picture by more than a step. When the queue
/// never fell below one tick in the last two seconds, the surplus is plain
/// delay: play the next two seconds one percent faster.
#[derive(Default)]
struct Backlog {
    lowest: Option<usize>,
    ticks: u32,
    trim: bool,
}

impl Backlog {
    const WINDOW: u32 = 120;
    const LIMIT: usize = RATE as usize / 10;

    /// Given the queue in samples: whether to shorten the next tick, or
    /// None to drop it when the queue is full.
    fn admit(&mut self, queued: usize) -> Option<bool> {
        self.lowest = Some(self.lowest.map_or(queued, |low| low.min(queued)));
        self.ticks += 1;
        if self.ticks == Self::WINDOW {
            self.trim = self.lowest > Some(SAMPLES_PER_TICK);
            self.lowest = None;
            self.ticks = 0;
        }
        (queued < Self::LIMIT).then_some(self.trim)
    }

    fn queue(
        &mut self,
        stream: &AudioStreamOwner,
        samples: &[f32; SAMPLES_PER_TICK],
    ) -> Result<()> {
        let queued = usize::try_from(stream.queued_bytes()?).unwrap_or(0) / 4;
        match self.admit(queued) {
            Some(false) => stream.put_data_f32(samples)?,
            Some(true) => stream.put_data_f32(&shorten(samples))?,
            None => (),
        }
        Ok(())
    }
}

fn shorten(samples: &[f32; SAMPLES_PER_TICK]) -> [f32; SHORT_TICK] {
    let step = (SAMPLES_PER_TICK - 1) as f32 / (SHORT_TICK - 1) as f32;
    std::array::from_fn(|i| {
        let at = i as f32 * step;
        let index = (at as usize).min(SAMPLES_PER_TICK - 2);
        let fraction = at - index as f32;
        samples[index] + (samples[index + 1] - samples[index]) * fraction
    })
}

/// The game has no console on Windows, so an error that stops it would
/// leave no trace. Write it to the log and tell the player where it is.
pub fn report_panics(dir: &Path) {
    let dir = dir.to_path_buf();
    std::panic::set_hook(Box::new(move |info| {
        let message = format!("The game stopped because of an error: {info}");
        log(&dir, &message);
        let shown = format!(
            "{message}\n\nThis is also written in {}.",
            dir.join(crate::host::LOG_NAME).display()
        );
        let _ = show_simple_message_box(MessageBoxFlag::ERROR, TITLE, &shown, None);
    }));
}

pub fn launch(dir: &Path, image: Option<&Path>, smoke: bool) -> std::result::Result<(), String> {
    run(dir, image, smoke).map_err(|error| {
        let message = error.to_string();
        log(dir, &message);
        if !smoke {
            let _ = show_simple_message_box(MessageBoxFlag::ERROR, TITLE, &message, None);
        }
        message
    })
}

fn open_audio(sdl: &sdl3::Sdl) -> Result<AudioStreamOwner> {
    let spec = AudioSpec {
        freq: Some(RATE as i32),
        channels: Some(1),
        format: Some(AudioFormat::f32_sys()),
    };
    let stream = sdl
        .audio()?
        .open_playback_device(&spec)?
        .open_device_stream(Some(&spec))?;
    Ok(stream)
}

// Keep two ticks in reserve so a device callback spanning more than one
// tick can finish before the next batch of samples arrives.
fn prime_audio(stream: &AudioStreamOwner) -> Result<()> {
    stream.clear()?;
    stream.put_data_f32(&[0.0; SAMPLES_PER_TICK * 2])?;
    Ok(())
}

/// Alt, but not the AltGr of many layouts, which arrives as Ctrl+Alt and
/// types characters instead.
fn alt(modifiers: Mod) -> bool {
    modifiers.intersects(Mod::LALTMOD | Mod::RALTMOD)
        && !modifiers.intersects(Mod::LCTRLMOD | Mod::RCTRLMOD)
}

/// God mode's keys, as in the PoP2 port's F3 tools.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GodKey {
    /// K: the opponent in the Prince's room falls.
    Smite,
    /// + and -: a minute more or less. They repeat while held.
    Minutes(i16),
    /// Alt+Shift+T: one more point of life.
    Heart,
}

fn god_key(key: Keycode, modifiers: Mod, repeat: bool) -> Option<GodKey> {
    let ctrl = modifiers.intersects(Mod::LCTRLMOD | Mod::RCTRLMOD);
    let shift = modifiers.intersects(Mod::LSHIFTMOD | Mod::RSHIFTMOD);
    let gui = modifiers.intersects(Mod::LGUIMOD | Mod::RGUIMOD);
    if ctrl || gui {
        return None;
    }
    if alt(modifiers) {
        return (shift && key == Keycode::T && !repeat).then_some(GodKey::Heart);
    }
    match key {
        Keycode::K if !repeat && !shift => Some(GodKey::Smite),
        Keycode::Plus | Keycode::Equals | Keycode::KpPlus => Some(GodKey::Minutes(1)),
        Keycode::Minus | Keycode::KpMinus => Some(GodKey::Minutes(-1)),
        _ => None,
    }
}

/// Whether a key pressed during a scene skips it. The Mac skips on any key
/// held in its KeyMap but ignores the whole keyboard while Command is down
/// (CODE 3 $0a3a). Alt and the Command or Windows key carry the port's
/// commands, so they play that part here, while Ctrl is a game key like
/// Shift. Volume, media and other keys the system acts on were never part
/// of the game's keyboard.
fn skips_scene(scancode: Option<Scancode>, modifiers: Mod) -> bool {
    use Scancode::*;
    if alt(modifiers) || modifiers.intersects(Mod::LGUIMOD | Mod::RGUIMOD) {
        return false;
    }
    match scancode {
        Some(LAlt | RAlt | LGui | RGui) => false,
        Some(PrintScreen | Mute | VolumeUp | VolumeDown) => false,
        // From Mode on: AltGr on some layouts, media, browser and phone keys.
        Some(code) => code.to_i32() < Mode.to_i32(),
        None => true,
    }
}

/// Whether a click lands on the game's picture rather than the bars around
/// it, which belong to the window as the Mac's desktop lay outside the game.
fn inside_game(x: i16, y: i16) -> bool {
    (0..WIDTH as i16).contains(&x) && (0..HEIGHT as i16).contains(&y)
}

/// The port's command keys, Alt and a letter as in the PoP2 port. On macOS
/// Command still gives the Mac's own four.
fn shortcut(key: Keycode, modifiers: Mod) -> Option<Command> {
    let mac = cfg!(target_os = "macos") && modifiers.intersects(Mod::LGUIMOD | Mod::RGUIMOD);
    if !alt(modifiers) && !mac {
        return None;
    }
    Some(match key {
        Keycode::N => Command::Show(Page::Confirm),
        Keycode::O | Keycode::L => Command::Saves(false),
        Keycode::S => Command::Saves(true),
        Keycode::Q => Command::Quit,
        _ if mac => return None,
        Keycode::R => Command::Restart,
        Keycode::M => Command::Music,
        Keycode::P => Command::Show(Page::Options),
        Keycode::K => Command::Show(Page::Controls),
        Keycode::H => Command::Show(Page::Hall),
        Keycode::C => Command::Cutscenes,
        Keycode::V => Command::Show(Page::About),
        _ => return None,
    })
}

/// Keys the menus act on again while they are held.
fn repeats(key: Keycode) -> bool {
    matches!(
        key,
        Keycode::Up
            | Keycode::Down
            | Keycode::Left
            | Keycode::Right
            | Keycode::PageUp
            | Keycode::PageDown
            | Keycode::Backspace
            | Keycode::Delete
    )
}

/// A key or button the game reads, once the port's own are handled.
#[derive(Clone, Copy)]
enum Press {
    Key(Scancode, Mod),
    Pad(Pad),
}

impl Press {
    fn latch(self, input: &mut Input, keys: &Keys, buttons: &Buttons) {
        match self {
            Press::Key(code, _) => latch(input, code, keys),
            Press::Pad(pad) => pad::latch(pad, buttons, input),
        }
    }
}

/// Letters, digits, punctuation, Space, Return, Backspace, the arrows and
/// the keypad: the keys that end a pause in the PoP2 port. Modifiers, locks,
/// function, editing and system keys leave it alone.
fn ordinary_key(code: Scancode) -> bool {
    use Scancode::*;
    let within =
        |first: Scancode, last: Scancode| (first.to_i32()..=last.to_i32()).contains(&code.to_i32());
    within(A, Return)
        || within(Space, Slash)
        || within(Right, Up)
        || within(KpDivide, NonUsBackslash)
        || matches!(code, Backspace | KpEquals)
}

/// Whether a press in play ends a pause, as in the PoP2 port: Some(true)
/// for a direction, which goes on into the game, Some(false) for another
/// ordinary key and for the forward jump, which could take the Prince over
/// an edge. Grab and Sword wait for the game, as Shift and Ctrl do there,
/// and a key with Alt or Command held belongs to the port.
fn resumes(press: Press, keys: &Keys, buttons: &Buttons) -> Option<bool> {
    if let Press::Key(_, keymod) = press
        && (alt(keymod) || keymod.intersects(Mod::LGUIMOD | Mod::RGUIMOD))
    {
        return None;
    }
    let mut held = Input::default();
    press.latch(&mut held, keys, buttons);
    if held.left || held.right || held.up || held.down {
        return Some(true);
    }
    if let Some(jump) = held.jump {
        return Some(jump != Jump::Forward);
    }
    match press {
        Press::Key(code, _) if held == Input::default() => ordinary_key(code).then_some(false),
        _ => None,
    }
}

/// Every key that is down, with a Shift that only Windows let go of.
fn keys_down(pump: &sdl3::EventPump, shift: &HeldShift) -> Vec<Scancode> {
    let keyboard = pump.keyboard_state();
    keyboard.pressed_scancodes().chain(shift.held()).collect()
}

/// The keys held for the game. Keys in `spent` were pressed in a menu: they
/// count again only once let go.
fn keys(down: &[Scancode], mut input: Input, bound: &Keys, spent: &mut Vec<Scancode>) -> Input {
    pad::let_go(spent, |code| down.contains(code));
    if down.contains(&Scancode::LGui) || down.contains(&Scancode::RGui) {
        return Input::default();
    }
    for &code in down.iter().filter(|code| !spent.contains(code)) {
        latch(&mut input, code, bound);
    }
    input
}

fn run(dir: &Path, image: Option<&Path>, smoke: bool) -> Result<()> {
    let sdl = sdl3::init()?;
    let video = sdl.video()?;
    let mut pump = sdl.event_pump()?;
    let mut prefs = if smoke {
        Preferences::default()
    } else {
        Preferences::read(dir).unwrap_or_else(|e| {
            log(dir, &e);
            Preferences::default()
        })
    };
    let scale = video
        .get_primary_display()
        .and_then(|display| display.get_usable_bounds())
        .map_or(1, |bounds| initial_scale((bounds.width(), bounds.height())));
    let mut builder = video.window(TITLE, WIDTH as u32 * scale, HEIGHT as u32 * scale);
    // Hidden until it is full screen if need be and painted black, so the
    // bare window frame never shows while the game loads.
    // Every pixel of a Retina or Wayland screen, as the PoP2 port asks for.
    builder
        .position_centered()
        .resizable()
        .high_pixel_density()
        .hidden();
    let mut window = builder.build()?;
    keep_aspect(&window);
    set_icon(&window);
    let mut host = Host {
        filter: prefs.filter,
        integer_scaling: prefs.integer_scaling,
        level_colours: prefs.level_colours,
        small_potions: prefs.small_potions,
        controller: prefs.controller,
        muted: prefs.muted,
        menu_sounds: prefs.menu_sounds,
        volumes: prefs.volumes,
        keys: Keys::read(&prefs),
        buttons: Buttons::read(&prefs),
        ..Host::default()
    };
    if prefs.fullscreen && window.set_fullscreen(true).is_ok() {
        host.fullscreen = true;
    }
    let mouse = sdl.mouse();
    let keyboard = sdl.keyboard();
    let events = sdl.event()?;
    let mut pads = match sdl.gamepad() {
        Ok(subsystem) => Some(Pads::new(subsystem)),
        Err(e) => {
            log(dir, &format!("Controllers unavailable: {e}"));
            host.no_pads = true;
            None
        }
    };
    let opened = Instant::now();
    let mut unplugged = false;
    let mut pointer = Pointer::new();
    let mut canvas = window.into_canvas();
    // Frames meet the screen's refresh, so a moving Prince never tears.
    // SAFETY: the renderer is alive; a driver without vsync just declines.
    unsafe {
        sdl3::sys::render::SDL_SetRenderVSync(canvas.raw(), 1);
    }
    let creator = canvas.texture_creator();
    let mut texture =
        creator.create_texture_streaming(PixelFormat::RGB24, WIDTH as u32, HEIGHT as u32)?;
    // The picture as the game drew it, before menus and notices.
    let mut clean = vec![0; WIDTH * HEIGHT * 3];
    // What the window shows, for screenshots to show too.
    let mut scene = Scene::plain(clean.clone());
    let mut place = Place::default();
    // The scene on a tube, at the window's own size. If the window cannot
    // take one, the plain picture stays until the game starts again.
    let mut glass = Glass::default();
    let mut lit = None;
    let no_tubes = std::cell::Cell::new(false);
    // A page with a layout of its own, over the game.
    let mut sheet: Option<Texture> = None;
    // Photos in a page (save previews, screenshots) at their own size, kept
    // while they are shown.
    let mut sharp: Vec<(*const u8, Texture)> = Vec::new();
    let mut present = |canvas: &mut WindowCanvas, scene: &Scene, place: Place| -> Result<()> {
        // Full screen bars stay black whatever the map drew last.
        canvas.set_draw_color(sdl3::pixels::Color::BLACK);
        canvas.clear();
        let window = canvas.output_size()?;
        let (frame, game) = (place.frame(window), place.game(window));
        let within = |x: f32, y: f32, width: f32, height: f32| {
            let (x, y, width, height) = frame.rect(x, y, width, height);
            sdl3::render::FRect::new(x, y, width, height)
        };
        let mode = plain_mode(place.filter);
        let mut on_tube = false;
        if let Some(tube) = tube::of(place.filter).filter(|_| !no_tubes.get()) {
            let layout = Layout::new(frame, game);
            let (pixels, changed) = glass.show(scene, tube, layout);
            match upload(&creator, &mut lit, pixels, layout.size, changed) {
                Ok(lit) => {
                    canvas.copy(lit, None, whole(&frame))?;
                    on_tube = true;
                }
                Err(error) => {
                    log(dir, &format!("CRT filters unavailable: {error}"));
                    no_tubes.set(true);
                }
            }
        }
        if !on_tube {
            if scene.page.is_some() {
                let [r, g, b] = BACKDROP;
                canvas.set_draw_color(sdl3::pixels::Color::RGB(r, g, b));
                canvas.fill_rect(whole(&frame))?;
            }
            texture.update(None, &scene.game, WIDTH * 3)?;
            scale_mode(&mut texture, mode);
            canvas.copy(&texture, None, whole(&game))?;
            if let Some(page) = &scene.page {
                let made = sheet_texture(&creator, &mut sheet, page)?;
                scale_mode(made, mode);
                canvas.copy(made, None, whole(&frame))?;
            }
        }
        let overlays = if on_tube { &[] } else { &scene.overlays[..] };
        sharp.retain(|(key, _)| {
            overlays
                .iter()
                .filter_map(Overlay::photo)
                .any(|photo| photo.rgb.as_ptr() == *key)
        });
        let scale = frame.scale();
        for overlay in overlays {
            let rect = overlay.rect;
            canvas.set_clip_rect(overlay.clip.map(|clip| {
                let (w, h) = (clip.right - clip.left + 1, clip.bottom - clip.top + 1);
                let clip = within(clip.left as f32, clip.top as f32, w as f32, h as f32);
                let (left, top) = (clip.x.floor(), clip.y.floor());
                let (right, bottom) = ((clip.x + clip.w).ceil(), (clip.y + clip.h).ceil());
                let (w, h) = ((right - left) as u32, (bottom - top) as u32);
                sdl3::rect::Rect::new(left as i32, top as i32, w, h)
            }));
            let (w, h) = (rect.right - rect.left + 1, rect.bottom - rect.top + 1);
            let dst = within(rect.left as f32, rect.top as f32, w as f32, h as f32);
            let photo = match &overlay.layer {
                Layer::Photo(photo) => photo,
                Layer::Lifted(photo) => {
                    // Part of this page: made again each time, never kept.
                    let mut made = photo_texture(&creator, photo)?;
                    scale_mode(&mut made, mode);
                    canvas.copy(&made, None, dst)?;
                    continue;
                }
                Layer::Words(words) => {
                    // Already the window's own pixels.
                    let Some(raster) = words.raster(scale) else {
                        continue;
                    };
                    let [r, g, b] = overlay.lit(words.colour);
                    let rgba: Vec<u8> = raster
                        .alpha
                        .iter()
                        .flat_map(|&alpha| [r, g, b, alpha])
                        .collect();
                    let mut made = creator.create_texture_static(
                        PixelFormat::RGBA32,
                        raster.width as u32,
                        raster.height as u32,
                    )?;
                    made.update(None, &rgba, raster.width * 4)?;
                    made.set_blend_mode(sdl3::render::BlendMode::Blend);
                    scale_mode(&mut made, SDL_ScaleMode::NEAREST);
                    let dst = sdl3::render::FRect::new(
                        (frame.left + raster.x) as f32,
                        (frame.top + raster.y) as f32,
                        raster.width as f32,
                        raster.height as f32,
                    );
                    canvas.copy(&made, None, dst)?;
                    continue;
                }
                Layer::Shade(alpha) => {
                    canvas.set_blend_mode(sdl3::render::BlendMode::Blend);
                    canvas.set_draw_color(sdl3::pixels::Color::RGBA(0, 0, 0, *alpha));
                    canvas.fill_rect(dst)?;
                    canvas.set_blend_mode(sdl3::render::BlendMode::None);
                    continue;
                }
            };
            let key = photo.rgb.as_ptr();
            if !sharp.iter().any(|(k, _)| *k == key) {
                sharp.push((key, photo_texture(&creator, photo)?));
            }
            let Some((_, made)) = sharp.iter_mut().find(|(k, _)| *k == key) else {
                continue;
            };
            // A dialog's veil dims the photos under it.
            made.set_color_mod(overlay.light, overlay.light, overlay.light);
            if photo.mask.is_some() {
                // A cut-out comes out at the window's own pixels, each the
                // nearest of its own, as the PoP2 port resizes its quill.
                let across = (w as f32 * scale).round().max(1.0);
                let down = photo.height_at(w as f32 * scale).round().max(1.0);
                scale_mode(made, SDL_ScaleMode::NEAREST);
                let dst = sdl3::render::FRect::new(dst.x, dst.y, across, down);
                canvas.copy(made, None, dst)?;
                continue;
            }
            // Shrinking averages; growing is for the filter to say, unless
            // the photo goes without.
            let mode = if w as f32 * scale < photo.width as f32 {
                SDL_ScaleMode::LINEAR
            } else if overlay.plain {
                SDL_ScaleMode::PIXELART
            } else {
                mode
            };
            scale_mode(made, mode);
            canvas.copy(made, None, dst)?;
        }
        canvas.set_clip_rect(None);
        if !canvas.present() {
            return Err(sdl3::get_error().into());
        }
        Ok(())
    };
    if !smoke {
        canvas.window_mut().show();
        present(&mut canvas, &scene, place)?;
    }

    let stream = match open_audio(&sdl) {
        Ok(stream) => Some(stream),
        Err(e) if smoke => return Err(e),
        Err(e) => {
            log(dir, &format!("Audio unavailable: {e}"));
            None
        }
    };
    if smoke {
        // Exercise the packaged video, audio and input paths on a fresh install.
        for (i, pixel) in scene.game.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            pixel[i % 3] = 255;
        }
        present(&mut canvas, &scene, place)?;
        if let Some(stream) = &stream {
            stream.put_data_f32(&[0.0; 480])?;
            stream.resume()?;
            stream.pause()?;
        }
        pump.pump_events();
        let down = keys_down(&pump, &HeldShift::default());
        let _ = keys(&down, Input::default(), &Keys::default(), &mut Vec::new());
        if !dir.join(assets::FILE_NAME).exists() {
            println!("Video, audio and keyboard ready.");
            return Ok(());
        }
    }

    if let Some(image) = image {
        assets::import(image, dir)?;
    } else if !dir.join(assets::FILE_NAME).exists() {
        show_simple_message_box(
            MessageBoxFlag::INFORMATION,
            TITLE,
            "Choose your Macintosh 1.0 disk image (.hfs) or Prince CD Collection (.iso). The game will keep a local copy of the files it needs.",
            canvas.window(),
        )?;
        // A file that cannot be used is explained, and the player chooses
        // again, as in the PoP2 port's game-files window.
        loop {
            let Some(path) = choose(canvas.window(), &mut pump)? else {
                return Ok(());
            };
            match assets::import(&path, dir) {
                Ok(()) => break,
                Err(error) => {
                    log(dir, &error);
                    show_simple_message_box(
                        MessageBoxFlag::WARNING,
                        TITLE,
                        &format!("{error}\n\nChoose another file, or Cancel to quit."),
                        canvas.window(),
                    )?;
                }
            }
        }
    }

    let bytes = assets::load(dir)?;
    let mut data = GameData::decode(&Assets::parse(&bytes)?)?;
    data.level_colours = prefs.level_colours;
    data.small_potions = prefs.small_potions;
    let mut screen = Screen::new(data.palette);
    let mut files = Files { dir, current: None };
    let scores = HighScores::read(&dir.join("HIGH")).unwrap_or_else(|e| {
        if !smoke {
            report(canvas.window(), &e);
        }
        HighScores::default()
    });
    // The Mac reads TickCount at launch. Only its low twelve bits matter,
    // so the wall clock in 60 Hz ticks gives the same 4,096 openings.
    let tick_count = (std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos()
        * 60
        / 1_000_000_000) as u32;
    let mut session = Session::boot(&data, scores, tick_count)?;
    session.challenge = prefs.challenge;
    // The PoP2 port's improvements to the controls are always on.
    session.game.extras = pop1mac::control::Extras::ALL;
    session.mixer.overlap = true;
    if stream.is_none() {
        session.audio(false, false);
    } else if !smoke {
        match Options::read(&dir.join("OPTS")) {
            Ok(options) => session.audio(options.sounds, options.music),
            Err(error) => report(canvas.window(), &error),
        }
    }
    if !smoke {
        match pop1mac::save::read_speed(&dir.join("SPEED")) {
            Ok(speed) => session.set_speed(speed),
            Err(error) => report(canvas.window(), &error),
        }
    }
    // F1 opens the game menu over the frozen game. It letters in the second
    // game's menu face when the player's CD gave it or the PoP2 port is set
    // up here, else in our own.
    let menu_font = pop1mac::lettering::imported(dir).unwrap_or_else(|| {
        let chosen = prefs.get("pop2 folder").map(PathBuf::from);
        let program = std::env::current_exe().ok();
        let candidates = pop1mac::lettering::pop2_candidates(chosen.as_deref(), program.as_deref());
        pop1mac::lettering::menu(&candidates).0
    });
    let mut menu: Option<GameMenu> = None;
    let mut menu_frames = crate::frames::Frames::default();
    // F3 opens the development map over the frozen game.
    let mut painter = devmap::Painter::new(&creator, &menu_font);
    // The map as a tube shows it.
    let mut map_lit = None;
    let mut map: Option<DevMap> = None;
    let mut map_level = 1;
    let mut dirty = true;
    let mut notice: Option<Notice> = None;
    let mut flash = None;
    let mut focus = true;
    let mut stopped = false;
    let mut typing = false;
    let mut text_input = false;
    let mut pending = Input::default();
    // Keys and buttons pressed for a menu, a dialog or a scene stay out of
    // the game until they are let go, so the button that chose Resume does
    // not also jump, as in the PoP2 port. Those held from before go on: a
    // Prince hanging from a ledge keeps his grip through the menu.
    let mut spent_keys: Vec<Scancode> = Vec::new();
    let mut spent_pads: Vec<Pad> = Vec::new();
    let mut held_shift = HeldShift::default();
    let mut repeat = pad::Repeat::default();
    // The key a slot of the Controls page took, until it is let go.
    let mut chosen_key: Option<Scancode> = None;
    // Both sticks held in start the level again, as a bar shows.
    let mut restart = pad::RestartHold::default();
    let mut restart_bar = None;
    // The Cutscene Viewer's covers, made when it first opens, and a chapter
    // it replays over the frozen game with sound of its own.
    let mut covers = None;
    let mut replay: Option<Replay> = None;
    let mut film_sound = false;
    // The menus' own sounds, and what the pointer was over when last heard.
    let mut chimes = MenuSound::new(|| {
        let channel = stream.as_ref().filter(|_| !smoke);
        let channel = channel.and_then(|_| open_audio(&sdl).ok())?;
        channel.resume().is_ok().then_some(channel)
    });
    let mut hovered = None;
    let writer = Writer::new();
    if let Some(stream) = &stream {
        prime_audio(stream)?;
        stream.resume()?;
    }
    let start = Instant::now();
    let mut last = 0;
    let mut backlog = Backlog::default();
    let mut smoke_ticks = 0;
    let mut has_audio = false;
    loop {
        // A direction that ended a pause, for the game once it goes on.
        let mut carried = None;
        while let Some(event) = pump.poll_event() {
            if cfg!(windows) && held_shift.follow(&event) {
                continue;
            }
            // The keyboard is the Mac's in the game's own dialogs and scenes;
            // controllers are the port's, so they follow the PoP2 port there too.
            let port_ui = menu.is_some() || map.is_some();
            let pads_aside = port_ui
                || !focus
                || session.prompt()
                || session.paused
                || session.mode != Mode::Playing;
            match &event {
                Event::KeyDown {
                    scancode: Some(code),
                    repeat: false,
                    ..
                } if port_ui => pad::spend(&mut spent_keys, *code),
                Event::GamepadButtonDown { button, .. } if pads_aside => {
                    pad::spend(&mut spent_pads, Pad::Button(*button));
                }
                Event::GamepadAxisMotion { axis, value, .. } if pads_aside => {
                    if let Some(trigger) = pad::pulled(*axis, *value) {
                        pad::spend(&mut spent_pads, trigger);
                    }
                }
                Event::Window {
                    win_event: WindowEvent::FocusGained,
                    ..
                } => {
                    chosen_key = None;
                    for held in pads.as_ref().map(Pads::pressed).unwrap_or_default() {
                        pad::spend(&mut spent_pads, held);
                    }
                }
                _ => (),
            }
            if let Some(film) = replay.as_mut()
                && !viewer::passes(&event)
            {
                match film.act(&event, host.controller) {
                    Some(viewer::Act::Pause) => film.paused = !film.paused,
                    Some(viewer::Act::Stop) => replay = None,
                    None => continue,
                }
                dirty = true;
                continue;
            }
            // F1 and F2 leave the map for the game menu or the screenshots.
            if matches!(
                event,
                Event::KeyDown {
                    keycode: Some(Keycode::F1 | Keycode::F2),
                    repeat: false,
                    ..
                }
            ) && let Some(view) = map.take()
            {
                map_level = view.level;
                painter.release();
                map_lit = None;
                dirty = true;
            }
            if let Some(view) = map.as_mut()
                && !passes_map(&event)
            {
                let mut key_pressed = None;
                let outcome = match event {
                    Event::MouseMotion { x, y, .. } | Event::MouseButtonDown { x, y, .. } => {
                        pointer.moved();
                        let click = matches!(
                            event,
                            Event::MouseButtonDown {
                                mouse_btn: MouseButton::Left,
                                ..
                            }
                        );
                        let output = canvas.output_size()?;
                        let (x, y) = output_point(canvas.window().size(), output, x, y);
                        let target = view.pointed(output, x, y);
                        if let Some(note) = pointer_note(click, hovered, target)
                            && focus
                        {
                            chimes.play(note, &prefs);
                        }
                        hovered = target;
                        view.pointer(output, x, y, click)
                    }
                    Event::Window {
                        win_event: WindowEvent::MouseLeave,
                        ..
                    } => {
                        view.leave();
                        None
                    }
                    // Arrows repeat while held; a held Enter or Escape
                    // does not go on to act a second time.
                    Event::KeyDown {
                        keycode: Some(key),
                        keymod,
                        repeat,
                        ..
                    } if !repeat
                        || matches!(
                            key,
                            Keycode::Left | Keycode::Right | Keycode::Up | Keycode::Down
                        ) =>
                    {
                        key_pressed = Some((key, view.focused()));
                        view.key(key, keymod.intersects(Mod::LSHIFTMOD | Mod::RSHIFTMOD))
                    }
                    _ => None,
                };
                match outcome {
                    None => (),
                    Some(devmap::Action::Level(level)) => {
                        if let Err(e) = view.set_level(&data, level) {
                            report(canvas.window(), &e);
                        }
                    }
                    Some(devmap::Action::Numbers) => {
                        prefs.room_numbers = view.numbers;
                        if let Err(e) = prefs.write(dir) {
                            report(canvas.window(), &e);
                        }
                    }
                    Some(devmap::Action::Close) => {
                        map_level = view.level;
                        map = None;
                    }
                    Some(devmap::Action::Tools) => {
                        map_level = view.level;
                        map = None;
                        menu = Some(GameMenu::new(Page::Tools));
                    }
                    Some(devmap::Action::Teleport(level, room)) => {
                        map_level = view.level;
                        let was_active = session.active();
                        match session.teleport(&data, level, room) {
                            Ok(()) => {
                                if !was_active {
                                    files.current = None;
                                }
                                map = None;
                                last = ticks(start);
                                pending = Input::default();
                                flash = None;
                            }
                            Err(e) => report(canvas.window(), &e),
                        }
                    }
                }
                if let Some((key, before)) = key_pressed {
                    let after = map.as_ref().and_then(DevMap::focused);
                    if let Some(note) = key_note(key, before, after) {
                        chimes.play(note, &prefs);
                    }
                }
                if map.is_none() {
                    painter.release();
                    map_lit = None;
                }
                dirty = true;
                continue;
            }
            let mut action = None;
            let mut press = None;
            // What the menus make of it, and a volume the pointer took hold of.
            let mut note = None;
            let mut grabbed = None;
            let naming = menu.as_ref().is_some_and(GameMenu::naming);
            match event {
                Event::Quit { .. }
                | Event::Window {
                    win_event: WindowEvent::CloseRequested,
                    ..
                } => action = Some(Command::Quit),
                Event::Window {
                    win_event: WindowEvent::FocusLost,
                    ..
                } if !smoke => {
                    focus = false;
                    chimes.stop();
                    if let Some(open) = &mut menu {
                        open.release();
                    }
                    pending = Input::default();
                }
                Event::Window {
                    win_event: WindowEvent::FocusGained,
                    ..
                } => focus = true,
                Event::Window { .. } => (),
                Event::GamepadAdded { which, .. } => {
                    if let Some(pads) = pads.as_mut()
                        && let Some(name) = pads.add(which)
                    {
                        host.pad_name = Some(name.clone());
                        host.pad_style = pads.style();
                        // Controllers already plugged in are announced at launch.
                        if host.controller && opened.elapsed() > Duration::from_secs(2) {
                            notice = Some(Notice::new(format!("{name} connected")));
                        }
                    }
                }
                Event::GamepadRemoved { which, .. } => {
                    if let Some(pads) = pads.as_mut() {
                        let used = pads.remove(which);
                        host.pad_name = pads.name();
                        host.pad_style = pads.style();
                        if used && host.controller {
                            notice = Some(Notice::new("Controller disconnected".into()));
                            unplugged = true;
                        }
                    }
                }
                Event::GamepadAxisMotion {
                    which, axis, value, ..
                } if host.controller => {
                    let Some(pads) = pads.as_mut() else {
                        continue;
                    };
                    // The left stick moves through the menus too, as the
                    // D-pad does, and then stays out of the game until let go.
                    let aimed = pads.aim(axis, value);
                    let shown = menu.as_ref().is_some_and(GameMenu::shows_pad);
                    let steering = typing || menu.is_some() || map.is_some() || session.prompt();
                    let pad = match (pads.trigger(axis, value), aimed) {
                        (Some(trigger), _) => trigger,
                        (None, Some(button)) if steering => {
                            pad::spend(&mut spent_pads, Pad::Button(button));
                            // Beside the drawn controller it only leans there.
                            if shown {
                                continue;
                            }
                            Pad::Button(button)
                        }
                        // Like the D-pad, the stick ends a pause.
                        (None, Some(button)) if session.paused => Pad::Button(button),
                        _ => continue,
                    };
                    pads.used = Some(which);
                    press = Some(Press::Pad(pad));
                }
                Event::GamepadButtonDown { which, button, .. } if host.controller => {
                    if let Some(pads) = pads.as_mut() {
                        pads.used = Some(which);
                    }
                    press = Some(Press::Pad(Pad::Button(button)));
                }
                Event::MouseButtonDown { mouse_btn, .. } if mouse_btn != MouseButton::Left => {
                    continue;
                }
                Event::MouseButtonDown { x, y, .. } if typing => {
                    let (x, y) = place.point(&canvas, x, y)?;
                    match session.name_button(x, y) {
                        Some(false) => session.resume_victory(),
                        Some(true) => {
                            if let Err(e) = submit_score(&mut session, &mut prefs, dir) {
                                report(canvas.window(), &e);
                            }
                        }
                        None => (),
                    }
                }
                Event::MouseButtonDown { x, y, .. } if session.prompt() => {
                    let (x, y) = place.point(&canvas, x, y)?;
                    if Trial::ok_button(x, y) {
                        session.dismiss();
                        pending = Input::default();
                    }
                }
                Event::MouseButtonUp {
                    mouse_btn: MouseButton::Left,
                    clicks,
                    x,
                    y,
                    ..
                } => match &mut menu {
                    Some(open) => {
                        let (x, y) = place.point(&canvas, x, y)?;
                        let double = clicks > 0 && clicks % 2 == 0;
                        action = open.let_go(i32::from(x) - place.shift, y.into(), double);
                    }
                    None => continue,
                },
                Event::MouseWheel { y, .. } => match &mut menu {
                    Some(open) if y != 0.0 => open.wheel(y),
                    _ => continue,
                },
                Event::KeyDown {
                    keycode: Some(Keycode::Return | Keycode::KpEnter),
                    repeat: false,
                    ..
                } if session.prompt() => {
                    session.dismiss();
                    pending = Input::default();
                }
                Event::TextInput { text, .. } if typing => {
                    let available = NAME_LIMIT.saturating_sub(session.name.chars().count());
                    session
                        .name
                        .extend(text.chars().filter(|c| !c.is_control()).take(available));
                }
                Event::TextInput { text, .. } if naming => {
                    if let Some(open) = &mut menu {
                        open.text(&text);
                    }
                }
                Event::MouseMotion { .. } if typing || session.prompt() => pointer.moved(),
                Event::MouseMotion { x, y, .. } | Event::MouseButtonDown { x, y, .. } => {
                    pointer.moved();
                    let (x, y) = place.point(&canvas, x, y)?;
                    let click = matches!(event, Event::MouseButtonDown { .. });
                    host.by_pad &= !click;
                    if let Some(open) = &mut menu {
                        // A wide page starts some way into the window.
                        let (x, y) = (i32::from(x) - place.shift, y.into());
                        if open.held().is_none() && !open.holding() {
                            let target = open.pointed(&session, &host, x, y);
                            note = pointer_note(click, hovered, target).filter(|_| focus);
                            hovered = target;
                        }
                        action = open.pointer(&session, &mut host, x, y, click);
                        grabbed = open.held().filter(|_| click);
                    } else if !click {
                        continue;
                    } else if inside_game(x, y) && !session.paused && session.mode != Mode::Playing
                    {
                        skip_scene(&data, &mut session, &mut files)?;
                    }
                }
                Event::KeyDown {
                    keycode: Some(key),
                    scancode,
                    keymod,
                    repeat,
                    which,
                    ..
                } => {
                    host.by_pad = which == PAD_KEYBOARD;
                    // A key just chosen does nothing more until let go.
                    if repeat && scancode.is_some() && scancode == chosen_key {
                        continue;
                    }
                    chosen_key = None;
                    let alt = alt(keymod);
                    let shift = keymod.intersects(Mod::LSHIFTMOD | Mod::RSHIFTMOD);
                    if let Some(open) = menu.as_mut().filter(|open| open.listening_keys()) {
                        // The Controls page takes the next key, whatever it is.
                        match scancode {
                            Some(code) if !repeat => {
                                action = open.bind_key(code, &mut host);
                                chosen_key = Some(code);
                            }
                            _ => continue,
                        }
                    } else if let Some(cheat) = god_key(key, keymod, repeat).filter(|_| {
                        menu.is_none()
                            && !typing
                            && !session.paused
                            && session.mode == Mode::Playing
                            && session.game.cheats().god
                            && scancode.is_none_or(|code| host.keys.action(code).is_none())
                    }) {
                        match cheat {
                            GodKey::Smite => session.game.request_smite(),
                            GodKey::Minutes(m) => session.add_minutes(m),
                            GodKey::Heart => {
                                session.game.add_heart();
                            }
                        }
                        dirty = true;
                        continue;
                    } else if repeat
                        && !(repeats(key) && menu.as_ref().is_some_and(|m| m.preview.is_none()))
                    {
                        // The preview changes the whole picture: once a press.
                        continue;
                    } else if alt && key == Keycode::Return {
                        action = Some(Command::FullScreen);
                    } else if alt && key == Keycode::T && !typing && !naming {
                        action = Some(Command::Mute);
                    } else if key == Keycode::F8 {
                        // The game alone, or with Shift what the window shows,
                        // whatever the screenshots page is set to.
                        let scale = ShotSettings::read(&prefs).scale;
                        let (shot, filter) = match &map {
                            _ if !shift => {
                                (Shot::Scene(Scene::plain(clean.clone())), Filter::Original)
                            }
                            Some(view) => {
                                let mut draw =
                                    |canvas: &mut _| painter.draw(canvas, view, &menu_font);
                                let across = view.across(canvas.output_size()?) * scale;
                                let size = (across, HEIGHT * scale);
                                let page = drawn_apart(&creator, &mut canvas, size, &mut draw)?;
                                (Shot::Drawn(page), host.filter)
                            }
                            None => (Shot::Scene(scene.clone()), place.filter),
                        };
                        writer.save(Job {
                            folder: shots_folder(dir, &prefs),
                            shot,
                            scale,
                            filter: shown_filter(&host, filter),
                        });
                    } else if key == Keycode::F2 && !typing && !naming {
                        note = Some(Note::Click);
                        if menu.as_ref().is_some_and(GameMenu::showing_gallery) {
                            action = Some(Command::Close);
                        } else {
                            action = Some(Command::Gallery);
                        }
                    } else if key == Keycode::F3 && !typing && !naming {
                        // F3 opens the Developer Tools, as in the PoP2 port.
                        note = Some(Note::Click);
                        if menu.as_ref().is_some_and(|open| open.page == Page::Tools) {
                            action = Some(Command::Close);
                        } else {
                            // As in the PoP2 port, the map can take the
                            // Prince back to the room he just died in.
                            if session.game.status == Status::Dead {
                                session.game.mark_return();
                            }
                            menu = Some(GameMenu::new(Page::Tools));
                            dirty = true;
                        }
                    } else if typing {
                        match key {
                            Keycode::Backspace => {
                                session.name.pop();
                            }
                            Keycode::Escape => session.resume_victory(),
                            Keycode::Return | Keycode::KpEnter => {
                                if let Err(e) = submit_score(&mut session, &mut prefs, dir) {
                                    report(canvas.window(), &e);
                                }
                            }
                            _ => (),
                        }
                    } else if naming {
                        // Space is a letter here, and the arrows move in the name.
                        if matches!(key, Keycode::Return | Keycode::KpEnter) {
                            note = Some(Note::Click);
                        }
                        if let Some(open) = &mut menu {
                            action = open.key(key, shift, &session, &mut host);
                        }
                    } else if let Some(command) = shortcut(key, keymod) {
                        action = Some(command);
                    } else if session.prompt() {
                        continue;
                    } else if let Some(open) = &mut menu {
                        // The game menu's own key leads back to the menu
                        // from its pages and closes it from the menu.
                        let page = open.page;
                        if scancode.and_then(|code| host.keys.action(code)) == Some(Act::Menu) {
                            action = open.menu_key();
                            if action.is_some() || open.page != page {
                                note = Some(Note::Click);
                            }
                        } else {
                            let before = open.focused(&session, &host);
                            let ctrl = keymod.intersects(Mod::LCTRLMOD | Mod::RCTRLMOD);
                            action = if ctrl && open.takes_ctrl(key) {
                                open.ctrl(key, &mut host)
                            } else {
                                open.key(key, shift, &session, &mut host)
                            };
                            note = key_note(key, before, open.focused(&session, &host));
                        }
                        if open.page != page {
                            chimes.stop();
                        }
                    } else if let Some(code) = scancode {
                        press = Some(Press::Key(code, keymod));
                    } else {
                        continue;
                    }
                }
                _ => continue,
            }
            if let Some(press) = press {
                pointer.hide();
                host.by_pad |= matches!(press, Press::Pad(_));
                if typing {
                    // The name dialog takes the D-pad as letters. The first
                    // button offers the name written last time.
                    dirty = true;
                    let Press::Pad(Pad::Button(button)) = press else {
                        continue;
                    };
                    repeat.start(button, Instant::now());
                    if session.name.is_empty()
                        && button != Button::East
                        && let Some(last) = prefs.get(LAST_NAME)
                    {
                        session.name = last.chars().take(NAME_LIMIT).collect();
                        continue;
                    }
                    match pad::name_button(button, &mut session.name, NAME_LIMIT) {
                        Some(pad::Naming::Submit) => {
                            if let Err(e) = submit_score(&mut session, &mut prefs, dir) {
                                report(canvas.window(), &e);
                            }
                        }
                        Some(pad::Naming::Cancel) => session.resume_victory(),
                        Some(pad::Naming::Edit) | None => (),
                    }
                    continue;
                }
                let act = match press {
                    Press::Key(code, _) => host.keys.action(code),
                    Press::Pad(pad) => host.buttons.action(pad),
                };
                let listening = menu.as_ref().is_some_and(GameMenu::listening_buttons);
                if naming && let (Some(open), Press::Pad(Pad::Button(button))) = (&mut menu, press)
                {
                    // The D-pad writes a save's name as in the Hall of Fame.
                    repeat.start(button, Instant::now());
                    action = open.pad_name(button);
                } else if let (true, Some(open), Press::Pad(pad)) = (listening, &mut menu, press) {
                    action = open.bind_pad(pad, &mut host);
                } else if let Some(open) = menu.as_mut().filter(|open| open.listening_keys()) {
                    // A slot for a key: a controller can only give up on it.
                    if matches!(press, Press::Pad(Pad::Button(Button::East | Button::Start))) {
                        action = open.bind_key(Scancode::Escape, &mut host);
                    }
                } else if let Press::Pad(pad) = press
                    && (menu.is_some() || session.prompt() || map.is_some())
                {
                    // Buttons stand for keys in the menus, the map and the
                    // game's own dialogs.
                    let key = match pad {
                        Pad::Button(button) => {
                            repeat.start(button, Instant::now());
                            pad_key(menu.as_ref(), button)
                        }
                        _ => None,
                    };
                    // Beside the drawn controller the menu's button only lights.
                    let leaves =
                        act == Some(Act::Menu) && !menu.as_ref().is_some_and(GameMenu::shows_pad);
                    let key = key.or(leaves.then_some((Keycode::F1, Scancode::F1)));
                    if let Some(key) = key {
                        push_key(&events, canvas.window().id(), key)?;
                    }
                    continue;
                } else if let (Press::Pad(pad), Some(pads)) = (press, &pads)
                    && pads.completes_restart(pad)
                    && !session.paused
                    && Command::Restart.enabled(&session)
                {
                    pad::spend(&mut spent_pads, pad);
                } else if act == Some(Act::Menu) {
                    action = Some(Command::Show(Page::Menu));
                    note = Some(Note::Click);
                } else if act == Some(Act::Pause) {
                    action = Some(Command::Pause);
                } else if matches!(press, Press::Key(Scancode::Tab, _)) && !session.in_trial() {
                    let down = keys_down(&pump, &held_shift);
                    let input = keys(&down, pending, &host.keys, &mut spent_keys);
                    if session.single_step(&data, input)?
                        && let Some(stream) = &stream
                    {
                        prime_audio(stream)?;
                    }
                    flash = None;
                    pending = Input::default();
                } else if session.mode != Mode::Playing {
                    let skips = match press {
                        Press::Key(code, keymod) => skips_scene(Some(code), keymod),
                        Press::Pad(_) => true,
                    };
                    // A press that would skip the scene ends a pause instead.
                    if skips && session.paused {
                        action = Some(Command::Pause);
                    } else if skips {
                        skip_scene(&data, &mut session, &mut files)?;
                    }
                } else if act == Some(Act::Time)
                    && (session.paused || session.game.status != Status::Dead)
                {
                    action = Some(Command::Time);
                } else if session.paused {
                    if let Some(direction) = resumes(press, &host.keys, &host.buttons) {
                        action = Some(Command::Pause);
                        if direction && session.game.status == Status::Playing {
                            if let Press::Pad(pad) = press {
                                spent_pads.retain(|&spent| spent != pad);
                            }
                            carried = Some(press);
                        } else if let Press::Key(code, _) = press {
                            // It only ended the pause, as a button does.
                            pad::spend(&mut spent_keys, code);
                        }
                    }
                } else if session.game.status == Status::Dead {
                    pending.shift = true;
                } else {
                    press.latch(&mut pending, &host.keys, &host.buttons);
                }
            }
            // Heard before what it does, which may take a moment or ask.
            note = note.filter(|_| action.as_ref().is_none_or(|a| a.enabled(&session)));
            if let Some(note) = note {
                chimes.play(note, &prefs);
            }
            if let Some(action) = action {
                if let Some(stream) = &stream {
                    stream.pause()?;
                }
                let mut close = action.closes();
                let outcome = match action {
                    _ if !action.enabled(&session) => Ok(Outcome::Continue),
                    Command::Close => Ok(Outcome::Continue),
                    // Without a game in progress there is nothing to lose.
                    Command::Show(Page::Confirm) if !session.active() => {
                        close = true;
                        files.command(&Command::New, &data, &mut session)
                    }
                    Command::Show(page) => {
                        match &mut menu {
                            Some(open) => open.show(page),
                            None => menu = Some(GameMenu::new(page)),
                        }
                        Ok(Outcome::Continue)
                    }
                    Command::Saves(saving) => {
                        let back = menu.as_ref().is_some_and(|open| open.page == Page::Menu);
                        let browser = SaveBrowser::new(
                            saving,
                            Command::Saves(true).enabled(&session),
                            saves::list(&saves::folder(dir), &data),
                            files.current.clone(),
                            format!("Level {}", session.game.number),
                            back,
                        );
                        menu.get_or_insert_with(|| GameMenu::new(Page::Saves))
                            .show_saves(browser);
                        Ok(Outcome::Continue)
                    }
                    Command::SaveNew(ref name) => {
                        let path = saves::new_save(&saves::folder(dir), name);
                        files.save(&mut session, &path).map(|()| {
                            notice = Some(saved(&path));
                            Outcome::Continue
                        })
                    }
                    Command::Rename(ref path, ref name) => saves::rename(path, name).map(|to| {
                        if files.current.as_deref() == Some(path.as_path()) {
                            files.current = Some(to.clone());
                        }
                        if let Some(browser) = menu.as_mut().and_then(|open| open.saves.as_mut()) {
                            let slots = saves::list(&saves::folder(dir), &data);
                            browser.renamed(slots, path, &to);
                        }
                        Outcome::Continue
                    }),
                    Command::Arrange(ref names) => {
                        saves::write_order(&saves::folder(dir), names).map(|()| Outcome::Continue)
                    }
                    Command::Overwrite(ref path) => files.save(&mut session, path).map(|()| {
                        notice = Some(saved(path));
                        Outcome::Continue
                    }),
                    Command::Load(ref path) => files
                        .load(&data, &mut session, path)
                        .map(|()| Outcome::Continue),
                    Command::Delete(ref path) => files.delete(path).map(|()| {
                        if let Some(browser) = menu.as_mut().and_then(|open| open.saves.as_mut()) {
                            let slots = saves::list(&saves::folder(dir), &data);
                            browser.refresh(slots, None, "Save deleted", false);
                        }
                        Outcome::Continue
                    }),
                    Command::FullScreen => {
                        let fullscreen = !host.fullscreen;
                        match canvas.window_mut().set_fullscreen(fullscreen) {
                            Ok(()) => {
                                host.fullscreen = fullscreen;
                                prefs.fullscreen = fullscreen;
                                prefs.write(dir).map(|()| Outcome::Continue)
                            }
                            Err(e) => Err(e.to_string()),
                        }
                    }
                    Command::SetDisplay(filter, whole) => {
                        (host.filter, host.integer_scaling) = (filter, whole);
                        (prefs.filter, prefs.integer_scaling) = (filter, whole);
                        prefs.write(dir).map(|()| Outcome::Continue)
                    }
                    Command::Controller => {
                        host.controller = !host.controller;
                        prefs.controller = host.controller;
                        prefs.write(dir).map(|()| Outcome::Continue)
                    }
                    Command::SetLevelColours(on) => {
                        host.level_colours = on;
                        data.level_colours = on;
                        prefs.level_colours = on;
                        prefs.write(dir).map(|()| Outcome::Continue)
                    }
                    Command::SetSmallPotions(on) => {
                        host.small_potions = on;
                        data.small_potions = on;
                        prefs.small_potions = on;
                        prefs.write(dir).map(|()| Outcome::Continue)
                    }
                    Command::Bindings => {
                        host.keys.write(&mut prefs);
                        host.buttons.write(&mut prefs);
                        prefs.write(dir).map(|()| Outcome::Continue)
                    }
                    Command::Challenge => {
                        session.challenge = !session.challenge;
                        prefs.challenge = session.challenge;
                        prefs.write(dir).map(|()| Outcome::Continue)
                    }
                    Command::Mute => {
                        host.muted = !host.muted;
                        prefs.muted = host.muted;
                        let text = if host.muted {
                            "Sound muted"
                        } else {
                            "Sound on"
                        };
                        notice = Some(Notice::new(text.into()));
                        chimes.hush();
                        if let Some(note) = note {
                            chimes.play(note, &prefs);
                        }
                        prefs.write(dir).map(|()| Outcome::Continue)
                    }
                    Command::MenuSounds => {
                        host.menu_sounds = !host.menu_sounds;
                        prefs.menu_sounds = host.menu_sounds;
                        // Turned on, its own press is the first one heard.
                        chimes.hush();
                        if let Some(note) = note {
                            chimes.play(note, &prefs);
                        }
                        prefs.write(dir).map(|()| Outcome::Continue)
                    }
                    Command::Map => {
                        close = true;
                        match DevMap::open(&data, &session, map_level, prefs.room_numbers) {
                            Ok(view) => {
                                map = Some(view);
                                Ok(Outcome::Continue)
                            }
                            Err(e) => Err(e),
                        }
                    }
                    // F3's switches last for the session and are never saved.
                    switch @ (Command::Peaceful | Command::God) => {
                        let mut cheats = session.game.cheats();
                        if switch == Command::Peaceful {
                            cheats.peaceful = !cheats.peaceful;
                        } else {
                            cheats.god = !cheats.god;
                        }
                        session.game.set_cheats(cheats);
                        Ok(Outcome::Continue)
                    }
                    Command::Cutscenes => {
                        let back = menu.as_ref().is_some_and(|open| open.page == Page::Menu);
                        viewer::open(&data, &mut covers, &mut prefs, dir, back).map(|page| {
                            menu.get_or_insert_with(|| GameMenu::new(Page::Cutscenes))
                                .show_viewer(page);
                            Outcome::Continue
                        })
                    }
                    Command::DevCutscenes => {
                        viewer::open_for_tools(&data, &mut covers).map(|page| {
                            menu.get_or_insert_with(|| GameMenu::new(Page::Tools))
                                .show_viewer(page);
                            Outcome::Continue
                        })
                    }
                    Command::Play(chapter) => {
                        let (sounds, music) = (session.sounds, session.music);
                        replay = Some(Replay::new(chapter, session.speed(), sounds, music));
                        Ok(Outcome::Continue)
                    }
                    Command::Gallery => {
                        let settings = ShotSettings::read(&prefs);
                        let back = menu.as_ref().is_some_and(|open| open.page == Page::Menu);
                        let gallery = Gallery::new(shots_folder(dir, &prefs), settings, back);
                        menu.get_or_insert_with(|| GameMenu::new(Page::Shots))
                            .show_gallery(gallery);
                        Ok(Outcome::Continue)
                    }
                    Command::Capture => {
                        let settings = ShotSettings::read(&prefs);
                        let shot = if settings.menus {
                            scene.clone()
                        } else {
                            Scene::plain(clean.clone())
                        };
                        let filter = if settings.filter {
                            shown_filter(&host, host.filter)
                        } else {
                            Filter::Original
                        };
                        writer.save(Job {
                            folder: shots_folder(dir, &prefs),
                            shot: Shot::Scene(shot),
                            scale: settings.scale,
                            filter,
                        });
                        Ok(Outcome::Continue)
                    }
                    Command::ShotFolder => {
                        let start = shots_folder(dir, &prefs);
                        match choose_folder(canvas.window(), &mut pump, &start) {
                            Ok(Some(folder)) => {
                                prefs.set("screenshot folder", &folder.to_string_lossy());
                                if let Some(gallery) =
                                    menu.as_mut().and_then(|open| open.gallery.as_mut())
                                {
                                    gallery.refresh(Some(folder), None, "");
                                }
                                prefs.write(dir).map(|()| Outcome::Continue)
                            }
                            Ok(None) => Ok(Outcome::Continue),
                            Err(e) => Err(e),
                        }
                    }
                    Command::Shots(settings) => {
                        settings.store(&mut prefs);
                        if let Err(error) = prefs.write(dir) {
                            log(dir, &error);
                            let gallery = menu.as_mut().and_then(|open| open.gallery.as_mut());
                            gallery.into_iter().for_each(Gallery::unsaved);
                        }
                        Ok(Outcome::Continue)
                    }
                    Command::Screenshots => {
                        let folder = shots_folder(dir, &prefs);
                        std::fs::create_dir_all(&folder)
                            .map_err(|e| format!("{}: {e}", folder.display()))
                            .and_then(|()| {
                                sdl3::url::open_url(&file_url(&folder)).map_err(|e| e.to_string())
                            })
                            .map(|()| Outcome::Continue)
                    }
                    Command::SetVolume(slider, level) => {
                        host.volumes[slider.index()] = level;
                        prefs.volumes = host.volumes;
                        if slider == Slider::Master && level > 0 {
                            host.muted = false;
                            prefs.muted = false;
                        }
                        let gain = heard_at(slider, &prefs, &session);
                        // One just taken hold of starts its sample below.
                        if menu.as_ref().is_none_or(|open| open.held().is_none()) {
                            chimes.key(slider, gain, &data);
                        } else if grabbed.is_none() {
                            chimes.drag(slider, gain, &data);
                        }
                        prefs.write(dir).map(|()| Outcome::Continue)
                    }
                    _ => files.command(&action, &data, &mut session),
                };
                match outcome {
                    Ok(Outcome::Quit) => return Ok(()),
                    Ok(Outcome::ResetAudio) => {
                        if let Some(stream) = &stream {
                            prime_audio(stream)?;
                        }
                    }
                    Err(message) => {
                        close = false;
                        report(canvas.window(), &message);
                    }
                    Ok(Outcome::Continue) => (),
                }
                if close {
                    menu = None;
                }
                if let Some(stream) = &stream
                    && ((!stopped && !session.paused) || film_sound)
                {
                    stream.resume()?;
                }
                last = ticks(start);
                pending = Input::default();
            }
            if let Some(slider) = grabbed {
                let gain = heard_at(slider, &prefs, &session);
                chimes.volume(slider, true, gain, &data);
            }
            dirty = true;
        }
        if menu.is_none() && map.is_none() {
            hovered = None;
            chimes.stop();
        }
        if chimes.due() && !repeat.holding() && !volume_key_held(&pump) {
            let gain = heard_at(Slider::Sound, &prefs, &session);
            chimes.volume(Slider::Sound, true, gain, &data);
        }

        // Coming back to the window should not drop the player into a jump
        // or a fight. The game's own dialogs have given the focus back by
        // now; any other change pauses until the player resumes.
        // Unplugging the controller in use pauses in the same way.
        if (!focus || std::mem::take(&mut unplugged))
            && !session.paused
            && Command::Pause.enabled(&session)
        {
            if session.toggle_pause()
                && let Some(stream) = &stream
            {
                prime_audio(stream)?;
            }
            dirty = true;
        }
        if let Some(film) = replay.as_mut().filter(|_| !focus) {
            film.paused = true;
        }
        let freeze = !focus || menu.is_some() || session.paused || map.is_some();
        let clicked = match &pads {
            Some(pads) if host.controller => pads.clicked(),
            _ => Vec::new(),
        };
        let ready = !freeze && Command::Restart.enabled(&session);
        let bar = restart.update(clicked, ready, Instant::now());
        dirty |= bar != restart_bar;
        restart_bar = bar;
        if bar == Some(100) {
            if let Err(e) = files.command(&Command::Restart, &data, &mut session) {
                report(canvas.window(), &e);
            }
            restart_bar = None;
            pending = Input::default();
            flash = None;
        }
        if freeze != stopped {
            stopped = freeze;
            pending = Input::default();
            if let Some(stream) = &stream {
                if stopped {
                    stream.pause()?;
                } else {
                    stream.resume()?;
                }
            }
            dirty = true;
        }
        if let Some(press) = carried {
            press.latch(&mut pending, &host.keys, &host.buttons);
        }
        let now = ticks(start);
        let count = if smoke {
            1
        } else {
            now.saturating_sub(last).min(5)
        };
        last = now;
        if !stopped {
            for _ in 0..count {
                dirty |= flash.take().is_some();
                let down = keys_down(&pump, &held_shift);
                let mut input = keys(&down, pending, &host.keys, &mut spent_keys);
                if host.controller
                    && let Some(pads) = pads.as_mut()
                {
                    input = pads.held(input, &host.buttons, &mut spent_pads);
                }
                if session.tick(&data, input)? {
                    pending = Input::default();
                    dirty = true;
                    if matches!(session.mode, Mode::Playing | Mode::Demo) {
                        flash = session.game.flash_colour();
                    }
                }
                // Scenes wait for cues to finish even if the device could
                // not open and the player later enabled sound in the menu.
                let mut samples = [0.0; SAMPLES_PER_TICK];
                session.mixer.mix_at(&data, prefs.gains(), &mut samples);
                if smoke {
                    has_audio |= samples.iter().any(|&v| v != 0.0);
                }
                if let Some(stream) = &stream {
                    backlog.queue(stream, &samples)?;
                }
                if smoke {
                    smoke_ticks += 1;
                    if smoke_ticks == 180 {
                        session.skip(&data)?;
                    }
                    if smoke_ticks == 480 {
                        if !has_audio || session.game.steps != 50 {
                            return Err(
                                "The opening did not produce the expected picture and sound".into(),
                            );
                        }
                        println!("Rendered the opening and 50 game steps with audio.");
                        return Ok(());
                    }
                }
            }
        }
        // A replay runs on its own clock over the frozen game. Its sound
        // takes the stream while it plays and leaves nothing behind.
        let playing = replay.as_ref().is_some_and(Replay::playing);
        if playing != film_sound {
            film_sound = playing;
            if let Some(stream) = &stream {
                prime_audio(stream)?;
                if playing {
                    stream.resume()?;
                } else if stopped {
                    stream.pause()?;
                }
            }
        }
        if let Some(film) = replay.as_mut().filter(|film| film.playing()) {
            dirty |= count > 0;
            let mut done = false;
            for _ in 0..count {
                done = film.tick(&data)?;
                let mut samples = [0.0; SAMPLES_PER_TICK];
                film.mixer.mix_at(&data, prefs.gains(), &mut samples);
                if let Some(stream) = &stream {
                    backlog.queue(stream, &samples)?;
                }
                if done {
                    break;
                }
            }
            if done {
                replay = None;
                dirty = true;
            }
        }
        if !smoke && let Err(e) = viewer::keep(&mut prefs, dir, session.chapters) {
            report(canvas.window(), &e);
        }
        // Screenshots are written away from here, so that a large one never
        // holds up the game. As in the PoP2 port, the screenshots page shows
        // the new one itself; elsewhere a toast names it.
        while let Some(saved) = writer.saved() {
            if let Err(error) = &saved {
                log(dir, error);
            }
            match menu.as_mut().and_then(|open| open.gallery.as_mut()) {
                Some(gallery) => match &saved {
                    Ok(name) => gallery.refresh(None, Some(name), &format!("Saved {name}")),
                    Err(error) => gallery.fail(error),
                },
                None => notice = Some(Notice::toast(shot_toast(&saved))),
            }
            dirty = true;
        }
        if let Some(open) = &mut menu {
            dirty |= open.animate(Instant::now());
            if open.opens_chapter() {
                chimes.play(Note::Reveal, &prefs);
            }
            // The drawn keyboard and controller light what is held.
            if open.follows() {
                let pads = pads.as_ref().filter(|_| host.controller);
                let held = if focus {
                    let down = keys_down(&pump, &held_shift);
                    held_now(down, keyboard.mod_state(), pads)
                } else {
                    Held::default()
                };
                dirty |= open.controls.follow(held, &host);
            }
        }
        // A direction held on a controller moves through a menu again and
        // again, as a held key does.
        let steering = typing || menu.is_some() || map.is_some() || session.prompt();
        let previewing = menu.as_ref().is_some_and(|open| open.preview.is_some());
        match &pads {
            Some(pads) if steering && !previewing && host.controller && focus => {
                if let Some(button) = repeat.due(Instant::now(), |b| pads.holds(b)) {
                    if typing {
                        pad::name_button(button, &mut session.name, NAME_LIMIT);
                        dirty = true;
                    } else if let Some(open) = menu.as_mut().filter(|open| open.naming()) {
                        // Only the D-pad writes again; a held A or B does
                        // not answer twice.
                        if pad::writes(button) {
                            open.pad_name(button);
                            dirty = true;
                        }
                    } else if let Some(key) = pad_key(menu.as_ref(), button) {
                        push_key(&events, canvas.window().id(), key)?;
                    }
                }
            }
            _ => repeat.stop(),
        }
        let needed = !focus || typing || menu.is_some() || session.prompt() || map.is_some();
        if let Some(shown) = pointer.update(needed, Instant::now()) {
            mouse.show_cursor(shown);
        }
        // Names are typed for the Hall of Fame and for a new save.
        typing = session.mode == Mode::EnterName;
        let naming = menu.as_ref().is_some_and(GameMenu::naming);
        if text_input != (typing || naming) {
            text_input = typing || naming;
            if text_input {
                video.text_input().start(canvas.window());
            } else {
                video.text_input().stop(canvas.window());
            }
        }
        if notice.as_ref().is_some_and(|n| n.expired(Instant::now())) {
            notice = None;
            dirty = true;
        }
        if dirty && let Some(view) = &map {
            painter.draw(&mut canvas, view, &menu_font)?;
            if let Some(tube) = tube::of(shown_filter(&host, host.filter)) {
                let (mut pixels, size) = read_back(&canvas)?;
                let lines = view.down((size.0 as u32, size.1 as u32));
                tube::cover(&mut pixels, size.0, tube, lines);
                let seen = upload(&creator, &mut map_lit, &pixels, size, Area::all(size))?;
                canvas.copy(seen, None, None)?;
            }
            if !canvas.present() {
                return Err(sdl3::get_error().into());
            }
            dirty = false;
        }
        if dirty {
            if let Some(film) = &replay {
                film.render(&data, &mut screen);
            } else if let Some(colour) = flash.filter(|_| !stopped) {
                // The Mac briefly changes the background of the picture
                // already on screen before displaying the next pose.
                screen.palette[2] = screen.palette[colour];
            } else {
                // Under a menu the strip says nothing of the game's, nor
                // beside a notice of the window's there, as in the PoP2 port.
                session.quiet_strip = menu.is_some()
                    || restart_bar.is_some()
                    || notice.as_ref().is_some_and(|notice| !notice.toast);
                session.render(&data, &mut screen);
            }
            screen.rgb(&mut clean);
            // In a window wide enough the saves, screenshots and cutscenes
            // pages are wider, over a picture as wide as the window, as in
            // the PoP2 port.
            let window = canvas.output_size()?;
            let units = window_units(window);
            let wide = menu
                .as_mut()
                .filter(|_| replay.is_none())
                .and_then(|open| open.lay_out(units as i32));
            // Pages that can be wide keep their own layout at any size.
            let own = menu.as_ref().is_some_and(GameMenu::own_layout) && replay.is_none();
            let tried = menu.as_ref().and_then(|open| open.preview);
            let (filter, whole) = tried.unwrap_or((host.filter, host.integer_scaling));
            let (spread, shift) = wide.unwrap_or_default();
            place = Place {
                units: if wide.is_some() { units } else { WIDTH },
                shift,
                own,
                whole,
                filter,
            };
            let frame = place.game(window);
            host.picture = (frame.width, frame.height);
            scene.game.copy_from_slice(&clean);
            let mut page = if own {
                let sheet = scene.page.get_or_insert_default();
                sheet.clear(place.units);
                let width = WIDTH as i32 + spread;
                Canvas::over(sheet, shift, width, &menu_font, &data.font)
            } else {
                scene.page = None;
                Canvas::new(&mut scene.game, &menu_font, &data.font)
            };
            if let Some(film) = &replay {
                if film.paused {
                    viewer::paused(&mut page);
                }
            } else if let Some(open) = &menu {
                let view = View {
                    session: &session,
                    host: &host,
                };
                page.theme = menu_frames.for_session(&data, &session);
                open.render(&mut page, &view);
                page.theme = None;
            }
            if let Some(notice) = &notice {
                if notice.toast {
                    menu::toast(&mut page, &notice.text);
                } else if restart_bar.is_none() && (menu.is_none() || replay.is_some()) {
                    // In the strip, in the game's own words' place and
                    // colour; a menu hides it, as in the PoP2 port.
                    menu::strip_notice(&mut page, &notice.text, data.palette[0]);
                }
            }
            if let Some(percent) = restart_bar {
                menu::restart_bar(&mut page, percent, data.palette[0]);
            }
            // The D-pad writes the Hall of Fame's name and a save's alike.
            if (typing || naming) && host.controller && host.pad_name.is_some() {
                menu::name_hint(&mut page, host.pad_style);
            }
            scene.overlays = page.take_overlays();
            present(&mut canvas, &scene, place)?;
            // The Display page says at once that a filter did not come up.
            dirty = no_tubes.get() != host.no_tubes;
            host.no_tubes = no_tubes.get();
        }
        if !smoke {
            // A replay draws every frame, as the game does.
            let moving = menu.as_ref().is_some_and(GameMenu::moving);
            let stopped = stopped && !film_sound && !moving;
            std::thread::sleep(Duration::from_millis(if stopped { 16 } else { 4 }));
        }
    }
}

/// What the menus make of the pointer, as in the PoP2 port: a press, or a
/// move onto something else that can be pressed. A slider is heard by itself.
fn pointer_note(click: bool, from: Option<Target>, to: Option<Target>) -> Option<Note> {
    let target = to?;
    if click {
        (target.answers != Answers::Drag).then_some(Note::Click)
    } else {
        (to != from).then_some(Note::Hover)
    }
}

/// The same for a key, from what it found chosen and what it left so.
fn key_note(key: Keycode, before: Option<Target>, after: Option<Target>) -> Option<Note> {
    match key {
        Keycode::Return | Keycode::KpEnter | Keycode::Space => {
            (before?.answers == Answers::Press).then_some(Note::Click)
        }
        Keycode::F3 => Some(Note::Click),
        Keycode::Up
        | Keycode::Down
        | Keycode::Left
        | Keycode::Right
        | Keycode::Tab
        | Keycode::Home
        | Keycode::End
        | Keycode::PageUp
        | Keycode::PageDown => (after.is_some() && after != before).then_some(Note::Hover),
        _ => None,
    }
}

/// How loud a volume's sample plays, as the game would play it now.
fn heard_at(slider: Slider, prefs: &Preferences, session: &Session) -> f32 {
    menu_sound::loudness(slider, prefs, (session.sounds, session.music))
}

/// Whether a key that sets a volume is down.
fn volume_key_held(pump: &sdl3::EventPump) -> bool {
    let keyboard = pump.keyboard_state();
    [
        Scancode::Left,
        Scancode::Right,
        Scancode::Home,
        Scancode::End,
    ]
    .into_iter()
    .any(|code| keyboard.is_scancode_pressed(code))
}

/// How a texture changes size on its way to the window.
fn scale_mode(texture: &mut Texture, mode: SDL_ScaleMode) {
    // SAFETY: the texture is alive and belongs to the window's renderer.
    unsafe {
        sdl3::sys::render::SDL_SetTextureScaleMode(texture.raw(), mode);
    }
}

/// How the plain picture changes size: each game pixel the nearest whole
/// screen pixels, or all of one size with only their edges blended, which is
/// what the PoP2 port calls Sharp. A renderer that cannot blend them shows
/// the first, as one that cannot show a tube does.
fn plain_mode(filter: Filter) -> SDL_ScaleMode {
    if filter == Filter::Sharp {
        SDL_ScaleMode::PIXELART
    } else {
        SDL_ScaleMode::NEAREST
    }
}

/// The filter that shows when this one is chosen: a window that cannot take
/// a tube's picture keeps the plain one.
fn shown_filter(host: &Host, filter: Filter) -> Filter {
    if host.no_tubes && tube::of(filter).is_some() {
        Filter::Original
    } else {
        filter
    }
}

/// All of a frame, as the renderer takes it.
fn whole(frame: &Frame) -> sdl3::render::FRect {
    let (left, top) = (frame.left as f32, frame.top as f32);
    sdl3::render::FRect::new(left, top, frame.width as f32, frame.height as f32)
}

/// A finished picture, kept from one to the next so that only the part that
/// changes goes to the graphics card.
fn upload<'a, 't>(
    creator: &'a TextureCreator<WindowContext>,
    kept: &'t mut Option<Texture<'a>>,
    pixels: &[u8],
    (width, height): (usize, usize),
    changed: Area,
) -> Result<&'t Texture<'a>> {
    let mut changed = changed;
    let same = kept.take().filter(|texture| {
        let size = texture.query();
        (size.width as usize, size.height as usize) == (width, height)
    });
    let mut texture = match same {
        Some(texture) => texture,
        None => {
            changed = Area::all((width, height));
            let (w, h) = (width as u32, height as u32);
            let mut made = creator.create_texture_streaming(PixelFormat::RGBA32, w, h)?;
            made.set_blend_mode(sdl3::render::BlendMode::None);
            scale_mode(&mut made, SDL_ScaleMode::NEAREST);
            made
        }
    };
    if !changed.is_empty() {
        let (w, h) = (changed.width() as u32, changed.height() as u32);
        let part = sdl3::rect::Rect::new(changed.left, changed.top, w, h);
        let first = (changed.top as usize * width + changed.left as usize) * 4;
        texture.update(part, &pixels[first..], width * 4)?;
    }
    Ok(kept.insert(texture))
}

/// A page with a layout of its own, as a texture to lie over the game.
fn sheet_texture<'a, 't>(
    creator: &'a TextureCreator<WindowContext>,
    kept: &'t mut Option<Texture<'a>>,
    page: &Sheet,
) -> Result<&'t mut Texture<'a>> {
    let width = page.units as u32;
    let same = kept.take().filter(|texture| texture.query().width == width);
    let mut texture = match same {
        Some(texture) => texture,
        None => {
            let height = HEIGHT as u32;
            let made = creator.create_texture_streaming(PixelFormat::RGBA32, width, height)?;
            // Its colours are already as dark as it is clear.
            // SAFETY: the texture is alive and belongs to the window's renderer.
            unsafe {
                use sdl3::sys::{blendmode::SDL_BLENDMODE_BLEND_PREMULTIPLIED, render};
                render::SDL_SetTextureBlendMode(made.raw(), SDL_BLENDMODE_BLEND_PREMULTIPLIED);
            }
            made
        }
    };
    texture.update(None, &page.rgba(), page.units * 4)?;
    Ok(kept.insert(texture))
}

/// What the canvas draws on now, four bytes to a pixel, and its size.
fn read_back(canvas: &WindowCanvas) -> Result<(Vec<u8>, (usize, usize))> {
    let surface = canvas
        .read_pixels(None)?
        .convert_format(PixelFormat::RGBA32)?;
    let (width, height) = (surface.width() as usize, surface.height() as usize);
    let (pitch, stride) = (surface.pitch() as usize, width * 4);
    // Row by row: a byte at a time took 40 ms of a 4K window.
    let mut pixels = Vec::with_capacity(stride * height);
    surface.with_lock(|bytes| {
        for row in bytes.chunks(pitch).take(height) {
            pixels.extend_from_slice(&row[..stride]);
        }
    });
    Ok((pixels, (width, height)))
}

/// A page the renderer draws, away from the window at a size of its own.
fn drawn_apart(
    creator: &TextureCreator<WindowContext>,
    canvas: &mut WindowCanvas,
    (width, height): (usize, usize),
    draw: &mut dyn FnMut(&mut WindowCanvas) -> std::result::Result<(), String>,
) -> Result<Vec<u8>> {
    let (width, height) = (width as u32, height as u32);
    let mut page = creator.create_texture_target(PixelFormat::RGBA32, width, height)?;
    let mut pixels = Ok(Vec::new());
    canvas.with_texture_canvas(&mut page, |canvas| {
        pixels = match draw(canvas) {
            Ok(()) => read_back(canvas).map(|(pixels, _)| pixels),
            Err(error) => Err(error.into()),
        };
    })?;
    pixels
}

/// A photo's pixels as a texture, clear where a cut-out is.
fn photo_texture<'a>(
    creator: &'a TextureCreator<WindowContext>,
    photo: &Photo,
) -> Result<Texture<'a>> {
    let (width, height) = (photo.width as u32, photo.height as u32);
    let Some(mask) = &photo.mask else {
        let mut made = creator.create_texture_static(PixelFormat::RGB24, width, height)?;
        made.update(None, &photo.rgb, photo.width * 3)?;
        return Ok(made);
    };
    let mut made = creator.create_texture_static(PixelFormat::RGBA32, width, height)?;
    let rgba: Vec<u8> = photo
        .rgb
        .as_chunks::<3>()
        .0
        .iter()
        .zip(mask.iter())
        .flat_map(|(&[r, g, b], &a)| [r, g, b, a])
        .collect();
    made.update(None, &rgba, photo.width * 4)?;
    made.set_blend_mode(sdl3::render::BlendMode::Blend);
    Ok(made)
}

fn ticks(start: Instant) -> u64 {
    (start.elapsed().as_nanos() * 60 / 1_000_000_000) as u64
}

fn skip_scene(data: &GameData, session: &mut Session, files: &mut Files<'_>) -> Result<()> {
    let active = session.active();
    session.skip(data)?;
    if !active && session.mode == Mode::Playing {
        files.current = None;
    }
    Ok(())
}

/// Where screenshots go: the folder chosen on the F2 page, or Pictures.
fn shots_folder(dir: &Path, prefs: &Preferences) -> PathBuf {
    prefs
        .get("screenshot folder")
        .filter(|folder| !folder.is_empty())
        .map_or_else(|| screenshot_dir(dir), PathBuf::from)
}

/// What the toast says of a screenshot, in the PoP2 port's words.
fn shot_toast(saved: &std::result::Result<String, String>) -> String {
    match saved {
        // The lettering has no underscore; a name keeps spaces instead.
        Ok(name) => format!("Saved screenshot as {}", name.replace('_', " ")),
        Err(_) => "Could not save PNG. Check the screenshot folder.".into(),
    }
}

/// Say which save the game went to.
fn saved(path: &Path) -> Notice {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    Notice::new(format!("Saved {name}"))
}

/// The key a button stands for in the menu that is open, or in the map and
/// the game's own dialogs.
fn pad_key(menu: Option<&GameMenu>, button: Button) -> Option<(Keycode, Scancode)> {
    menu.map_or_else(|| pad::menu_key(button), |open| open.pad_key(button))
}

/// Everything the player holds down, for the Controls page.
fn held_now(keys: Vec<Scancode>, locks: Mod, pads: Option<&Pads>) -> Held {
    Held {
        keys,
        locks: [Mod::NUMMOD, Mod::CAPSMOD, Mod::SCROLLMOD].map(|lock| locks.contains(lock)),
        pad: pads.map(Pads::state).unwrap_or_default(),
    }
}

/// The keyboard that a controller's buttons seem to be typed on, which no
/// real one is.
const PAD_KEYBOARD: u32 = u32::MAX;

/// Hand a key to the menus as if it were typed, for a controller button.
fn push_key(
    events: &sdl3::EventSubsystem,
    window_id: u32,
    (keycode, scancode): (Keycode, Scancode),
) -> std::result::Result<(), sdl3::Error> {
    events.push_event(Event::KeyDown {
        timestamp: 0,
        window_id,
        keycode: Some(keycode),
        scancode: Some(scancode),
        keymod: Mod::NOMOD,
        repeat: false,
        which: PAD_KEYBOARD,
        raw: 0,
    })
}

/// The longest name the Hall of Fame keeps.
const NAME_LIMIT: usize = 20;

fn submit_score(
    session: &mut Session,
    prefs: &mut Preferences,
    dir: &Path,
) -> std::result::Result<(), String> {
    let mut updated = session.scores.clone();
    let name = session.name.trim().to_string();
    if !name.is_empty() && updated.insert(session.score()?)? {
        updated.write(&dir.join("HIGH"))?;
        session.scores = updated;
    }
    session.resume_victory();
    // A controller offers it again next time, as the PoP2 port does.
    if !name.is_empty() && prefs.get(LAST_NAME) != Some(name.as_str()) {
        prefs.set(LAST_NAME, &name);
        prefs.write(dir)?;
    }
    Ok(())
}

const LAST_NAME: &str = "last name";

/// A key does only what it was chosen for.
fn latch(input: &mut Input, key: Scancode, bound: &Keys) {
    if let Some(act) = bound.action(key) {
        act.hold(input);
    }
}

/// The pointer in output pixels, which differ from window coordinates on
/// high-density displays.
fn output_point(window: (u32, u32), output: (u32, u32), x: f32, y: f32) -> (f32, f32) {
    let ratio = |o: u32, w: u32| o as f32 / w.max(1) as f32;
    (x * ratio(output.0, window.0), y * ratio(output.1, window.1))
}

/// Events the map leaves to the window: quitting, the window itself,
/// controllers (their buttons come back as keys), full screen, mute and
/// screenshots.
pub(crate) fn passes_map(event: &Event) -> bool {
    match event {
        Event::KeyDown {
            keycode: Some(key),
            keymod,
            ..
        } => {
            (alt(*keymod) && matches!(*key, Keycode::Return | Keycode::T))
                || *key == Keycode::F8
                || shortcut(*key, *keymod) == Some(Command::Quit)
        }
        Event::Window {
            win_event: WindowEvent::MouseLeave,
            ..
        } => false,
        Event::Quit { .. }
        | Event::Window { .. }
        | Event::GamepadAdded { .. }
        | Event::GamepadRemoved { .. }
        | Event::GamepadButtonDown { .. } => true,
        _ => false,
    }
}

/// Where the page was last drawn.
#[derive(Clone, Copy)]
struct Place {
    /// The picture's width: the game's, or as wide as a wide window for a
    /// wide page.
    units: usize,
    /// The page's left edge in it.
    shift: i32,
    /// The page has a layout of its own: it fills the window, and the game
    /// keeps its place behind it.
    own: bool,
    /// The game in whole multiples of its own pixels.
    whole: bool,
    filter: Filter,
}

impl Default for Place {
    fn default() -> Self {
        Self {
            units: WIDTH,
            shift: 0,
            own: false,
            whole: false,
            filter: Filter::default(),
        }
    }
}

impl Place {
    /// The picture in a window of this many pixels.
    fn frame(self, window: (u32, u32)) -> Frame {
        Frame::new(window, self.units, self.whole && !self.own)
    }

    /// The game's own picture there, under the page if it is not in it.
    fn game(self, window: (u32, u32)) -> Frame {
        Frame::new(window, WIDTH, self.whole)
    }

    /// Where a point of the window, in its own coordinates, falls in the
    /// picture.
    fn point(self, canvas: &sdl3::render::WindowCanvas, x: f32, y: f32) -> Result<(i16, i16)> {
        let output = canvas.output_size()?;
        let (x, y) = output_point(canvas.window().size(), output, x, y);
        Ok(self.frame(output).point(x, y))
    }
}

/// How many units wide a picture as tall as the game's (400) is in a
/// window of this size: 640 in a window of the game's own shape.
fn window_units(size: (u32, u32)) -> usize {
    (size.0 as usize * HEIGHT / size.1.max(1) as usize).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_lasting_surplus_shortens_the_sound() {
        let mut backlog = Backlog::default();
        for tick in 1..=240 {
            // A device that takes large blocks empties the queue now and then.
            let queued = if tick % 7 == 0 { 100 } else { 2400 };
            assert_eq!(backlog.admit(queued), Some(false));
        }
        for _ in 1..120 {
            assert_eq!(backlog.admit(1000), Some(false));
        }
        assert_eq!(backlog.admit(1000), Some(true));
        for _ in 0..120 {
            assert_eq!(backlog.admit(1600), Some(true));
        }
        assert_eq!(backlog.admit(4800), None);
        for _ in 1..120 {
            backlog.admit(500);
        }
        assert_eq!(backlog.admit(500), Some(false));
    }

    #[test]
    fn a_shortened_tick_keeps_its_ends_and_its_shape() {
        let samples = std::array::from_fn(|i| i as f32);
        let short = shorten(&samples);
        assert_eq!(short.len(), 792);
        assert_eq!(short[0], 0.0);
        assert!((short[791] - 799.0).abs() < 1e-3);
        assert!(
            short
                .windows(2)
                .all(|w| (w[1] - w[0] - 799.0 / 791.0).abs() < 1e-3)
        );
    }

    #[test]
    fn command_keys_use_alt_as_in_the_pop2_port() {
        let alt = Mod::LALTMOD;
        assert_eq!(
            shortcut(Keycode::N, alt),
            Some(Command::Show(Page::Confirm))
        );
        assert_eq!(shortcut(Keycode::O, alt), Some(Command::Saves(false)));
        assert_eq!(shortcut(Keycode::L, alt), Some(Command::Saves(false)));
        assert_eq!(shortcut(Keycode::S, alt), Some(Command::Saves(true)));
        assert_eq!(shortcut(Keycode::Q, Mod::RALTMOD), Some(Command::Quit));
        assert_eq!(shortcut(Keycode::R, alt), Some(Command::Restart));
        assert_eq!(shortcut(Keycode::M, alt), Some(Command::Music));
        assert_eq!(
            shortcut(Keycode::P, alt),
            Some(Command::Show(Page::Options))
        );
        assert_eq!(
            shortcut(Keycode::K, alt),
            Some(Command::Show(Page::Controls))
        );
        assert_eq!(shortcut(Keycode::H, alt), Some(Command::Show(Page::Hall)));
        assert_eq!(shortcut(Keycode::C, alt), Some(Command::Cutscenes));
        assert_eq!(shortcut(Keycode::V, alt), Some(Command::Show(Page::About)));
        assert_eq!(shortcut(Keycode::S, Mod::NOMOD), None);
        // Ctrl is the sword now, and AltGr types characters.
        assert_eq!(shortcut(Keycode::S, Mod::LCTRLMOD), None);
        assert_eq!(shortcut(Keycode::Q, Mod::LCTRLMOD | Mod::RALTMOD), None);
        assert_eq!(shortcut(Keycode::P, Mod::LCTRLMOD | Mod::RALTMOD), None);
        if cfg!(target_os = "macos") {
            assert_eq!(shortcut(Keycode::Q, Mod::LGUIMOD), Some(Command::Quit));
            assert_eq!(shortcut(Keycode::R, Mod::LGUIMOD), None);
        }
    }

    #[test]
    fn scenes_skip_on_game_keys_and_not_on_the_ports_own() {
        use Scancode::*;
        let alt = Mod::LALTMOD;
        // The game's keyboard, Shift and Ctrl included, as in the Mac's KeyMap.
        for code in [Left, Up, Space, Return, A, LShift, RShift, LCtrl, F2, Kp5] {
            assert!(skips_scene(Some(code), Mod::NOMOD), "{code:?}");
        }
        // AltGr types a character rather than giving a command.
        assert!(skips_scene(Some(E), Mod::LCTRLMOD | Mod::RALTMOD));
        // Alt alone, Alt+Enter, Alt+T, Alt+F4 and Alt with a key of no command.
        for (code, keymod) in [
            (LAlt, alt),
            (RAlt, Mod::RALTMOD),
            (Return, alt),
            (T, alt),
            (F4, alt),
            (X, Mod::RALTMOD),
        ] {
            assert!(!skips_scene(Some(code), keymod), "Alt {code:?}");
        }
        // Command on the Mac, the Windows key elsewhere.
        for (code, keymod) in [(LGui, Mod::LGUIMOD), (Q, Mod::LGUIMOD), (Tab, Mod::RGUIMOD)] {
            assert!(!skips_scene(Some(code), keymod), "Gui {code:?}");
        }
        for code in [
            VolumeUp,
            VolumeDown,
            Mute,
            MediaPlayPause,
            MediaNextTrack,
            PrintScreen,
            Mode,
            Sleep,
            AcHome,
        ] {
            assert!(!skips_scene(Some(code), Mod::NOMOD), "{code:?}");
        }
    }

    #[test]
    fn ordinary_keys_and_buttons_end_a_pause_and_directions_go_on() {
        use Scancode::*;
        let buttons = Buttons::default();
        let resume = |code, keymod, keys: &Keys| resumes(Press::Key(code, keymod), keys, &buttons);
        let keys = Keys::default();
        for code in [Left, Right, Up, Down, Kp4, Kp9] {
            assert_eq!(resume(code, Mod::NOMOD, &keys), Some(true), "{code:?}");
        }
        assert_eq!(resume(Right, Mod::LSHIFTMOD, &keys), Some(true));
        assert_eq!(resume(Left, Mod::LCTRLMOD, &keys), Some(true));
        for code in [
            A, _0, Return, Backspace, Slash, Space, KpDivide, KpEnter, KpEquals,
        ] {
            assert_eq!(resume(code, Mod::NOMOD, &keys), Some(false), "{code:?}");
        }
        // Shift and Ctrl wait for the game, as in the PoP2 port.
        for code in [
            LShift,
            RShift,
            LCtrl,
            RCtrl,
            Kp0,
            KpPeriod,
            LAlt,
            LGui,
            CapsLock,
            NumLockClear,
            F5,
            Insert,
            Home,
            PageUp,
            Delete,
            End,
            PageDown,
            PrintScreen,
            Mute,
            VolumeUp,
            Application,
        ] {
            assert_eq!(resume(code, Mod::NOMOD, &keys), None, "{code:?}");
        }
        assert_eq!(resume(Left, Mod::LALTMOD, &keys), None);
        assert_eq!(resume(A, Mod::RGUIMOD, &keys), None);
        // Keys follow their bindings: a letter moved onto Left goes on, the
        // arrow it replaced only resumes, Grab on a letter waits and Shift,
        // left free, is still no ordinary key.
        let mut keys = Keys::default();
        assert!(keys.set(Act::Left, 0, A).is_ok());
        assert!(keys.set(Act::Grab, 0, G).is_ok());
        assert_eq!(resume(A, Mod::NOMOD, &keys), Some(true));
        assert_eq!(resume(Left, Mod::NOMOD, &keys), Some(false));
        assert_eq!(resume(G, Mod::NOMOD, &keys), None);
        assert_eq!(resume(LShift, Mod::NOMOD, &keys), None);
        // The forward jump only resumes, as it may face an edge.
        assert!(keys.set(Act::JumpForward, 0, J).is_ok());
        assert_eq!(resume(J, Mod::NOMOD, &keys), Some(false));
        // The D-pad, the stick (as its direction) and A or B go on; grab,
        // strike and buttons of no action wait.
        let keys = Keys::default();
        let pad = |pad| resumes(Press::Pad(pad), &keys, &buttons);
        for button in [
            Button::DPadLeft,
            Button::DPadRight,
            Button::DPadUp,
            Button::DPadDown,
            Button::South,
            Button::East,
        ] {
            assert_eq!(pad(Pad::Button(button)), Some(true), "{button:?}");
        }
        for button in [Button::West, Button::RightShoulder, Button::LeftStick] {
            assert_eq!(pad(Pad::Button(button)), None, "{button:?}");
        }
        assert_eq!(pad(Pad::RightTrigger), None);
        let mut buttons = Buttons::default();
        assert!(
            buttons
                .set(Act::JumpForward, 0, Pad::Button(Button::South))
                .is_ok()
        );
        assert!(buttons.set(Act::JumpLeft, 0, Pad::LeftTrigger).is_ok());
        let pad = |pad| resumes(Press::Pad(pad), &keys, &buttons);
        assert_eq!(pad(Pad::Button(Button::South)), Some(false));
        assert_eq!(pad(Pad::LeftTrigger), Some(true));
    }

    #[test]
    fn clicks_around_the_picture_leave_scenes_alone() {
        for (x, y) in [(0, 0), (320, 200), (639, 399)] {
            assert!(inside_game(x, y), "{x},{y}");
        }
        for (x, y) in [(-1, 200), (640, 200), (320, -1), (320, 400)] {
            assert!(!inside_game(x, y), "{x},{y}");
        }
    }

    #[test]
    fn the_keypads_diagonals_jump_and_its_zero_grabs() {
        let bound = Keys::default();
        let mut keys = Input::default();
        latch(&mut keys, Scancode::Kp7, &bound);
        latch(&mut keys, Scancode::Kp0, &bound);
        assert_eq!(
            keys,
            Input {
                jump: Some(Jump::Left),
                shift: true,
                ..Input::default()
            }
        );
        latch(&mut keys, Scancode::Kp9, &bound);
        assert_eq!(keys.jump, Some(Jump::Right));
        // Their keys can change like any other, and then they jump no more.
        let mut bound = bound;
        assert!(bound.set(Act::JumpLeft, 0, Scancode::U).is_ok());
        let mut keys = Input::default();
        latch(&mut keys, Scancode::Kp7, &bound);
        assert_eq!(keys, Input::default());
        latch(&mut keys, Scancode::U, &bound);
        assert_eq!(keys.jump, Some(Jump::Left));
        // So do the rest of it: cleared, they leave the Prince alone.
        let mut keys = Input::default();
        latch(&mut keys, Scancode::Kp1, &bound);
        assert!(keys.left);
        bound.clear(Act::Left, 2);
        let mut keys = Input::default();
        latch(&mut keys, Scancode::Kp1, &bound);
        assert_eq!(keys, Input::default());
    }

    #[test]
    fn letters_and_alt_leave_the_prince_alone() {
        let bound = Keys::default();
        let mut keys = Input::default();
        for key in [
            Scancode::S,
            Scancode::E,
            Scancode::R,
            Scancode::K,
            Scancode::LAlt,
        ] {
            latch(&mut keys, key, &bound);
        }
        assert_eq!(keys, Input::default());
        latch(&mut keys, Scancode::Left, &bound);
        latch(&mut keys, Scancode::LShift, &bound);
        assert!(keys.left && keys.shift && !keys.up);
    }

    #[test]
    fn menus_sound_for_a_press_and_for_a_move_onto_something_else() {
        let button = |item| Some(Target::new(0, item));
        let answers = |answers| {
            Some(Target {
                answers,
                ..Target::new(0, 9)
            })
        };
        let (slider, picture) = (answers(Answers::Drag), answers(Answers::Click));
        let (hover, click) = (Some(Note::Hover), Some(Note::Click));
        assert_eq!(pointer_note(false, None, button(1)), hover);
        assert_eq!(pointer_note(false, button(1), button(1)), None);
        assert_eq!(pointer_note(false, button(1), slider), hover);
        assert_eq!(pointer_note(false, button(1), None), None);
        assert_eq!(pointer_note(true, button(1), button(1)), click);
        assert_eq!(pointer_note(true, None, picture), click);
        assert_eq!(pointer_note(true, slider, slider), None);
        assert_eq!(pointer_note(true, None, None), None);
        for key in [Keycode::Return, Keycode::KpEnter, Keycode::Space] {
            assert_eq!(key_note(key, button(1), None), click);
            assert_eq!(key_note(key, None, button(1)), None);
            assert_eq!(key_note(key, slider, slider), None);
            assert_eq!(key_note(key, picture, picture), None);
        }
        assert_eq!(key_note(Keycode::Down, button(1), button(2)), hover);
        assert_eq!(key_note(Keycode::Down, None, button(2)), hover);
        // Onto a row that is off, or against the end of a line.
        assert_eq!(key_note(Keycode::Down, button(1), None), None);
        assert_eq!(key_note(Keycode::Left, button(1), button(1)), None);
        assert_eq!(key_note(Keycode::Escape, button(1), button(2)), None);
    }

    #[test]
    fn chosen_keys_move_and_the_keys_they_replace_stop() {
        let mut bound = Keys::default();
        assert!(bound.set(Act::Left, 0, Scancode::A).is_ok());
        assert!(bound.set(Act::Up, 1, Scancode::Kp4).is_ok());
        let mut keys = Input::default();
        latch(&mut keys, Scancode::Left, &bound);
        assert_eq!(keys, Input::default());
        latch(&mut keys, Scancode::A, &bound);
        latch(&mut keys, Scancode::Kp4, &bound);
        assert!(keys.left && keys.up && !keys.right);
        let mut keys = Input::default();
        latch(&mut keys, Scancode::RCtrl, &bound);
        assert!(keys.shift && keys.draw);
    }

    #[test]
    fn a_screenshot_toast_names_the_file_as_the_pop2_port_does() {
        assert_eq!(
            shot_toast(&Ok("PoP1_2026-12-18_18.15.37.png".into())),
            "Saved screenshot as PoP1 2026-12-18 18.15.37.png"
        );
        assert_eq!(
            shot_toast(&Err("denied".into())),
            "Could not save PNG. Check the screenshot folder."
        );
    }

    #[test]
    fn menu_coordinates_account_for_both_letterbox_directions() {
        let point = |window, output, x, y, place: Place| {
            let (x, y) = output_point(window, output, x, y);
            place.frame(output).point(x, y)
        };
        let fit = Place::default();
        let at = |window, x, y| point(window, window, x, y, fit);
        assert_eq!(at((1280, 800), 16., 40.), (8, 20));
        assert_eq!(at((640, 480), 16., 39.), (16, -1));
        assert_eq!(at((800, 400), 80., 5.), (0, 5));
        // A wide page's picture fills a 16:9 window.
        assert_eq!(window_units((1920, 1080)), 711);
        let wide = Place { units: 711, ..fit };
        assert_eq!(point((1920, 1080), (1920, 1080), 28., 27., wide), (10, 10));
        // Integer scaling counts the screen's pixels, two to each of the
        // window's own units on a Retina display.
        let whole = Place { whole: true, ..fit };
        assert_eq!(point((1440, 900), (2880, 1800), 80., 50., whole), (0, 0));
        assert_eq!(point((1440, 900), (2880, 1800), 79., 50., whole), (-1, 0));
        assert_eq!(point((1440, 900), (2880, 1800), 100., 70., whole), (10, 10));
    }
}
