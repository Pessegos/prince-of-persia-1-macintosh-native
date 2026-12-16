# Prince of Persia Macintosh Native

I'm rebuilding the 1992 Macintosh version of *Prince of Persia* in Rust for Linux, macOS and Windows. This is an early playable build of the 640 × 400 colour version.

## Playing

Download your platform's package from the **Artifacts** section of a successful [build](https://github.com/Pessegos/prince-of-persia-1-macintosh-native/actions/workflows/native.yml). Extract it and open the game.

On first launch, select your own Macintosh 1.0 disk image (`.hfs`) or Prince CD Collection image (`.iso`). The original game files aren't included.

Use the **arrow keys** to move, jump and climb. Hold **Shift** to step carefully or grab a ledge. Press it to pick up items or strike. **Esc** pauses the game and **Space** shows the time remaining. Move the pointer to the top of the window for the menus. **Game → DOS Speed** makes the Prince move at the faster pace of the PC version, the same one-byte change I used in my Mini vMac pack.

Controllers work too: the d-pad or left stick runs, **A** jumps, **B** crouches, **X** or the right trigger steps carefully and **Start** pauses. **Alt+Enter** switches to full screen, **Alt+T** mutes the sound and **F8** saves a screenshot to your Pictures folder. The other shortcuts use **Alt** too, as in my PoP2 port: **Alt+N** new game, **Alt+O** open, **Alt+S** save, **Alt+R** restart the level, **Alt+M** music, **Alt+P** and **Alt+K** the Options and Controls menus, **Alt+Q** quit. The **Options** menu holds these and the volume controls, lets you leave out the manual challenge and can give some levels the colours of DOS version 1.3.

The **Controls** menu has a few things I brought over from my PoP2 port. The first three are on by default. Holding **Up** while running keeps taking running jumps. **Ctrl** (or the left shoulder button) draws the sword while the Prince stands still, even with nobody around, and it stays out until you press **Down**. Pressing **Down** while the Prince puts his sword away after a fight no longer makes him crouch afterwards. **Early Running Jump**, off by default, changes what **Up** does just after the Prince starts to run. On the Mac and in DOS it still gives a standing jump for about a third of a second. With this option it only does so on the first frame of the run, as in my PoP2 port, and a later **Up** waits for the running jump. The menu can also let the Mac's letter keys (**S D F**, **J K L** and the keys above them) move the Prince, which is off by default.

**F3** opens the game map I use for testing. It shows every room of a level, and clicking one starts the level there.

## Building

With stable Rust, CMake and a C compiler installed, run `cargo build --release --locked`. The [build workflow](.github/workflows/native.yml) lists the Linux dependencies. Run `cargo test --locked` to test without the original game files.
