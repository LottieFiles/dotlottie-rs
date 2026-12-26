/* What the loader reads as a whole. `dotlottie.patch` has `wasm_loader.c`
 * include this in the middle, so what is above that is known here.
 *
 * Our linker, `src/script/link.rs`, writes two things over and over, always the
 * same way: taking from the counter, and writing a call on the tape. Each is
 * read here to be one instruction, which `dotlottie_interp.h` runs. Code that is
 * not quite that is left as it is, so what the linker writes and what is read
 * here change together. */

#if DOTLOTTIE_COUNTS != 0
/* How many were read, for a test of that: from the counter, calls, and calls
   that take lists. */
static _Thread_local uint32 dl_merged[3];
#define DL_COUNT(which) \
    (dl_merged[which] += loader_ctx->p_code_compiled != NULL)

uint32
dotlottie_take_merged(uint32 which)
{
    uint32 merged = dl_merged[which];
    dl_merged[which] = 0;
    return merged;
}
#else
#define DL_COUNT(which) (void)0
#endif

/* Inlined, these would be in the loader many times over. */
#define DL_APART __attribute__((noinline))

typedef struct DLCode {
    const uint8 *p, *end;
    bool ok;
} DLCode;

DL_APART static uint32
dl_leb(DLCode *c)
{
    uint32 value = 0, shift = 0;
    while (c->ok) {
        if (c->p >= c->end || shift > 28)
            break;
        value |= (uint32)(*c->p & 0x7f) << shift;
        shift += 7;
        if (!(*c->p++ & 0x80)) {
            return value;
        }
    }
    c->ok = false;
    return 0;
}

DL_APART static uint32
dl_const(DLCode *c)
{
    const uint8 *from;
    uint32 value, bits;
    if (!c->ok || c->p >= c->end || *c->p != WASM_OP_I32_CONST) {
        c->ok = false;
        return 0;
    }
    from = ++c->p;
    value = dl_leb(c);
    bits = (uint32)(c->p - from) * 7;
    if (c->ok && bits < 32 && (c->p[-1] & 0x40))
        value |= ~(uint32)0 << bits;
    return value;
}

DL_APART static void
dl_byte(DLCode *c, uint8 byte)
{
    if (c->ok && c->p < c->end && *c->p == byte)
        c->p++;
    else
        c->ok = false;
}

DL_APART static uint32
dl_op(DLCode *c, uint8 opcode)
{
    dl_byte(c, opcode);
    return dl_leb(c);
}

DL_APART static void
dl_same(DLCode *c, uint32 a, uint32 b)
{
    if (a != b)
        c->ok = false;
}

/* The offset of a load or a store of four bytes. */
DL_APART static uint32
dl_access(DLCode *c, uint8 opcode)
{
    dl_same(c, dl_op(c, opcode), 2);
    return dl_leb(c);
}

/* The last global that was asked for, plus one, and where it is. */
typedef struct DLSeen {
    uint32 next, place;
} DLSeen;

/* Where a global is, laid out as globals_instantiate does. It is the same one
   each time, so `seen` has the last. */
DL_APART static uint32
dl_place(const WASMModule *module, DLSeen *seen, uint32 global)
{
    uint32 i, place = 0;
    if (seen->next == global + 1)
        return seen->place;
    for (i = 0; i < module->import_global_count; i++)
        place += wasm_value_type_size(
            module->import_globals[i].u.global.type.val_type);
    for (i = 0; i < global - module->import_global_count; i++)
        place += wasm_value_type_size(module->globals[i].type.val_type);
    seen->next = global + 1;
    seen->place = place;
    return place;
}

