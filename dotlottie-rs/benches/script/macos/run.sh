#!/bin/sh
# Runs a program once it may compile code, for cargo to run tests and benchmarks
# with: in any other, JavaScriptCore interprets a script.
codesign --sign - --force --entitlements "$(dirname "$0")/jit.plist" "$1" 2>/dev/null || exit 1
exec "$@"
