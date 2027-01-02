## 0.1.65 (2027-01-02)

### Features

- fix: markers and segments no longer show their end frame

#### fix: load files whose manifest `background` is a number

The dotLottie 2.0 spec defines `background` as a u32 color. Such a manifest was rejected, so the whole file failed to load. `ManifestAnimation::background` is now an `Option<u32>`, and the manifest JSON has it as a number. A value of another type is ignored, so files with a string still load, without a background.

## 0.1.64 (2026-12-28)

### Features

- feat: `dotlottie_version` in the C API returns the version of the library

#### feat: scripts and WGSL shaders for dotLottie on WebGPU, an experiment

A WebGPU player for the web that is built with the new `experimental-scripting` feature runs a WebAssembly script that draws over the animation that plays, or by itself: shapes, texts, pictures, the animations of its .lottie, and what WGSL shaders make. `dotlottie-rs/wit/script.wit` is all that a script can call and all that is needed to write one, in any language that compiles to WebAssembly. The feature is off by default, and a build without it is as it was.

- A .lottie can have scripts, in `w/`, and its manifest says which one starts with it: over an animation, or alone. `set_autoplay_scripts(false)` has a player not start them. `load_script` starts one of the file by its id and `load_script_data` one from bytes, with `unload_script`, `is_script_running` and `script_error`.
- Shaders are WGSL files in `x/`. A script fills surfaces with them, draws meshes in 3D, has them read other surfaces and what was there before, and has them change a text, an animation or any other node. A picture shows a surface, so it is moved, clipped, masked and blended like all else. A mistake in a shader is told in the log, and nothing is drawn with it.
- `jobs` has a script do work on every core within a frame, and `workers` has it done on another thread while frames go on. `jobs` needs a page that is cross-origin isolated: elsewhere they run one after the other. `set_script_threads` and `set_script_threads_url` are for the app to say how many threads there may be, and where they are loaded from.
- Scripts, their jobs and their workers may be built with SIMD.
- A script can have inputs: numbers, booleans, colors, choices, texts, lists of numbers and triggers. The manifest lists them, and both the app and the script read and set them, with `set_script_number` and one for each other kind, `script_input` and `poll_script_input`.
- Pointers, keys, text and scrolling reach a script by `script_device_event`.
- Scripts can fill the slots of an animation that they show, find its markers, play sounds, log, and ask for the time.
- A script that fails is stopped, and the animation plays on. One that computes for more than 2^28 units in a frame, or in its `init`, is stopped too, which `script_error_code` tells as `ScriptTimeout`. `set_script_limit` sets another limit, or none with 0. What the player holds for a script may come to 256 MiB, and as much again on the GPU.

Until version 1.0.0 of `script.wit`, scripts may have to be built again for a later player.

It also fixes how the WebGPU player blends where color and opacity are not blended alike: the two were the wrong way round.

## 0.1.63 (2026-12-22)

### Features

- feat: bump thorvg to upstream main (1.2.0-dev)
- feat: `tvg-simd` on wasm32-unknown-unknown, and a `wasm-simd` make target

#### feat: player-owned pixel buffer, specific errors and bounded C string getters

`Player::set_sw_target(width, height, color_space)` now allocates the pixel buffer; read it with `Player::pixels()`. To draw into memory you own, use the unsafe `Player::set_sw_target_raw`. A failed load says why (`InvalidArchive`, `ManifestNotFound`, `AnimationNotFound`, `InvalidAnimation`) instead of `Unknown`, with matching C result codes. Players that load the same .lottie file share one copy of it.

Existing callers must change:

- The thread count is process-wide: `set_threads` and `dotlottie_set_threads` replace `Player::with_threads` and the argument of `dotlottie_new_player`.
- Every C getter that fills a string buffer takes a `capacity` argument before `size_out`, and returns `BufferTooSmall` when the buffer is too short.
- `load_animation_data` takes `&str`, `animation_size` returns `(f32, f32)`, and `StateMachineEngine::get_inputs` returns `(name, InputType)` pairs.
- `override_current_state` is removed from the Rust, C and WASM APIs.

### Fixes

- fix: redraw after a theme or slot change on a still frame
- fix: `tvg-simd` on arm64_32-apple-watchos

## 0.1.62 (2026-12-11)

### Fixes

