/* What the player asks of the engine and WAMR has no function for. */
#include <stdlib.h>

#include "wasm_memory.h"
#include "wasm_runtime.h"

/* Has an instance use the memory of another of its module, and frees what it
   had. It has to be taken back, with `from` null, before the instance is
   destroyed. Neither may have its memory grow while the other runs. */
void
dotlottie_lend_memory(WASMModuleInstance *to, WASMModuleInstance *from)
{
    if (from)
        wasm_deallocate_linear_memory(to->memories[0]);
    to->memories[0] = from ? from->memories[0] : NULL;
}

/* The values of all the globals of an instance. */
uint8 *
dotlottie_globals(WASMModuleInstance *instance, uint32 *size)
{
    *size = instance->global_data_size;
    return instance->global_data;
}

/* These are in place of `posix_malloc.c`, for a test that a frame allocates
   nothing. */
#if DOTLOTTIE_COUNTS != 0
static _Thread_local unsigned allocations;
#define ALLOCATES() (allocations++)

unsigned
dotlottie_take_allocations(void)
{
    unsigned taken = allocations;
    allocations = 0;
    return taken;
}
#else
#define ALLOCATES() (void)0
#endif

void *
os_malloc(unsigned size)
{
    ALLOCATES();
    return malloc(size);
}

void *
os_realloc(void *ptr, unsigned size)
{
    ALLOCATES();
    return realloc(ptr, size);
}

void
os_free(void *ptr)
{
    free(ptr);
}

int
os_dumps_proc_mem_info(char *out, unsigned int size)
{
    (void)out;
    (void)size;
    return -1;
}