/* Where the code goes on after taking `cost` from `counter`, or NULL. */
DL_APART static const uint8 *
dl_burn(const WASMModule *module, DLSeen *seen, const uint8 *p,
        const uint8 *end, uint32 *counter, uint32 *cost)
{
    DLCode c = { p, end, true };
    uint32 global = dl_op(&c, WASM_OP_GET_GLOBAL);
    const WASMGlobal *of;

    *cost = dl_const(&c);
    if (!c.ok)
        return NULL;
    dl_byte(&c, WASM_OP_I32_SUB);
    dl_same(&c, dl_op(&c, WASM_OP_SET_GLOBAL), global);
    dl_same(&c, dl_op(&c, WASM_OP_GET_GLOBAL), global);
    dl_same(&c, dl_const(&c), 0);
    dl_byte(&c, WASM_OP_I32_LT_S);
    dl_byte(&c, WASM_OP_IF);
    dl_byte(&c, VALUE_TYPE_VOID);
    dl_byte(&c, WASM_OP_UNREACHABLE);
    dl_byte(&c, WASM_OP_END);
    if (!c.ok || global < module->import_global_count
        || global - module->import_global_count >= module->global_count)
        return NULL;
    of = &module->globals[global - module->import_global_count];
    if (of->type.val_type != VALUE_TYPE_I32 || !of->type.is_mutable)
        return NULL;
    *counter = dl_place(module, seen, global);
    return c.p;
}

typedef struct DLRecord {
    const uint8 *done;
    /* which call, the last place on the tape it fits, its length, the tape */
    uint32 index, most, len, tape;
    uint32 end, count, args[8];
} DLRecord;

DL_APART static bool
dl_record(const WASMModule *module, const uint8 *p, const uint8 *end,
          uint32 locals, DLRecord *r)
{
    DLCode c = { p, end, true };
    uint64 memory;

    dl_same(&c, dl_const(&c), 0);
    dl_same(&c, dl_access(&c, WASM_OP_I32_LOAD), 0);
    if (!c.ok)
        return false;
    r->end = dl_op(&c, WASM_OP_TEE_LOCAL);
    r->most = dl_const(&c);
    dl_byte(&c, WASM_OP_I32_GT_U);
    dl_byte(&c, WASM_OP_IF);
    dl_byte(&c, VALUE_TYPE_VOID);
    dl_op(&c, WASM_OP_CALL);
    dl_byte(&c, WASM_OP_DROP);
    dl_same(&c, dl_const(&c), 0);
    dl_same(&c, dl_op(&c, WASM_OP_SET_LOCAL), r->end);
    dl_byte(&c, WASM_OP_END);

    dl_same(&c, dl_op(&c, WASM_OP_GET_LOCAL), r->end);
    r->index = dl_const(&c);
    r->tape = dl_access(&c, WASM_OP_I32_STORE);
    for (r->count = 0; c.ok && c.p < end && *c.p == WASM_OP_GET_LOCAL;
         r->count++) {
        uint32 arg;
        dl_same(&c, dl_op(&c, WASM_OP_GET_LOCAL), r->end);
        arg = dl_op(&c, WASM_OP_GET_LOCAL);
        if (r->count == 8 || arg >= locals || arg == r->end || c.p >= end)
            return false;
        r->args[r->count] = arg;
        dl_same(&c,
                dl_access(&c, *c.p == WASM_OP_F32_STORE ? WASM_OP_F32_STORE
                                                        : WASM_OP_I32_STORE),
                r->tape + 4 + 4 * r->count);
    }
    dl_same(&c, dl_const(&c), 0);
    dl_same(&c, dl_op(&c, WASM_OP_GET_LOCAL), r->end);
    r->len = dl_const(&c);
    dl_byte(&c, WASM_OP_I32_ADD);
    dl_same(&c, dl_access(&c, WASM_OP_I32_STORE), 0);
    r->done = c.p;

    if (!c.ok || r->end >= locals || module->import_memory_count
        || !module->memory_count || r->len < 4 + 4 * r->count)
        return false;
    memory = (uint64)module->memories[0].init_page_count
             * module->memories[0].num_bytes_per_page;
    return (uint64)r->tape + r->most + r->len <= memory;
}

#define DL_MAX_LISTS 2

typedef struct DLLists {
    const uint8 *done;
    uint32 counter, index, tape, most, fixed, base, paid;
    uint32 count, args[8], lists;
    struct {
        uint32 from, len, shift;
    } list[DL_MAX_LISTS];
} DLLists;

static bool
dl_next(const DLCode *c, uint8 opcode)
{
    return c->ok && c->p < c->end && *c->p == opcode;
}