#### fix: keep `SetString` literal values that match an input name

A state machine `SetString` action now reads another input only when `value` starts with `$`. A plain value such as `"idle"` was replaced by the contents of an input with that name.

## 0.1.61 (2026-11-27)

### Features

- feat: bump thorvg to v1.1.4

#### feat: state machine override, input reset and input listing in the C API

Adds `dotlottie_state_machine_override_current_state`, `dotlottie_state_machine_reset_input`, `dotlottie_state_machine_get_inputs_count`, `dotlottie_state_machine_get_input_name` and `dotlottie_state_machine_get_input_type` to the C API. The WASM bindings already had these, so native wrappers can now offer them too.

#### feat: GIF image assets

Adds a `tvg-gif` feature that enables ThorVG's GIF loader. GIF image assets then render, embedded or external. An animated GIF shows its first frame only.

The feature is off by default. The loader does not limit the image size a GIF declares, so enable it only for trusted assets.

#### feat: stride for the software target

`Player::set_sw_target` and `dotlottie_set_sw_target` take a `stride` argument before `width`. Pass the width to keep the old behaviour. A larger stride targets a region of a wider pixel buffer, so several players can share one buffer.

This changes both signatures: existing callers must add the argument.

#### feat: typed bezier path slot setters for C and WASM

Adds `dotlottie_set_bezier_path_slot` to the C API and `set_bezier_path_slot` to the WASM bindings. Bezier path slots and the `"BezierPath"` theme rule are no longer marked experimental.

#### feat: wav, flac, ogg and m4a audio

Adds opt-in `audio-wav`, `audio-flac`, `audio-ogg` and `audio-m4a` features alongside the default MP3. Each enables the matching rodio decoder on native targets and the format's blob MIME type on the web. rodio is bumped to 0.21, which decodes `.m4a` files that rodio 0.17 panicked on.

#### feat: publish to crates.io

The crate is now published to crates.io on every release. Default features include the ThorVG software renderer (`tvg-cpu`) with PNG, JPEG, WebP, TTF, expressions and threads. Use `default-features = false` to choose your own set.

### Fixes

#### chore: Rust 1.89 and dependency upgrades

The minimum supported Rust version is now 1.89. rodio moves to 0.23, miniz_oxide to 0.9 and wasm-bindgen to 0.2.130. `cbindgen` is only built when the `c_api` feature is on.

#### fix: replay full-span audio on loop, seek and stop

An audio layer that spans the whole animation played once and then stayed silent on later loops, after `stop()` then `play()`, and after seeking back to the start.

#### fix: audio volume uses the left channel

Static audio levels such as `[100, 0]` played silent because ThorVG read the right channel. ThorVG now reads the left one, like lottie-web.

#### fix: regenerate the C header when the C API changes

`build/dotlottie_player.h` was only regenerated when ThorVG sources changed, so an incremental build after a C API change kept the old header.

#### fix: renderer crashes and stalled rendering

- `set_sw_target` rejects a buffer that is too small or a size that overflows, and `dotlottie_set_sw_target` returns `InvalidParameter` for a NULL buffer.
- A slot or theme rule whose id is not in the animation is ignored. Before, every later render failed.

#### fix: state machines skip unknown entries and keep events pending

Unknown state, transition, guard, action, interaction and input entries are now skipped instead of failing the whole file. A fired event stays pending until a transition is taken or the state exits, so a transition that waits for a later input change can still see it.

#### fix: mute web audio at volume 0

On iOS Safari, `set_audio_volume(0)` did not silence a playing animation, because script cannot change `HTMLMediaElement.volume` there. A volume of 0 now also sets `muted`.

#### fix: web audio levels outside 0–100% no longer break the player

An audio layer above 100% or below 0 made `HTMLMediaElement.volume` throw, which left the player unusable. The web backend now clamps the level to [0, 1].

## 0.1.60 (2026-10-26)

### Features

#### single src field for image rules (#585)

#### expose set_image_slot binding (#590)

#### state machine tweening redirection (#592)

#### external assets resolver (#602)

#### render a placeholder for images that fail to resolve (#604)

#### experimental video support (#609)

#### bump thorvg to v1.1.3 (#616)

#### bezier path slots (#608)

#### feat: bezier path slots

