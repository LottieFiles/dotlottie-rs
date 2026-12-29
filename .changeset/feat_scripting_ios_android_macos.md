---
default: minor
---

# feat: scripts and WGSL shaders on iOS, Android and macOS

Builds with `experimental-scripting` and `tvg-wg` now run scripts and their shaders natively, not only on the web. The feature is still an experiment and off by default. `script.wit` has not changed, so a .lottie made for the web player runs as it is.

- Scripts run on WAMR, an interpreter, on iOS, Android and macOS, and on wasmtime on Linux and Windows. The build refuses the feature on tvOS, watchOS, visionOS and 32-bit machines.
- The C API has the script functions, and scripts are heard in builds with `audio`.
- A GPU device that is lost is replaced, and the animation and its script are set up again.

Existing callers of `tvg-wg` must change: `dotlottie_set_wg_target(player, kind, window, display, width, height)`, and `Player::set_wg_target` in Rust, take a window or a layer instead of a GPU device. All players share one device that the library makes. A script needs this target before its file is loaded.

It also fixes the generated C header, which did not compile as C in 0.1.64.
