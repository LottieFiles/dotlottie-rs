---
default: minor
---

# feat: scripts and WGSL shaders for dotLottie on WebGPU, an experiment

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
