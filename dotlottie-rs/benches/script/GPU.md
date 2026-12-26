# Shaders for scripts: what they cost

Measured with the feature `script-gpu` on 2026-12-26 and 27. A script loads a WGSL file from `x/` of
its .lottie and draws with it, by `gpu` in `wit/script.wit`. ThorVG draws all else with WebGPU too,
on the same device, and shows what a shader drew without a copy.

## In short

- **A shader holds the app's thread for 0.2 to 0.4 ms a frame on macOS, and the page for 0.3 to 0.4 ms
  in Chromium**, whatever it draws. Ray traced marbles at 1280 x 720 held the page for 190 ms a frame
  when a script computed them.
- **Scripts and shaders make the player 2.9 MB larger on iOS, 3.7 MB on Android and 590 KB on the
  web**, of the 600 KB that are allowed there.
- **The first start ever is slow**, as shaders are compiled while the app's thread waits: 0.35 s for
  Glide on macOS, and more than 3 s in the iOS simulator. A phone was not measured. The system keeps
  them, so the next start is quick.

## How it was measured

On an M1 Pro **in Low Power Mode**, so another day is faster. Times are medians of 60 frames. `lava` is
a light shader, `marbles` a heavy one that follows 4 rays for each pixel, and `boxes` is 1,728 lit
boxes in 3D with depth. Over each ThorVG draws a circle. A surface is as large as the canvas.

    cargo bench --features script-bench,script-gpu,tvg-wg --bench gpu -- [scene.lottie] [--paced] [--bmp=folder]
    make wasm-script-gpu
    node dotlottie-rs/benches/script/web/gpu.mjs [folder]

"Held" is how long a tick takes on the thread of the app or the page. "GPU done" is until the picture
is there, on a thread that does nothing else meanwhile. "First" is the first frame, for shaders that the
system has seen before.

| | macOS: held | GPU done | Chromium 148: held | GPU done | frames a second | First |
| --- | --- | --- | --- | --- | --- | --- |
| `lava` 512 x 512 | 0.2 | 1.8 | 0.3 | 1.2 | 120 | 13 |
| `lava` 1280 x 720 | 0.2 | 1.8 | 0.3 | 1.3 | 120 | 7 |
| `lava` 1920 x 1080 | 0.4 | 3.5 | 0.3 | 2.3 | 120 | 10 |
| `marbles` 512 x 512 | 0.3 | 4.8 | 0.3 | 5.9 | 120 | 14 |
| `marbles` 1280 x 720 | 0.2 to 1.1 | 9 to 13 | 0.4 | 6.4 | 116 | 24 |
| `marbles` 1920 x 1080 | 0.4 | 16 | 0.4 | 15 | 101 | 29 |
| `boxes` 512 x 512 | 0.2 | 1.7 | 0.4 | 1.3 | 120 | 7 |
| `boxes` 1280 x 720 | 0.3 | 1.8 | 0.4 | 1.4 | 120 | 7 |
| `boxes` 1920 x 1080 | 0.3 | 1.8 | 0.3 | 1.9 | 120 | 8 |

- What a frame costs the thread goes neither by the size nor by the shader. In some runs `marbles` held
  it for 1.1 ms, and why was not looked into.
- This is as fast as it goes on macOS. At 60 frames a second the processor sleeps in between and clocks
  down, so the same tick takes longer.
- `marbles` at 1920 x 1080 takes the GPU longer than a frame lasts at 120 a second.

### Many draws

What a draw costs by itself, 512 x 512 on macOS, milliseconds of a tick at 60 frames a second and in
brackets as fast as it goes:

| | At first | Now |
| --- | --- | --- |
| 200 draws, each with numbers of its own | 5.2 (2.07) | 1.3 (0.31) |
| 60 fills of two surfaces that read each other | 3.9 (1.74) | 3.0 (1.75) |
| 60 fills of one that reads itself | 3.5 (1.94) | 3.0 (1.40) |

- A shader's text tells what it reads (`src/gpu/wgsl.rs`), all numbers of a frame go over at once, and
  what is bound is kept while a material reads the same.
- A fill that covers all of a surface that it also reads has the two textures trade places, where the
  surface was copied first. One that ThorVG shows by itself is still copied, as ThorVG has the texture.
- What is left of the fills is the passes themselves, 25 µs each in wgpu.

### Scenes that agents wrote

Three agents who had nothing but the interface, and no way to try it, wrote a sky with an aurora, smoke
that the pointer stirs, and 205 crates with shadows around a ball that mirrors them. All three drew
what they should at the first try. On macOS at 1280 x 720:

| | Held | GPU done | First frame |
| --- | --- | --- | --- |
| Aurora, 3 shaders | 0.2 | 1.7 | 3 |
| Smoke, 6 shaders | 0.6 | 3.6 | 3 |
| Crates, 7 shaders | 0.2 | 3.2 | **782**, then 54 |

