---
default: minor
---

# feat: scripts for dotLottie, a preview

A player built with the new `scripting` feature runs a WebAssembly script that draws with ThorVG, over the animation that plays or by itself: shapes, texts, pictures and the animations of its .lottie. `dotlottie-rs/wit/script.wit` is all that a script can call and all that is needed to write one, in any language that compiles to WebAssembly.

- A .lottie can have scripts, in `w/`, and its manifest says which one starts with it: over an animation, or alone. `set_autoplay_scripts(false)` has a player not start them. This changes `DotLottieManager::active_animation_id`, which is now an `Option`, as a file need not have an animation.
- `load_script` starts one of the file by its id and `load_script_data` one from bytes, with `unload_script`, `is_script_running` and `script_error`, in Rust and on the web. In C they are `dotlottie_load_script`, `dotlottie_load_script_data`, `dotlottie_unload_script`, `dotlottie_is_script_running` and `dotlottie_get_script_error`.
- A script can have inputs: numbers, booleans, colors, choices, texts, lists of numbers and triggers. The manifest lists them (`ManifestScript::inputs`), and both the app and the script read and set them. In Rust that is `set_script_input`, `script_input` and `poll_script_input`, in C `dotlottie_set_script_input`, `dotlottie_get_script_input` and `dotlottie_poll_script_input`, and on the web `set_script_number` and one for each other kind, `script_input` and `poll_script_input`. What is set before a script starts is there from its start on.
- Pointers, keys, text and scrolling reach a script by `script_device_event`, or `dotlottie_script_device_event` in C.
- Scripts can fill the slots of an animation that they show, each node for itself, and find its markers by name.
- Scripts can log, which the app reads with `poll_script_log` (`dotlottie_poll_script_log` in C). They can ask for the date and the time, and for a number to start their random numbers with, which `set_script_seed` (`dotlottie_set_script_seed`) makes the same each time.
- Scripts can play sounds: an MP3 or a WAV of the .lottie, or samples that they make. The player has to be built with the `audio` feature too for them to be heard. On the web they are played by what `set_script_audio` is given.
- A script that fails is stopped, and the animation plays on. One that computes for more than 2^28 units in a frame, or in its `init`, is stopped too: that is about a second on a fast computer, longer on a phone, and counted the same on every device. `set_script_limit` (`dotlottie_set_script_limit`) sets another limit, or none with 0, and `script_error_code` on the web and `dotlottie_get_script_error_code` in C tell this from other errors as `ScriptTimeout`.
- What the player holds for a script outside of the memory of its module may come to 256 MiB, and a script that goes past it is stopped. These are pictures, animations, fonts, paths and texts. Pictures that no node shows are let go of first.
- The engine is the browser's on the web, WAMR on Android and on Apple's systems other than macOS, and wasmtime on macOS, Linux and Windows. Android and watchOS have none yet where they are 32-bit, and a build with `scripting` fails there. A notarized macOS app needs the `com.apple.security.cs.allow-unsigned-executable-memory` entitlement to run scripts.

The feature is off by default. It is a preview: until version 1.0.0 of `script.wit`, scripts may have to be built again for a later player.
