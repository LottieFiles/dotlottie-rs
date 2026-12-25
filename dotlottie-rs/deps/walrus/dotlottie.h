// What the player calls of Walrus, in C: see dotlottie.cpp.
#ifndef DOTLOTTIE_WALRUS_H
#define DOTLOTTIE_WALRUS_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct dotlottie_walrus_module dotlottie_walrus_module;
typedef struct dotlottie_walrus_instance dotlottie_walrus_instance;
typedef struct dotlottie_walrus_function dotlottie_walrus_function;

// Where a call says why it failed: a text that ends with a 0, cut to `room` bytes.

// Null if it is not valid. `code` need not live on.
dotlottie_walrus_module* dotlottie_walrus_load(const uint8_t* code, size_t len, char* why, size_t room);
// Whether it was compiled. If not, as the system gave no memory for code, it is interpreted.
bool dotlottie_walrus_is_compiled(const dotlottie_walrus_module* module);
// No instance of it may be left.
void dotlottie_walrus_unload(dotlottie_walrus_module* module);

// `owner` is what `dotlottie_walrus_flush` is passed. One thread at a time may make or free any
// of a module, and others may run theirs meanwhile.
dotlottie_walrus_instance* dotlottie_walrus_instantiate(dotlottie_walrus_module* module, const void* owner,
                                                        char* why, size_t room);
void dotlottie_walrus_free(dotlottie_walrus_instance* instance);

// Null if there is none of that name. Both live as long as the instance.
dotlottie_walrus_function* dotlottie_walrus_find(dotlottie_walrus_instance* instance, const char* name);
int32_t* dotlottie_walrus_global(dotlottie_walrus_instance* instance, const char* name);

// Calls what takes `count` numbers of 32 bits, and puts what it answers, if anything, where the
// first of them is. All that it calls has `stack` bytes of the thread's stack. Whether it ran to
// its end.
bool dotlottie_walrus_call(dotlottie_walrus_function* function, uint32_t* args, size_t count, size_t stack,
                           char* why, size_t room);

uint8_t* dotlottie_walrus_memory(const dotlottie_walrus_instance* instance, size_t* len);
bool dotlottie_walrus_grow(dotlottie_walrus_instance* instance, uint32_t pages);
// Has `to` use the memory that `from` has now, and never one of its own again.
void dotlottie_walrus_lend(dotlottie_walrus_instance* to, const dotlottie_walrus_instance* from);

// How many bytes the globals take that can change. They are the same for all of a module.
size_t dotlottie_walrus_globals(const dotlottie_walrus_instance* instance);
void dotlottie_walrus_keep(const dotlottie_walrus_instance* instance, uint8_t* kept);
void dotlottie_walrus_put_back(dotlottie_walrus_instance* instance, const uint8_t* kept);

// The one function a script imports, which the player has. Puts its answer in `answer`, or
// answers why the script is to stop.
const char* dotlottie_walrus_flush(const void* owner, int32_t* answer);

#ifdef __cplusplus
}
#endif

#endif
