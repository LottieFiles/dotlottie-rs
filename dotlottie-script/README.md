# Scripts for dotLottie

A script is a WebAssembly module that draws: shapes, text, pictures and the animations of
its `.lottie`, over the animation that plays or by itself. The same file runs on every
platform. It has no access to anything else.

[`script.wit`](../dotlottie-rs/wit/script.wit) is all that a script can call, and says
what each function does. Anything that compiles to WebAssembly can call it. What is here
makes that easier:

| Folder  | For       | Examples                                                                                                                                                                                                                                                  |
| ------- | --------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `rust/` | Rust      | [`fire`](rust/examples/fire.rs), [`explosion`](rust/examples/explosion.rs), [`light`](rust/examples/light.rs), [`lava`](rust/examples/lava.rs), [`paint`](rust/examples/paint.rs), [`chimes`](rust/examples/chimes.rs), [`chart`](rust/examples/chart.rs) |
| `c/`    | C and C++ | [`snow`](c/examples/snow.c)                                                                                                                                                                                                                               |

`make script-examples` at the root of the repository compiles all of them into
`release/script-examples`.

## In Rust

```rust
use dotlottie_script::*;

struct Badge {
    star: Shape,
}

impl Script for Badge {
    // Once: compose what is there from the start.
    fn init(stage: Size) -> Self {
        let star = Shape::new();
        star.star(5, 80.0, 40.0).fill(0xFFC828FF);
        star.set_position(stage.width / 2.0, stage.height / 2.0);
        root().add(&star);
        Badge { star }
    }

    // Each frame: change what is to change.
    fn update(&mut self, delta: f32) {
        self.star.rotate_by(delta);
    }
}

export!(Badge);
```

With `crate-type = ["cdylib"]` in its `Cargo.toml`:

    RUSTFLAGS="-Ctarget-feature=+simd128" cargo build --release --target wasm32-unknown-unknown

### Inputs

