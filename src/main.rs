// No console window behind the game on Windows. Commands typed in a
// terminal still print there (see `console`).
#![cfg_attr(
    all(windows, feature = "desktop", not(test)),
    windows_subsystem = "windows"
)]
#[cfg(feature = "desktop")]
mod bindings;
#[cfg(feature = "desktop")]
mod controls;
#[cfg(feature = "desktop")]
mod desktop;
#[cfg(feature = "desktop")]
mod devmap;
#[cfg(feature = "desktop")]
mod dialogs;
#[cfg(feature = "desktop")]
mod display;
#[cfg(feature = "desktop")]
mod drawn;
#[cfg(feature = "desktop")]
mod frames;
#[cfg(feature = "desktop")]
mod gallery;
#[cfg(feature = "desktop")]
mod host;
#[cfg(feature = "desktop")]
mod keypad;
#[cfg(feature = "desktop")]
mod menu;
#[cfg(feature = "desktop")]
mod menu_sound;
#[cfg(feature = "desktop")]
mod overlay;
#[cfg(feature = "desktop")]
mod pad;
#[cfg(feature = "desktop")]
mod pictures;
#[cfg(feature = "desktop")]
mod saves;
#[cfg(feature = "desktop")]
mod scene;
#[cfg(feature = "desktop")]
mod scroll;
#[cfg(feature = "desktop")]
mod tube;
#[cfg(feature = "desktop")]
mod ui;
#[cfg(feature = "desktop")]
mod viewer;

use pop1mac::{
    assets::{self, Assets},
    data::GameData,
};
use std::path::PathBuf;
use std::process::ExitCode;

const HELP: &str = "PoP1 Macintosh Native\n\nUsage: pop1mac [--data-dir DIR] [play | IMAGE]\n       pop1mac [--data-dir DIR] import IMAGE\n       pop1mac [--data-dir DIR] check";

fn run() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1).peekable();
    let dir = if args.next_if(|a| a == "--data-dir").is_some() {
        PathBuf::from(args.next().ok_or(HELP)?)
    } else {
        assets::data_dir()?
    };
    let command = args.next();
    match (
        command.as_deref().and_then(|a| a.to_str()),
        args.next(),
        args.next(),
    ) {
        (Some("import"), Some(image), None) => {
            assets::import(&PathBuf::from(image), &dir)?;
            println!("Imported Macintosh 1.0 into {}", dir.display());
        }
        (Some("check"), None, None) => {
            let bytes = assets::load(&dir)?;
            let assets = Assets::parse(&bytes)?;
            let data = GameData::decode(&assets)?;
            let sprites = data.sprite_count();
            let sounds = data.sounds.len();
            let count: usize = [&assets.app, &assets.color, &assets.lc, &assets.monochrome]
                .iter()
                .map(|f| f.resources.len())
                .sum();
            println!(
                "Macintosh 1.0 verified. {count} resources, 16 level layouts, {sprites} colour sprites, {sounds} samples."
            );
        }
        (Some("--help" | "-h"), None, None) => println!("{HELP}"),
        #[cfg(feature = "desktop")]
        (Some("--smoke"), None, None) => desktop::launch(&dir, None, true)?,
        #[cfg(feature = "desktop")]
        (Some("play") | None, None, None) => {
            desktop::report_panics(&dir);
            desktop::launch(&dir, None, false)?
        }
        #[cfg(feature = "desktop")]
        (Some(_), None, None)
            if command
                .as_ref()
                .is_some_and(|p| std::path::Path::new(p).is_file()) =>
        {
            desktop::report_panics(&dir);
            desktop::launch(&dir, command.as_deref().map(std::path::Path::new), false)?
        }
        _ => return Err(HELP.into()),
    }
    Ok(())
}

/// A windowed program starts without a console. When it is run from a
/// terminal and its output is not redirected, write to that terminal.
#[cfg(windows)]
fn console() {
    use std::ffi::c_void;
    type Handle = *mut c_void;
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
    const STD_ERROR_HANDLE: u32 = -12i32 as u32;
    const GENERIC_READ_WRITE: u32 = 0xC000_0000;
    const FILE_SHARE_READ_WRITE: u32 = 3;
    const OPEN_EXISTING: u32 = 3;
    unsafe extern "system" {
        fn AttachConsole(process: u32) -> i32;
        fn GetStdHandle(id: u32) -> Handle;
        fn SetStdHandle(id: u32, handle: Handle) -> i32;
        fn CreateFileW(
            name: *const u16,
            access: u32,
            share: u32,
            security: *mut c_void,
            disposition: u32,
            flags: u32,
            template: Handle,
        ) -> Handle;
    }
    let usable = |handle: Handle| !handle.is_null() && handle as isize != -1;
    // SAFETY: plain Win32 calls with valid arguments. The console handle is
    // kept for the life of the process.
    unsafe {
        if usable(GetStdHandle(STD_OUTPUT_HANDLE)) || AttachConsole(ATTACH_PARENT_PROCESS) == 0 {
            return;
        }
        let name: Vec<u16> = "CONOUT$\0".encode_utf16().collect();
        let handle = CreateFileW(
            name.as_ptr(),
            GENERIC_READ_WRITE,
            FILE_SHARE_READ_WRITE,
            std::ptr::null_mut(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        );
        if usable(handle) {
            SetStdHandle(STD_OUTPUT_HANDLE, handle);
            if !usable(GetStdHandle(STD_ERROR_HANDLE)) {
                SetStdHandle(STD_ERROR_HANDLE, handle);
            }
        }
    }
}

fn main() -> ExitCode {
    #[cfg(windows)]
    console();
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