/* The bytes of a list on the tape, added to what is on the stack. */
DL_APART static uint32
dl_padded(DLCode *c, uint32 *shift)
{
    uint32 len = dl_op(c, WASM_OP_GET_LOCAL);
    *shift = dl_const(c);
    if (dl_next(c, WASM_OP_I32_ADD)) {
        dl_same(c, *shift, 3);
        *shift = 0;
        dl_byte(c, WASM_OP_I32_ADD);
        dl_same(c, dl_const(c), ~(uint32)3);
        dl_byte(c, WASM_OP_I32_AND);
    }
    else {
        c->ok &= *shift == 2 || *shift == 3;
        dl_byte(c, WASM_OP_I32_SHL);
    }
    dl_byte(c, WASM_OP_I32_ADD);
    return len;
}

DL_APART static bool
dl_lists(const WASMModule *module, DLSeen *seen, const uint8 *p,
         const uint8 *end, uint32 locals, DLLists *r)
{
    DLCode c = { p, end, true };
    DLRecord far;
    uint32 size, spent = 0, global = 0, at, last, nth, i;
    bool is_counted;
    uint64 memory;
    const WASMGlobal *of;

    r->fixed = dl_const(&c);
    for (r->lists = 0; dl_next(&c, WASM_OP_GET_LOCAL); r->lists++) {
        if (r->lists == DL_MAX_LISTS)
            return false;
        r->list[r->lists].len = dl_padded(&c, &r->list[r->lists].shift);
    }
    size = dl_op(&c, WASM_OP_SET_LOCAL);
    if (!c.ok || !r->lists)
        return false;

    dl_same(&c, dl_op(&c, WASM_OP_GET_LOCAL), size);
    r->paid = dl_const(&c);
    dl_byte(&c, WASM_OP_I32_SHR_U);
    is_counted = !dl_next(&c, WASM_OP_DROP);
    if (is_counted) {
        spent = dl_op(&c, WASM_OP_SET_LOCAL);
        global = dl_op(&c, WASM_OP_GET_GLOBAL);
        dl_same(&c, dl_op(&c, WASM_OP_GET_LOCAL), spent);
        dl_byte(&c, WASM_OP_I32_SUB);
        dl_same(&c, dl_op(&c, WASM_OP_SET_GLOBAL), global);
        dl_same(&c, dl_op(&c, WASM_OP_GET_GLOBAL), global);
        dl_same(&c, dl_const(&c), 0);
        dl_byte(&c, WASM_OP_I32_LT_S);
        dl_byte(&c, WASM_OP_IF);
        dl_byte(&c, VALUE_TYPE_VOID);
        dl_byte(&c, WASM_OP_UNREACHABLE);
        dl_byte(&c, WASM_OP_END);
    }
    else
        dl_byte(&c, WASM_OP_DROP);

    dl_same(&c, dl_op(&c, WASM_OP_GET_LOCAL), size);
    r->most = dl_const(&c);
    dl_byte(&c, WASM_OP_I32_GT_U);
    for (nth = 0; nth < r->lists; nth++) {
        dl_same(&c, dl_op(&c, WASM_OP_GET_LOCAL), r->list[nth].len);
        dl_same(&c, dl_const(&c), r->most >> r->list[nth].shift);
        dl_byte(&c, WASM_OP_I32_GT_U);
        dl_byte(&c, WASM_OP_I32_OR);
    }
    dl_byte(&c, WASM_OP_IF);
    dl_byte(&c, VALUE_TYPE_VOID);
    if (!c.ok || !dl_record(module, c.p, end, locals, &far))
        return false;
    c.p = far.done;
    dl_op(&c, WASM_OP_CALL);
    dl_byte(&c, WASM_OP_DROP);
    dl_byte(&c, WASM_OP_ELSE);

    dl_same(&c, dl_const(&c), 0);
    dl_same(&c, dl_access(&c, WASM_OP_I32_LOAD), 0);
    last = dl_op(&c, WASM_OP_TEE_LOCAL);
    dl_same(&c, dl_const(&c), r->most);
    dl_same(&c, dl_op(&c, WASM_OP_GET_LOCAL), size);
    dl_byte(&c, WASM_OP_I32_SUB);
    dl_byte(&c, WASM_OP_I32_GT_U);
    dl_byte(&c, WASM_OP_IF);
    dl_byte(&c, VALUE_TYPE_VOID);
    dl_op(&c, WASM_OP_CALL);
    dl_byte(&c, WASM_OP_DROP);
    dl_same(&c, dl_const(&c), 0);
    dl_same(&c, dl_op(&c, WASM_OP_SET_LOCAL), last);
    dl_byte(&c, WASM_OP_END);
    dl_same(&c, dl_op(&c, WASM_OP_GET_LOCAL), last);
    r->index = dl_const(&c);
    r->tape = dl_access(&c, WASM_OP_I32_STORE);
    for (r->count = 0; dl_next(&c, WASM_OP_GET_LOCAL); r->count++) {
        dl_same(&c, dl_op(&c, WASM_OP_GET_LOCAL), last);
        i = dl_op(&c, WASM_OP_GET_LOCAL);
        if (!c.ok || r->count == 8 || i >= locals || c.p >= end)
            return false;
        r->args[r->count] = i;
        dl_same(&c,
                dl_access(&c, *c.p == WASM_OP_F32_STORE ? WASM_OP_F32_STORE
                                                        : WASM_OP_I32_STORE),
                r->tape + 4 + 4 * r->count);
    }
    dl_same(&c, r->fixed, 4 + 4 * r->count);
    dl_same(&c, dl_const(&c), 0);
    dl_same(&c, dl_op(&c, WASM_OP_GET_LOCAL), last);
    dl_same(&c, dl_op(&c, WASM_OP_GET_LOCAL), size);
    dl_byte(&c, WASM_OP_I32_ADD);
    dl_same(&c, dl_access(&c, WASM_OP_I32_STORE), 0);

    dl_same(&c, dl_op(&c, WASM_OP_GET_LOCAL), last);
    dl_same(&c, dl_const(&c), r->tape + r->fixed);
    dl_byte(&c, WASM_OP_I32_ADD);
    at = dl_op(&c, WASM_OP_SET_LOCAL);
    for (nth = 0; nth < r->lists; nth++) {
        uint32 shift;
        dl_same(&c, dl_op(&c, WASM_OP_GET_LOCAL), at);
        r->list[nth].from = dl_op(&c, WASM_OP_GET_LOCAL);
        i = dl_op(&c, WASM_OP_SET_LOCAL);
        if (nth == 0 && !is_counted)
            spent = i;
        dl_same(&c, i, spent);
        dl_same(&c, dl_const(&c), ~(uint32)0);
        dl_same(&c, dl_op(&c, WASM_OP_GET_LOCAL), spent);
        if (nth == 0)
            r->base = dl_const(&c);
        else
            dl_same(&c, dl_const(&c), r->base);
        dl_byte(&c, WASM_OP_I32_ADD);
        dl_same(&c, dl_op(&c, WASM_OP_GET_LOCAL), spent);
        dl_same(&c, dl_const(&c), 0 - r->base);
        dl_byte(&c, WASM_OP_I32_GE_U);
        dl_byte(&c, WASM_OP_SELECT);
        dl_same(&c, dl_op(&c, WASM_OP_GET_LOCAL), r->list[nth].len);
        dl_same(&c, dl_const(&c), r->list[nth].shift);
        dl_byte(&c, WASM_OP_I32_SHL);
        dl_byte(&c, WASM_OP_MISC_PREFIX);
        dl_same(&c, dl_leb(&c), WASM_OP_MEMORY_COPY);
        dl_same(&c, dl_leb(&c), 0);
        dl_same(&c, dl_leb(&c), 0);
        if (nth + 1 < r->lists) {
            dl_same(&c, dl_op(&c, WASM_OP_GET_LOCAL), at);
            dl_same(&c, dl_padded(&c, &shift), r->list[nth].len);
            dl_same(&c, shift, r->list[nth].shift);
            dl_same(&c, dl_op(&c, WASM_OP_SET_LOCAL), at);
        }
        if (!c.ok || r->list[nth].from >= locals || r->list[nth].len >= locals)
            return false;
    }
    dl_byte(&c, WASM_OP_END);
    r->done = c.p;

    if (!c.ok || r->paid > 31 || r->fixed > r->most)
        return false;
    /* The lists are above the tape, so they cannot be what is written. */
    if ((uint64)r->tape + r->most > r->base)
        return false;
    r->counter = DL_UNCOUNTED;
    if (is_counted) {
        if (global < module->import_global_count
            || global - module->import_global_count >= module->global_count)
            return false;
        of = &module->globals[global - module->import_global_count];
        if (of->type.val_type != VALUE_TYPE_I32 || !of->type.is_mutable)
            return false;
        r->counter = dl_place(module, seen, global);
    }
    memory = (uint64)module->memories[0].init_page_count
             * module->memories[0].num_bytes_per_page;
    return r->base <= memory;
}

