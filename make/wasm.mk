WASM_TARGET  := wasm32-unknown-unknown
WASM_FEATURES_COMMON := tvg,tvg-cpu,tvg-png,tvg-jpg,tvg-webp,tvg-ttf,tvg-otf,tvg-lottie-expressions,dotlottie,theming,state-machines,audio,audio-wav,audio-flac,audio-ogg,audio-m4a,wasm-bindgen-api
WASM_MANIFEST := dotlottie-rs/Cargo.toml
WASM_ARTIFACT := dotlottie-rs/target/$(WASM_TARGET)/release/dotlottie_rs.wasm

LLVM_PREFIX := $(shell brew --prefix llvm 2>/dev/null)
ifneq ($(LLVM_PREFIX),)
  WASM_CC  := $(LLVM_PREFIX)/bin/clang
  WASM_CXX := $(LLVM_PREFIX)/bin/clang++
else
  WASM_CC  := clang
  WASM_CXX := clang++
endif

WASM_LOCKFILE := dotlottie-rs/Cargo.lock
WASM_RUSTFLAGS := -C target-feature=+bulk-memory
WASM_OPT_FLAGS := --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext --enable-mutable-globals

.PHONY: wasm-setup wasm wasm-simd wasm-webgl wasm-webgpu wasm-script-bench wasm-script-gpu wasm-all wasm-clean

wasm-setup:
	@rustup target add $(WASM_TARGET)
	@if [ ! -f $(WASM_LOCKFILE) ]; then cargo generate-lockfile --manifest-path $(WASM_MANIFEST); fi
	@cargo install wasm-bindgen-cli \
		--version "$$(grep -A1 'name = "wasm-bindgen"' $(WASM_LOCKFILE) | grep version | head -1 | sed 's/.*"\(.*\)"/\1/')" \
		--locked

define wasm_build
	@mkdir -p $(3)
	CC=$(WASM_CC) CXX=$(WASM_CXX) RUSTFLAGS="$(WASM_RUSTFLAGS) $(2)" \
		cargo rustc \
			--manifest-path $(WASM_MANIFEST) \
			--crate-type cdylib \
			--target $(WASM_TARGET) \
			--release \
			--no-default-features \
			--features $(WASM_FEATURES_COMMON)$(if $(1),$(comma)$(1))
	wasm-bindgen $(WASM_ARTIFACT) \
		--out-dir $(3) \
		--target web \
		--typescript
	@if command -v node >/dev/null 2>&1; then \
		node scripts/check_wasm_imports.js $(3)/dotlottie_rs_bg.wasm; \
	else \
		echo "warning: node not found, skipping undefined-symbol check for $(3)"; \
	fi
	@if command -v wasm-opt >/dev/null 2>&1; then \
		wasm-opt $(3)/dotlottie_rs_bg.wasm -o $(3)/dotlottie_rs_bg.wasm -O3 $(WASM_OPT_FLAGS) $(4); \
	fi
endef

comma := ,

wasm:
	$(call wasm_build,,,release/wasm)

# Same as wasm, with ThorVG's SIMD kernels. Needs an engine with WASM SIMD: load it
# only after feature detection, and keep the wasm build as the fallback.
wasm-simd:
	$(call wasm_build,tvg-simd,,release/wasm-simd,--enable-simd)

wasm-webgl:
	$(call wasm_build,tvg-gl$(comma)webgl,,release/wasm-webgl)

wasm-webgpu:
	$(call wasm_build,tvg-wg$(comma)webgpu,--cfg=web_sys_unstable_apis,release/wasm-webgpu)

# What benches/script/web/run.mjs runs. Not for apps.
wasm-script-bench:
	$(call wasm_build,script-bench,,release/wasm-script-bench)

# With scripts that draw on the GPU, which benches/script/web/gpu.mjs measures.
wasm-script-gpu:
	$(call wasm_build,script-gpu$(comma)webgpu,--cfg=web_sys_unstable_apis,release/wasm-script-gpu)

wasm-all: wasm wasm-webgl wasm-webgpu

wasm-clean:
	@cargo clean --manifest-path $(WASM_MANIFEST) --target $(WASM_TARGET)
	@rm -rf release/wasm release/wasm-simd release/wasm-webgl release/wasm-webgpu release/wasm-script-bench release/wasm-script-gpu
