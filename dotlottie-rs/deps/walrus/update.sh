#!/bin/sh
# Gets Walrus and what it needs into `walrus/`, which git ignores, with dotlottie.patch on it.
# It is an experiment, so nothing of it is kept here. Does nothing if it is there already.
#
#     deps/walrus/update.sh           gets it
#     deps/walrus/update.sh --force   gets it anew
set -eu
export LC_ALL=C

WALRUS=04ec3a8b4038e8c794940ed0d62f68b3705ed63f # main, 2026-12-24
SLJIT=7df33b486bde929d595f47c56a13aa76637b7c31  # as Walrus has it

here=$(cd "$(dirname "$0")" && pwd)
into=$here/walrus
is="$WALRUS $SLJIT $(cksum <"$here/dotlottie.patch")"
if [ "${1-}" != --force ] && [ "$(cat "$into/.is" 2>/dev/null)" = "$is" ]; then
    exit 0
fi
work=$(mktemp -d "$here/.walrus.XXXXXX")
trap 'rm -rf "$work"' EXIT

# fetch <folder> <repository> <commit> <folder in it>...
fetch() {
    to=$work/$1 from=https://github.com/$2 commit=$3
    shift 3
    git init -q "$to"
    git -C "$to" remote add origin "$from"
    git -C "$to" sparse-checkout set "$@"
    git -C "$to" fetch -q --depth 1 --filter=blob:none origin "$commit"
    git -C "$to" -c advice.detachedHead=false checkout -q FETCH_HEAD
}
fetch walrus Samsung/walrus "$WALRUS" src third_party/wabt
fetch sljit zherczeg/sljit "$SLJIT" sljit_src

git -C "$work/walrus" apply --whitespace=nowarn "$here/dotlottie.patch"
rm -rf "$work/walrus/.git" "$work/walrus/third_party/sljit"
mkdir "$work/walrus/third_party/sljit"
mv "$work/sljit/sljit_src" "$work/sljit/LICENSE" "$work/walrus/third_party/sljit"
echo "$is" >"$work/walrus/.is"
rm -rf "$into"
mv "$work/walrus" "$into"
