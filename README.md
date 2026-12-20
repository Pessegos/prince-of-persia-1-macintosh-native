# Prince of Persia Macintosh Native

I'm rebuilding the 1992 Macintosh version of *Prince of Persia* in Rust for Linux, macOS and Windows. This is an early playable build of the 640 × 400 colour version.

<br/>

I need to write a better read me, but basically the core gameplay is pretty much done. It was 100x times easier than PoP2 due to the available source code and different sources.<br/>I'm working on making the original gameplay more fluid, with cool toggles and features. Most noticeable one is probably being able to play in the DOS speed. The original speed feels like slowmo.
I'm also porting the PoP2 features for PoP1 to get both ports consistent.

<br/>

## Download & Play

Download the build for your system under **Assets** on the [latest release page](https://github.com/Pessegos/prince-of-persia-1-macintosh-native/releases/latest).

- **Windows** — Extract the `windows-x64` ZIP and run `pop1mac.exe`.
- **Linux** and **Steam Deck** — Extract the `linux-x86_64.tar.gz` archive and run `pop1mac`. On the Deck, add it to Steam as a non-Steam game to play in Game Mode.
- **macOS 11 or later** — Choose the `macos-arm64` ZIP for Apple silicon or `macos-x86_64` for Intel. Unzip it, move the app to Applications and open it. The app isn't notarised, so macOS refuses it the first time: go to **System Settings → Privacy & Security** and choose **Open Anyway**.

On first launch, select **one** disk image. You don't need to mount it. Both have the same Macintosh version of the game.

- **Macintosh + DOS (recommended)** — [`PRINCECD.ISO` (29.3 MB)](https://drive.google.com/file/d/1U5DZwSU4iS0_TsDeK4L2lkkdLI8YZNru/view) from the **Prince of Persia CD Collection**. It also gives the menus the lettering from *Prince of Persia 2*, and works with my PoP2 port too. On [PopUW](https://popuw.com/download2.html), look for **DOS and Macintosh 1 & 2**.
- **Macintosh only** — [`PoP1.hfs` (5 MB)](https://www.popot.org/get_the_games/software/PoP1.hfs) from [PoPOT](https://www.popot.org/get_the_games.php?game=1_Mac). Choose the single disk, not the two 1.2 MB ones.

The port accepts `.hfs`, `.hfv`, `.dsk`, `.img`, `.iso`, `.toast`, `.cdr` and uncompressed `.dmg` files containing the original Macintosh HFS volume. DiskCopy (`.image`, `.dc42`) and MacBinary (`.bin`) copies work too. If yours is inside a ZIP or another archive, extract it first. A DOS-only CD won't work.

The port doesn't include or automatically download the game files. Links to independent archives don't grant permission to redistribute their files.

<br/>

## Default Controls

| Key               | Controller        | Action                                         |
| ----------------- | ----------------- | ---------------------------------------------- |
| Left / Right      | D-pad, left stick | Run, turn or move in sword mode                |
| Up                | A, up             | Jump, climb or block with the sword            |
| Down              | B, down           | Crouch, descend or sheathe the sword           |
| Shift + Direction | RB/RT + direction | Careful step                                   |
| Shift             | RB, RT            | Hold onto ledges, pick up items, attack        |
| Ctrl              | X                 | Draw the sword or attack                       |
| Num 7 / Num 9     |                   | Jump left / jump right                         |
| Space             | Y                 | Show the time left                             |
| Esc               | View              | Pause the game                                 |
| F1                | Menu              | Game Menu                                      |
|                   | Hold LS + RS      | Restart the level                              |
| Alt + P           |                   | Options                                        |
| Alt + K           |                   | Controls                                       |
| Alt + C           |                   | Cutscene Viewer                                |
| Alt + T           |                   | Mute or unmute all audio                       |
| Alt + M           |                   | Toggle music                                   |
| Alt + Enter       |                   | Toggle fullscreen                              |
| F2                |                   | Screenshot Gallery                             |
| F3                |                   | Developer Tools                                |
| F8                |                   | Take a clean screenshot                        |
| Shift + F8        |                   | Take a screenshot with the menus and filter    |

These are the defaults. Keys and controller buttons can be changed in F1 > Controls, where a forward jump can also have a key or button of its own. PlayStation and Nintendo controllers use the same positions (for example, A is Cross on PlayStation).

The F1 menu also includes the rest of the shortcuts for starting or restarting a game, saving and loading, the Hall of Fame and version info. Audio, fullscreen, game speed and the other settings are in F1 > Options.

<br/>

## Development

The port is written in Rust, with the code in `src/`. To build it, you'll need stable Rust, CMake and a C compiler. The [build workflow](.github/workflows/native.yml) lists the extra packages for Linux.

```sh
cargo build --release --locked
cargo test --locked
```

The tests don't need the original game files.

<br/>

## License

Newly written port code is licensed under [MIT](LICENSE). Original game content is not covered by that license. Each download includes `THIRD-PARTY-NOTICES.txt` with the dependency licenses.
