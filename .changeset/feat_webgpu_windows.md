---
default: minor
---

# feat!: the WebGPU player draws on a window, and finds the GPU itself

`set_wg_target` takes a window and its size in pixels: a `CAMetalLayer`, an `ANativeWindow`, an `HWND`, or one of Wayland or X11. Before, an app had to make a WebGPU instance, a device and a surface, and to show each frame itself. In C it is `dotlottie_set_wg_target(player, kind, window, display, width, height)`.

- All players of an app share one GPU device.
- No window (`None`, or NULL in C) lets go of the last one, as when a phone puts the app away. What is loaded stays, and is drawn on the next window.
- When the GPU is lost the player goes on with another by itself, at the frame, with the theme, the slots and the segment it had.
- `dotlottie_tick` says that nothing was drawn while the window is hidden.
- The renderer is built with the `wgpu` crate, and no longer downloads wgpu-native. It draws with Metal, Vulkan and Direct3D 12.
- `WgpuDevice`, `WgpuInstance`, `WgpuTarget` and `WgpuTargetType` are gone.
