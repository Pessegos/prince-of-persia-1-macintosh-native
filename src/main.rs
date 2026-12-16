use pop1mac::{
    assets::{self, Assets},
    audio, graphics,
    level::Level,
};
use std::path::PathBuf;
use std::process::ExitCode;

const HELP: &str = "PoP1 Macintosh Native\n\nUsage: pop1mac [--data-dir DIR] import IMAGE\n       pop1mac [--data-dir DIR] check";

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
            for id in 0..=15 {
                Level::parse(assets.app.get(b"LEVL", id)?)?;
            }

            let mut sprites = 0;
            let mut sounds = 0;
            let color = &assets.color;
            graphics::palette(assets.app.get(b"clut", 2000)?)?;
            for (kind, id) in color.resources.keys() {
                if kind == b"SHPD" {
                    let bank = graphics::decode_bank(
                        color.data,
                        color.get(kind, *id)?,
                        color.get(b"SHPT", *id)?,
                    )?;
                    sprites += bank.iter().flatten().count();
                }
            }
            for ((kind, _), data) in &assets.app.resources {
                if kind == b"snd " || kind == b"csnd" {
                    audio::decode(*kind, data)?;
                    sounds += 1;
                }
            }
            let count: usize = [&assets.app, &assets.color, &assets.lc, &assets.monochrome]
                .iter()
                .map(|f| f.resources.len())
                .sum();
            println!(
                "Macintosh 1.0 verified. {count} resources, 16 level layouts, {sprites} colour sprites, {sounds} samples."
            );
        }
        (Some("--help" | "-h") | None, None, None) => println!("{HELP}"),
        _ => return Err(HELP.into()),
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
