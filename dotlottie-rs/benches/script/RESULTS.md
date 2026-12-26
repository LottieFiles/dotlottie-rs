# What scripts cost

Apple M1 Pro, macOS 26.5.2, rustc 1.98.1, 2026-12-23, on top of 6258049d.

    make bench-script
    make wasm-script-bench && node dotlottie-rs/benches/script/web/run.mjs

Scripts run on wasmtime on macOS, Linux and Windows, on WAMR on iOS and Android, and on the engine
of the browser. WAMR is measured on the same Mac, with `RUSTFLAGS="--cfg script_wamr"`. Its columns
are of 2026-12-27, of WAMR 2.4.6 and `src/script/runtime/wamr`. What is under "Jobs", "The limit of
a frame" and "Android", and `churn`, `pixels` and `runaway`, was measured with an earlier build of
it, in which what a script computes by itself took some 20% less time.

## Against the targets

|                                              | wasmtime | WAMR        | Chromium | Firefox  | WebKit   | Target         |
| -------------------------------------------- | -------- | ----------- | -------- | -------- | -------- | -------------- |
| One `set-position`, applied to ThorVG        | 13.4 ns  | **26.5 ns** | 13.7 ns  | 20.0 ns  | 14.9 ns  | ≤ 15, web ≤ 25 |
| of that, ThorVG's own `set_transform`        | 4.3 ns   | 4.3 ns      | 7.5 ns   | 5.0 ns   | 4.8 ns   |                |
| Moving 2,000 nodes, script and bridge        | 0.027 ms | 0.053 ms    | 0.027 ms | 0.040 ms | 0.030 ms | ≤ 1 ms         |
| Particle math, SIMD against scalar           | 3.9x     | 3.6x        | 4.3x     | 3.2x     | 4.9x     | ≥ 2x           |
| Whole frame against native Rust, 2,000 nodes | 1.08x    | 1.18x       | 1.03x    | 1.01x    | 1.02x    | ≤ 1.2x         |
| Endless loop, stopped after                  | 40 ms    | 52 ms       | 13 ms    | 41 ms    | 36 ms    | stopped        |
| Endless long paths, stopped after            | 39 ms    | 39 ms       | 56 ms    | 63 ms    | 56 ms    | stopped        |
| Added to the player                          | below    | below       | 240 KB   | 240 KB   | 240 KB   | web ≤ 400 KB   |

Those in bold miss. 25 ns on web is for now.

The endless loop and paths are with the first limit: see "The limit of a frame".

- Allocations in a frame, target 0: none of the script's or the bridge's, for every
  function there is, nor of ThorVG's for `scene`, `shape` and `paint`. ThorVG makes some
  of its own when it is given something new of the others: 1 for a text or the size of its
  font, 2 for its gradient or to lay it out, 3 for an effect, 2 for a picture and 3 for
  its pixels, 5 for each frame of an animation and 34 to load a small one. A node that is
  made and dropped is 4. What ThorVG allocates to draw is not counted, nor what engines
  other than WAMR do, and on web nothing is.
- Size of the engine, target ≤ 1,300 KB with a JIT and ≤ 1,000 KB without: wasmtime
  is about 4,000 KB and misses, on computers only. WAMR is 200 KB. All that scripts add to an
  arm64 iOS library, stripped, is 346 KB, or 117 KB with xz.
- Added to the web player: see dotlottie-web below for all of it, with sound. Before that it
  was 182 KB of WebAssembly (57 KB with brotli) and 19 KB of JavaScript (3 KB), with all
  eight interfaces, jobs, input and scripts of a file. Without those of a file it was 177 KB (56) and 18 KB (3), without input 172 KB
  (55) and 17 KB (2.5), and without jobs either 151 KB (47) and 9 KB (1.4). The player here is the build without
  SIMD, the scripts are with it. It was 184 KB until the small functions that write a
  linked module were kept as one of each, and not copied to wherever they are called.

## Microseconds a frame

| Benchmark, 2,000 nodes            | Chromium | Firefox | WebKit | wasmtime | WAMR   |
| --------------------------------- | -------- | ------- | ------ | -------- | ------ |
| `idle`                            | 0.14     | 0.08    | 0.06   | 0.05     | 0.198  |
| `move` (`set-position`)           | 27.4     | 40.0    | 29.3   | 26.8     | 52.9   |
| `scattered` (in no order)         |          |         |        | 28.4     | 54.4   |
| `transform` (`set-transform`)     | 33.7     | 51.8    | 36.6   | 36.9     | 62.1   |
| `still` (nothing changes)         | 13.2     | 18.6    | 13.7   | 14.9     | 35.9   |
| `rect` (`clear`, `rect`, `fill`)  | 51.7     | 67.4    | 73     | 48.6     | 66.2   |
| `path` (`set-path`)               | 98.2     | 135     | 66.4   | 101      | 125    |
| `churn` (make, add, detach, drop) |          |         |        | 2,895    | 2,932  |
| `native-move` (the same in Rust)  | 15.0     | 10.0    | 9.5    | 8.6      | 8.6    |
| `frame/script`, drawn             | 1,008    | 1,109   | 953    | 256      | 293    |
| `frame/native`, drawn             | 978      | 1,094   | 938    | 237      | 248    |
| 10,000 particles, scalar          | 48.8     | 47.9    | 48.8   | 56.9     | 687    |
| 10,000 particles, SIMD            | 11.4     | 14.9    | 10.0   | 14.7     | 190    |
| `load`                            | 1,200    | 3,000   | 2,000  | 118,820  | 3,855  |
| `runaway/endless`                 | 12,800   | 41,000  | 36,000 | 39,864   | 52,337 |
| `runaway/flood`                   | 56,100   | 63,000  | 56,000 | 38,995   | 39,191 |

`load` and `runaway` are to the nearest millisecond or so in browsers, whose
clocks are coarse.

## Nanoseconds a shape, for each function

Of 2,000 shapes, each given something else every frame. "ThorVG" is its share: the
same calls of it from Rust, where that was measured.

