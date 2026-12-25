// Walrus as the player needs it. Its C API has a store for each thread and frees by tracing, so
// this uses what is below that. Nothing thrown here gets out.
#include "dotlottie.h"

#include "Walrus.h"
#include "parser/WASMParser.h"
#include "runtime/Engine.h"
#include "runtime/Function.h"
#include "runtime/Global.h"
#include "runtime/Instance.h"
#include "runtime/Memory.h"
#include "runtime/Module.h"
#include "runtime/Store.h"
#include "runtime/Table.h"
#include "runtime/Tag.h"
#include "runtime/Trap.h"

#include <cstring>
#include <memory>
#include <string>
#include <vector>

using namespace Walrus;

struct dotlottie_walrus_module {
    Engine engine;
    std::unique_ptr<Store> store;
    Module* module = nullptr;
};

struct dotlottie_walrus_instance {
    Store* store = nullptr;
    Instance* instance = nullptr;
    const void* owner = nullptr;
    // All that goes with it.
    std::vector<StoreObject*> objects;
    // Those that can change.
    std::vector<Global*> globals;
};

static void say(const char* what, char* why, size_t room)
{
    if (room) {
        size_t len = std::min(strlen(what), room - 1);
        memcpy(why, what, len);
        why[len] = 0;
    }
}

// Runs what may throw. Whether it ran to its end.
template <typename Run>
static bool guarded(const Run& run, char* why, size_t room)
{
    try {
        Trap::TrapResult result = Trap().run(
            [](ExecutionState& state, void* data) { (*static_cast<const Run*>(data))(state); },
            const_cast<Run*>(&run));
        if (result.exception) {
            say(result.exception->message().data(), why, room);
        }
        return !result.exception;
    } catch (const std::exception& error) {
        say(error.what(), why, room);
    } catch (...) {
        say("the engine failed", why, room);
    }
    return false;
}

dotlottie_walrus_module* dotlottie_walrus_load(const uint8_t* code, size_t len, char* why, size_t room)
{
    std::unique_ptr<dotlottie_walrus_module> made;
    // Where nothing can be compiled, what it made is of no use. The interpreter runs it then.
    for (uint32_t flags : { static_cast<uint32_t>(JITFlagValue::useJIT), 0u }) {
        std::string error;
        bool ran = guarded([&](ExecutionState&) {
            made.reset(new dotlottie_walrus_module());
            made->store.reset(new Store(&made->engine));
            auto parsed = WASMParser::parseBinary(made->store.get(), std::string(), code, len, flags);
            error = parsed.second;
            made->module = parsed.first ? parsed.first.value() : nullptr;
            // It is made here, where one thread is.
            made->store->getDefinedFunctionType(Store::RI32);
        }, why, room);
        if (!ran) {
            return nullptr;
        }
        if (!made->module) {
            say(error.c_str(), why, room);
            return nullptr;
        }
        if (!flags || made->module->isCompiled()) {
            break;
        }
    }
    return made.release();
}

bool dotlottie_walrus_is_compiled(const dotlottie_walrus_module* module)
{
    return module->module->isCompiled();
}

void dotlottie_walrus_unload(dotlottie_walrus_module* module)
{
    delete module;
}

static void flush(ExecutionState&, Value*, Value* result, void* data)
{
    int32_t answer = 0;
    const char* why = dotlottie_walrus_flush(static_cast<dotlottie_walrus_instance*>(data)->owner, &answer);
    if (why) {
        Trap::throwException(why);
    }
    result[0] = Value(answer);
}

dotlottie_walrus_instance* dotlottie_walrus_instantiate(dotlottie_walrus_module* from, const void* owner, char* why,
                                                        size_t room)
{
    std::unique_ptr<dotlottie_walrus_instance> made(new dotlottie_walrus_instance());
    Store* store = from->store.get();
    Module* module = from->module;
    made->store = store;
    made->owner = owner;
    // What one that fails half way has made goes with the module.
    bool ran = guarded([&](ExecutionState& state) {
        ExternVector imports;
        // Whatever it imports is the one function there is: the linker saw to that.
        for (size_t i = 0; i < module->imports().size(); i++) {
            FunctionType* type = store->getDefinedFunctionType(Store::RI32);
            imports.push_back(ImportedFunction::createImportedFunction(store, type, flush, made.get()));
        }
        Instance* instance = module->instantiate(state, imports);
        made->instance = instance;
        made->objects.push_back(instance);
        for (size_t i = 0; i < module->numberOfFunctions(); i++) {
            made->objects.push_back(instance->function(i));
        }
        for (size_t i = 0; i < module->numberOfTableTypes(); i++) {
            made->objects.push_back(instance->table(i));
        }
        for (size_t i = 0; i < module->numberOfMemoryTypes(); i++) {
            made->objects.push_back(instance->memory(i));
        }
        for (size_t i = 0; i < module->numberOfTagTypes(); i++) {
            made->objects.push_back(instance->tag(i));
        }
        for (size_t i = 0; i < module->numberOfGlobalTypes(); i++) {
            Global* global = instance->global(i);
            made->objects.push_back(global);
            if (global->isMutable()) {
                made->globals.push_back(global);
            }
        }
    }, why, room);

    return ran ? made.release() : nullptr;
}

