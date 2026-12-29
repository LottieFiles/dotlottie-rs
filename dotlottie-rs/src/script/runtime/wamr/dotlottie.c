#include <stdlib.h>

#include "wasm_memory.h"
#include "wasm_runtime.h"

void
dotlottie_lend_memory(WASMModuleInstance *to, WASMModuleInstance *from)
{
    if (from)
        wasm_deallocate_linear_memory(to->memories[0]);
    to->memories[0] = from ? from->memories[0] : NULL;
}

uint8 *
dotlottie_globals(WASMModuleInstance *instance, uint32 *size)
{
    *size = instance->global_data_size;
    return instance->global_data;
}

void *
os_malloc(unsigned size)
{
    return malloc(size);
}

void *
os_realloc(void *ptr, unsigned size)
{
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
