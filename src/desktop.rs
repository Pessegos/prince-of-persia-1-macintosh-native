//! Window, keyboard and audio device. The game itself has no SDL dependencies.
use pop1mac::{
    assets::{self, Assets},
    control::Input,
    data::GameData,
    game::{Game, Status},
    screen::{HEIGHT, Screen, WIDTH},
    timing::Pacer,
};
use sdl3::{
    audio::{AudioFormat, AudioSpec, AudioStreamOwner},
    dialog::{DialogFileFilter, show_open_file_dialog},
    event::{Event, WindowEvent},
    keyboard::{Keycode, Mod, Scancode},
    messagebox::{MessageBoxFlag, show_simple_message_box},
    pixels::PixelFormat,
    render::ScaleMode,
    sys::render::SDL_RendererLogicalPresentation,
};
use std::{
    error::Error,
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant},
};

const TITLE: &str = "Prince of Persia";
const RATE: u32 = 48_000;
type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub fn launch(dir: &Path, image: Option<&Path>, smoke: bool) -> std::result::Result<(), String> {
    run(dir, image, smoke).map_err(|error| {
        let message = error.to_string();
        if !smoke {
            let _ = show_simple_message_box(MessageBoxFlag::ERROR, TITLE, &message, None);
        }
        message
    })
}

fn choose_image(
    window: &sdl3::video::Window,
    pump: &mut sdl3::EventPump,
) -> Result<Option<PathBuf>> {
    let (tx, rx) = mpsc::channel();
    show_open_file_dialog(
        &[
            DialogFileFilter {
                name: "Prince of Persia 1.0 for Macintosh",
                pattern: "hfs;iso;HFS;ISO",
            },
            DialogFileFilter {
                name: "All files",
                pattern: "*",
            },
        ],
        None::<PathBuf>,
        false,
        window,
        Box::new(move |files, _| {
            let _ = tx.send(
                files
                    .map(|paths| paths.into_iter().next())
                    .map_err(|e| e.to_string()),
            );
        }),
    )
    .map_err(|e| e.to_string())?;
    loop {
        if let Some(Event::Quit { .. }) = pump.wait_event_timeout(Duration::from_millis(20)) {
            return Ok(None);
        }
        match rx.try_recv() {
            Ok(paths) => return Ok(paths?),
            Err(mpsc::TryRecvError::Empty) => (),
            Err(e) => return Err(e.into()),
        }
    }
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
    stream.resume()?;
    Ok(stream)
}

fn keys(pump: &sdl3::EventPump) -> Input {
    let keyboard = pump.keyboard_state();
    let down = |code| keyboard.is_scancode_pressed(code);
    Input {
        left: down(Scancode::Left),
        right: down(Scancode::Right),
        up: down(Scancode::Up),
        down: down(Scancode::Down),
        shift: down(Scancode::LShift) || down(Scancode::RShift),
    }
}

fn run(dir: &Path, image: Option<&Path>, smoke: bool) -> Result<()> {
    let sdl = sdl3::init()?;
    let video = sdl.video()?;
    let mut pump = sdl.event_pump()?;
    let mut builder = video.window(TITLE, WIDTH as u32, HEIGHT as u32);
    builder.position_centered().resizable();
    if smoke {
        builder.hidden();
    }
    let window = builder.build()?;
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
    let mut present = |canvas: &mut sdl3::render::WindowCanvas, pixels: &[u8]| -> Result<()> {
        texture.update(None, pixels, WIDTH * 3)?;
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
            eprintln!("Audio unavailable: {e}");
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
        }
        pump.pump_events();
        let _ = keys(&pump);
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
        let Some(path) = choose_image(canvas.window(), &mut pump)? else {
            return Ok(());
        };
        assets::import(&path, dir)?;
    }

    let bytes = assets::load(dir)?;
    let data = GameData::decode(&Assets::parse(&bytes)?)?;
    let mut screen = Screen::new(data.palette);
    let mut game = Game::new(&data)?;
    let mut pacer = Pacer::default();
    let start = Instant::now();
    let mut paused = false;
    let mut dirty = true;
    let mut frame = 0;
    loop {
        let was_paused = paused;
        for event in pump.poll_iter() {
            match event {
                Event::Quit { .. }
                | Event::Window {
                    win_event: WindowEvent::CloseRequested,
                    ..
                } => return Ok(()),
                Event::Window {
                    win_event: WindowEvent::FocusLost,
                    ..
                } if !smoke => paused = true,
                Event::Window { .. } => dirty = true,
                Event::KeyDown {
                    keycode: Some(key),
                    keymod,
                    repeat: false,
                    ..
                } => {
                    let command = keymod
                        .intersects(Mod::LCTRLMOD | Mod::RCTRLMOD | Mod::LGUIMOD | Mod::RGUIMOD);
                    match key {
                        Keycode::Q if command => return Ok(()),
                        Keycode::N if command => {
                            game = Game::new(&data)?;
                            paused = false;
                        }
                        Keycode::R if command && !game.clock.expired() => {
                            game.retry(&data)?;
                            paused = false;
                        }
                        Keycode::Escape | Keycode::P => paused = !paused,
                        Keycode::Return | Keycode::Space if game.status == Status::Dead => {
                            game.retry(&data)?
                        }
                        Keycode::Return | Keycode::Space if game.status != Status::Playing => {
                            game = Game::new(&data)?
                        }
                        _ => (),
                    }
                    dirty = true;
                }
                _ => (),
            }
        }
        if was_paused != paused {
            if let Some(stream) = &stream {
                if paused {
                    stream.pause()?;
                } else {
                    stream.resume()?;
                }
            }
            dirty = true;
        }
        if !paused && (smoke || pacer.ready(start.elapsed(), game.player.sword)) {
            game.step(&data, keys(&pump))?;
            dirty = true;
            frame += 1;
        }
        if dirty {
            screen.render(&data, &game);
            screen.rgb(&mut pixels);
            present(&mut canvas, &pixels)?;
            dirty = false;
        }
        if smoke {
            if frame >= 50 {
                println!("Rendered {frame} game steps.");
                return Ok(());
            }
        } else {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
