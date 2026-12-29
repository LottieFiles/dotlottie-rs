#ifndef DOTLOTTIE_OPS_H
#define DOTLOTTIE_OPS_H

enum {
    DL_OP_BURN,
    DL_OP_RECORD_0,
    DL_OP_RECORD_8 = DL_OP_RECORD_0 + 8,
    DL_OP_LISTS,
    DL_OP_COUNT,
};

#define DL_UNCOUNTED (~(uint32)0)

void **
wasm_interp_get_dotlottie_labels(void);

void **
wasm_interp_get_dotlottie_simd_labels(void);

#endif
