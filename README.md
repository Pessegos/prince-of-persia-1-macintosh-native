# Prince of Persia Macintosh Native

I'm rebuilding the 1992 Macintosh version of *Prince of Persia* in Rust for Linux, macOS and Windows. This is an early playable build of the 640 × 400 colour version.

## Playing

Download your platform's package from the **Artifacts** section of a successful [build](https://github.com/Pessegos/prince-of-persia-1-macintosh-native/actions/workflows/native.yml). Extract it and open the game.

On first launch, select your own Macintosh 1.0 disk image (`.hfs`) or Prince CD Collection image (`.iso`). The original game files aren't included.

Use the **arrow keys** to move, jump and climb. Hold **Shift** to step carefully or grab a ledge. Press it to pick up items or strike. **Esc** pauses the game and **Space** shows the time remaining. **F1** opens the game menu, as in my PoP2 port, to save and load, change the options or choose your own keys and controller buttons. **Options → Game speed → DOS** makes the Prince move at the faster pace of the PC version, the same one-byte change I used in my Mini vMac pack. Saved games keep the Mac's format, so the original game can open them too.

Controllers work too: the d-pad or left stick runs, **A** jumps, **B** crouches, **RB** or the right trigger steps carefully, **X** strikes, **Y** shows the time, **View** pauses and **Menu** opens the game menu. **Alt+Enter** switches to full screen, **Alt+T** mutes the sound and **F8** saves a screenshot to your Pictures folder. The other shortcuts use **Alt** too: **Alt+N** new game, **Alt+S** save, **Alt+O** load, **Alt+R** restart the level, **Alt+M** music, **Alt+P** options, **Alt+K** controls, **Alt+H** Hall of Fame, **Alt+Q** quit. The **Options** page holds the volume controls, lets you leave out the manual challenge and can give some levels the colours of DOS version 1.3.

The **Controls** page has a few things I brought over from my PoP2 port. The first three are on by default. Holding **Up** while running keeps taking running jumps. **Ctrl** (or **X**) draws the sword while the Prince stands still, even with nobody around, and it stays out until you press **Down**. Pressing **Down** while the Prince puts his sword away after a fight no longer makes him crouch afterwards. **Early running jump**, off by default, changes what **Up** does just after the Prince starts to run. On the Mac and in DOS it still gives a standing jump for about a third of a second. With this option it only does so on the first frame of the run, as in my PoP2 port, and a later **Up** waits for the running jump. The page can also let the Mac's letter keys (**S D F**, **J K L** and the keys above them) move the Prince, which is off by default.

**F3** opens the game map I use for testing. It shows every room of a level, and clicking one starts the level there.

## Building

With stable Rust, CMake and a C compiler installed, run `cargo build --release --locked`. The [build workflow](.github/workflows/native.yml) lists the Linux dependencies. Run `cargo test --locked` to test without the original game files.