- The other two had run before, so their first start ever was not seen.

### Glide

The example of `dotlottie-script` makes its land with a shader once, and draws it with others in each
frame. 120 frames a second did not mean that it was smooth: a page counts the frames that it sends, not
how far each moves on. In Chromium, canvas 2208 x 1242:

| | First | Now |
| --- | --- | --- |
| The step of a frame is off from even by, half / at most | 5.2% / 24% | 0.9% / 3.7% |
| Its shaders at 1920 x 1080, half / at most | 6.2 / 7.2 ms | 3.1 / 3.6 ms |
| Render passes a frame | 10 | 5 |

- That browser told of a frame up to 2 ms early or late, though it showed them evenly. The kit's `Pace`
  evens that out.
- A text that is seen through and has an outline is drawn in a picture of its own, for which ThorVG ends
  the pass on the canvas and starts it again: three of them were 6 of the 10 passes.
- Times on a page do not compare for the clock, which the GPU lowers until the work just fits. Those of
  shaders alone do, one batch after the other until `onSubmittedWorkDone`.

## Size of the player

Bytes, stripped, for arm64 on phones, built as the SDKs build theirs: `lto = "fat"`, one codegen unit,
`panic = "abort"`, and `opt-level` 3, or 2 on iOS. "Packed" is with gzip. All have images, fonts, themes,
state machines and expressions. Those for the web have audio too, and those for phones neither audio nor
ThorVG for OpenGL, which the Android library has today.

| | iOS | packed | Android | packed | Web | packed |
| --- | --- | --- | --- | --- | --- | --- |
| ThorVG for the CPU, no scripts | 1.47 MB | 0.73 | 1.79 MB | 0.86 | 1.34 MB | 0.53 |
| and scripts | 1.91 MB | 0.96 | 2.34 MB | 1.13 | 1.66 MB | 0.65 |
| ThorVG for WebGPU, no scripts | | | | | 1.53 MB | 0.59 |
| **and scripts with shaders** | 4.38 MB | 2.08 | 5.44 MB | 2.50 | 1.88 MB | 0.73 |

- **On the web the player that draws with WebGPU also has ThorVG for the CPU**, and the browser has
  WebGPU itself. On phones wgpu is most of what is added.
- With wgpu-native in place of the `wgpu` crate the last row was 7.83 MB on iOS and 9.33 MB on Android.
- What a page loads more than for the first row, module and JavaScript together: 350 KB for scripts, and
  590 KB for the last row. Of the JavaScript 13 KB are what dotlottie-web has of its own for scripts.

## Tried, and not kept

- **ThorVG on the CPU, and shaders on the GPU.** Every frame was copied back from the GPU: 3 to 7 ms a
  frame for the page at 1280 x 720 and 1920 x 1080, and the picture came a frame late or more. It saved
  next to no size. So only the player that draws all with WebGPU has shaders.
- **wgpu-native.** On Android it did not link into the player, as both bring Rust's standard library, and
  a GPU that was lost ended the app.

## What to know

- **ThorVG was taught to show a texture that is on the GPU already**: `tvg_picture_load_texture`, on the
  local branch `renderer/picture-external-texture` of the submodule. **It is not pushed, so nobody else
  can check out this commit with its submodules yet.**
- **An app hands over a window or a layer**, by `dotlottie_set_wg_target`. The player finds the GPU, and
  all players of the process share it. On the web the package makes a device for each player.
- When the GPU is lost the player goes on with another: it loads what was loaded again, at the same frame
  and with what the app has set, and a script starts anew with the inputs it had. After three times
  within a minute scripts run without a GPU, as they may be why.
- Of a window that is hidden nothing is drawn, and what changed is drawn once it is back. A tick says so.
- wgpu is built without OpenGL, where a shader could read past the end of an array. **So a phone without
  Vulkan cannot have this player.**
- What is drawn first with a shader waits until it is compiled, and is never left out. So a scene draws
  with all of its shaders in `init`. That they are compiled on other threads meanwhile is not there yet.
- A shader with a mistake, and a mesh that does not fit it, are told in the log once and draw nothing.
  Until the GPU has judged a shader each draw with it is handed over by itself, so that what is right in
  the same frame is drawn.
- A surface that a script drops ends once no material reads it and nothing shows it, 3 frames later, as
  ThorVG lets go of a texture only when it draws the next one.
- A script may keep 256 MiB on the GPU, and what it draws counts as steps. That is a price and no guard:
  how long a shader takes for a pixel nobody knows before.
- **Run on**: macOS, in windows too, the iOS 26.5 simulator, and Chromium 148. The spike also ran in Firefox 155 and WebKit
  26.6.
- **Not run on**: a phone, Windows, Linux and Safari itself. Nor was it looked at whether all other
  animations look right with ThorVG's WebGPU renderer.