| `call/`              | What a shape does                             | ThorVG | Chromium | Firefox | WebKit | wasmtime | WAMR   |
| -------------------- | --------------------------------------------- | ------ | -------- | ------- | ------ | -------- | ------ |
| `outline`            | `clear`, `move-to`, 6 `line-to`, `close`      | 32     | 87       | 100     | 66     | 68       | 101    |
| `curve`              | `clear`, `move-to`, 4 `cubic-to`, `close`     | 26     | 108      | 137     | 90     | 76       | 106    |
| `ellipse`            | `clear`, `ellipse`                            | 9      | 27       | 36      | 29     | 24       | 43     |
| `stroke`             | `stroke`                                      | 5      | 14       | 21      | 16     | 13       | **32** |
| `stroke-style`       | `set-stroke-style`                            | 3      | 13       | 20      | 16     | 13       | **36** |
| `stroke-first`       | `set-stroke-first`                            | 3      | 10       | 16      | 14     | 11       | **29** |
| `fill-rule`          | `set-fill-rule`                               | 2      | 15       | 25      | 21     | **17**   | **35** |
| `trim`               | `set-trim`                                    | 5      | 15       | 23      | 19     | 14       | **32** |
| `dash`               | `set-dash` of 2                               | 6      | 34       | 36      | 38     | 23       | 41     |
| `fill-gradient`      | `fill-gradient`                               | 11     | 47       | 48      | 44     | 29       | 48     |
| `stroke-gradient`    | `stroke-gradient`                             |        | 49       | 54      | 48     | 31       | 49     |
| `stops`              | `set-stops` of 3, `fill-gradient`             | 11     | 75       | 76      | 63     | 56       | 72     |
| `gradient`           | a new one, `set-stops`, `fill-gradient`, drop | 11     | 99       | 113     | 90     | 74       | 111    |
| `gradient-radial`    | the same, radial                              |        | 102      | 117     | 92     | 74       | 116    |
| `gradient-conic`     | the same, conic                               |        | 100      | 111     | 90     | 72       | 112    |
| `gradient-transform` | `set-transform`, `set-spread` of a gradient   | none   | 16       | 24      | 20     | 18       | 42     |

In bold is one setter of numbers alone that takes more than its target, 15 ns and 25
on web; `fill-rule` in Firefox is at 25.4. The others are a few calls, or pass a list
or a gradient, and have no target.

A shape that has a gradient keeps it, and gets the new colours put in it. A new one
would be 52 ns of ThorVG each time, not 11.

## Nanoseconds a node, for the rest

Of 2,000 nodes: shapes for what any node has, and else nodes of the kind it is for, with
each given something else every frame.

| `call/`         | What a node does          | Chromium | Firefox | WebKit | wasmtime | WAMR  |
| --------------- | ------------------------- | -------- | ------- | ------ | -------- | ----- |
| `rotation`      | `set-rotation`            | 28       | 40      | 35     | 20       | 37    |
| `scale`         | `set-scale`               | 25       | 36      | 33     | 19       | 37    |
| `pivot`         | `set-pivot`               | 25       | 36      | 32     | 20       | 38    |
| `opacity`       | `set-opacity`             | 10       | 15      | 15     | 11       | 32    |
| `visible`       | `set-visible`             | 10       | 15      | 16     | 11       | 29    |
| `blend`         | `set-blend`               | 10       | 15      | 15     | 11       | 32    |
| `insert-before` | `insert-before`           | 94       | 94      | 92     | 60       | 81    |
| `clip`          | `set-clip`                | 54       | 71      | 50     | 42       | 68    |
| `mask`          | `set-mask`                | 72       | 90      | 67     | 52       | 79    |
| `duplicate`     | `duplicate`, drop         | 271      | 297     | 246    | 193      | 231   |
| `text-fill`     | text `fill`               | 27       | 46      | 33     | 30       | 47    |
| `text-gradient` | text `fill-gradient`      | 163      | 168     | 146    | 101      | 119   |
| `text-outline`  | `set-outline`             | 31       | 48      | 38     | 32       | 49    |
| `italic`        | `set-italic`              | 40       | 55      | 40     | 34       | 51    |
| `spacing`       | `set-spacing`             | 40       | 55      | 41     | 35       | 53    |
| `align`         | `set-align`               | 40       | 55      | 41     | 35       | 53    |
| `box`           | `set-box`                 | 42       | 58      | 42     | 36       | 54    |
| `set-text`      | `set-text`                | 104      | 135     | 92     | 92       | 272   |
| `font-size`     | `set-font`, another size  | 101      | 121     | 90     | 86       | 104   |
| `blur`          | `clear`, `blur`           | 136      | 172     | 133    | 103      | 125   |
| `motion-blur`   | `clear`, `motion-blur`    | 141      | 176     | 141    | 104      | 125   |
| `drop-shadow`   | `clear`, `drop-shadow`    | 143      | 176     | 135    | 107      | 129   |
| `effect-fill`   | `clear`, `fill`           | 136      | 172     | 131    | 104      | 125   |
| `tint`          | `clear`, `tint`           | 141      | 176     | 133    | 107      | 128   |
| `tritone`       | `clear`, `tritone`        | 146      | 180     | 137    | 110      | 131   |
| `same-effects`  | the effects it has, again | 44       | 54      | 47     | 37       | 62    |
| `picture-size`  | `set-size`                | 18       | 22      | 21     | 16       | 33    |
| `filter`        | `set-filter`              | 10       | 14      | 12     | 13       | 30    |
| `pixels`        | `set-pixels` of 2 by 2    | 15,500   | 17,750  | 16,500 | 9,484    | 9,862 |
| `play-pause`    | `play` or `pause`         | 12       | 19      | 16     | 15       | 35    |
| `speed`         | `set-speed`               | 8        | 15      | 12     | 12       | 29    |
| `looping`       | `set-looping`             | 8        | 15      | 12     | 12       | 29    |
| `segment`       | `set-segment`             | 12       | 19      | 15     | 14       | 32    |
| `set-frame`     | `set-frame`               | 567      | 672     | 609    | 412      | 442   |
| `playing`       | nothing: it plays         | 559      | 672     | 602    | 397      | 439   |

- Setting an effect makes it anew in ThorVG, which is three allocations. Those a group
  has already are left as they are.
- `set-pixels` is ThorVG looking through all the pictures there are: see its own bugs.
- An animation that plays costs what ThorVG takes to bring its (small) Lottie to a frame,
  whether the script or the time that goes by moves it.
- The table is from before scripts could fill slots. Since then `looping`, `speed`, `play-pause`
  and `segment` read 8 to 12% more on wasmtime, or 1 to 2 ns a node, and the others that were
  repeated from 4% less to 6% more. How busy the computer was for either is not known, so
  whether it is the slots is not either.

These ask, so what is on the tape is done first, and the script waits for the answer:

