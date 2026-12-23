#!/bin/sh
# Makes this folder anew: WAMR as it is published, with Rive's patches and then
# dotlottie.patch, and of that the files the player is built from.
#
#     deps/wamr/update.sh           writes them
#     deps/wamr/update.sh --check   fails if they are not what is here
set -eu
export LC_ALL=C

WAMR=25bd7eb63e828e4bd242cc9b38d260b4b31c6605 # WAMR-2.4.5
RIVE=d2717d96e6b2f5abe1061ee39872743fcb119773
SIMDE=71fd833d9666141edcd1d3c109a80e228303d8d7 # v0.8.2

here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# fetch <folder> <repository> <commit> [folder in it]...
fetch() {
    into=$work/$1 from=https://github.com/$2 commit=$3
    shift 3
    git init -q "$into"
    git -C "$into" remote add origin "$from"
    [ $# = 0 ] || git -C "$into" sparse-checkout set "$@"
    git -C "$into" fetch -q --depth 1 --filter=blob:none origin "$commit"
    git -C "$into" -c advice.detachedHead=false checkout -q FETCH_HEAD
}
fetch wamr bytecodealliance/wasm-micro-runtime "$WAMR" core &
fetch rive rive-app/rive-runtime "$RIVE" scripting/wamr_patches &
fetch simde simd-everywhere/simde "$SIMDE" simde &
wait

cd "$work/wamr"
for patch in ../rive/scripting/wamr_patches/*.patch "$here/dotlottie.patch"; do
    git apply --whitespace=nowarn --include='core/*' "$patch"
done

made=$work/made
mkdir "$made"
cp "$here/README.md" "$here/dotlottie.patch" "$here/update.sh" "$made"
cp LICENSE "$made/LICENSE"
cp ../rive/LICENSE "$made/LICENSE.rive"
cp ../simde/COPYING "$made/LICENSE.simde"

# take <checkout> <folder> <file>...
take() {
    from=$work/$1/$2 into=$made/$2
    shift 2
    mkdir -p "$into"
    for file; do cp "$from/$file" "$into"; done
}
# Every file the compiler reads, for any platform.
take wamr core \
    config.h version.h
take wamr core/iwasm/aot \
    aot_runtime.h
take wamr core/iwasm/common/arch \
    invokeNative_aarch64_simd.s invokeNative_em64_simd.s
take wamr core/iwasm/common \
    wasm_c_api.c wasm_c_api_internal.h wasm_exec_env.c wasm_exec_env.h \
    wasm_loader_common.c wasm_loader_common.h wasm_memory.c wasm_memory.h \
    wasm_native.c wasm_native.h wasm_runtime_common.c wasm_runtime_common.h \
    wasm_shared_memory.h wasm_suspend_flags.h
take wamr core/iwasm/compilation \
    aot.h
take wamr core/iwasm/include \
    lib_export.h wasm_c_api.h wasm_export.h
take wamr core/iwasm/interpreter \
    wasm.h wasm_interp.h wasm_interp_fast.c wasm_loader.c wasm_loader.h \
    wasm_opcode.h wasm_runtime.c wasm_runtime.h
take wamr core/shared/mem-alloc/ems \
    ems_alloc.c ems_gc.h ems_gc_internal.h ems_hmu.c ems_kfc.c
take wamr core/shared/mem-alloc \
    mem_alloc.c mem_alloc.h
take wamr core/shared/platform/android \
    platform_init.c platform_internal.h
take wamr core/shared/platform/common/memory \
    mremap.c
take wamr core/shared/platform/common/posix \
    posix_blocking_op.c posix_malloc.c posix_memmap.c posix_thread.c \
    posix_time.c
take wamr core/shared/platform/darwin \
    platform_init.c platform_internal.h
take wamr core/shared/platform/include \
    platform_api_extension.h platform_api_vmcore.h platform_common.h \
    platform_wasi_types.h
take wamr core/shared/platform/linux \
    platform_init.c platform_internal.h
take wamr core/shared/utils \
    bh_assert.c bh_assert.h bh_atomic.h bh_bitmap.c bh_bitmap.h bh_common.c \
    bh_common.h bh_hashmap.c bh_hashmap.h bh_leb128.c bh_leb128.h bh_list.c \
    bh_list.h bh_log.c bh_log.h bh_platform.h bh_queue.h bh_vector.c \
    bh_vector.h gnuc.h runtime_timer.c runtime_timer.h
take simde simde \
    check.h debug-trap.h hedley.h simde-align.h simde-arch.h simde-common.h \
    simde-constify.h simde-detect-clang.h simde-diagnostic.h \
    simde-features.h simde-math.h
take simde simde/wasm \
    simd128.h

if [ "${1-}" = --check ]; then
    diff -r "$here" "$made" && echo "deps/wamr is what update.sh makes"
else
    find "$here" -mindepth 1 -maxdepth 1 -exec rm -rf {} +
    cp -R "$made/." "$here"
fi