/* The arguments of a call are put in locals of the linker's own, which nothing
   reads after it. A merged call takes them from where they are before that. */
typedef struct DLSets {
    const uint8 *next;
    uint32 count, locals[16];
} DLSets;

DL_APART static void
dl_sets(const uint8 *p, const uint8 *end, DLSets *sets)
{
    DLCode c = { p, end, true };
    sets->count = 0;
    sets->next = p;
    while (dl_next(&c, WASM_OP_SET_LOCAL) && sets->count < 16) {
        uint32 local = dl_op(&c, WASM_OP_SET_LOCAL);
        if (!c.ok)
            break;
        sets->locals[sets->count++] = local;
        sets->next = c.p;
    }
}

static int16
dl_slot(const DLSets *sets, uint32 local, const int16 *frame_offset,
        const uint16 *local_offsets)
{
    uint32 nth;
    for (nth = sets->count; nth-- > 0;)
        if (sets->locals[nth] == local)
            return frame_offset[-1 - (int32)nth];
    return (int16)local_offsets[local];
}

/* What there is to know from one instruction of a function to the next. */
typedef struct DLState {
    DLSeen seen;
    /* where the code of a call ends that was read, and where to write that */
    const uint8 *done;
    uint8 *done_at;
    /* whether the last instruction for vectors left a value: all but stores */
    bool vector_left_one;
} DLState;

