---
default: patch
---

# fix: load files whose manifest `background` is a number

The dotLottie 2.0 spec defines `background` as a u32 color. Such a manifest was rejected, so the whole file failed to load. A string is still accepted.
