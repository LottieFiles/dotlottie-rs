/*
 * Copyright (C) 2024 Amazon Inc.  All rights reserved.
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */

/* rive patch: glibc declares mremap only with _GNU_SOURCE */
#if defined(__linux__) && !defined(_GNU_SOURCE)
#define _GNU_SOURCE
#endif

#include "platform_api_vmcore.h"

/* rive patch: thread sanitizer misses pages that move, then reports races
   between memories that only reused an address */
#if defined(__SANITIZE_THREAD__)
#define RIVE_COPY_ON_GROW 1
#elif defined(__has_feature)
#if __has_feature(thread_sanitizer)
#define RIVE_COPY_ON_GROW 1
#endif
#endif

#if defined(__APPLE__) && !defined(RIVE_COPY_ON_GROW)
#include <mach/mach.h>
#include <sys/mman.h>
#elif defined(__linux__) && !defined(RIVE_COPY_ON_GROW)
#include <sys/mman.h>
#endif

/* rive patch: a copy stalls a frame in proportion to the memory's size, so
   extend in place or move the pages, copying only when both are refused */
void *
os_mremap(void *old_addr, size_t old_size, size_t new_size)
{
#if defined(__APPLE__) && !defined(RIVE_COPY_ON_GROW)
    vm_address_t tail = (vm_address_t)old_addr + old_size;
    vm_address_t moved = 0, head;
    vm_prot_t cur_prot, max_prot;

    if (vm_allocate(mach_task_self(), &tail, new_size - old_size,
                    VM_FLAGS_FIXED)
        == KERN_SUCCESS) {
        return old_addr;
    }
    if (vm_allocate(mach_task_self(), &moved, new_size, VM_FLAGS_ANYWHERE)
        == KERN_SUCCESS) {
        head = moved;
        /* copy into this plain map, not os_mremap_slow's JIT one, so later
           growth can still remap */
        if (vm_remap(mach_task_self(), &head, old_size, 0,
                     VM_FLAGS_FIXED | VM_FLAGS_OVERWRITE, mach_task_self(),
                     (vm_address_t)old_addr, FALSE, &cur_prot, &max_prot,
                     VM_INHERIT_DEFAULT)
            != KERN_SUCCESS) {
            memcpy((void *)moved, old_addr, old_size);
        }
        munmap(old_addr, old_size);
        return (void *)moved;
    }
#elif defined(__linux__) && !defined(RIVE_COPY_ON_GROW)
    void *moved = mremap(old_addr, old_size, new_size, MREMAP_MAYMOVE);

    if (moved != MAP_FAILED) {
        return moved;
    }
#endif
    return os_mremap_slow(old_addr, old_size, new_size);
}