| `call/`          | What a node does          | Chromium | Firefox | WebKit | wasmtime | WAMR  |
| ---------------- | ------------------------- | -------- | ------- | ------ | -------- | ----- |
| `bounds`         | `bounds`, a turn          | 905      | 891     | 859    | 72       | 182   |
| `contains`       | `contains`                | 789      | 828     | 812    | 61       | 111   |
| `line-count`     | `set-text`, `line-count`  | 5,488    | 5,125   | 4,438  | 3,015    | 3,293 |
| `measure`        | `set-text`, `measure`     | 5,550    | 5,250   | 4,562  | 3,020    | 3,429 |
| `natural-size`   | `natural-size`            | 859      | 812     | 781    | 47       | 97    |
| `picture-load`   | `load`, another picture   | 1,116    | 1,094   | 1,078  | 150      | 191   |
| `animation-load` | `load`, another animation | 7,638    | 8,250   | 6,875  | 4,912    | 5,054 |
| `frame`          | `frame`                   | 761      | 781     | 750    | 49       | 115   |
| `is-complete`    | `is-complete`             | 745      | 750     | 734    | 36       | 79    |

- `pick` of 2,000 shapes is 45 µs in Chromium, 62 in Firefox and 44 in WebKit.
- To lay out a text takes ThorVG 3 µs, and is what `line-count` and `measure` wait for.
  A text that nothing asks about is laid out as it is drawn.
- On web it is 0.8 µs, of which half is to try whether enough of the stack is left. The
  script may have left almost none, and the player shares it.

What the Rust SDK adds to a call was not found: `move/2000` takes 26.5 µs with it and 26.3 without
on wasmtime, 49.9 and 49.4 on WAMR.

## What changed the numbers

- Whether enough of the stack is left was tried on web by 1,500 calls, one in the other,
  before each answer: `contains` 13 µs in Chromium and WebKit, and 3.5 in Firefox. Now it
  is 64 calls that have room for 256 numbers each, which are never put there: 0.8 µs. How
  many was measured, by leaving the player less and less of the stack: see `HEADROOM`.
  1,500 did not fit in a worker in WebKit, so no script that asks ran there. The checks of
  the browsers now run in a worker too.

- What a node needs each frame is 32 bytes in one array, and the rest in others that
  most frames do not touch: 100,000 nodes in no order went from 64 to 53 ns each
  on WAMR. In order, `move` gained 2%, and nothing up to 10,000:
  all of it fits the cache either way.
- What a shape was last given is kept beside its node. Asking ThorVG, which has each
  shape elsewhere in memory, made `rect` 27 ns and not 23.
- A gradient is plain data in one array, and no object of ThorVG's until a shape is
  given it.
- Points are looked at two at once, as one integer: `path` is as fast as it was with
  no limit on them. On web it is 3 to 10% slower than it was, and more than the 5%
  that is let elsewhere: it is what stops ThorVG reading outside its memory.
- Dashes are counted when the path, the pattern or the width is another, and not for
  another offset, which is how dashes are made to move: `dash` 96 to 38 ns in
  WebKit.
- Tried and dropped: adding the calls of a path to ThorVG many at once made `outline`
  97 ns and not 73. Keeping the larger calls out of the loop that reads the tape
  changed nothing in browsers.
- WAMR reads what the linker writes for a call, some 30 instructions, as one:
  with a host that only reads the tape, `move` 52 to 31 µs, `transform` 63 to 34,
  `rect` 82 to 34, `path` 158 to 70.
- Lists go on the tape too, copied there by the script. Before, `set-path` was a
  call of the host each time: `path/2000` 1,288 to 95 µs in Chromium, 1,156 to
  127 in Firefox, 891 to 61 in WebKit.
- The matrix ThorVG is given has a line of the cache to itself. Where the stack
  starts is by chance, and in some runs the matrix was across two lines: the same
  program took 1.4 or 4.0 µs for `move/100`, and 0.3 or 1.8 for `native-move/100`.
- A list too long for the tape is paid for like any other. It was free, and a
  script that passed one at each level of a recursion held a frame for most of a
  minute (in a debug build).
- Reading the tape in fixed-size pieces and moving nodes in place: `move/2000`
  37.6 to 28.2 µs, `still/2000` 23.9 to 14.7 µs, on wasmtime.
- A call with lists was read as one only if its script had a limit, so not since there is none by
  default. On WAMR `path` went from 202 to 125 µs, `dash` from 62 to 41 ns and `stops` from 93 to 72.
- One exported wrapper that sets the counter and calls `update`: one call of the
  engine a frame, not two, and no allocation for the answer.

## Known limits

- `churn` grew with the square of the count, as ThorVG looked through all the children for each
  that it removed. Since 929f9e401 it grows with the count.
- A script that does not return is not stopped, unless the app asks for it. See "The limit of a
  frame".
- Nothing stops a script that is made to take long to load. On WAMR one of 1 MB
  took 2.5 s, and one of 3 MB 8 s before it was refused.
- ThorVG makes each node and each path an allocation of its own, wherever the system
  puts it. What is here cannot pack those.
- ThorVG never ends drawing some shapes, or reads outside its memory. So a stroke has
  65,536 dashes at most, and fewer if it is wide; a point is at most 100,000 from its
  node, and a node 1,000,000 from the one above; and each part of a path starts with
  a move. With ThorVG built to report them, there was no memory error in some 4,000 random scenes
  of all kinds of node, nor in 140,000 random scripts of extreme numbers, though nearly
  all of the latter are refused for such a number before they have done much. A group has
  8 effects at most, and a blur a sigma of 1,000.
- Nothing bounds how much memory pictures, texts and paths take together.
- One is left: a curve that comes to some millions of pixels, after all it is scaled
  by, may hold a frame for ever on the CPU renderer. Its integers overflow, so it
  depends on how ThorVG was compiled. A point 30,000 away and a scale of 100 are
  enough, and a Lottie can have those. A rounded square of up to a hundred million
  pixels was always drawn in under 60 ms. Keeping places in bounds in `utilExport`
  of ThorVG cured it, tried on a copy.
- Thousands of shapes that are each as large as is let take as long as they take.
- Some slots of an animation are not found, as ThorVG ends the process when they are filled, or
  does nothing: see its own bugs. They are those of a mask, of an effect, of a dash, of a
  place that is one number for each side, of a turn in 3D, of a zigzag (but for its size), of
  how a text follows a path, of what the letters of a text turn about, of a text that names no
  font, and of a shape that is hidden or in a layer that is. Nor is one whose id is also at any
  of those, at things of two types, or twice in one shape. To ThorVG how opaque something is, is
  another type than other numbers, and a place another than a size. Gradients and paths could be
  filled, and the contract has no way to.
- An animation in which any object has a key twice has no slots to a script, as ThorVG and the
  player would each take another of the two. Nor has a shape that says what it is after a text
  with a brace or a quote, or after one that is `ty`, as ThorVG looks for that in the raw file.
