---
default: minor
---

# fix: load files whose manifest `background` is a number

The dotLottie 2.0 spec defines `background` as a u32 color. Such a manifest was rejected, so the whole file failed to load. `ManifestAnimation::background` is now an `Option<u32>`, and the manifest JSON has it as a number. A value of another type is ignored, so files with a string still load, without a background.
