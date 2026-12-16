//! Window, keyboard and audio device. The game itself has no SDL dependencies.
use pop1mac::{
    assets::{self, Assets},
    control::Input,
    data::GameData,
    game::Status,
    mixer::RATE,
    preferences::Preferences,
    save::{HighScores, Options},
    screen::{HEIGHT, Screen, WIDTH},
    session::{Mode, Session},
    trial::Trial,
};
use sdl3::{
    audio::{AudioFormat, AudioSpec, AudioStreamOwner},
    event::{Event, WindowEvent},
    keyboard::{Keycode, Mod, Scancode},
    messagebox::{MessageBoxFlag, show_simple_message_box},
    mouse::MouseButton,
    pixels::PixelFormat,
    render::ScaleMode,
    sys::render::SDL_RendererLogicalPresentation,
};
use std::{
    error::Error,
    path::Path,
    time::{Duration, Instant},
};

use crate::{
    devmap::{self, DevMap},
    dialogs::{Files, Outcome, Pick, TITLE, choose, report},
    host::{
        Notice, Pointer, file_url, initial_scale, keep_aspect, log, save_screenshot,
        screenshot_dir, set_icon,
    },
    menu::{self, Command, Host, Menu, Slider},
    pad::{self, Pads},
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

/// Whether a click lands on the game's picture. The menu bar and the bars
/// around the picture belong to the port, as the Mac's menu bar and desktop
/// lie outside the game's window.
fn inside_game(x: i16, y: i16) -> bool {
    (0..WIDTH as i16).contains(&x) && (menu::ROW..HEIGHT as i16).contains(&y)
}

/// The port's command keys, Alt and a letter as in the PoP2 port. On macOS
/// Command still gives the Mac's own four.
fn shortcut(key: Keycode, modifiers: Mod) -> Option<Command> {
    let mac = cfg!(target_os = "macos") && modifiers.intersects(Mod::LGUIMOD | Mod::RGUIMOD);
    if !alt(modifiers) && !mac {
        return None;
    }
    match key {
        Keycode::N => Some(Command::New),
        Keycode::O | Keycode::L => Some(Command::Open),
        Keycode::S => Some(Command::Save),
        Keycode::Q => Some(Command::Quit),
        Keycode::R if !mac => Some(Command::Restart),
        Keycode::M if !mac => Some(Command::Music),
        Keycode::V if !mac => Some(Command::About),
        _ => None,
    }
}

/// The menus Alt+P and Alt+K open.
fn menu_shortcut(key: Keycode, modifiers: Mod) -> Option<&'static str> {
    if !alt(modifiers) {
        return None;
    }
    match key {
        Keycode::P => Some("Options"),
        Keycode::K => Some("Controls"),
        _ => None,
    }
}