Adds experimental bezier path slots (`set_bezier_path_slot`, `"BezierPath"` theme rule). Themes now skip unknown rule types instead of failing.

### Fixes

#### initialize audio manager when loading JSON animations (#582)

#### 🐛 reset_theme clear slots instead of reseting the slots (#586)

#### normalize image slots before handing them to ThorVG (#591)

#### accept fractional keyframe frames in themes and slots (#610)

#### sync audio playback with seek, segments, speed and direction (#611)

## 0.1.59 (2026-08-22)

This version was never published because its release build failed. Its changes shipped in 0.1.60.

### Features

#### single src field for image rules (#585)

#### expose set_image_slot binding (#590)

#### state machine tweening redirection (#592)

#### external assets resolver (#602)

#### render a placeholder for images that fail to resolve (#604)

#### feat: state machine tweening redirection

Tweened transitions are now interruptible. A transition arriving while a tween is in
flight retargets it from the currently interpolated pose instead of being ignored until
the tween finishes.

Behavioural changes with no opt-out:

- All tweened transitions are interruptible. Blocking can be recreated with a
  boolean-input guard where it is actually wanted.
- Inputs can be set while tweening; the previous no-op guards on
  `set_numeric` / `set_string` / `set_boolean` are gone.
- The transition pipeline now runs during a tween, evaluating the source state.

`current_frame()` now settles on the target frame once a tween completes, instead of
keeping the frame the tween started from.

Also bumps ThorVG to v1.1.0 for the dynamic tweening API.

#### refactor: rework error handling

### Fixes

#### initialize audio manager when loading JSON animations (#582)

#### 🐛 reset_theme clear slots instead of reseting the slots (#586)

#### normalize image slots before handing them to ThorVG (#591)

#### accept fractional keyframe frames in themes and slots (#610)

#### sync audio playback with seek, segments, speed and direction (#611)

#### refactor: audit wasm GL/WebGPU stubs

## 0.1.58 (2026-06-22)

### Features

#### add watchOS support (#542)

#### upgrade to thorvg v1.0.4 (#555)

#### added fmt and clippy checks on git pre-hooks (#568)

#### upgrade thorvg to v1.0.5 (#574)

#### 🎸 [state machine] added elapsed_time reserved input (#571)

#### update ThorVG to v1.0.6 (#578)

#### state machine SetRandom, Clamp, Multiple, Floor actions  (#577)

#### webgpu for macos + ios (#576)

### Fixes

#### emit cargo:root= so dependents can locate ThorVG artifacts (#538)

#### use stable Rust toolchain for WASM release build (#540)

#### default crate-type to rlib for portability (#539)

#### respect externally-set CXXSTDLIB env var (#541)

#### add rerun-if-changed directives for ThorVG sources (#543)

#### exclude wasm stubs from generated C header (#550)

#### bridge wgpuSurfaceConfigure to native C ABI (#572)

## 0.1.57 (2026-04-10)

### Features

#### Added windows build support (#534)

#### experimental dotlottie audio support (#469)

### Fixes

#### ignore animation property on GlobalState (#512)

#### cross-animation state machine transitions (#513)

#### SM tweening for no-segment states and reverse playback modes (#514)

#### remove redundant width/height from load methods and remove resize (#531)

#### skip background shape when fully transparent (#533)

## 0.1.56 (2026-03-29)

### Features

#### upgrade to thorvg v1.0.3 (#506)

#### add console_error_panic_hook for wasm builds (#507)

#### allow passing display and surface handle to the tvg gl target (#505)

### Fixes

#### correct frame tweening correctness bugs (#491)

#### align wasm-bindgen feature flag with c_api's (#502)

#### 🐛 gl build for android (#503)

#### add missing isdigit/tolower stubs and remove JS post-processing (#508)

#### use straight alpha for SW renderer to fix dark colors (#509)

#### reapply active theme after load_animation (#511)

#### adjust playback mode setting to prevent spurious OnComplete event (#510)

## 0.1.55 (2026-03-13)

### Features

#### update thorvg to v1.0.x (#460)

#### thorvg wgpu/opengl renderers (#457)

#### feature flagging for theming, state machines and dotlottie  (#464)

#### add WgpuTargetType to distinguish surface vs texture rendering (#467)

#### feature flagging that prevents loss of symbols (#470)

