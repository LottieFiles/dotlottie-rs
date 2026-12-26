/* Runs what `dotlottie_loader.h` read. `dotlottie.patch` has `wasm_interp_fast.c`
 * include this among its own instructions, so what those have is known here. */

/* Takes from the counter, and stops a script that has
   none left */
DL_BURN:
{
    int32 *left = (int32 *)(global_data + read_uint32(frame_ip));
    uint32 cost = read_uint32(frame_ip);
    int32 now = (int32)((uint32)*left - cost);
    *left = now;
    if (now < 0) {
        wasm_set_exception(module, "unreachable");
        goto got_exception;
    }
    HANDLE_OP_END();
}

/* Writes a call on the tape and goes on past the code
   that does the same. With no room it goes on into that code, which
   flushes. The loader checked that the memory has all of the tape. */
#define DL_RECORD(n, STORES)                                              \
    DL_RECORD_##n:                                                        \
    {                                                                     \
        uint32 *tape_end = (uint32 *)memory->memory_data;                 \
        uint32 end = *tape_end;                                           \
        const uint32 *op = (const uint32 *)(frame_ip + sizeof(void *));   \
        const int16 *slots = (const int16 *)(op + 4);                     \
        if (end <= op[1]) {                                               \
uint32 *to = (uint32 *)(memory->memory_data + op[3] + end);   \
to[0] = op[0];                                                \
STORES                                                        \
*tape_end = end + op[2];                                      \
frame_lp[slots[0]] = end;                                     \
frame_ip = (uint8 *)LOAD_PTR(frame_ip);                       \
        }                                                                 \
        else                                                              \
frame_ip = (uint8 *)(slots + 1 + n);                          \
        HANDLE_OP_END();                                                  \
    }
#define DL_1 to[1] = frame_lp[slots[1]];
#define DL_2 DL_1 to[2] = frame_lp[slots[2]];
#define DL_3 DL_2 to[3] = frame_lp[slots[3]];
#define DL_4 DL_3 to[4] = frame_lp[slots[4]];
#define DL_5 DL_4 to[5] = frame_lp[slots[5]];
#define DL_6 DL_5 to[6] = frame_lp[slots[6]];
#define DL_7 DL_6 to[7] = frame_lp[slots[7]];
#define DL_8 DL_7 to[8] = frame_lp[slots[8]];
DL_RECORD(0, )
DL_RECORD(1, DL_1)
DL_RECORD(2, DL_2)
DL_RECORD(3, DL_3)
DL_RECORD(4, DL_4)
DL_RECORD(5, DL_5)
DL_RECORD(6, DL_6)
DL_RECORD(7, DL_7)
DL_RECORD(8, DL_8)

/* A call that takes lists, with what is in them. It is
   done only if nothing is in its way: a long list, no room, no
   counter left or a list outside the memory are for the code after
   it, and until it is known that none is, nothing is written. */
DL_LISTS:
{
    const uint8 *base = memory->memory_data;
    const uint32 *op = (const uint32 *)(frame_ip + sizeof(void *));
    const int16 *slots = (const int16 *)(op + 7);
    uint32 heads = (uint16)slots[0], lists = (uint16)slots[1];
    uint32 *tape_end = (uint32 *)memory->memory_data;
    int32 uncounted = INT32_MAX;
    int32 *left = op[0] == DL_UNCOUNTED ? &uncounted
                                        : (int32 *)(global_data + op[0]);
    uint32 end = *tape_end, most = op[3], size = op[4], nth;
    const int16 *list = slots + 2 + heads;
    bool ok = true;

    for (nth = 0; nth < lists; nth++, list += 3) {
        uint32 len = frame_lp[list[1]], shift = (uint16)list[2];
        ok &= len <= most >> shift;
        len <<= shift;
        ok &= (uint64)(uint32)frame_lp[list[0]] + op[5] + len
              <= GET_LINEAR_MEMORY_SIZE(memory);
        size += (len + 3) & ~(uint32)3;
    }
    ok &= size <= most && end <= most - size;
    ok &= *left >= (int32)(size >> op[6]);
    if (ok) {
        uint8 *to = memory->memory_data + op[2] + end;
        ((uint32 *)to)[0] = op[1];
        for (nth = 0; nth < heads; nth++)
            ((uint32 *)to)[1 + nth] = frame_lp[slots[2 + nth]];
        to += op[4];
        list = slots + 2 + heads;
        for (nth = 0; nth < lists; nth++, list += 3) {
            uint32 len = (uint32)frame_lp[list[1]]
                         << (uint16)list[2];
            memcpy(to, base + op[5] + (uint32)frame_lp[list[0]],
                   len);
            to += (len + 3) & ~(uint32)3;
        }
        *left -= (int32)(size >> op[6]);
        *tape_end = end + size;
        frame_ip = (uint8 *)LOAD_PTR(frame_ip);
    }
    else
        frame_ip = (uint8 *)(slots + 2 + heads + 3 * lists);
    HANDLE_OP_END();
}