- WAMR refuses a function with more than some 32,000 locals, more than 4,096
  values on the stack, and some code after an `unreachable` that is valid but that
  no compiler was seen to write. So the linker refuses more than 10,000 locals, on every engine.

## ThorVG's own bugs

Found while this was built, and left as they are. Each happens with ThorVG alone, on
the CPU renderer, and with no script. Those that ThorVG f8a463497 fixes are gone from here:
stretching pictures, looking through all children for one, and through all pictures for the
pixels of one, which was not measured here since, and a count of who has a font that ended at
65,535.

- **Players on several threads can crash as one is made or goes.** `ScopedLock` in
  `tvgLock.h` locks only if ThorVG has threads of its own, and the player starts it with
  none. So what all players have in common is not guarded: the count of who uses
  `LottieExpressions` for one, which is then freed while in use, or twice. To see it: run
  the library's tests without `--test-threads=1` and without those of scripts, which ends
  in a crash about one time in 25.
- **A clip and a mask on one paint clip what is drawn after it.** `Paint::Impl::update`
  in `tvgPaint.cpp` keeps the viewport to put it back, and a rectangle for either
  narrows it. With both, the second keeps the narrow one, so it stays narrow for all
  that comes after, and in the frames after. To see it: a square clipped by a rectangle
  or a circle and masked (alpha) by an opaque square, then another square drawn after
  it, away from both: none of its 1,200 pixels is drawn, and all are with the clip or
  the mask alone.
- **A shape's blend can be drawn as it was some frames ago.** One with a fill, a stroke
  and an opacity is drawn on a surface of its own. `SwRenderer::request` keeps those
  surfaces, and one that is used again has the blend function of when it was made. To
  see it: draw such a shape with no blend, then set one: 336 of its 1,296 pixels are not as
  when it is drawn like that from the start. A masked group can show the same. Of
  44,000 random scripts 0.3% differed, by up to 220 of 255, and with no blends none of
  35,000 did, nor of 29,000 with texts, pictures and animations in them.
- **A tween starts a little off.** `LottieTween::inited` in `tvgLottieTween.h` answers no for a value
  the second time it is asked too, if the first was what added it. So how things are after the first
  update is taken for the start, and not how they were before. To see it: tween once right after an
  animation is loaded, over 100 ms, with the first update at 50: the next goes on as if it had
  started from the middle. One that is updated 60 times a second is off by its first step.
- **A clip nothing was ever set on is a crash.** `Shape::skip` leaves it out, and its
  null data is then clipped by (`tvgTaskScheduler.h:77`). Here a clip is always moved,
  so it is never left out.
- **`clip()` and `mask()` mark nothing**, so set alone they show when something else of
  the paint changes. Here the paint is moved too.
- **A drop shadow that is not the only effect shows what was in memory before.**
  `effectDropShadow` clears one surface and draws on another, which is the first one
  only if no effect before it swapped them. To see it: fill the heap with something
  before drawing. A fill and then a shadow has 198 of 10,000 pixels that differ, and
  a shadow alone, a blur and a tint, two blurs, or a fill and a motion blur none. Of
  8,000 random scripts of effects without shadows, 2 differed by a few pixels, and
  only when others were drawn before them.
- **A gradient keeps the opacity it was first drawn with.** Its table of colours has the opacity
  in it, and `SwShapeTask::run` has `fillPrepare` make that anew only for
  `RenderUpdateFlag::Gradient`, where `Paint::opacity` marks `Color`. So a shape with a gradient
  that fades in stays as faint as it began, until its colours are set again. To see it: a black
  gradient over (90, 58, 112), drawn with an opacity of 26 and then with 255, is (80, 52, 100)
  and not black.
- **A see-through gradient that is blended has what is behind it in it twice.**
  `_rasterBlendingGradientRect` and `_rasterBlendingGradientRle` lay it over what is there
  (`opBlendPreNormal`), and then give that to the blend function. An opacity makes any gradient
  see-through. To see it: a black one that is added, with an opacity of 102, makes (144, 92, 179)
  of (90, 58, 112), where it should change nothing.
- **What is both masked and blended is blended as normal**, whatever it is.
- **A font that was loaded from memory is never let go.** Unloading it, by a call with
  null data as the header says, answers that it did, but the font is still found:
  looking for it counts as a use, and that is all that is then taken back. A font of a
  .lottie so stays until the last player is gone.
- **An outlined text that is aligned far away for its size may never end.** It is when
  its box is some ten thousands of times as wide as its font is large, and it is
  aligned to other than the start: `tvg_canvas_update` does not return. Seen with a font
  of 16 in a box of 5,000,000, one of 1.9 in a box of 92,000, and one of 0.00001 in a
  box of 2.5. Without the outline or the alignment it did, and so did a stroked circle
  as far away as a script may put one. Nothing here prevents it. A box is 100,000 wide
  at most, so a script can reach it with a font below some 2: of 12,000 random texts
  with fonts from 2 to 200 all ended.
- **Filling some slots is a crash.** `registerSlot` keeps the object that a property is of, and
  gets none for the two sides of a split place, the turns in 3D, the opacity and the growth of a
  mask, dashes, and where a text starts on a path. `LottieSlot::apply` then writes through a
  null. For the points and the radius of a zigzag it is `LottieParser::parse`, which has no way
  to read what they are, and takes the null for a property. To see it: give one of them a `sid`
  and call `set_scalar_slot` with that. Scripts do not find such slots, but **nothing keeps an
  app from filling them**, nor those of the next two.
- **Filling the slot of a hidden shape writes to memory that was let go of.** `parseObject`
  deletes a shape with `"hd": true` or `"fillEnabled": false`, and `LottieLayer::prepare` all that
  a hidden layer draws, but what `registerSlot` kept still points to them. The same goes for the
  glyphs of a font that is not there. Mostly something else is there by then, and nothing is to
  be seen. To see it: `set_color_slot` for the fill of such a group, under
  `libgmalloc`, stops in `LottieSlot::apply`.
- **An id that is at properties of two types is read as the first of them.**
  `LottieOverride::apply` casts to the type of what it writes to, and not of what it was given:
  with an id at both how opaque a layer is and how far it is turned, the former is a byte of a
  float: to fill it with 50 leaves it at 255 of 255. Slots are told apart by `djb2Encode` of their
  ids alone, so two ids with the same number, such as `Ab` and `BA`, are one too. And of two
  properties of one shape that have one id, such as the two radii of a star, only the first is
  filled, and it is not as it was once the slot is reset.
- **A text that names no font is a crash** where the player has an asset resolver:
  `updateURLFont` takes the length of a null. It is as it is drawn, with no slot and no script.
