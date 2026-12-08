---
default: patch
---

# fix: keep `SetString` literal values that match an input name

A state machine `SetString` action now reads another input only when `value` starts with `$`. A plain value such as `"idle"` was replaced by the contents of an input with that name.