#### add wasm32-unknown-unknown target support via wasm-bindgen (#473)

#### improve slot management with per-slot lifecycle and getter/reset APIs (#474)

#### update thorvg to v1.0.2 (#490)

### Fixes

#### 🐛 ci (#451)

#### make dotlottie-rs publishable to crates.io (#468)

#### reload fallback font on engine re-initialization (#471)

#### fix crash when switching renderer + per-instance GL context (#483)

#### 🐛 use-after-free in TvgAnimation::load_data with threaded (#484)

#### replace fallback font subset to fix number glyph glitches (#487)

#### add tvg-webp to WASM build features (#488)

## 0.1.54 (2025-12-17)

### Fixes

#### missing number glyphs in fallback font (#437)

## 0.1.53 (2025-12-08)

### Features

#### update thorvg to  v1.0-pre33 (#434)

## 0.1.52 (2025-11-21)

### Features

#### upgrade thorvg to v1.0.0-pre31 (#425)

#### improve slots apis (#430)

## 0.1.51 (2025-11-04)

### Features

#### add experimental text slot handling for dotLottie themes (#407)

#### add registerFont API for custom TTF font loading (#422)

### Fixes

#### preserve theme_id across state machine transitions (#417)

#### remove redundant renderer.update() call in set_slots() (#418)

#### reject invalid segments where start >= end (#419)

#### add Linux artifact to release assets in knope.toml (#421)

## 0.1.50 (2025-10-27)

### Features

#### update thorvg to v1.0-pre30

#### added benchmarking to pr checks (#400)

#### add linux(x86_64 & arm64) targets (#412)

#### added state_machine_get_inputs (#413)

#### add wasm support for safari version >= v13.0.0 (#416)

### Fixes

#### ensure renderer updates and marks state as updated in set_slots (#408)

## 0.1.49 (2025-10-03)

### Features

#### dotLottie v2.0 font assets support (#404)

### Fixes

#### preserve layout property when entering state (#402)

## 0.1.48 (2025-09-29)

### Features

#### update thorvg to v1.0-pre26 (#377)

#### added loop count (#383)

#### input referencing for SetTheme and OpenUrl actions (#389)

#### control animation transform on the canvas (#390)

#### upgrade to thorvg v1.0-pre29 (#398)

#### add set_quality API to balance Lottie effect performance and quality (#399)

### Fixes

#### create version in makefile

#### reset playback config when state machine is stopped (#380)

#### framework sym links for macos (#381)

#### render current frame after resize (#385)

#### added clamps to setFrame and setProgress actions (#387)

#### dont fire value change event if value is the same (#388)

#### pause state machine during tweening to prevent invalid transitions (#393)

#### create open url config before entering first state (#391)

#### added bundle identifier to root info.plist (#397)

## 0.1.47 (2025-08-12)

### Features

#### update thorvg submodule to v1.0-pre25 (#367)

#### add ThorVG multithreading support (#371)

#### add ThorVG SIMD support (#374)

## 0.1.46 (2025-07-29)

### Features

#### mac catalyst support, codesigning for apple (#354)

### Fixes

#### Observer & StateMachineObserver Emscripten bindings (#361)

## 0.1.45 (2025-07-23)

### Features

#### update thorvg v1.0-pre23 (#355)

#### upgrade to thorvg-1.0-pre24 (#357)

## 0.1.44 (2025-06-23)

### Features

#### reduced binary size through dependency cleanup and optimization

### Fixes

#### Implement Error for LottieRendererError and TvgError (#345)

#### handle missing image assets gracefully (#347)

## 0.1.43 (2025-06-07)

### Features

#### enable ttf font loader in ThorVG (#334)

#### 🎸 add 16KB page size support for arm64 & x86_64 Android (#330)

#### target Android API level 21 for wider device support (#332)

#### add support for Apple visionOS & tvOS (#327)

#### refactor: replace base64 encoding dependency with custom implementation

#### refactor: simplify error handling and remove unnecessary error details

#### binary size improvement by removing external webp/png/jpeg dependencies in favor of ThorVG's internal implementations

### Fixes

#### correct internal frame buffer length (#336)

#### remove emscripten Observer bindings violating CSP in WASM (#338)

## 0.1.42 (2025-05-28)

### Features

#### lazily create the animation and background shape right after setting the frame buffer and renderer target