- **A WebGPU canvas that is given another device goes on with what it freed.** This one is of the
  WebGPU renderer. `WgRenderer::target` calls `release`, which ends the pools that the render data
  of all paints is from, and the paints that are on the canvas still point to it. To see it: draw
  anything, call `tvg_wgcanvas_set_target` with a second device, and remove the paint, or have it
  drawn: `WgRenderer::region` reads what is gone. The player refuses another device while something
  is loaded.
- **A rectangle that masks counts as its four corners**, to whole pixels: its own stroke
  and clip are not looked at.
- **Very sharp ends of thick curves have holes, and a nearly flat ellipse a spike** at
  its tip.
- Curves of millions of pixels, and strokes of too many dashes: see above.

## macOS

An app has to be hardened to be notarized, and then needs an entitlement to run scripts.

|                                              | wasmtime            |
| -------------------------------------------- | ------------------- |
| Not hardened, no entitlement                 | compiled            |
| Hardened, no entitlement                     | macOS kills the app |
| Hardened, `allow-jit`                        | macOS kills the app |
| Hardened, `allow-unsigned-executable-memory` | compiled            |

These were signed ad hoc, and one signed by a developer was not tried.

## Jobs

A script can split work into jobs, which run on every core over its own memory (`jobs.run`,
`jobs::run` in Rust). The times are of the same maths on dots that move, 4 steps each, all
of it in 32 jobs: microseconds a frame, one after another and on 8 threads, back to back.

| Dots    | wasmtime        | WAMR                 | Chromium    | Firefox     | WebKit      |
| ------- | --------------- | -------------------- | ----------- | ----------- | ----------- |
| 2,000   | 8 → 11–12       | 98 → 20–21           | 9 → 17      | 20 → 35     | 12 → 52     |
| 8,000   | 33 → 12         | 398 → 65–79          | 34 → 18     | 63 → 64     | 63 → 72     |
| 32,000  | 130 → 35        | 1,577 → 312–325      | 135 → 50    | 248 → 137   | 250 → 87    |
| 128,000 | 522 → 136–145   | 6,330 → 1,112–1,146  | 539 → 165   | 740 → 240   | 730 → 270   |
| 512,000 | 2,100 → 441–532 | 25,320 → 4,246–4,466 | 2,153 → 471 | 2,115 → 530 | 2,090 → 545 |

- In an app threads sleep from one frame to the next. With 60 frames a second, of which each
  draws for 5 ms, work of 0.07 ms is slower with jobs on wasmtime (0.8x), of 0.25 ms 1.3 to
  2.2x as fast, and of 0.8 ms and more 3.2 to 3.7x on 6 or 8 threads. On WAMR it is 3.5 to
  6.9x from 8,000 dots on.
- Not every frame: a thread that has taken a job and then loses its core is waited for. With
  other apps at work, 1 frame in 20 took 1 to 2 ms where the middle was 0.1 to 0.2.
- `lava`, which computes 512 x 512 pixels: 4.7 → 1.1 ms on wasmtime, 58 → 10 on WAMR,
  and once a frame in a browser 5.5 → 1.7 in Chromium, 5.0 → 1.9 in Firefox and 7.0 → 1.9 in
  WebKit. It draws the same on every engine and any number of threads.
- Empty jobs are not free: 32 of them take 7 to 18 µs natively, by what else the machine does,
  and 17 to 50 in a browser.
- A round allocates nothing, on any thread.
- 328,000 rounds of random sizes, thread counts and pauses, on wasmtime and WAMR, each came
  to what the same script does without jobs.
- A script without jobs is linked to the same bytes as before there were any: compared for
  31 scripts on three engines. It is up to 3% slower on the way through the player.

What it does not do:

- On a web page that is not cross-origin isolated the jobs run one after another, where they
  mostly cost 10 to 40 µs more than no jobs.
- It does not see two jobs that write the same place. In Rust that does not compile, and a job
  that allocates stops the script. In C a `malloc` that knows nothing of threads may give two
  jobs the same memory, if it needs no more pages for it.
- All scripts of a process have the same up to 7 threads, and all of a page, or of one of
  its workers, the same 7 workers. Each script had its own before: 8 players of `lava` on
  one page started 56, and now 7. A frame of all 8 takes what it did: 15.4 ms in Chromium
  153 (15.6 before), 15.0 in Firefox 155 (15.2), 13.9 in WebKit 26.6 (13.8). Making the 8
  and their first frame went from 62 to 58 ms in Chromium, and from 64 to 56 in Firefox.
- Phones were not measured. How many of their cores are fast, and how they are woken, differs.

### The stack of a job

Each thread has 64 KiB for it, also the one that asks. Where the script sets its stack pointer
the linker adds a check, and a job that goes lower stops the script before it writes there.

- The same scripts in one binary, with the check and without, in turn for 4 seconds each:

| µs a frame                                     | wasmtime    | WAMR            |
| ---------------------------------------------- | ----------- | --------------- |
| `lava`                                         | 826 and 831 | 9,113 and 9,104 |
| 32 jobs of 4,000 calls that do next to nothing | 73 and 73   | 369 and 292     |
| 32,000 such calls, outside of jobs             | 85 and 85   | 628 and 491     |

So on WAMR it is some 5 ns for a call of a function that has variables in memory. On wasmtime,
and in `lava`, it is too little to measure. Scripts without jobs have no check.

- The stack pointer is found by how functions make room on it, so nothing is to be exported.
  Tried: `clang` 21 with `-O0`, `-O1`, `-O2`, `-O3` and `-Oz`, each also after `wasm-opt -O3`,
  and `rustc` 1.98.1 with 0 and 3, all stripped. Not optimized, `lava` is linked, but computes
  for longer than a frame may take. A script where it is not clear is refused, and
  says which flag it needs. No other compiler was tried.
- The stacks are the last 8 pages of the script's memory, and `memory.size` does not count them.
  They are there from the start, so an allocator that takes all of its memory for its own keeps
  clear of them. Before, the first `jobs.run` grew the memory by them, and `memory.size` was
  larger after it. When the script grows its memory they are at the new end, and the linker has
  what they were filled with 0, as WebAssembly says of all that a memory grows by.
- Every script with jobs has 512 KiB more memory for that, whether it runs any or not.
- What an engine keeps of its calls is not on that stack, and has an end of its own. A function
  that has 8 `f64` left to add after it calls itself goes so deep in a job, and out of one:

| Engine         | In a job   | Elsewhere      |
| -------------- | ---------- | -------------- |
| wasmtime       | 810        | 810            |
| WAMR           | 1,767      | 7,081          |
| WebKit 26.6    | 400 to 450 | more than 5,000 |

  So `script.wit` says 250. Chromium and Firefox do 500 in a job, and were not tried for more.

