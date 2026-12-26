/* The instructions that code of our linker is read as. */
#ifndef DOTLOTTIE_OPS_H
#define DOTLOTTIE_OPS_H

enum {
    /* takes from the counter */
    DL_OP_BURN,
    /* a call, one for each count of arguments up to 8 */
    DL_OP_RECORD_0,
    DL_OP_RECORD_8 = DL_OP_RECORD_0 + 8,
    /* a call that takes lists */
    DL_OP_LISTS,
    DL_OP_COUNT,
};

/* In place of where the counter is, for a script that has none. */
#define DL_UNCOUNTED (~(uint32)0)

/* Where the interpreter runs each. */
void **
wasm_interp_get_dotlottie_labels(void);

/* And each of upstream's instructions for vectors, by its number. */
void **
wasm_interp_get_dotlottie_simd_labels(void);

#endif