#### upgrade thorvg v1.0-pre21

### Fixes

#### on_loop_complete event firing issue in state machine

#### optimize frame buffer reuse to reduce unnecessary memory allocations

## 0.1.41 (2025-05-16)

### Features

#### add animation_id to DotLottieConfig (#317)

#### upgrade to ThorVG@v1.0-pre20 (#321)

### Fixes

#### active_animation_id not being updated when the .lottie file is initially loaded (#320)

#### return unadjusted frame count from total_frames()  (#319)

## 0.1.40 (2025-04-16)

### Features

#### state machine support

#### feat: add support for state machines, bumps ThorVG to version 1.0-pre19

Added cross-platform state machine support. State machines allow you to create deep interactive scenarios with Lottie animations. With a single state machine definition file your animations can become interactive across Web, Android and iOS.

To get started you can either load a state machine via a string with it's contents like so:

```rust
const success = animation.stateMachineLoadData("{initial: ...}");
```

Or from a definition file inside your .lottie:

```rust
const success = animation.stateMachineLoad("state_machine_id");
```

The to start it:

```rust
const success = animation.stateMachineStart();
```

You can add a state machine observer like so:

```rust
struct MyStateMachineObserver;

impl StateMachineObserver for MyStateMachineObserver {
    fn on_transition(&self, previous_state: String, new_state: String) {
        println!(
            "[state machine event] on_transition: {} -> {}",
            previous_state, new_state
        );
    }

    ...
}

    let observer: Arc<dyn StateMachineObserver + 'static> = Arc::new(MyStateMachineObserver {});

    animation.state_machine_subscribe(observer.clone());
```


Notes:

- This update also includes support for event observer bindings for WASM. All player events are supported alongside state machine events.

- Bumps ThorVG to v1.0-pre19 for the use of new OBB (Oriented Bounding Box) support.

## 0.1.39 (2025-03-31)

### Features

#### optimize WASM build for size  (#301)

#### upgrade thorvg v1.0-pre14 (#303)

#### add tweening between markers and frames (#294)

#### 🎸 pick up .lot ext from dotLottie files (#308)

#### upgrade thorvg-v1.0-pre18 (#313)

#### feat: add animation tweening support

Added new tweening capabilities to smoothly animate between frames using cubic bezier easing:

- Added `tween` method to directly tween between two frames with linear progress:

  ```rust
  animation.tween(10.0, 20.0, 0.5); // Tween from frame 10 to 20 at 50% progress
  ```

- Added `tween_to` method for time-based tweening with custom easing:

  ```rust
  // Tween to frame 20 from the current frame over 2 seconds using custom easing curve
  animation.tween_to(20.0, 2.0, [0.4, 0.0, 0.6, 1.0]);
  ```

- Added `tween_to_marker` method for marker-based tweening with custom easing:

  ```rust
  // Tween to marker "jump" from the current frame over 2 seconds using custom easing curve
  animation.tween_to_marker("jump", 2.0, [0.4, 0.0, 0.6, 1.0]);
  ```

- Added helper methods to manage tween state:
  - `is_tweening()` - Check if animation is currently tweening
  - `tween_update()` - Update tween progress based on elapsed time

The tweening implementation uses cubic bezier interpolation for smooth easing effects. The easing curve is defined by control points P1(x1,y1) and P2(x2,y2), with P0(0,0) and P3(1,1) fixed.

#### feat: update hit detection from simple layer bounding box to OBB (Oriented Bounding Box)

### Fixes

#### 🐛 WASM build fails with nightly toolchain (#300)

#### chore: Update ThorVG to v1.0-pre12

## 0.1.38 (2025-01-24)

### Features

#### update thorvg to v1.0-pre11 (#288)

## 0.1.37 (2025-01-17)

### Features

#### upgrade thorvg v1.0-pre10 (#244)

### Fixes

#### 🐛 memory leak when LottieRenderer is created (#282)

## 0.1.36 (2025-01-03)

### Features

#### upgrade to thorvg v0.15.8 (#277)

## 0.1.35 (2025-01-02)

### Features

#### optimize android/ios release binaries for size (#274)

#### update thorvg to v0.15.7 (#276)

### Fixes

#### thorvg engine init and termination (#265)

## 0.1.34 (2024-12-09)