What an app and a script share are the script's inputs: a score, a color, the points of a
chart. The manifest lists them (see [below](#inputs-of-a-script)), so an editor can offer
them without knowing the script. There is one list, and both sides read it and set it:

```rust
struct Game { speed: NumberInput, score: NumberInput, over: TriggerInput }

// In `init`, once. None if the manifest has none of that id and kind.
let speed = NumberInput::find("speed").unwrap();

// In `update`:
self.x += self.speed.get() * delta;
if self.has_hit { self.score.set(self.score.get() + 10.0); }
if self.has_lost { self.over.fire(); }
```

| Kind      | In Rust        | What it is                                                              |
| --------- | -------------- | ----------------------------------------------------------------------- |
| `number`  | `NumberInput`  | `f32`                                                                   |
| `boolean` | `BooleanInput` | `bool`                                                                  |
| `color`   | `ColorInput`   | `Rgba`                                                                  |
| `choice`  | `ChoiceInput`  | `u32`: the `value` of one of the options                                |
| `text`    | `TextInput`    | `String`                                                                |
| `numbers` | `NumbersInput` | `Vec<f32>`: a list, such as the points of a chart                       |
| `trigger` | `TriggerInput` | Has no value. It happens: `fire()`, and `fired()` says how often it did |

`changed()` says whether the app set it since the last `update`. A text and a list are
copied when they are asked for, so ask only then:

```rust
if self.points.changed() { self.draw(&self.points.get()); }
```

What the app set before the script starts is there in its `init`. That is how a game goes on
from where it was: `readonly` inputs are the script's to set, but for that.
[`chart`](rust/examples/chart.rs) has inputs of most kinds. A job (`jobs::run`) can read those
that are no text or list, and set none.

### What a designer left open

An animation that a script shows can have slots: a name on a card, the color of a team, a
picture, how full a bar is. Its designer gives each an id, and the script fills it:

```rust
let card = Animation::new();
card.load("card");
let name = card.slot("name", SlotKind::Text).unwrap();
let photo = card.slot("photo", SlotKind::Image).unwrap();

card.set_slot_text(name, "Ada");
card.set_slot_image(photo, "ada.png");
```

A text keeps its font, size and color, and an image the size of the one that was there. In C it
is `dl_slots_find`, `dl_slots_set_text` and so on.

The moments that the designer named are there too: `card.marker("walk")` has the frames to give
to `set_segment`.

### Pointer and keys

There are two ways to them, and a script may use both. What is so right now, asked for once a
frame:

```rust
if key_down(Key::Right) { self.x += 200.0 * delta; }
if pointer().pressed { self.jump(); }
```

And each event as it came, with where it was and how long ago:

```rust
for event in device::events() {
    if event.kind == POINTER_MOVE {
        self.line.line_to(event.position.x, event.position.y);
    }
}
```

`pointer()` is the mouse, or the first finger that is down; `pointers()` are all of them.
Every place is on the stage, whatever the size of the canvas and wherever the stage is on
it; `viewport()` says which part of the stage the canvas shows, and `canvas_size()` how many
pixels that is, for pictures that a script makes. `key_pressed` and `pressed` are true for one
`update`, and also if the key went up again before it.

Events are there for one `update`, and up to 254 of them. If there are more, moves are
added up, and presses are kept. If even those are too many, all is let go: the script is
told so by a `BLUR`, so that nothing stays held.

### Sounds and music

```rust
let coin = Sound::load("coin.mp3").unwrap();
let music = Sound::load("theme.mp3").unwrap().play();
music.set_looping(true).set_volume(0.0, 0.0).set_volume(0.6, 2.0);

// Later:
coin.play().set_speed(1.2, 0.0);
music.stop(1.0);
```

A `Sound` is an MP3 or a WAV of the `.lottie`, or samples that the script makes
(`Sound::from_samples`, as [`chimes`](rust/examples/chimes.rs) does). Each `play` is a
`Playback` of its own, which need not be kept: what plays goes on without it. A playback
gets to a volume or a speed evenly, in as many seconds as it is told, and stopping fades it
out likewise. `play_in` starts one a little later, so that notes can be in time with each
other whatever the frames are.

The files that a script loads may come to twelve minutes, and the samples that it makes to
three, in stereo. There are up to 32 playbacks at once. One more ends the oldest that does
not loop. Time goes on for a playback also where nobody hears it, so `position` is the same
for everyone: what is seen can go by it.

### Later versions of the player

A player runs all scripts of its major version, so one that was built stays as it is. What a
later version adds is asked for by its name in `script.wit`:

```rust
let can_glow = has("effects.glow");
```

A script that calls a function that the player does not have loads all the same, and is stopped
when it calls it.

### Work on every core

```rust
jobs::run(&mut self.dots, |nth, dot| dot.step(nth, delta));
```

does the closure with every item, on all the cores the player may use, and goes on once all
are done. The closure reads what it likes and writes its own item. It may not allocate, nor
call the player: gather what the items came to, and draw it after. [`lava`](rust/examples/lava.rs)
does so with the rows of a picture. Such a script is built as any other.

The closure has 64 KiB of stack, whatever the script has. One that needs more stops the
script, on any core: keep large buffers in the script and not on the stack. The result is
the same on any number of cores, one included, which is what there is on a web page that is
not cross-origin isolated.

### Work that takes longer than a frame

Jobs are done when `jobs::run` returns, so the frame waits for them. What takes longer is for
a worker, which has a state of its own and answers in a later frame:

```rust
#[derive(Default)]
struct Finder { map: Vec<u8> }

message! { struct FindPath { from: (u32, u32), to: (u32, u32) } }

impl Work for Finder {
    type Message = FindPath;
    type Answer = Vec<(u32, u32)>;

    fn message(&mut self, message: FindPath) -> Self::Answer { /* ... */ }
}

// In `init`:
self.finder = Worker::<Finder>::new();
// In `update`:
self.finder.post(&FindPath { from, to });
// And in that of a later frame:
if let Some(path) = self.finder.poll() {
    self.path = path;
}
```

A message is any of numbers, texts, `Vec`, `Option`, arrays, tuples, and structs of them made
with `message!`. It is copied, both ways. A worker does one message after the other and
answers in that order; for more at once make more of them, up to 16.
[`fractal`](rust/examples/fractal.rs) has six that each compute a part of a picture.

A worker is a copy of the script that shares no memory with it: a `static` that the script
set is as it was at the start there. It cannot draw, nor read the inputs, nor have jobs or
workers: one that tries, panics or does not come to an end stops the script. The threads that
workers run on are shared by all scripts of the app, so there can be more workers than those.

Unlike jobs, they run beside the script on any web page. Where a page's rules (its
`Content-Security-Policy`) allow no workers they still answer, but take their time from the
frames.

|                      | `jobs`                         | `Worker`                       |
| -------------------- | ------------------------------ | ------------------------------ |
| Done                 | When `jobs::run` returns       | In a later frame               |
| What it works on     | The script's own memory        | Messages, and its own state    |
| On the web, needs    | A cross-origin isolated page   | Nothing                        |
| Good for             | Particles, pixels, physics     | Finding paths, making levels   |

### Large examples

These compute most of what is seen, on every core, and draw it as one picture. They show how a
script of that size is laid out, and are what whole frames are measured with
(`make bench-demos`). Each does less where it does not get done in time, and the keys 1, 2 and
3 keep it to a size.

| Example                                         |                                         | To see                                      |
| ----------------------------------------------- | --------------------------------------- | ------------------------------------------- |
| [`marbles`](rust/examples/marbles/lib.rs)       | Glass and metal, ray traced             | SIMD, pixels by `jobs`                      |
| [`ink`](rust/examples/ink/lib.rs)               | A fluid to draw on                      | A simulation by `jobs`                      |
| [`particles`](rust/examples/particles/lib.rs)   | Up to two million that form shapes      | A `Worker` for the shapes, `jobs` to move them |
| [`glide`](rust/examples/glide/lib.rs)           | A paper plane over a land, through rings | A long start, some of it in each frame      |

[`kickshift`](rust/examples/kickshift/lib.rs) is a whole game, of car football: menus, matches
against bots, a cup, replays, sounds, and the pointer, fingers and keys. It draws its arena in
perspective, of shapes, and plays the animations of [its `.lottie`](rust/examples/kickshift/lottie)
in it: the ball, the effects and the skylines. `make script-examples` packs them into
`kickshift.lottie`.

What they share is in [`kit`](rust/examples/kit/mod.rs): vectors, colors, four numbers at once,
labels, and a synthesizer that makes their sounds in a `Worker`.

## In C

`c/dotlottie_script.h` is all there is to include. No library is needed, nor any of C's.

    clang --target=wasm32 -O3 -msimd128 -mbulk-memory -nostdlib -Wl,--no-entry -o snow.wasm snow.c

The pointer and the keys are read by `dl_device_event_at`, one event after the other. What
is held is for the script to keep.

Inputs are found by `dl_inputs_find`. A script that reads a text or a list has to say where
they go, once and outside of all functions: `DL_ROOM(4096)`, for up to 4,096 bytes. Each that
is read writes over the last.

Jobs are `DL_JOB` and `dl_jobs_run`. If a script brings a `malloc`, a job may not call it:
one that knows nothing of threads gives two jobs the same memory, and nothing says so.

Workers are `DL_MESSAGE`, `dl_worker_new`, `dl_worker_post`, `dl_worker_poll` and
`dl_worker_answer`. A script with workers has to have a `DL_ROOM` that is as large as its
largest message.

A player finds the stack pointer of a script that has jobs by how `clang` and `rustc` use
it. If it says that it cannot, as it may of another compiler, add
`-Wl,--export=__stack_pointer`.

The clang that comes with Xcode makes no WebAssembly. That of Homebrew's `llvm` does.

## In a .lottie

A `.lottie` is a ZIP. Its scripts are in `w/`, beside the animations (`a/`), pictures (`i/`),
fonts (`f/`) and sounds (`u/`) that they load by name:

    game.lottie
    ├── manifest.json
    ├── a/coin.json
    ├── u/coin.mp3
    └── w/game.wasm

```json
{
  "version": "2",
  "animations": [{ "id": "coin" }],
  "scripts": [{ "id": "game", "name": "Coins", "width": 800, "height": 600 }],
  "initial": { "script": "game" }
}
```

<a id="inputs-of-a-script"></a>The inputs of a script are listed with it:

```json
{
  "id": "game", "width": 800, "height": 600,
  "inputs": [
    { "id": "speed", "type": "number", "name": "Speed", "value": 200, "min": 0, "max": 500, "step": 10 },
    { "id": "sky", "type": "color", "value": "#87CEEB" },
    { "id": "level", "type": "choice", "value": 1,
      "options": [{ "value": 0, "name": "Easy" }, { "value": 1, "name": "Hard" }] },
    { "id": "player", "type": "text", "value": "Ada", "maxLength": 12 },
    { "id": "restart", "type": "trigger" },
    { "id": "score", "type": "number", "readonly": true }
  ]
}
```

`id` and `type` have to be there. `value` is what it starts as; without one that is 0, `false`,
black, the first option or nothing. `name`, `description`, `group`, `unit`, `min`, `max`,
`step` and `maxLength` are for whoever builds controls for them: the player holds nobody to
them. One that is `readonly` is only for the script to set while it runs, so it needs no
control. There are up to 256. One that is wrong is left out, as is a second of the same `id`, and
the script does not find it.

`initial` is what starts when the file is loaded:

| `initial`                                   | What runs                                                 |
| ------------------------------------------- | --------------------------------------------------------- |
| `{ "script": "game" }`                      | The script alone. The animations are there for it to load |
| `{ "animation": "main", "script": "game" }` | The script, over the animation                            |
| `{ "animation": "main" }`                   | The animation. The app can start a script later           |

`width` and `height` are the script's stage. Without them it is as large as the animation
that it starts over, so a script that starts alone needs them. `animations` may be empty,
but has to be there. Keep `version` at `"2"`. Players read a later one as that, and an earlier
one, or none, as the first version of the format, which has its files in other folders. A player
without scripts plays the first animation there is, and does not load a file that has none.

To pack one, from the folder it is in:

    zip -X -D -r ../game.lottie manifest.json a u w

It may have 4,096 files of up to 64 MiB, and may not be encrypted.

`dotlottie-js` does not know of scripts yet: it leaves them out of a file that it saves.

## In an app

| Rust                                           | C                                                          | Web                                       |
| ---------------------------------------------- | ---------------------------------------------------------- | ----------------------------------------- |
| `player.load_dotlottie_data(&file)`            | `dotlottie_load_dotlottie_data(player, file, size)`        | `player.load_dotlottie_data(file)`        |
| `player.set_autoplay_scripts(false)`           | `dotlottie_set_autoplay_scripts(player, false)`            | `player.set_autoplay_scripts(false)`      |
| `player.load_script(c"game")`                  | `dotlottie_load_script(player, "game")`                    | `player.load_script("game")`              |
| `player.load_script_data(&wasm, 800.0, 600.0)` | `dotlottie_load_script_data(player, wasm, size, 800, 600)` | `player.load_script_data(wasm, 800, 600)` |
| `player.unload_script()`                       | `dotlottie_unload_script(player)`                          | `player.unload_script()`                  |
| `player.is_script_running()`                   | `dotlottie_is_script_running(player)`                      | `player.is_script_running()`              |
| `player.script_error()`                        | `dotlottie_get_script_error(player, …)`                    | `player.script_error()`                   |
| `player.script_device_event(&event)`           | `dotlottie_script_device_event(player, events, count)`     | `player.script_device_event(kind, …)`     |
| `player.set_script_input(c"speed", value)`     | `dotlottie_set_script_input(player, "speed", &value)`      | `player.set_script_number("speed", 200)`  |
| `player.script_input(c"score")`                | `dotlottie_get_script_input(player, "score", &value)`      | `player.script_input("score")`            |
| `player.manifest()`                            | `dotlottie_get_manifest(player, …)`                        | `player.manifest_string()`                |
| `player.poll_script_input()`                   | `dotlottie_poll_script_input(player, &id, &value)`         | `player.poll_script_input()`              |
| `player.poll_script_log()`                     | `dotlottie_poll_script_log(player, &line)`                 | `player.poll_script_log()`                |
| `player.set_script_seed(7)`                    | `dotlottie_set_script_seed(player, 7)`                     | `player.set_script_seed(7)`               |

The player has to be built with the feature `script`, and to be given its canvas before a
file is loaded. A `.lottie` then starts the script that its `initial` names. An app that
loads files it does not trust to run code turns that off with `set_autoplay_scripts` before
it loads them, and can still start one by its id.

The two numbers are the stage: what the script is told it has, and is fitted to the canvas
as an animation of that size would be. One script runs at a time. That of a file runs until
the app loads something else, and goes on if it loads another animation of the same file;
one from `load_script_data` runs until it is unloaded or replaced. A script that fails is
stopped, and the animation plays on. One that does not return holds the thread that ticks the
player for ever: nothing limits how long it may take. An app that plays files of people it does
not trust can call `set_script_limit(true)` in Rust before it loads them. What a script does is
then counted, and one that does far more than a frame has time for is stopped. Loading a file
whose script fails is no error: ask for `script_error`.

What a script says with `log` is for who writes it, and goes nowhere by itself: ask for one line
after the other with `poll_script_log` until there is no more, also after a script has failed.
The last 256 are kept. The number that `seed` gives a script is another each time it starts. With
`set_script_seed` it is the one that the app says, so that a test sees the same each time.

A script draws in `tick`, also when no animation plays, or there is none. So go on calling
that while `is_script_running`.

Its sounds are heard if the player is built with the feature `audio` too: on the device that
the system has as its default, as loud as `set_audio_volume` says. Without that feature a
script runs all the same, and is silent. They stop while the app does not call `tick`.
Pausing the animation pauses neither the script nor its sounds. On the web a player has to be
given what plays them (`player.set_script_audio`), which `dotlottie-web` does, and a page
makes no sound before somebody touches it.

The manifest has the inputs of each script, with all that a UI needs to offer them:
`scripts[].inputs`, as JSON in C and on the web. Those of the script that runs are set and
read by their ids. The script has what is set
in the next `tick`, and after that the app asks what the script did, until there is no more:

```js
player.set_script_number("speed", 250);
player.fire_script_trigger("restart");
player.tick(delta);
for (let one; (one = player.poll_script_input()); ) console.log(one.id, one.value);
```

- An input is heard of once, as it is by then, however often it was set. Triggers come last,
  with how often they were fired.
- What is set while no script runs is kept for the next that starts, which has it in `init`.
  One that fails to start leaves it to the one after.
  So a saved game is set first, and the file loaded then. If another script still runs, unload
  it before: else it is that one's inputs that are set, and those it does not have are refused.
- On a page there is a function for each kind (`set_script_number`, `_boolean`, `_color`,
  `_choice`, `_text`, `_numbers`), and handing over an id takes longer than all the rest. For
  hundreds of numbers a frame, take `script_input_index` once and use `set_script_number_at`,
  or make them one input that is a list.
- One from `load_script_data` has no manifest, so it has no inputs.

A script hears of the pointer and the keys only what the app hands it with `script_device_event`,
before the `tick` that is to see it. Places are pixels of the canvas, from its top left, and
the player finds where on the stage that is. On a page, [`web/input.js`](web/input.js) does all of it:

```js
import { listen } from "./input.js";
const input = listen(canvas, player, { keeps: true });

// Each frame:
input.send();
player.tick(delta);
```

`keeps` is for what a script cannot say itself, as it runs later: that the page is not to
scroll by what is done on the canvas.

## To have it fast

- Setting something is written down in the script's own memory, and costs some
  nanoseconds. Asking (`bounds`, `contains`, `pick`, `measure`, `frame`) has the player do
  all that was written down first, and answer: about a tenth of a microsecond natively,
  and one on the web. `measure` and `line-count` lay the text out, which takes three more.
- Reading an input costs what reading a variable does, but for a text or a list. A chart of
  10,000 points is one input that is a list, and not 10,000 numbers.
- Filling the slots of an animation takes about as long as showing another of its frames,
  whether that is one slot or fifty. To set one to what it is costs next to nothing.
- Make nodes in `init` and hide those that are not needed, rather than make and drop them
  each frame.
- Work of a quarter of a millisecond or more is faster on every core (`jobs::run`;
  `dl_jobs_run` in C). Less than that may not be: the threads have to wake up first.
- Give a long path at once (`set-path`; `Path` in Rust), not line by line.
- Compile with SIMD. A player whose engine has none says so (`SimdUnsupported`), and can
  then be given a build without.
- A picture of the script's own pixels is drawn five times as fast where a pixel of it is one
  of the stage. Stretching one over 1280 x 720 takes some 7 to 10 ms.
- Drawing takes most of a frame. Blurs and masks of large groups take the most of that.
