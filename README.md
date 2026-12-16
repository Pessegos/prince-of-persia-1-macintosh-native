# Prince of Persia Macintosh Native

I'm rebuilding the 1992 Macintosh version of *Prince of Persia* in Rust for Linux, macOS and Windows. This is an early playable build of the 640 × 400 colour version.

## Playing

Download your platform's package from the **Artifacts** section of a successful [build](https://github.com/Pessegos/prince-of-persia-1-macintosh-native/actions/workflows/native.yml). Extract it and open the game.

On first launch, select your own Macintosh 1.0 disk image (`.hfs`) or Prince CD Collection image (`.iso`). The original game files aren't included.

Use the **arrow keys** to move, jump and climb. Hold **Shift** to step carefully or grab a ledge. Press it to pick up items or strike. **Esc** pauses the game and **Space** shows the time remaining. Move the pointer to the top of the window for the menus. **Game → DOS Speed** makes the Prince move at the faster pace of the PC version, the same one-byte change I used in my Mini vMac pack.

Controllers work too: the d-pad or left stick runs, **A** jumps, **B** crouches, **X** or the right trigger steps carefully and **Start** pauses. **Alt+Enter** switches to full screen, **Alt+T** mutes the sound and **F8** saves a screenshot to your Pictures folder. The **Options** menu holds these and the volume controls, lets you leave out the manual challenge and can give some levels the colours of DOS version 1.3.

**F3** opens the game map I use for testing. It shows every room of a level, and clicking one starts the level there.

## Building

With stable Rust, CMake and a C compiler installed, run `cargo build --release --locked`. The [build workflow](.github/workflows/native.yml) lists the Linux dependencies. Run `cargo test --locked` to test without the original game files.
