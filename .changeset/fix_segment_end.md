---
default: minor
---

fix: markers and segments no longer show their end frame, as in lottie-web. A marker or segment from 0 to 22 plays frames 0 to 21, so add one to the end of a segment that should include its last frame. Markers without a duration hold their start frame
