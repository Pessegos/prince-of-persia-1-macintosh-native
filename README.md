# Prince of Persia Macintosh Native

I'm working on a native Rust version of *Prince of Persia* for Linux, macOS and Windows. It uses the graphics, animation, levels, music and sound effects from your own copy of the 1992 Macintosh game.

I want it to feel like the Mac version I remember. Take a running jump, for example. You can press Up a little before the edge and the Prince will take his last few steps before jumping. I'm comparing those steps with the original game, right down to the frame when he can grab the ledge.

## Gameplay Status

This is an early playable build of the 640 × 400 colour version. I've played through Level 1 with a keyboard replay, picked up the sword, fought the guard and opened the exit. I'm still checking the rest of the game, including what happens between levels.

The opening sequence, title demonstration, music and sound effects are in place. You can save a game and come back to the start of the level, or to the checkpoint in Level 3.

## Download & Play

1. Open a successful [Native builds run](https://github.com/Pessegos/prince-of-persia-1-macintosh-native/actions/workflows/native.yml) and download the package for your system from **Artifacts**. GitHub requires you to sign in to download development builds.
2. Extract the archive and open **PoP1 Macintosh Native** on macOS, **pop1mac** on Linux or **pop1mac.exe** on Windows.
3. Choose your Macintosh 1.0 disk image (`.hfs`) or your Prince CD Collection image (`.iso`). You only need to do this once.
4. Press a key during the introduction to start a new game, or wait to watch the demonstration.

The package includes the native player. You'll need your own game files. I've tested a Macintosh 1.0 HFS image and the Macintosh side of the CD collection. Both contain the same game data. The importer leaves the disk image alone and checks the files before replacing an earlier import.

## Controls

| Key | Action |
| --- | --- |
| Left, Right | Run or turn around |
| Up | Jump, climb, go through an open exit or parry |
| Down | Crouch, climb down or put the sword away |
| Shift | Take a careful step, hold on to a ledge, pick something up or strike |
| Space | Show the time remaining |
| Esc | Pause or resume |
| Backspace | Show or hide the menu bar |
| F10 | Open the menus with the keyboard |

Move the pointer to the top of the window to see the menus. Use **File** to start, open or save a game. **Game** lets you restart the level, check the clock and switch music and sound effects on or off.

The shortcuts for New, Open, Save and Quit are Command with N, O, S and Q on macOS, or Ctrl with the same keys on Linux and Windows.

## Building from Source

I use stable Rust, Cargo, CMake and a native C compiler. Cargo builds SDL3 from source and links it into the executable. On Linux, the [build workflow](.github/workflows/native.yml) lists the development packages I use for the window and audio backends.

```sh
cargo build --release --locked
cargo test --locked
cargo run --release --locked
```

You can also import or check game files from a terminal.

```sh
pop1mac import "Prince of Persia.hfs"
pop1mac check
```

Use `--data-dir DIR` before the command to choose a different location for the import, preferences and high scores. The normal build and test suite work without a copy of the game.