fn keys(pump: &sdl3::EventPump, mut input: Input, letters: bool) -> Input {
    let keyboard = pump.keyboard_state();
    let held = |a, b| keyboard.is_scancode_pressed(a) || keyboard.is_scancode_pressed(b);
    if held(Scancode::LGui, Scancode::RGui) {
        return Input::default();
    }
    // Letters held with Alt are command keys.
    let letters = letters && !held(Scancode::LAlt, Scancode::RAlt);
    for code in keyboard.pressed_scancodes() {
        latch(&mut input, code, letters);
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
    builder.position_centered().resizable();
    if smoke {
        builder.hidden();
    }
    let mut window = builder.build()?;
    keep_aspect(&window);
    set_icon(&window);
    let mut host = Host {
        level_colours: prefs.level_colours,
        controller: prefs.controller,
        letter_keys: prefs.letter_keys,
        muted: prefs.muted,
        volumes: prefs.volumes,
        ..Host::default()
    };
    if prefs.fullscreen && window.set_fullscreen(true).is_ok() {
        host.fullscreen = true;
    }
    let mouse = sdl.mouse();
    let events = sdl.event()?;
    let mut pads = match sdl.gamepad() {
        Ok(subsystem) => Some(Pads::new(subsystem)),
        Err(e) => {
            log(dir, &format!("Controllers unavailable: {e}"));
            None
        }
    };
    let opened = Instant::now();
    let mut unplugged = false;
    let mut pointer = Pointer::new();
    let mut canvas = window.into_canvas();
    canvas.set_logical_size(
        WIDTH as u32,
        HEIGHT as u32,
        SDL_RendererLogicalPresentation::LETTERBOX,
    )?;
    let creator = canvas.texture_creator();
    let mut texture =
        creator.create_texture_streaming(PixelFormat::RGB24, WIDTH as u32, HEIGHT as u32)?;
    texture.set_scale_mode(ScaleMode::Nearest);
    let mut pixels = vec![0; WIDTH * HEIGHT * 3];
    // The picture as the game drew it, before menus and notices.
    let mut clean = pixels.clone();
    let mut present = |canvas: &mut sdl3::render::WindowCanvas, pixels: &[u8]| -> Result<()> {
        texture.update(None, pixels, WIDTH * 3)?;
        // Full screen bars stay black whatever the map drew last.
        canvas.set_draw_color(sdl3::pixels::Color::BLACK);
        canvas.clear();
        canvas.copy(&texture, None, None)?;
        if !canvas.present() {
            return Err(sdl3::get_error().into());
        }
        Ok(())
    };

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
        for (i, pixel) in pixels.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            pixel[i % 3] = 255;
        }
        present(&mut canvas, &pixels)?;
        if let Some(stream) = &stream {
            stream.put_data_f32(&[0.0; 480])?;
            stream.resume()?;
            stream.pause()?;
        }
        pump.pump_events();
        let _ = keys(&pump, Input::default(), false);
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
        let Some(path) = choose(canvas.window(), &mut pump, Pick::Image)? else {
            return Ok(());
        };
        assets::import(&path, dir)?;
    }

    let bytes = assets::load(dir)?;
    let mut data = GameData::decode(&Assets::parse(&bytes)?)?;
    data.level_colours = prefs.level_colours;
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
    session.game.extras = prefs.extras;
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
    let mut menu = Menu::default();
    // F3 opens the development map over the frozen game.
    let mut painter = devmap::Painter::new(&creator, &data.font);
    let mut map: Option<DevMap> = None;
    let mut map_level = 1;
    let mut dirty = true;
    let mut notice: Option<Notice> = None;
    let mut flash = None;
    let mut focus = true;
    let mut stopped = false;
    let mut typing = false;
    let mut pending = Input::default();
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
        while let Some(event) = pump.poll_event() {
            if let Some(view) = map.as_mut()
                && !passes_map(&event)
            {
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
                        view.pointer(&data.font, output, x, y, click)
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
                        repeat,
                        ..
                    } if !repeat
                        || matches!(
                            key,
                            Keycode::Left | Keycode::Right | Keycode::Up | Keycode::Down
                        ) =>
                    {
                        view.key(key)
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
                    Some(devmap::Action::Teleport(level, room)) => {
                        map_level = level;
                        let was_active = session.active();
                        match session.teleport(&data, level, room) {
                            Ok(()) => {
                                if !was_active {
                                    files.current = None;
                                }
                                map = None;
                                if let Some(stream) = &stream {
                                    prime_audio(stream)?;
                                }
                                last = ticks(start);
                                pending = Input::default();
                                flash = None;
                            }
                            Err(e) => report(canvas.window(), &e),
                        }
                    }
                }
                if map.is_none() {
                    painter.release();
                    canvas.set_logical_size(
                        WIDTH as u32,
                        HEIGHT as u32,
                        SDL_RendererLogicalPresentation::LETTERBOX,
                    )?;
                }
                dirty = true;
                continue;
            }
            let mut action = None;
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
                    menu.close();
                    pending = Input::default();
                }
                Event::Window {
                    win_event: WindowEvent::FocusGained,
                    ..
                } => focus = true,
                Event::Window { .. } => (),
                Event::GamepadAdded { which, .. } => {
                    // Controllers already plugged in are announced at launch.
                    if let Some(name) = pads.as_mut().and_then(|pads| pads.add(which))
                        && host.controller
                        && opened.elapsed() > Duration::from_secs(2)
                    {
                        notice = Some(Notice::new(format!("{name} connected")));
                    }
                }
                Event::GamepadRemoved { which, .. } => {
                    if pads.as_mut().is_some_and(|pads| pads.remove(which)) && host.controller {
                        notice = Some(Notice::new("Controller disconnected".into()));
                        unplugged = true;
                    }
                }
                Event::GamepadButtonDown { which, button, .. } if host.controller && !typing => {
                    pointer.hide();
                    if let Some(pads) = pads.as_mut() {
                        pads.used = Some(which);
                    }
                    let choosing = menu.active() || session.prompt() || map.is_some();
                    if let Some((keycode, scancode)) = pad::key_for(button, choosing) {
                        events.push_event(Event::KeyDown {
                            timestamp: 0,
                            window_id: canvas.window().id(),
                            keycode: Some(keycode),
                            scancode: Some(scancode),
                            keymod: Mod::NOMOD,
                            repeat: false,
                            which: 0,
                            raw: 0,
                        })?;
                    }
                    continue;
                }
                Event::MouseButtonDown { mouse_btn, .. } if mouse_btn != MouseButton::Left => {
                    continue;
                }
                Event::MouseButtonDown { x, y, .. } if typing => {
                    let (x, y) = logical_point(canvas.window().size(), x, y);
                    match session.name_button(x, y) {
                        Some(false) => session.resume_victory(),
                        Some(true) => {
                            if let Err(e) = submit_score(&mut session, dir) {
                                report(canvas.window(), &e);
                            }
                        }
                        None => (),
                    }
                }
                Event::MouseButtonDown { x, y, .. } if session.prompt() => {
                    let (x, y) = logical_point(canvas.window().size(), x, y);
                    if Trial::ok_button(x, y) {
                        session.dismiss();
                        pending = Input::default();
                    }
                }
                Event::KeyDown {
                    keycode: Some(Keycode::Return | Keycode::KpEnter),
                    repeat: false,
                    ..
                } if session.prompt() => {
                    session.dismiss();
                    pending = Input::default();
                }
                Event::TextInput { text, .. } if typing => {
                    let available = 20_usize.saturating_sub(session.name.chars().count());
                    session
                        .name
                        .extend(text.chars().filter(|c| !c.is_control()).take(available));
                }
                Event::MouseMotion { .. } if typing || session.prompt() => pointer.moved(),
                Event::MouseMotion { x, y, .. } | Event::MouseButtonDown { x, y, .. }
                    if !typing && !session.prompt() =>
                {
                    pointer.moved();
                    let (x, y) = logical_point(canvas.window().size(), x, y);
                    let click = matches!(event, Event::MouseButtonDown { .. });
                    let was_open = menu.active();
                    action = menu.pointer(&data.font, x, y, click);
                    if click
                        && !was_open
                        && !menu.active()
                        && inside_game(x, y)
                        && !session.paused
                        && session.mode != Mode::Playing
                    {
                        skip_scene(&data, &mut session, &mut files, stream.as_ref())?;
                    }
                }
                Event::KeyDown {
                    keycode: Some(key),
                    scancode,
                    keymod,
                    repeat: false,
                    ..
                } => {
                    let alt = alt(keymod);
                    if alt && key == Keycode::Return {
                        action = Some(Command::FullScreen);
                    } else if alt && key == Keycode::T && !typing {
                        action = Some(Command::Mute);
                    } else if key == Keycode::F8 {
                        // Shift+F8 keeps the menus and notices on screen.
                        let picture = if keymod.intersects(Mod::LSHIFTMOD | Mod::RSHIFTMOD) {
                            &mut pixels
                        } else {
                            &mut clean
                        };
                        notice = Some(screenshot(dir, picture));
                    } else if key == Keycode::F3 && !typing {
                        menu.close();
                        match DevMap::open(&data, &session, map_level, prefs.room_numbers) {
                            Ok(view) => {
                                canvas.set_logical_size(
                                    0,
                                    0,
                                    SDL_RendererLogicalPresentation::DISABLED,
                                )?;
                                map = Some(view);
                            }
                            Err(e) => report(canvas.window(), &e),
                        }
                    } else if typing {
                        match key {
                            Keycode::Backspace => {
                                session.name.pop();
                            }
                            Keycode::Escape => session.resume_victory(),
                            Keycode::Return | Keycode::KpEnter => {
                                if let Err(e) = submit_score(&mut session, dir) {
                                    report(canvas.window(), &e);
                                }
                            }
                            _ => (),
                        }
                    } else if let Some(command) = shortcut(key, keymod) {
                        action = Some(command);
                    } else if let Some(title) = menu_shortcut(key, keymod) {
                        if !session.prompt() {
                            menu.open(title);
                        }
                    } else if session.prompt() {
                        continue;
                    } else if menu.active() {
                        match key {
                            Keycode::Escape | Keycode::F10 => menu.close(),
                            Keycode::Up => menu.vertical(-1),
                            Keycode::Down => menu.vertical(1),
                            Keycode::Left | Keycode::Right => {
                                let step = if key == Keycode::Left { -1 } else { 1 };
                                action = menu.adjust(step, &host);
                                if action.is_none() {
                                    menu.horizontal(step);
                                }
                            }
                            Keycode::Return | Keycode::Space => action = menu.current(),
                            _ => (),
                        }
                    } else if key == Keycode::Backspace {
                        menu.toggle();
                    } else if key == Keycode::F10 {
                        menu.select();
                    } else if matches!(key, Keycode::Escape | Keycode::Grave) {
                        action = Some(Command::Pause);
                    } else if key == Keycode::Tab && !session.in_trial() {
                        if session.single_step(&data, keys(&pump, pending, host.letter_keys))?
                            && let Some(stream) = &stream
                        {
                            prime_audio(stream)?;
                        }
                        flash = None;
                        pending = Input::default();
                    } else if session.mode != Mode::Playing {
                        if !session.paused && skips_scene(scancode, keymod) {
                            skip_scene(&data, &mut session, &mut files, stream.as_ref())?;
                        }
                    } else if key == Keycode::Space
                        && (session.paused || session.game.status != Status::Dead)
                    {
                        action = Some(Command::Time);
                    } else if !session.paused {
                        if session.game.status == Status::Dead {
                            pending.shift = true;
                        } else if let Some(code) = scancode {
                            latch(&mut pending, code, host.letter_keys && !alt);
                        }
                    }
                }
                _ => continue,
            }
            if let Some(action) = action {
                if !matches!(action, Command::Volume(_) | Command::SetVolume(..)) {
                    menu.close();
                }
                if let Some(stream) = &stream {
                    stream.pause()?;
                }
                let outcome = match action {
                    _ if !action.enabled(&session) => Ok(Outcome::Continue),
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
                    Command::Controller => {
                        host.controller = !host.controller;
                        prefs.controller = host.controller;
                        prefs.write(dir).map(|()| Outcome::Continue)
                    }
                    Command::LevelColours => {
                        host.level_colours = !host.level_colours;
                        data.level_colours = host.level_colours;
                        prefs.level_colours = host.level_colours;
                        prefs.write(dir).map(|()| Outcome::Continue)
                    }
                    Command::LetterKeys => {
                        host.letter_keys = !host.letter_keys;
                        prefs.letter_keys = host.letter_keys;
                        prefs.write(dir).map(|()| Outcome::Continue)
                    }
                    Command::Challenge => {
                        session.challenge = !session.challenge;
                        prefs.challenge = session.challenge;
                        prefs.write(dir).map(|()| Outcome::Continue)
                    }
                    Command::HeldJumps
                    | Command::EarlyJump
                    | Command::QuietSheathe
                    | Command::FreeSword => {
                        let extras = &mut session.game.extras;
                        let flag = match action {
                            Command::HeldJumps => &mut extras.held_jumps,
                            Command::EarlyJump => &mut extras.early_run_jump,
                            Command::QuietSheathe => &mut extras.quiet_sheathe,
                            _ => &mut extras.free_sword,
                        };
                        *flag = !*flag;
                        prefs.extras = *extras;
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
                        prefs.write(dir).map(|()| Outcome::Continue)
                    }
                    Command::Screenshot => {
                        notice = Some(screenshot(dir, &mut clean));
                        Ok(Outcome::Continue)
                    }
                    Command::Screenshots => {
                        let folder = screenshot_dir(dir);
                        std::fs::create_dir_all(&folder)
                            .map_err(|e| format!("{}: {e}", folder.display()))
                            .and_then(|()| {
                                sdl3::url::open_url(&file_url(&folder)).map_err(|e| e.to_string())
                            })
                            .map(|()| Outcome::Continue)
                    }
                    Command::Volume(_) => Ok(Outcome::Continue),
                    Command::SetVolume(slider, level) => {
                        host.volumes[slider.index()] = level;
                        prefs.volumes = host.volumes;
                        if slider == Slider::Master && level > 0 {
                            host.muted = false;
                            prefs.muted = false;
                        }
                        prefs.write(dir).map(|()| Outcome::Continue)
                    }
                    _ => files.command(action, &data, &mut session, canvas.window(), &mut pump),
                };
                match outcome {
                    Ok(Outcome::Quit) => return Ok(()),
                    Ok(Outcome::ResetAudio) => {
                        if let Some(stream) = &stream {
                            prime_audio(stream)?;
                        }
                    }
                    Err(message) => report(canvas.window(), &message),
                    Ok(Outcome::Continue) => (),
                }
                if let Some(stream) = &stream
                    && !stopped
                    && !session.paused
                {
                    stream.resume()?;
                }
                last = ticks(start);
                pending = Input::default();
            }
            dirty = true;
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
        let freeze = !focus || menu.active() || session.paused || map.is_some();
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
                let mut input = keys(&pump, pending, host.letter_keys);
                if host.controller
                    && let Some(pads) = pads.as_mut()
                {
                    input = pads.held(input);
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
                let gain = prefs.gain(session.mixer.music_playing());
                session.mixer.mix(&data, &mut samples);
                if smoke {
                    has_audio |= samples.iter().any(|&v| v != 0.0);
                }
                if gain != 1.0 {
                    samples.iter_mut().for_each(|v| *v *= gain);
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
        let needed = !focus || typing || menu.active() || session.prompt() || map.is_some();
        if let Some(shown) = pointer.update(needed, Instant::now()) {
            mouse.show_cursor(shown);
        }
        let entering = session.mode == Mode::EnterName;
        if typing != entering {
            typing = entering;
            if typing {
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
            painter.draw(&mut canvas, view, &data.font)?;
            if !canvas.present() {
                return Err(sdl3::get_error().into());
            }
            dirty = false;
        }
        if dirty {
            if let Some(colour) = flash.filter(|_| !stopped) {
                // The Mac briefly changes the background of the picture
                // already on screen before displaying the next pose.
                screen.palette[2] = screen.palette[colour];
            } else {
                session.render(&data, &mut screen);
            }
            screen.rgb(&mut clean);
            menu.render(&mut screen, &data.font, &session, &host);
            if let Some(notice) = &notice {
                menu::notice(&mut screen, &data.font, &notice.text);
            }
            screen.rgb(&mut pixels);
            present(&mut canvas, &pixels)?;
            dirty = false;
        }
        if !smoke {
            std::thread::sleep(Duration::from_millis(if stopped { 16 } else { 4 }));
        }
    }
}

fn ticks(start: Instant) -> u64 {
    (start.elapsed().as_nanos() * 60 / 1_000_000_000) as u64
}

fn skip_scene(
    data: &GameData,
    session: &mut Session,
    files: &mut Files<'_>,
    stream: Option<&AudioStreamOwner>,
) -> Result<()> {
    let previous = session.mode;
    let active = session.active();
    session.skip(data)?;
    if !active && session.mode == Mode::Playing {
        files.current = None;
    }
    if previous != session.mode
        && let Some(stream) = stream
    {
        prime_audio(stream)?;
    }
    Ok(())
}

/// Save a picture and say where it went.
fn screenshot(dir: &Path, picture: &mut [u8]) -> Notice {
    Notice::new(match save_screenshot(&screenshot_dir(dir), picture) {
        Ok(name) => format!("Saved {name}"),
        Err(error) => {
            log(dir, &error);
            "The screenshot could not be saved".into()
        }
    })
}

fn submit_score(session: &mut Session, dir: &Path) -> std::result::Result<(), String> {
    let mut updated = session.scores.clone();
    if !session.name.trim().is_empty() && updated.insert(session.score()?)? {
        updated.write(&dir.join("HIGH"))?;
        session.scores = updated;
    }
    session.resume_victory();
    Ok(())
}

/// The arrows and keypad always move. The Mac's letter keys only when the
/// player asks for them in the Controls menu.
fn latch(input: &mut Input, key: Scancode, letters: bool) {
    use Scancode::*;
    match key {
        S | J | F | L | E | I | D | K | W | U | R | O if !letters => (),
        Left | S | J | Kp1 | Kp4 => input.left = true,
        Right | F | L | Kp3 | Kp6 => input.right = true,
        Up | E | I | Kp8 => input.up = true,
        Down | D | K | Kp2 | Kp5 => input.down = true,
        W | U | Kp7 => {
            input.up = true;
            input.left = true;
        }
        R | O | Kp9 => {
            input.up = true;
            input.right = true;
        }
        // Alt is left for the command keys, as in the PoP2 port.
        LShift | RShift | Kp0 => input.shift = true,
        // The Mac treats Control as Shift. The free sword also reads it.
        LCtrl | RCtrl => {
            input.shift = true;
            input.draw = true;
        }
        _ => (),
    }
}

/// The map follows the pointer in output pixels, which differ from window
/// coordinates on high-density displays.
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

fn logical_point(size: (u32, u32), x: f32, y: f32) -> (i16, i16) {
    let (w, h) = (size.0 as f32, size.1 as f32);
    let scale = (w / WIDTH as f32).min(h / HEIGHT as f32);
    let convert = |v: f32, size: f32, logical: usize| {
        ((v - (size - logical as f32 * scale) / 2.0) / scale).floor() as i16
    };
    (convert(x, w, WIDTH), convert(y, h, HEIGHT))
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
        assert_eq!(shortcut(Keycode::N, alt), Some(Command::New));
        assert_eq!(shortcut(Keycode::O, alt), Some(Command::Open));
        assert_eq!(shortcut(Keycode::L, alt), Some(Command::Open));
        assert_eq!(shortcut(Keycode::S, alt), Some(Command::Save));
        assert_eq!(shortcut(Keycode::Q, Mod::RALTMOD), Some(Command::Quit));
        assert_eq!(shortcut(Keycode::R, alt), Some(Command::Restart));
        assert_eq!(shortcut(Keycode::M, alt), Some(Command::Music));
        assert_eq!(shortcut(Keycode::V, alt), Some(Command::About));
        assert_eq!(menu_shortcut(Keycode::P, alt), Some("Options"));
        assert_eq!(menu_shortcut(Keycode::K, alt), Some("Controls"));
        assert_eq!(shortcut(Keycode::S, Mod::NOMOD), None);
        // Ctrl is the sword now, and AltGr types characters.
        assert_eq!(shortcut(Keycode::S, Mod::LCTRLMOD), None);
        assert_eq!(shortcut(Keycode::Q, Mod::LCTRLMOD | Mod::RALTMOD), None);
        assert_eq!(
            menu_shortcut(Keycode::P, Mod::LCTRLMOD | Mod::RALTMOD),
            None
        );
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
        for code in [Left, Up, Space, Return, A, LShift, RShift, LCtrl, F1, Kp5] {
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
    fn clicks_on_the_menu_bar_or_around_the_picture_leave_scenes_alone() {
        for (x, y) in [(0, menu::ROW), (320, 200), (639, 399)] {
            assert!(inside_game(x, y), "{x},{y}");
        }
        for (x, y) in [
            (600, 0),
            (320, menu::ROW - 1),
            (-1, 200),
            (640, 200),
            (320, 400),
        ] {
            assert!(!inside_game(x, y), "{x},{y}");
        }
    }

    #[test]
    fn diagonals_latch_both_axes_and_keypad_zero_grabs() {
        let mut keys = Input::default();
        latch(&mut keys, Scancode::Kp7, false);
        latch(&mut keys, Scancode::Kp0, false);
        assert_eq!(
            keys,
            Input {
                left: true,
                up: true,
                shift: true,
                ..Input::default()
            }
        );
        latch(&mut keys, Scancode::O, true);
        assert!(keys.left && keys.right && keys.up);
    }

    #[test]
    fn letters_and_alt_leave_the_prince_alone_by_default() {
        let mut keys = Input::default();
        for key in [
            Scancode::S,
            Scancode::E,
            Scancode::R,
            Scancode::K,
            Scancode::LAlt,
        ] {
            latch(&mut keys, key, false);
        }
        assert_eq!(keys, Input::default());
        latch(&mut keys, Scancode::Left, false);
        latch(&mut keys, Scancode::LShift, false);
        assert!(keys.left && keys.shift && !keys.up);
    }
    #[test]
    fn menu_coordinates_account_for_both_letterbox_directions() {
        assert_eq!(logical_point((1280, 800), 16., 40.), (8, 20));
        assert_eq!(logical_point((640, 480), 16., 39.), (16, -1));
        assert_eq!(logical_point((800, 400), 80., 5.), (0, 5));
    }
}