### What changed the numbers

- Workers that look for another round before they sleep do so by the clock, for 20 µs. By
  count it was 0.4 ms in WebKit, where one look takes 0.2 µs, and as long for the smallest
  round: they kept the cores from the workers that still had a job. 32,000 dots went from
  715 to 87 µs. Natively it is the same as the count was, on this machine.
- Six threads or eight, on this machine with six fast cores: mixed. On wasmtime six are faster,
  102 µs against 137 for 128,000 dots back to back, and 120 against 148 with 1 ms between. On
  WAMR eight often are, and in frames of an app the two are about level. It stays at eight until
  phones are measured, which have fewer fast cores.
- Not done, as it was only tried: to give each thread a share of the jobs of its own, and have
  it take of the others' after. An empty round of 32 jobs is then 3 to 4 µs and not 12 to 15,
  as threads no longer all write one number, for which each waits 0.45 µs a job. It shows in
  small rounds back to back: 2,000 dots 10 → 5 µs. With 30 µs or 1 ms between them nothing is
  gained on 6 threads, and 8 are often slower: 123 → 154 µs for 128,000 dots, 32 → 35 for 8,000.
  It was not put under stress either.
- Tried and worse: to wake one thread, which wakes the next, and not all at once. 8 µs of work
  then takes 18 µs and not 22, but 130 µs of work 67 and not 51.
- What is left is that threads which sleep take some 20 µs to wake. Work of less than 30 µs is
  slower with jobs if there was a pause before it.
- Giving the threads the priority of the one that asks changed nothing that repeats, so they
  do not get it. It may matter on iOS, where a script may be run by a thread of high priority.
- What the player answers a script is two numbers in registers again. As a larger value it
  made `rect` 5% slower for every script.

## The limit of a frame

There is none since 2026-12-24, so a script that does not return holds its thread for ever.
Files are to come from an editor that makes their scripts, and counting takes time: 3 to 10% of
what a script computes, on wasmtime with one thread.
`set_script_limit(true)` has what a script does counted: it may do up to eight thousand million
instructions a frame, and a loop pays for 32 each time round, however short it is. A script that
traced rays for each pixel of 1280 x 720 did 56 to 58% of that. With the limit, this is how long a
script without an end holds a frame:

|                   | wasmtime | WAMR   | Chromium | Firefox | WebKit |
| ----------------- | -------- | ------ | -------- | ------- | ------ |
| `runaway/endless` | 718 ms   | 945 ms | 228 ms   | 737 ms  | 260 ms |
| first limit       | 40 ms    | 52 ms  | 13 ms    | 41 ms   | 36 ms  |
| `runaway/flood`   | 77 ms    | 77 ms  | 110 ms   | 400 ms  | 112 ms |
| first limit       | 39 ms    | 39 ms  | 56 ms    | 63 ms   | 56 ms  |

It does so once, and is stopped then. These are loops that do next to nothing. One that only
divides takes 5.0 s on wasmtime and 11.0 on WAMR, and one of only square roots 10.6 and 20.0.
In a worker, or where a page allows none in the frame, a message may take twice that. Growing
memory and asking the player are paid for as they were, so a frame can do no more of those.

## Workers

A worker is a copy of the script with a memory of its own, for what takes longer than a
frame. A script computed a 512 x 512 picture of the Mandelbrot set with six. How long the
player's thread was at a frame of it, in milliseconds, middle and 95th percentile, 4 seconds
each:

| Page                                    | Chromium 153 | Firefox 155 | WebKit 26.6 |
| --------------------------------------- | ------------ | ----------- | ----------- |
| Any                                     | 2.8, 3.1     | 3, 7        | 3, 3        |
| Cross-origin isolated                   | 2.8, 3.2     | 3.1, 7.4    | 2.7, 3.0    |
| One that allows no workers (by its CSP) | 62, 139      | 68, 145     | 61, 133     |

- `lava` beside it, whose jobs then share the cores with those workers, on an isolated page:
  the 95th percentile of its frames goes from 4.3 to 5.2 ms in Chromium and from 3.0 to 7.4 in
  Firefox. WebKit's was 9.2 alone and 2.3 beside it, so there it says nothing.
- A page that has jobs and workers may have 7 threads for each. Workers have no lower priority:
  a browser has none to give, and natively it was not tried.
- Where a page allows no workers, one message of each worker is done as a frame starts. It is
  there so that a script still works, not to be fast.
- What a script takes for its workers has a limit also when it drops them, or when nothing is
  drawn that would collect their answers: 7 threads, and 64 MB of answers for each worker.
- They made the web build 29 KB larger, of 1.6 MB before it is compressed.
- Firefox 155 crashes, with the whole tab, when a worker from a `blob:` is ended by `terminate`
  before it has read its first message. Ten lines of plain JavaScript do it. So the player tells
  such a one to end itself. The threads of jobs, too, were ended that way until then.

## Input

What happened since the last frame is put in the script's memory at once, as rows of 32 bytes,
and reading a row is no call to the player. Nanoseconds a frame, with as many moves of the
pointer in it, from handing them to the player to the end of `update`:

|                                       | Chromium | Firefox | WebKit | wasmtime | WAMR  |
| ------------------------------------- | -------- | ------- | ------ | -------- | ----- |
| none, in a script that asks for input | 163      | 93      | 86     | 57       | 220   |
| 1, read, and a node put there         | 579      | 458     | 435    | 91       | 285   |
| 8                                     | 671      | 595     | 519    | 174      | 545   |
| 64                                    | 1,373    | 1,648   | 1,251  | 812      | 2,438 |
| 1, for `pointer()` and `key_down()`   | 371      | 278     | 252    | 91       | 402   |
| 64, for the same                      | 1,486    | 1,770   | 1,312  | 1,431    | 5,265 |
| one `event-at`                        | 2.6      | 3.4     | 2.0    | 4.2      | 25    |
| one `viewport`                        | 1.6      | 2.9     | 1.4    | 3.0      | 16    |

- Neither handing events over nor reading them allocates, also when there are more than fit.
- What a page itself does with an event before it calls `script_device_event` is not in this.
- The rest is as fast as before: with the same script, `idle` is up to 3.5% slower (1.8 ns on
  wasmtime), and `move`, `still`, `bounds` and `set-text` differ by less than the runs do. The
  guest of the benchmarks has grown, which alone makes its `set-text` 7% slower on macOS.

## Inputs

What an app and a script share is a table in the script's memory, so to read a number is a load
and no call. What the script sets is there at once, and goes on the tape for the app.