/* `local.set` and `local.tee` right after what computes the value are not run:
   that writes to the local by itself. Upstream has it for `local.set` of a
   number. After a `local.tee` the value is on the stack as if by `local.get`. */
static bool
dl_merge(WASMLoaderContext *loader_ctx, uint8 last_op, bool vector_left_one,
         uint8 type, int16 local_offset, bool is_tee)
{
    int32 cells = (int32)wasm_value_type_cell_num(type);
    bool computed = last_op == WASM_OP_SIMD_PREFIX ? vector_left_one
                    : is_32bit_type(type)          ? (LAST_OP_OUTPUT_I32())
                    : is_64bit_type(type)          ? (LAST_OP_OUTPUT_I64())
                                                   : false;
    /* A constant is in the frame already, so it was not computed. */
    if (!computed
        || loader_ctx->frame_offset[-cells]
               != loader_ctx->dynamic_offset - cells)
        return false;

    if (is_tee) {
        skip_label();
        loader_ctx->frame_offset[-cells] = local_offset;
    }
    else
        loader_ctx->frame_offset -= cells;
    /* the last thing written is where the value goes */
    if (loader_ctx->p_code_compiled)
        STORE_U16(loader_ctx->p_code_compiled - 2, (uint16)local_offset);
    loader_ctx->dynamic_offset -= cells;
    return true;
}

/* Reads what starts with `*opcode`, just before `*p`, if it is one of the two.
   `*p` is past a counter then, and `*opcode` a nop. The code of a call is not
   passed: it comes after the instruction, which goes on in it if it cannot do
   the call by itself. */
