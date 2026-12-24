# Emberline

A game as one `.lottie`: nine runs over the roofs of an old city, from dusk to dawn, each to a
beacon that is to be lit. The script, its pictures, its sounds and a physics engine are in it.

|                          | Keys                 | Touch              |
| ------------------------ | -------------------- | ------------------ |
| Choose a level           | Left, Right          | Tap its lantern    |
| Run                      | Space, Up, Enter     | Tap above          |
| Jump, and again to flip  | Up, W, Space         | Tap, or swipe up   |
| Slide, and roll          | Down, S              | Swipe down         |
| Back to the levels       | Esc, M               | The round button   |

The lamp burns down, and the dark comes nearer as it does. Lanterns, flips, and a roll as one lands
from high up feed it; stumbles take from it. A run ends in the street or in the dark. Each beacon
has up to three flames: one for getting there, one for seven of ten lanterns, and one for not
stumbling.

What is done is in the text input `save`, one digit a level. Who plays the file may keep that and
set it again before the script starts, as `play.mjs` does.

## To build it

    ./build.sh          # release/emberline.lottie, at the root of the repository
    node play.mjs       # at http://127.0.0.1:4173, with the web player of ~/Projects/dotlottie-web

The player has to be of the same contract (`dotlottie-rs/wit/script.wit`) as the script, or it
does not start. One from before `set-stops` took one list wants the script built with a
`game/src/stops.rs` that gives `set_stops` the offsets and the colours apart, against the
`dotlottie-script/rust` of that time.

## What is where

| Folder   |                                                                                         |
| -------- | --------------------------------------------------------------------------------------- |
| `game/`  | The script                                                                              |
| `core/`  | The roofs and the moves, which the tools need as well                                   |
| `bake/`  | Makes the art: a path tracer, its materials and clouds, a synthesizer, and the moves    |
| `check/` | Plays the game without a player, some 200 times as fast as it is seen                   |
| `lottie/`| What `art.sh` made: the pictures and the sounds                                         |
| `moves/` | The moves, as cut from motion capture                                                   |

**The runner** has recorded moves. From one to the next it goes on with the speed that each joint
has, and what is left of the difference dies away. The feet stay where they stand, and legs and
hands are put where the roof is. A jump is as strong as it has to be to land well. Who crashes is
a ragdoll until it lies still, and gets up from there.

**The world** is [Rapier](https://rapier.rs): crates, panes of glass that break, bridges of planks
on ropes. The scarf, the lanterns and the sheets are ropes and cloth of their own, that only the
runner and the wind act on.

**The pictures** are ray traced ahead of time with one sun, so what stands on a roof and the
shadows that the script draws agree. All that moves is drawn as shapes.

The levels are in `core/src/level.rs`. `./art.sh` makes the pictures and sounds again, for three
hours of the day. After a change to how it plays, or to a level, have them played:

    cargo run --release --manifest-path check/Cargo.toml                   # all levels, by the pilot, newcomers, and any keys at any time
    cargo run --release --manifest-path check/Cargo.toml -- 6 --human 9    # one level, by one newcomer

A script can not give back a picture that it has loaded. One hour takes some 108 MB once it is
decoded, and all three are there after one has been to each.

`moves.bin` is made by `emberline-bake moves <folder of .bvh> moves/moves.bin`.

## Credits

The data used in this project was obtained from [mocap.cs.cmu.edu](http://mocap.cs.cmu.edu). The
database was created with funding from NSF EIA-0196217. It is free for use in research and in
commercial projects. The BVH conversion is by Bruce Hahne, who places no more restrictions on it.

All pictures, sounds and music are made by the code in `bake/`. Rapier is under Apache-2.0.