void dotlottie_walrus_free(dotlottie_walrus_instance* instance)
{
    instance->store->release(instance->objects);
    delete instance;
}

dotlottie_walrus_function* dotlottie_walrus_find(dotlottie_walrus_instance* instance, const char* name)
{
    std::string named(name);
    return reinterpret_cast<dotlottie_walrus_function*>(instance->instance->resolveExportFunction(named));
}

int32_t* dotlottie_walrus_global(dotlottie_walrus_instance* instance, const char* name)
{
    std::string named(name);
    Global* global = instance->instance->resolveExportGlobal(named);
    // The number is what a value starts with, on a machine that has its low bytes first.
    return global && global->value().type() == Value::I32 ? reinterpret_cast<int32_t*>(&global->value()) : nullptr;
}

bool dotlottie_walrus_call(dotlottie_walrus_function* named, uint32_t* args, size_t count, size_t stack, char* why,
                           size_t room)
{
    Function* function = reinterpret_cast<Function*>(named);
    const TypeVector::Types& takes = function->functionType()->param().types();
    const TypeVector::Types& gives = function->functionType()->result().types();
    Value values[4], result;
    if (takes.size() != count || count > 4 || gives.size() > 1 || (gives.size() && !count)) {
        say("a function of another type", why, room);
        return false;
    }
    for (size_t i = 0; i < count; i++) {
        if (takes[i] == Value::F32) {
            float number;
            memcpy(&number, &args[i], sizeof(number));
            values[i] = Value(number);
        } else {
            values[i] = Value(static_cast<int32_t>(args[i]));
        }
    }
    // One may be called from another, which has its own limit.
    size_t before = ExecutionState::s_stackLimitFromBase;
    ExecutionState::s_stackLimitFromBase = stack;
    bool ran = guarded([&](ExecutionState& state) { function->call(state, values, &result); }, why, room);
    ExecutionState::s_stackLimitFromBase = before;
    if (ran && gives.size()) {
        args[0] = static_cast<uint32_t>(result.asI32());
    }
    return ran;
}

uint8_t* dotlottie_walrus_memory(const dotlottie_walrus_instance* instance, size_t* len)
{
    const Memory* memory = instance->instance->module()->numberOfMemoryTypes() ? instance->instance->memory(0) : nullptr;
    *len = memory ? static_cast<size_t>(memory->sizeInByte()) : 0;
    return memory ? memory->buffer() : nullptr;
}

bool dotlottie_walrus_grow(dotlottie_walrus_instance* instance, uint32_t pages)
{
    return instance->instance->memory(0)->grow(static_cast<uint64_t>(pages) * Memory::s_memoryPageSize);
}

void dotlottie_walrus_lend(dotlottie_walrus_instance* to, const dotlottie_walrus_instance* from)
{
    to->instance->memory(0)->borrow(*from->instance->memory(0));
}

size_t dotlottie_walrus_globals(const dotlottie_walrus_instance* instance)
{
    return instance->globals.size() * sizeof(Value);
}

void dotlottie_walrus_keep(const dotlottie_walrus_instance* instance, uint8_t* kept)
{
    for (const Global* global : instance->globals) {
        const Value value = global->value();
        memcpy(kept, static_cast<const void*>(&value), sizeof(Value));
        kept += sizeof(Value);
    }
}

void dotlottie_walrus_put_back(dotlottie_walrus_instance* instance, const uint8_t* kept)
{
    for (Global* global : instance->globals) {
        memcpy(static_cast<void*>(&global->value()), kept, sizeof(Value));
        kept += sizeof(Value);
    }
}

#if defined(__ANDROID__) && defined(__aarch64__)
// What sljit calls once it has written code, so that no core runs what was there before. It is in
// the compiler's own library, which Rust does not link on Android: without this an app would only
// find out as it loads the player. If that library is there too, its own is taken.
extern "C" __attribute__((weak, visibility("hidden"))) void __clear_cache(void* start, void* end)
{
    const uintptr_t from = reinterpret_cast<uintptr_t>(start);
    const uintptr_t to = reinterpret_cast<uintptr_t>(end);
    // How long the lines of both caches are, and whether either has to be told at all.
    uint64_t caches;
    __asm__ volatile("mrs %0, ctr_el0" : "=r"(caches));
    if (!(caches >> 28 & 1)) {
        const uintptr_t line = static_cast<uintptr_t>(4) << (caches >> 16 & 15);
        for (uintptr_t at = from & ~(line - 1); at < to; at += line) {
            __asm__ volatile("dc cvau, %0" ::"r"(at));
        }
    }
    __asm__ volatile("dsb ish");
    if (!(caches >> 29 & 1)) {
        const uintptr_t line = static_cast<uintptr_t>(4) << (caches & 15);
        for (uintptr_t at = from & ~(line - 1); at < to; at += line) {
            __asm__ volatile("ic ivau, %0" ::"r"(at));
        }
        __asm__ volatile("dsb ish");
    }
    __asm__ volatile("isb sy");
}
#endif