static bool
dl_read(WASMLoaderContext *loader_ctx, const WASMModule *module, DLState *state,
        uint32 locals, const uint16 *local_offsets, uint8 **p, uint8 *p_end,
        uint8 *opcode, uint8 *last_op, char *error_buf, uint32 error_buf_size)
{
    void **labels = wasm_interp_get_dotlottie_labels();
    const uint8 *start = *p - 1;
    const BranchBlock *block = loader_ctx->frame_csp - 1;
    bool is_record;
    uint32 nth;
    DLSets sets;
    DLRecord record;
    DLLists lists;

    if (state->done == start) {
        if (loader_ctx->p_code_compiled)
            STORE_PTR(state->done_at, loader_ctx->p_code_compiled);
        state->done = NULL;
    }

    if (*opcode == WASM_OP_GET_GLOBAL) {
        uint32 counter, cost;
        const uint8 *next =
            dl_burn(module, &state->seen, start, p_end, &counter, &cost);
        if (next) {
            wasm_loader_emit_ptr(loader_ctx, labels[DL_OP_BURN]);
            emit_uint32(loader_ctx, counter);
            emit_uint32(loader_ctx, cost);
            *p = (uint8 *)next;
            /* so that nothing is merged across it */
            *opcode = WASM_OP_NOP;
            DL_COUNT(0);
        }
        return true;
    }

    if ((*opcode != WASM_OP_I32_CONST && *opcode != WASM_OP_SET_LOCAL)
        || state->done || block->is_stack_polymorphic)
        return true;
    /* A call starts with a constant, after its arguments. */
    dl_sets(start, p_end, &sets);
    if (sets.next >= p_end || *sets.next != WASM_OP_I32_CONST
        || sets.count > loader_ctx->stack_cell_num - block->stack_cell_num)
        return true;
    for (nth = 0; nth < sets.count; nth++)
        if (!is_32bit_type(*(loader_ctx->frame_ref - 1 - nth)))
            return true;
    is_record = dl_record(module, sets.next, p_end, locals, &record);
    if (!is_record
        && !dl_lists(module, &state->seen, sets.next, p_end, locals, &lists))
        return true;

    /* The code after this copies the locals on the stack to where it does not
       write. Passing it must not pass those. The arguments are gone by then.
       What copies them takes a label back, and writes it again after. */
    loader_ctx->stack_cell_num -= sets.count;
    emit_label(*opcode);
    if (!preserve_local_for_block(loader_ctx, *opcode, error_buf,
                                  error_buf_size))
        return false;
    skip_label();
    loader_ctx->stack_cell_num += sets.count;

#define DL_SLOT(local)       \
    emit_operand(loader_ctx, \
                 dl_slot(&sets, local, loader_ctx->frame_offset, local_offsets))
    wasm_loader_emit_ptr(
        loader_ctx,
        labels[is_record ? DL_OP_RECORD_0 + record.count : DL_OP_LISTS]);
    state->done = is_record ? record.done : lists.done;
    state->done_at = loader_ctx->p_code_compiled;
    wasm_loader_emit_ptr(loader_ctx, NULL);
    if (is_record) {
        emit_uint32(loader_ctx, record.index);
        emit_uint32(loader_ctx, record.most);
        emit_uint32(loader_ctx, record.len);
        emit_uint32(loader_ctx, record.tape);
        emit_operand(loader_ctx, local_offsets[record.end]);
        for (nth = 0; nth < record.count; nth++)
            DL_SLOT(record.args[nth]);
        DL_COUNT(1);
    }
    else {
        emit_uint32(loader_ctx, lists.counter);
        emit_uint32(loader_ctx, lists.index);
        emit_uint32(loader_ctx, lists.tape);
        emit_uint32(loader_ctx, lists.most);
        emit_uint32(loader_ctx, lists.fixed);
        emit_uint32(loader_ctx, lists.base);
        emit_uint32(loader_ctx, lists.paid);
        emit_operand(loader_ctx, lists.count);
        emit_operand(loader_ctx, lists.lists);
        for (nth = 0; nth < lists.count; nth++)
            DL_SLOT(lists.args[nth]);
        for (nth = 0; nth < lists.lists; nth++) {
            DL_SLOT(lists.list[nth].from);
            DL_SLOT(lists.list[nth].len);
            emit_operand(loader_ctx, lists.list[nth].shift);
        }
        DL_COUNT(2);
    }
#undef DL_SLOT
    *last_op = WASM_OP_NOP;
    return true;
}
