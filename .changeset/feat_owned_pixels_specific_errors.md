---
default: minor
---

# feat: player-owned pixel buffer, specific errors and bounded C string getters

`Player::set_sw_target(width, height, color_space)` now allocates the pixel buffer; read it with `Player::pixels()`. To draw into memory you own, use the unsafe `Player::set_sw_target_raw`. A failed load says why (`InvalidArchive`, `ManifestNotFound`, `AnimationNotFound`, `InvalidAnimation`) instead of `Unknown`, with matching C result codes. Players that load the same .lottie file share one copy of it.

Existing callers must change:

- The thread count is process-wide: `set_threads` and `dotlottie_set_threads` replace `Player::with_threads` and the argument of `dotlottie_new_player`.
- Every C getter that fills a string buffer takes a `capacity` argument before `size_out`, and returns `BufferTooSmall` when the buffer is too short.
- `load_animation_data` takes `&str`, `animation_size` returns `(f32, f32)`, and `StateMachineEngine::get_inputs` returns `(name, InputType)` pairs.
- `override_current_state` is removed from the Rust, C and WASM APIs.