Microseconds a frame, with what the app does before it and hears after it:

| `inputs/`           | What                                                       | wasmtime | WAMR  | Chromium | Firefox | WebKit |
| ------------------- | ---------------------------------------------------------- | -------- | ----- | -------- | ------- | ------ |
| `get`               | The script reads 2,000 numbers                             | 5.5      | 36.2  | 2.6      | 3.0     | 2.7    |
| `own`               | The same from a list of its own                            | 5.5      | 23.2  | 2.6      | 2.6     | 2.6    |
| `set`               | It sets 2,000, and the app hears of 200                    | 27.2     | 61.2  | 31.1     | 42.0    | 35.2   |
| `app-sets/0`        | Nothing is set                                             | 0.065    | 0.203 |          |         |        |
| `app-sets/200`      | The app sets 200 numbers                                   | 1.8      | 1.95  | 2.8      | 3.4     | 2.8    |
| `dashboard`         | The same, and the script moves a node by each              | 4.2      | 6.91  | 5.3      | 7.1     | 5.5    |
| `charts/10000`      | The app sets ten lists, and the script makes lines of them | 72.6     | 330   | 79.7     | 102     | 80.1   |
| `charts-own/10000`  | The same of lists of its own                               | 70.2     | 325   | 68.9     | 91.8    | 69.3   |
| `charts/100000`     | Ten times as many points                                   | 724      | 3,252 |          |         |        |
| `charts-own/100000` |                                                            | 711      | 3,274 |          |         |        |

- To read one is as fast as what the script has itself, but on WAMR, where it is 6.5 ns more.
  To set one takes 14 ns, with checking it and the app hearing of it.
- The points of a chart are copied twice: when the app sets them, and when the script asks. For
  100,000, 400 KB, that is 13 µs on wasmtime, 2% of what the script takes to make the
  lines. For 10,000 it is 3% there, 2% on WAMR and 11 to 16% in browsers.
- A page sets 200 numbers a frame by their ids in 26 µs in Chromium, 25 in Firefox and 16 in
  WebKit: each id is copied to the player and looked up. By `set_script_number_at` it is 5.4,
  5.5 and 14.
- A script without inputs is as fast as before. On wasmtime, both builds measured in turns:
  `idle` 61 ns and 61 before, `move` 27.2 µs and 27.5, `still` 15.2 and 15.1, `set-text` 202
  and 201.
- They add 48 KB to the web player: 41 of WebAssembly, 10 with brotli, and 7 of JavaScript.
  That is not in the table for dotlottie-web below, which does not have them yet.
- Nothing is allocated in a frame, neither for what the app sets and hears nor for the lists of
  the charts, once each has been as long.
- Texts and lists come to 16 MiB at most, and one that gets shorter lets go of the memory.

## Slots

Microseconds a frame of a script that shows an animation, at 512 x 512 on the CPU, on wasmtime.
Each is the median of 250 frames, and of three runs. The balls are `bouncy_ball.json` so many
times in one animation, each with a slot of its own.

| Balls            | Another frame | One color, the same frame | Another frame and one color | And 50 colors | The same color |
| ---------------- | ------------- | ------------------------- | --------------------------- | ------------- | -------------- |
| 1, of 3 KB       | 30.8          | 29.8                      | 32.0                        |               | 0.5            |
| 50, of 171 KB    | 603           | 582                       | 605                         | 661           | 0.5            |
| 300, of 1,032 KB | 3,553         | 3,451                     | 3,505                       | 3,550         | 0.5            |

- ThorVG makes all of an animation anew for a slot, so what it takes is by how large the
  animation is, and not by how many slots are filled. So it is told of them once a frame, right
  before the frame itself, and makes it once for both.
- A slot that is set to what it is, and a node that is not to be seen, take nothing.
- An app that sets one color on the player (`set_color_slot`) waits 5,799 for the last of these,
  and not 3,451. Why was not looked into.
- ThorVG keeps an image for each slot that has one, and reads it each time that is filled.

## Sound

The player's own work for sound, on wasmtime and in browsers. On web that is without what a
page does then: nothing is heard there.

| `sound/`   | What                                                  | wasmtime | Chromium | Firefox | WebKit |
| ---------- | ----------------------------------------------------- | ------ | -------- | ------- | ------ |
| `sounding` | A frame of a script in which 32 sounds play on        | 162 ns | 380 ns   | 300 ns  | 290 ns |
| `volume`   | One `set-volume`                                      | 7.8 ns | 7.4 ns   | 9.4 ns  | 8.1 ns |
| `play`     | One `play`, which ends the oldest of 32, and its drop | 48 ns  | 51 ns    | 55 ns   | 53 ns  |
| `position` | One `position`, which the script waits for            | 28 ns  | 815 ns   | 797 ns  | 750 ns |

What the thread of the audio device does, for each 128 frames of 48,000 in a second, which
are 2.67 ms:

| Sounds that play | Mono    | Stereo  | Of a core |
| ---------------- | ------- | ------- | --------- |
| 0                | 0.29 µs | 0.29 µs | 0.01%     |
| 1                | 0.58 µs | 0.58 µs | 0.02%     |
| 32               | 9.6 µs  | 9.5 µs  | 0.36%     |

- Targets: ≤ 15 ns to set something, 25 on web, and ≤ 2% of a core for 32 sounds, which are
  met. A `play` was to take as little, and **misses**: it is two calls and 2,000 of them in a
  frame, of which all but 32 end another. A game starts a few.
- Nothing is allocated in a frame, also when sounds start. The thread of the device is made
  not to either, which is not counted.
- To find the oldest sound took 283 ns in one build and 41 in another of the same source: the
  search kept a place and a voice, and branched at each. Now it is the least of the tags,
  which end with the place, and takes the same in any.
- Chromium, Firefox and WebKit play what is asked, as loud as asked, go round an MP3
  without a gap, and are silent on a page nobody touched. What played by then is heard from
  where it is. That is in the normal player and in the one in a worker.
- An MP3 without the tag that encoders write is not cut to its sound in any of them, as
  nothing says where that starts.
- On web a sound is decoded whole, some 21 MB for a minute of stereo. Natively one of more
  than 10 seconds is decoded as it plays.
- A script without sounds takes 3.5 ns more a frame: `idle` is 58 ns on macOS, and was 55. It
  was 64 until such a script was asked first whether it ever had any. `move`, `transform`,
  `bounds`, `frame` and `looping` are as they were, natively and in the three browsers. So is
  `set-text` with the same script: that of the benchmarks has grown by 9 KB, which alone
  makes it 6 to 8% slower.
