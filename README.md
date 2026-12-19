# Prince of Persia Macintosh Native

I'm rebuilding the 1992 Macintosh version of *Prince of Persia* in Rust for Linux, macOS and Windows. This is an early playable build of the 640 × 400 colour version.

## Playing

Download the package for your system under **Assets** on the [latest release](https://github.com/Pessegos/prince-of-persia-1-macintosh-native/releases/latest).

- **Windows**: extract the `windows-x64` ZIP and run `pop1mac.exe`.
- **macOS 11 or later**: unzip `macos-arm64` for Apple silicon or `macos-x86_64` for Intel, then move the app to Applications and open it. The app isn't notarised, so macOS refuses it the first time: go to **System Settings → Privacy & Security** and choose **Open Anyway**.
- **Linux** and **Steam Deck**: extract the `linux-x86_64` archive and run `pop1mac`. On the Deck, add it to Steam as a non-Steam game to play in Game Mode.

On first launch, select your own Macintosh 1.0 disk image (`.hfs`) or Prince CD Collection image (`.iso`). DiskCopy and MacBinary copies work too. The original game files aren't included.

Use the **arrow keys** to move, jump and climb. Hold **Shift** to step carefully or grab a ledge. Press it to pick up items or strike. **Esc** pauses the game and **Space** shows the time remaining. **F1** opens the game menu, as in my PoP2 port, to save and load, change the options or choose your own keys and controller buttons. There you can also give a jump forward, left or right a button or key of its own; **7** and **9** on the keypad already jump left and right. The **Controls** page draws the keyboard and the controller from my PoP2 port and lights what you press. The Prince moves at the faster pace of the PC version, the same one-byte change I used in my Mini vMac pack. **Options → Game speed → Macintosh** brings back the original pace. Saved games keep the Mac's format, so the original game can open them too.

Controllers work too: the d-pad or left stick runs, **A** jumps, **B** crouches, **RB** or the right trigger steps carefully, **X** strikes, **Y** shows the time, **View** pauses and **Menu** opens the game menu. Holding both sticks in restarts the level. **Alt+Enter** switches to full screen, **Alt+T** mutes the sound and **F8** saves a screenshot to your Pictures folder, and **F2** shows the screenshots you have taken. The other shortcuts use **Alt** too: **Alt+N** new game, **Alt+S** save, **Alt+O** load, **Alt+R** restart the level, **Alt+M** music, **Alt+P** options, **Alt+K** controls, **Alt+H** Hall of Fame, **Alt+Q** quit. The **Options** page holds the volume controls, lets you turn off the copy protection and can give some levels the colours of DOS versions 1.3 and 1.4. **Potion size → Proportional** makes the potions smaller next to the Prince, closer to how they look in *Prince of Persia 2*. The menus have the same quiet sounds as my PoP2 port, which **Sound settings** can turn off.

A few things are brought over from my PoP2 port and are always on. Holding **Up** while running keeps taking running jumps, and **Up** just after the Prince starts to run waits for the running jump. A jump, a careful step or a climb leads straight into the next move, without the moment the Prince used to stand still in between, and the sword and the careful step answer at once. **Ctrl** (or **X**) draws the sword while the Prince stands still, even with nobody around, and it stays out until you press **Down**. Pressing **Down** while the Prince puts his sword away after a fight no longer makes him crouch afterwards.

**F3** opens the developer tools I use for testing. Their map shows every room of a level, and clicking one starts the level there. **Peaceful** sets the guards aside, and in **God mode** nothing takes the Prince's life: there **K** defeats the guard in the room, **+** and **-** change the time by a minute and **Alt+Shift+T** adds a life. Both last until you quit.

## Building

With stable Rust, CMake and a C compiler installed, run `cargo build --release --locked`. The [build workflow](.github/workflows/native.yml) lists the Linux dependencies. Run `cargo test --locked` to test without the original game files.

## License

The port's code is under the [MIT License](LICENSE). It doesn't cover *Prince of Persia* itself: the game's files, art, sound and music aren't included.