### Features

#### 🎸 upgrade to thorvg v0.15.6

### Fixes

#### add -Dfile=false flag for thorvg wasm builds to resolve runtime errors related to missing filesystem operations (#267)

#### minimum deployment version of the iOS and MacOSX targets (#269)

## 0.1.33 (2024-11-20)

### Features

#### made thorvg an optional dependency (#248)

#### update thorvg to version 0.15.2 (#255)

#### Update thorvg to v0.15.4 (#262)

#### handling of dotLottie v2 specs  (#254)

### Fixes

#### removed unused lib.rs file (#247)

## 0.1.32 (2024-10-07)

### Features

#### migration to conan for dotlottie-rs (#225)

#### c-api (#237)

#### chore(dependencies): 🤖 upgrade thorvg v0.14.9

#### chore(dependencies): 🤖 upgrade thorvg v0.15.0

## 0.1.31 (2024-09-04)

### Features

#### added GlobalState node type (#215)

#### bump thorvg to v0.14.5 (#216)

#### layer detection api (#217)

#### x86 android support (#218)

#### bump thorvg to v0.14.8

### Fixes

#### thorvg canvas resize problem. (#206)

#### corrected thorvg canvas sync (#222)

## 0.1.30 (2024-08-01)

### Fixes

#### clippy lints (#213)

## 0.1.29 (2024-07-30)

### Fixes

#### deleted extra println (#211)

## 0.1.28 (2024-07-30)

### Fixes

#### post_event return codes (#207)

## 0.1.27 (2024-07-29)

### Features

#### interactivity sync state (#203)

### Fixes

#### iOS build issue caused by meson 1.5.0 (#204)

#### rolled thorvg back to 0.13.8 (#208)

## 0.1.26 (2024-07-12)

### Fixes

#### chore(dependencies): 🤖 upgrade thorvg@0.14.1

## 0.1.25 (2024-07-05)

### Features

#### chore: 🤖 upgrade thorvg@0.14.0

## 0.1.24 (2024-06-27)

### Features

#### 🎸 expose lottie animation original size (#180)

#### added context methods (#191)

#### added load_state_machine_data (#190)

#### chore(wasm): 🤖 reduce WASM binary size

- **WASM Binary Optimization:**

  - Applied the `-Oz` flag with `emcc` for size optimization.
  - Used the compact `emmalloc` allocator.
  - Used the rust nightly toolchain to remove location details and panic string formatting for a smaller binary size.
  - Reduced binary size by ~142 KB (from 1,245,102 bytes to 1,099,243 bytes).

- **JavaScript Glue Optimization:**

  - Enabled the Closure compiler with the `--closure=1` flag.
  - Reduced glue code size by ~36.88 KB (from 67,964 bytes to 30,197 bytes).

### Fixes

#### removed commented out target_arch (#184)

#### iOS bundle minimum supported version on AppStore fix (#185)

#### 🐛 manifest_string() panics when no manifest available (#189)

#### chore(dependencies): 🤖 upgrade uniffi-rs to v0.28.0

## 0.1.23 (2024-06-19)

### Features

#### dotLottie interactivity v0.1 (#166)

## 0.1.22 (2024-06-13)

### Fixes

#### 🐛 incorrect ios build env variable (#177)

## 0.1.21 (2024-06-13)

### Fixes

#### 🐛 prevent inlining of already embedded image assets in .lottie (#173)

#### wrong minimum OS version on binary target (#174)

#### chore(dependencies): 🤖 thorvg v0.13.7, emsdk v3.1.61, uniffi-rs v0.27.3

## 0.1.20 (2024-05-31)

### Features

#### 🎸 segment duration getter (#161)

#### 🎸 add tvg_canvas_set_viewport integration and bindings (#158)

#### chore: 🤖 update ThorVG 0.13.5

#### feat: 🎸 add tvg_canvas_set_viewport integration and bindings

#### feat(playback): 🎸 segment duration getter

### Fixes

#### 🐛 update speed causes animation frame jump (#160)

#### chore: 🤖 update ThorVG 0.13.6

#### fix(playback): 🐛 update speed causes animation frame jump

## 0.1.19 (2024-05-21)

### Features

#### chore: 🤖 Upgrade ThorVG to v0.13.4 (#148)