- `rect` in WebKit was 51 µs in the table above and is 73 now. That is no doing of sound, nor
  of any commit: the first that has scripts takes as long today, in the same WebKit. What was
  measured then is not known, so the table has what can be measured.
- The files that a script loads are up to 12 minutes together, 276 MB once a browser has
  decoded them, and the samples it makes up to 2^24. The latter count until the thread that
  has them frees them. How long a file is for that is counted, and not what it says: Chromium
  and Firefox decode all of an MP3 that says it has one frame, and all three go on after what
  is no frame. So a page is given the frames that were counted and nothing else, and a WAV
  with a header that is written anew.
- Tested on macOS, without a device and with the real one. Linux and Windows are of the same
  code, which was not run there.
- Not measured: how long it takes from a touch to a sound, and headphones that are pulled out.

## Scripts of a .lottie

Microseconds to load a small animation and to start a script of 52 KB that does nothing. The
best of two runs, which differ by up to a tenth:

| `file/`     | What                                     | WAMR  |
| ----------- | ---------------------------------------- | ----- |
| `animation` | The `.lottie`, with no script to start   | 355   |
| `parts`     | The same, and then the script from bytes | 4,319 |
| `whole`     | Both from the `.lottie`, not compressed  | 4,256 |
| `whole`     | Both from the `.lottie`, compressed      | 5,125 |

- A script that is not compressed is read where it is in the file, and not copied: that it is
  of a file makes three small allocations, for its id twice and its path. To inflate one
  makes three more, and takes 0.2 to 0.4 ms for 52 KB.
- There is nothing more to do in a frame. `idle` and `move` of 2,000 nodes, `load/all` and
  a file without a script take within 2% of what they did.
- Not measured: wasmtime, where compiling the script takes 119 ms of any of these, and
  browsers.

## In dotlottie-web

What its users download, before scripts and with them, by brotli at its highest:

|                         | Before    | With scripts | And sound | More    | Brotli, more |
| ----------------------- | --------- | ------------ | --------- | ------- | ------------ |
| `dotlottie-player.wasm` | 1,222,184 | 1,397,299    | 1,415,007 | 192,823 | 62,350       |
| `index.js`              | 167,615   | 195,794      | 206,308   | 38,693  | 7,051        |
| both                    | 1,389,799 | 1,593,093    | 1,621,315 | 231,516 | 69,401       |

`index.js` is the player's own JavaScript with what `wasm-bindgen` makes, which is in it twice:
for the page and for the worker.

All together 240 KB, and 400 are allowed: 8 of it for what of a script is checked, for input ids
that have their kind, and for `system.has`. Without sound it was 203 KB (60 with brotli). An
animation without a script takes as long as it did:
0.233 ms a frame before and after for `test.json` at 512 by 512 in Chromium, and 0.252 for
`test.lottie`. A second run had both 0.7% faster. Both players were on one page and took turns.

## Engines

The same linked scripts, with a host that only reads the tape. Best of many runs
of five frames. The size is what the engine adds to an arm64 macOS library, with
LTO, one codegen unit and `opt-level = "s"`; WAMR's is with C's `-O3`.

| Engine                         | Move 2,000 | 10k particles, scalar | with SIMD | Load   | Adds     | xz       |
| ------------------------------ | ---------- | --------------------- | --------- | ------ | -------- | -------- |
| wasmtime, signal handlers      | 5.9 µs     | 48 µs                 | 14.0 µs   | 24 ms  | 3,995 KB | 1,179 KB |
| wasmtime, no signal handlers   | 8.9 µs     | 57 µs                 | 13.8 µs   | 42 ms  | 3,995 KB | 1,179 KB |
| wasmtime, Winch                | 13.2 µs    | 168 µs                | 33.5 µs   | 6 ms   | 3,730 KB | 1,168 KB |
| WAMR e2666d7, fast interpreter | 71 µs      | 984 µs                | 1,202 µs  | 1–4 ms | 217 KB   | 62 KB    |

In the player, where the host does more than read the tape, WAMR 2.4.6 takes this many microseconds,
as published and with what `src/script/runtime/wamr` adds:

| WAMR 2.4.6                     | Particles, scalar | with SIMD | 2,000 `get` | `charts/10000` | `path` |
| ------------------------------ | ----------------- | --------- | ----------- | -------------- | ------ |
| with calls read as one only    | 786               | 1,186     | 41          | 894            | 212    |
| and vectors copied in place    | 788               | 298       | 42          | 439            | 210    |
| and jumped to like the rest    | 844               | 216       | 41          | 386            |        |
| and results put in their local | 689               | 191       | 36          | 328            | 202    |
| and calls with lists as one    | 687               | 190       | 36          | 329            | 125    |

It is still behind an interpreter that runs common pairs of instructions as one, which took 540 µs
for the scalar particles, 153 with SIMD and 25 for the 2,000 `get`.

## Android

A Galaxy S23 (Snapdragon 8 Gen 2) with Android 17, on its fastest core, by USB and charging,
2026-12-25. The median of three rounds. The phone was warm, so its clock is lower than it can be:
these can be compared with other tables only roughly.

| 2,000 nodes              | Microseconds |
| ------------------------ | ------------ |
| `idle`                   | 0.39         |
| `move`                   | 67.6         |
| `transform`              | 79.6         |
| `still`                  | 51.0         |
| `rect`                   | 87.7         |
| `path`                   | 218          |
| `native-move`            | 21.3         |
| `outline`                | 278          |
| `fill-gradient`          | 125          |
| `opacity`                | 80.2         |
| `contains`               | 605          |
| `frame/script`, drawn    | 397          |
| `frame/native`, drawn    | 349          |
| 10,000 particles, scalar | 638          |
| 10,000 particles, SIMD   | 190          |
| `load`                   | 5,081        |

- A whole frame, script and drawing, is 1.14x of native: most of it is drawing.
- The arm64 library of dotlottie-android is 4.4 MB, or 1.9 MB zipped.
- On 32 bits there is no engine, and the build says so.
- On a middle core `move` takes 126 µs.
- To run them again, keep the phone awake: asleep, it turns its fastest core off and halves the
  clock.

## Of ThorVG

- **A JPEG with 4:4:4 color as FFmpeg writes it is not drawn**, with a script or without. FFmpeg
  gives all three components a sampling of 1x2, and `tvgJpgd.cpp` knows only 1x1 for the second
  and third (`JPGD_UNSUPPORTED_SAMP_FACTORS`), in every version since June 2026. The header is
  read, so loading succeeds: a script's `picture.load` answers true, `natural-size` has the size,
  and nothing is seen. 4:2:0, which is what most programs write, is drawn.

## Not measured yet

iOS, and most effects on Android.
