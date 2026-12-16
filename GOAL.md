# From the first room to Level 2

The aim is to play through the whole game, from the intro to the ending. For now, I'll be happy to get through Level 1 and carry on into Level 2 without having to load a room by hand.

## Reading the game files

I'm starting with the colour version of Prince of Persia 1.0 at 640 × 400. I've checked two copies of the game, one on an HFS disk image and the other on the Mac side of the Prince CD Collection. The graphics data and all 360 resources I compared matched across both copies.

The importer should accept either image. If you give it the wrong disc, it should leave any files you've already imported alone.

## Getting the movement right

A running jump is a good test. You can press Up a little before the edge and the Prince will take the last few steps before he jumps. I want to compare that jump side by side with the Mac game, right down to when you can grab the ledge on the other side.

The first playthrough should also cover careful steps, climbing, loose floors, pressure plates, gates, picking up the sword and fighting the guard. Dying and restarting should put everything back where it belongs. I'll also try a palace room early on to check that the Prince appears in front of and behind the right parts of the scenery.

## Playing through the game

Once I can get into Level 2, I'll work through the rest of the game, including the cutscenes, music and sound effects. I'll also check the original menu commands, saving and loading, and what happens when you run out of time.

The final test is a full playthrough from New Game to the ending, without skipping levels or using debug tools.

The original Mac speed comes first. I'd also like to add a [DOS speed option](BACKLOG.md) later.

## Building the port

I'm using Rust and Cargo for the game and the importer. I plan to build and test on all three desktop platforms from the start.

I want to keep the game logic separate from the window and audio so I can replay the same inputs in tests. I'm considering SDL3 for graphics, sound and controller support.

The Mac game is my reference whenever the versions differ. [Jordan Mechner's Apple II source](https://github.com/jmechner/Prince-of-Persia-Apple-II) and the [notes he wrote for the original porting teams](https://www.jordanmechner.com/downloads/popsource.pdf) help explain how the game works.