Release details: [ThorVG v0.13.4](https://github.com/thorvg/thorvg/releases/tag/v0.13.4)

### Fixes

#### perf: 🚀 Optimize frame interpolation by rounding to 3 decimal places (#148)

## 0.1.18 (2024-05-20)

### Features

#### 🎸 active_animation_id() (#125)

#### 🎸 create_default_config ffi (#129)

#### Add `active_theme_id` function (#131)

### Fixes

#### 🐛 unexpected is_complete result for Bounce modes on load (#130)

#### 🐛 invalid embed of image assets (#132)

#### 🐛 failed to reach end frame on frame interpolation enabled (#134)

#### 🐛 play() after set_frame() resets the animation (#135)

#### 🐛 .lottie file load failure with float speed property (#151)

## 0.1.17 (2024-05-02)

### Features

#### 🎸 active_animation_id() (#125)

#### 🎸 create_default_config ffi (#129)

#### Add `active_theme_id` function (#131)

### Fixes

#### 🐛 unexpected is_complete result for Bounce modes on load (#130)

#### 🐛 invalid embed of image assets (#132)

#### 🐛 failed to reach end frame on frame interpolation enabled (#134)

#### 🐛 play() after set_frame() resets the animation (#135)

## 0.1.16 (2024-04-03)

### Features

#### 🎸 markers (#89)

#### 🎸 theming (#81)

#### 🎸 layout config (#93)

#### 🎸 revert loaded theme (#104)

#### updated readme (#105)

### Fixes

#### 🐛 ensure canvas is cleared before loading a new animation (#86)

#### 🐛 segmentation fault when LottieRender is dropped (#91)

#### 🐛 markers emscripten wasm bindings (#96)

#### 🐛 added a guard for is_complete (#97)

#### 🐛 unnecessary extra array wrapper in theme serialization (#98)

#### added thorvg backlink inside readme (#120)

## 0.1.15 (2024-02-22)

### Fixes

#### added load_error event (#75)

#### 🐛 memory access out of range on resize (#76)

#### 🐛 on_loop/on_complete events are not triggered when in Reverse/Forward modes (#77)

#### 🐛 reset playback_state,loop_count,start_time on load (#71)

#### 🐛 pass animation data to tvg_picture_load_data as a valid C string (#78)

#### 🐛 themes structure in manifest file (#65)

#### re-init dotlottie manager when loading from animation_data (#85)

#### build workflow fix for missing symbols (#87)

## 0.1.14 (2024-02-20)

### Fixes

#### added load_error event (#75)

#### 🐛 memory access out of range on resize (#76)

#### 🐛 on_loop/on_complete events are not triggered when in Reverse/Forward modes (#77)

#### 🐛 reset playback_state,loop_count,start_time on load (#71)

#### 🐛 pass animation data to tvg_picture_load_data as a valid C string (#78)

#### 🐛 themes structure in manifest file (#65)

#### re-init dotlottie manager when loading from animation_data (#85)

## 0.1.13 (2024-02-02)

### Features

#### 🎸 add a way to check if the animation is completed (#58)

#### 🎸 add events support (#46)

#### 🎸 add unsubscribe method (#64)

#### removed manifest setting loading (#67)

### Fixes

#### 🐛 resume playing from the current_frame after pause (#55)

#### 🐛 start_time not updated on set_frame (#56)

#### 🐛 direction change while animation is playing (#60)

#### 🐛 resize method to validate and update the width,height (#57)

#### 🐛 events interface issue in foreign language (#62)

#### 🐛 uniffi-bindgen-cpp doesn't support WithForeign (#63)

#### 🐛 missing [byRef] udl syntax in unsubscribe method (#66)

#### 🐛 rwlock read lock would result in deadlock (#68)

#### 🐛 only pause if animation is playing (#69)

#### 🐛 set_frame to return an error for invalid frame number (#70)

## 0.1.12 (2024-01-22)

### Features

#### 🎸 bounce modes (#41)

#### 🎸 segments (#45)

#### 🎸 background color (#48)

#### 🎸 emscripten bindings .d.ts module generation  (#49)

#### added crate to manage .lotties (#23)

### Fixes

#### 🤖 update emscripten bindings (#40)

## 0.1.11 (2024-01-15)

### Features

#### 🎸 init playback controls implementation (#31)
