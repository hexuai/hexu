# Native Paseo builds.
.DEFAULT_GOAL := porffor-cli
#
# Dependency patches live in patches/porffor-node-modules/. Outputs land in builds/ and dist/.

ROOT := $(abspath $(dir $(lastword $(MAKEFILE_LIST))))
PASEO := $(ROOT)/paseo
PATCH_DIR := $(ROOT)/patches
BUILD_DIR := $(ROOT)/builds
DIST_DIR := $(ROOT)/dist
# porffor-revision pins upstream's latest release; `make porffor-latest` moves it.
# Separate checkouts per revision and patch set prevent stale reuse.
PORFFOR_REPO ?= https://github.com/CanadaHonk/porffor.git
PORFFOR_REVISION := $(shell cat "$(ROOT)/porffor-revision")
PORFFOR_KEY := $(shell cat "$(ROOT)/porffor-revision" "$(PATCH_DIR)"/porffor/*.patch | git hash-object --stdin | cut -c1-12)
PORFFOR_DIR ?= $(ROOT)/.scratch/porffor/$(PORFFOR_KEY)
PORF ?= $(PORF_ENV) $(NODE) --max-old-space-size=8192 $(if $(EXE),,--stack-size=4096) --experimental-import-text $(PORFFOR_DIR)/runtime/index.js
PORFFOR_JOBS ?= 4
# CLI and supervisor stay uncompressed for demand-paged startup (~4 ms --version).
PORFFOR_OPT ?= -Oz -s -j=$(PORFFOR_JOBS)
PORFFOR_SUPERVISOR_OPT ?= -Os -s -j=$(PORFFOR_JOBS)
# Main worker keeps -O2 on hot units and -Oz on cold third-party/generated units (patch 39) with compressed static data.
PORFFOR_WORKER_OPT ?= -O2 -s -j=$(PORFFOR_JOBS) --compress-data
NPM ?= npm
NODE ?= node
ZIG ?= zig
PYTHON ?= python3
SHA256SUM := $(if $(shell command -v sha256sum 2>/dev/null),sha256sum,shasum -a 256)

# Host platform for archive and installer names.
UNAME_S := $(shell uname -s)
UNAME_M := $(shell uname -m)
ifeq ($(UNAME_S),Linux)
  ifeq ($(UNAME_M),x86_64)
    HOST_TARGET := x86_64-linux-gnu
    HOST_NAME := linux-x64
  else ifeq ($(UNAME_M),aarch64)
    HOST_TARGET := aarch64-linux-gnu
    HOST_NAME := linux-arm64
  else ifeq ($(UNAME_M),arm64)
    HOST_TARGET := aarch64-linux-gnu
    HOST_NAME := linux-arm64
  endif
else ifeq ($(UNAME_S),Darwin)
  ifeq ($(UNAME_M),arm64)
    HOST_TARGET := aarch64-apple-darwin
    HOST_NAME := darwin-arm64
  else ifeq ($(UNAME_M),x86_64)
    HOST_TARGET := x86_64-apple-darwin
    HOST_NAME := darwin-x64
  endif
else ifneq ($(filter Windows_NT MINGW% MSYS%,$(UNAME_S)),)
  HOST_TARGET := x86_64-windows-gnu
  HOST_NAME := windows-x64
  EXE := .exe
endif
EXE ?=
ROOT_NATIVE := $(if $(EXE),$(shell cygpath -m "$(ROOT)"),$(ROOT))
DIST_DIR_NATIVE := $(if $(EXE),$(shell cygpath -m "$(DIST_DIR)"),$(DIST_DIR))
BUILD_DIR_NATIVE := $(if $(EXE),$(shell cygpath -m "$(BUILD_DIR)"),$(BUILD_DIR))

ifndef HOST_TARGET
  $(error unsupported host $(UNAME_S)/$(UNAME_M); set HOST_TARGET and HOST_NAME)
endif

# Programs for Linux are static. Zig compiles them against musl, with libraries built from source.
ifeq ($(UNAME_S),Linux)
  STATIC_KEY := $(shell cat "$(ROOT)/native/static/sources.sha256" "$(ROOT)/scripts/static-libs.sh" "$(ROOT)"/native/static/*.patch | git hash-object --stdin | cut -c1-12)
  MUSL_TARGET := $(HOST_TARGET:-gnu=-musl)
  MUSL_LIBS := $(BUILD_DIR)/static/$(MUSL_TARGET)-$(STATIC_KEY)
  LINKED_LIB := $(MUSL_LIBS)/lib/libporf-linked.a
  MUSL_CC := ZIG="$(ZIG)" ZIG_TARGET="$(MUSL_TARGET)" "$(ROOT)/scripts/zig-cc.sh"
  PORF_ENV = PKG_CONFIG_PATH= PKG_CONFIG_LIBDIR="$(MUSL_LIBS)/lib/pkgconfig" ZIG="$(ZIG)" ZIG_TARGET="$(MUSL_TARGET)" \
    CC="$(ROOT)/scripts/zig-cc.sh" CXX="$(ROOT)/scripts/zig-cc.sh c++" CC_FLAGS=-DPORF_FFI_LINKED \
    CC_LIBS="-static -L$(MUSL_LIBS)/lib -lporf-linked -lsqlite3"

$(MUSL_LIBS)/.ready:
	ZIG="$(ZIG)" ZIG_TARGET="$(MUSL_TARGET)" CC="$(ROOT)/scripts/zig-cc.sh" \
	  "$(ROOT)/scripts/static-libs.sh" "$(MUSL_LIBS)" libuv openssl zlib brotli zstd sqlite licenses
	touch "$@"

# What node:ffi finds in a static program.
$(LINKED_LIB): $(ROOT)/native/static/programs.c $(ROOT)/native/static/sqlite-checkpoint.c $(ROOT)/native/pty/pty.c $(MUSL_LIBS)/.ready
	rm -rf "$@" "$(@D)/linked"
	mkdir -p "$(@D)/linked"
	cd "$(@D)/linked" && $(MUSL_CC) -std=c11 -Os -Wall -Wextra -ffunction-sections -fdata-sections -fno-unwind-tables -fno-asynchronous-unwind-tables -fno-ident -I"$(MUSL_LIBS)/include" -c "$(ROOT)/native/static/programs.c" "$(ROOT)/native/static/sqlite-checkpoint.c" "$(ROOT)/native/pty/pty.c"
	ar rcs "$@" "$(@D)"/linked/*.o
endif

.PHONY: help host daemon tp tp-check dist FORCE patches paseo-build paseo-deps paseo-check clean distclean

.PHONY: porffor-compiler porffor-latest porffor-smoke
porffor-compiler: $(PORFFOR_DIR)/.ready $(LINKED_LIB)
$(PORFFOR_DIR)/.ready:
	git init -q "$(PORFFOR_DIR)"
	git -C "$(PORFFOR_DIR)" config core.autocrlf false
	git -C "$(PORFFOR_DIR)" fetch -q --depth=1 $(PORFFOR_REPO) $(PORFFOR_REVISION)
	git -C "$(PORFFOR_DIR)" checkout -q --force --detach $(PORFFOR_REVISION)
	@set -e; for patch in "$(PATCH_DIR)"/porffor/*.patch; do git -C "$(PORFFOR_DIR)" apply "$$patch"; done
	cd "$(PORFFOR_DIR)" && $(NODE) --experimental-import-text compiler/precompile.js
	touch "$@"

# Pins the latest release and checks our patches on it. If a patch no longer applies,
# this fails and leaves the new revision in place for porting.
porffor-latest:
	@set -eu; line=$$(git ls-remote --tags $(PORFFOR_REPO) 'alpha-*' | sed 's|refs/tags/||' | sort -k2 -V | tail -1); \
	  test -n "$$line"; echo "latest Porffor release: $$line"; \
	  printf '%s\n' "$$line" | cut -f1 > "$(ROOT)/porffor-revision"
	$(MAKE) porffor-smoke

porffor-smoke: porffor-regexp-check porffor-event-loop-delay-check porffor-signal-check \
  porffor-async-return-check porffor-call-return-type-check porffor-sqlite-check porffor-web-stream-check porffor-stdio-check \
  porffor-fs-watch-check porffor-readline-check porffor-child-process-check porffor-generator-gc-check \
  porffor-gc-pause-check porffor-node-parity-check

host: porffor-cli

daemon: porffor-supervisor porffor-worker

help:
	@echo "host binary:  $(HOST_NAME)  ($(HOST_TARGET))"
	@echo "output dir:   $(BUILD_DIR)"
	@echo
	@echo "make                  Porffor CLI ($(BUILD_DIR)/porffor/paseo-tp)"
	@echo "make host             link the Porffor CLI"
	@echo "make daemon           link the Porffor supervisor, daemon and terminal worker"
	@echo "make tp               Rust install manager ($(BUILD_DIR)/tp-$(HOST_NAME))"
	@echo "make tpui             desktop client (Rust 1.98 or newer), TPUI_PGO=1 for a faster one in two builds"
	@echo "make tpui-check       its tests"
	@echo "make tpui-web         experimental WebAssembly browser client in $(BUILD_DIR)/tpui-web (needs wasm32 target, wasm-bindgen, bun)"
	@echo "make tpui-web-check   host unit tests for the experimental WebAssembly client"
	@echo "make site             build the static website with the bundled WebAssembly app in $(BUILD_DIR)/site"
	@echo "make docs-check       verify Markdown links, doc indexes, unique basenames, word budgets and site tests"
	@echo "make tpui-appimage    it as an AppImage in $(DIST_DIR) (needs mksquashfs)"
	@echo "make tpui-flatpak     it as a Flatpak bundle in $(DIST_DIR) (needs flatpak-builder)"
	@echo "make tpui-dmg         it as a macOS disk image in $(DIST_DIR) (on a Mac)"
	@echo "make tpui-exe         it as one program in $(DIST_DIR) (on Windows, with Visual Studio)"
	@echo "make tpui-cross-windows  MSVC x64 release on Linux (with the CI cross toolchain)"
	@echo "make tpui-wire-check  its wire format against the paseo submodule"
	@echo "make porffor-mobile-plugins-check  check staged plugins with Paseo mobile and Hermes (Linux x64)"
	@echo "make tp-check         build tp and check its options, output and errors"
	@echo "make porffor-compiler fetch, patch and prepare the pinned Porffor compiler"
	@echo "make porffor-latest   pin Porffor's latest release and run the smoke checks on it"
	@echo "make porffor-smoke    run the small native checks"
	@echo "make porffor-deps     install the pinned CLI and daemon dependencies"
	@echo "make porffor-cli      link the Porffor CLI"
	@echo "make porffor-supervisor  link the Porffor daemon supervisor"
	@echo "make porffor-worker    link the Porffor daemon worker"
	@echo "make porffor-parity-check  check CLI replay, daemon lifecycle and local ACP using installed binaries"
	@echo "make porffor-worker-c  compile the daemon worker to C"
	@echo "make porffor-cli-c    compile the pinned CLI to C for porting checks"
	@echo "make dist             release files tp, paseo-tp and tpui in $(DIST_DIR) (needs zig and zstd)"
	@echo "make patches          apply the Porffor dependency patches"
	@echo "make paseo-deps       npm install $(PASEO) and build its packages"
	@echo "make paseo-build      rebuild the workspace packages and server dist/ (native builds run it)"
	@echo "make paseo-check      Paseo's own typecheck and build, then the JS CLI under node"
	@echo "make clean            delete the executables in $(BUILD_DIR)"
	@echo "make distclean        also delete $(PASEO)'s node_modules and build output"
	@echo

$(PASEO)/package.json:
	git -C $(ROOT) submodule update --init paseo

patches:
	$(call apply_paseo_patches,$(PATCH_DIR)/porffor-node-modules)

paseo-deps: porffor-deps
	$(MAKE) porffor-build

# Build the workspace packages and the daemon runtime assets from source.
paseo-build: $(PASEO)/package.json
	cd $(PASEO) && { $(NPM) run build --workspace=@getpaseo/protocol & protocol=$$!; \
	  $(NPM) run build --workspace=@getpaseo/relay & relay=$$!; \
	  $(NPM) run build --workspace=@getpaseo/highlight & highlight=$$!; \
	  wait $$protocol && wait $$relay && wait $$highlight; }
	cd $(PASEO) && $(NPM) run build:only --workspace=@getpaseo/client
	cd $(PASEO) && $(NPM) run build --workspace=@getpaseo/plugin
	cd $(PASEO) && $(NPM) run build --workspace=@getpaseo/server
	cd "$(PASEO)" && $(NPM) run postinstall

# The submodule must still build and run as normal Paseo under Node.
paseo-check: patches
	cd $(PASEO) && $(NPM) run build:server
	cd $(PASEO) && $(NPM) run typecheck:server
	cd $(PASEO) && $(NODE) packages/cli/bin/paseo --help | grep -q '^Usage: paseo '
	cd $(PASEO) && test "$$($(NODE) packages/cli/bin/paseo --version)" = "$$($(NODE) -p 'require("./packages/cli/package.json").version')"
	@echo 'paseo-check: typecheck, build, node CLI --help and --version passed'

FORCE:

.PHONY: porffor-deps porffor-patches porffor-build porffor-cli porffor-cli-c porffor-supervisor porffor-worker porffor-worker-c

TP_RUST_TARGET ?=
TP_RUST_ENV := $(if $(EXE),env -u CC -u CXX)
tp: $(BUILD_DIR)/tp-$(HOST_NAME)$(EXE)

$(BUILD_DIR)/tp-$(HOST_NAME)$(EXE): tp/VERSION src/tp/Cargo.lock FORCE
	mkdir -p "$(BUILD_DIR)"
	tag=$$(git -C "$(ROOT)" describe --tags --exact-match --match 'tp-v*' 2>/dev/null || true); \
	if [ "$$GITHUB_REF_TYPE" = tag ]; then tag=$$GITHUB_REF_NAME; fi; \
	cd src/tp && $(TP_RUST_ENV) TP_RELEASE_TAG="$$tag" cargo build --release --locked --target-dir target $(if $(TP_RUST_TARGET),--target $(TP_RUST_TARGET))
	cp "src/tp/target/$(if $(TP_RUST_TARGET),$(TP_RUST_TARGET)/)release/tp$(EXE)" "$@"

tp-check: tp
	$(PYTHON) scripts/tp-check.py "$(BUILD_DIR)/tp-$(HOST_NAME)$(EXE)"

# npm 12 refuses tarball URLs by default. Upstream pins its zod-aot fork by URL and hash.
porffor-deps: $(PASEO)/package.json
	cd "$(PASEO)" && $(NPM) ci --allow-remote=root --include-workspace-root --ignore-scripts --no-audit --no-fund \
	  --workspace=@getpaseo/app --workspace=@getpaseo/builtin-plugins --workspace=@getpaseo/cli --workspace=@getpaseo/client \
	  --workspace=@getpaseo/highlight --workspace=@getpaseo/plugin \
	  --workspace=@getpaseo/protocol --workspace=@getpaseo/relay \
	  --workspace=@getpaseo/server

define apply_paseo_patches
	@set -e; for patch in "$(1)"/*.patch; do \
	  if ! git -C "$(PASEO)" apply --reverse --check "$$patch" 2>/dev/null; then \
	    git -C "$(PASEO)" apply "$$patch"; \
	  fi; \
	done
endef

porffor-patches: $(PASEO)/package.json patches

# A make inside another one sets PASEO_IS_BUILT, as the packages are built once.
porffor-build: porffor-compiler porffor-patches
	$(if $(PASEO_IS_BUILT),,$(MAKE) paseo-build)

porffor-cli: porffor-build
	mkdir -p "$(BUILD_DIR)/porffor"
	cd "$(PASEO)" && $(PORF) native $(PORFFOR_OPT) packages/cli/src/index.ts -o "$(BUILD_DIR)/porffor/paseo-tp$(EXE)"
	cd "$(BUILD_DIR)/porffor" && $(if $(EXE),cp paseo-tp.exe paseo.exe,ln -sf paseo-tp paseo)
	cp "$(PASEO)/packages/server/package.json" "$(BUILD_DIR)/porffor/"

porffor-supervisor: porffor-build
	mkdir -p "$(BUILD_DIR)/porffor"
	cd "$(PASEO)" && $(PORF) native $(PORFFOR_SUPERVISOR_OPT) packages/server/scripts/supervisor-entrypoint.ts -o "$(BUILD_DIR)/porffor/paseo-daemon$(EXE)"

# Exercise the real CLI entry point through Porffor's module resolver and
# code generator. The Paseo workspace dependencies must already be installed.
porffor-cli-c: porffor-build
	mkdir -p "$(BUILD_DIR)/porffor"
	cd "$(PASEO)" && $(PORF) c $(PORFFOR_OPT) packages/cli/src/index.ts -o "$(BUILD_DIR)/porffor/paseo-cli.c"

PORFFOR_TERMINAL_ALIASES := "--alias:node-pty=$(ROOT_NATIVE)/native/porffor/pty.mjs" \
  "--alias:@xterm/headless=$(BUILD_DIR_NATIVE)/porffor/xterm/headless.js" \
  "--alias:@xterm/addon-serialize=$(BUILD_DIR_NATIVE)/porffor/xterm/addon-serialize.js" \
  "--alias:@xterm/addon-unicode-graphemes=$(BUILD_DIR_NATIVE)/porffor/xterm/addon-unicode-graphemes.js"
ifeq ($(UNAME_S),Darwin)
  PORFFOR_PTY_LIB := libpaseo-pty.dylib
  PORFFOR_PTY_LINK := -dynamiclib
  PORFFOR_PTY_FLAGS := -pthread -fPIC
else ifneq ($(EXE),)
  PORFFOR_PTY_LIB := libpaseo-pty.dll
  PORFFOR_PTY_LINK := -shared
  PORFFOR_PTY_FLAGS :=
endif

ifdef PORFFOR_PTY_LIB
PORFFOR_PTY_FILE := $(BUILD_DIR)/porffor/$(PORFFOR_PTY_LIB)
$(PORFFOR_PTY_FILE): $(ROOT)/native/pty/pty.c
	mkdir -p "$(BUILD_DIR)/porffor"
	$(CC) -std=c11 -O2 -Wall -Wextra $(PORFFOR_PTY_FLAGS) $(PORFFOR_PTY_LINK) "$<" -o "$@"
endif

.PHONY: libghostty-replay-check libghostty-xterm-replay-check
libghostty-replay-check:
	mkdir -p "$(BUILD_DIR)"
	$(CC) -std=c11 -Wall -Wextra "$(ROOT)/scripts/libghostty-replay-check.c" \
	  "$(ROOT)/native/ghostty/replay.c" \
	  $$(pkg-config --cflags --libs libghostty-vt) -o "$(BUILD_DIR)/libghostty-replay-check$(EXE)"
	"$(BUILD_DIR)/libghostty-replay-check$(EXE)"

libghostty-xterm-replay-check: libghostty-replay-check
	"$(BUILD_DIR)/libghostty-replay-check$(EXE)" --emit-replay > "$(BUILD_DIR)/libghostty-replay.vt"
	cd "$(PASEO)" && $(NODE) "$(ROOT)/scripts/libghostty-xterm-replay-check.mjs" "$(BUILD_DIR)/libghostty-replay.vt"

.PHONY: porffor-terminal-worker porffor-terminal-check porffor-pty-check porffor-xterm porffor-xterm-check
porffor-xterm:
	$(NODE) "$(PASEO)/node_modules/typescript/bin/tsc" -p "$(ROOT)/native/xterm/tsconfig.json" --noEmit false --outDir "$(BUILD_DIR)/porffor/xterm"
porffor-pty-check: porffor-compiler $(PORFFOR_PTY_FILE)
	mkdir -p "$(BUILD_DIR)/porffor"
	$(PORF) native $(PORFFOR_OPT) "$(ROOT)/native/porffor/pty-smoke.mjs" -o "$(BUILD_DIR)/porffor/pty-smoke$(EXE)"
	"$(BUILD_DIR)/porffor/pty-smoke$(EXE)"

ifeq ($(EXE),)
.PHONY: porffor-pty-bench
porffor-pty-bench: porffor-compiler $(PORFFOR_PTY_FILE)
	$(PORF) native $(PORFFOR_OPT) "$(ROOT)/native/porffor/pty-bench.mjs" -o "$(BUILD_DIR)/porffor/pty-bench"
	@"$(BUILD_DIR)/porffor/pty-bench"
endif

.PHONY: porffor-regexp-check
porffor-regexp-check: porffor-compiler
	mkdir -p "$(BUILD_DIR)/porffor"
	$(PORF) native $(PORFFOR_OPT) "$(ROOT)/native/porffor/regexp-smoke.mjs" -o "$(BUILD_DIR)/porffor/regexp-smoke$(EXE)"
	"$(BUILD_DIR)/porffor/regexp-smoke$(EXE)"

.PHONY: porffor-node-parity-check
porffor-node-parity-check: porffor-compiler
	mkdir -p "$(BUILD_DIR)/porffor"
	$(PORF) native $(PORFFOR_OPT) "$(ROOT)/native/porffor/node-parity/main.mjs" -o "$(BUILD_DIR)/porffor/node-parity$(EXE)"
	$(NODE) "$(ROOT)/native/porffor/node-parity/main.mjs" > "$(BUILD_DIR)/porffor/node-parity.expected"
	"$(BUILD_DIR)/porffor/node-parity$(EXE)" > "$(BUILD_DIR)/porffor/node-parity.actual"
	diff "$(BUILD_DIR)/porffor/node-parity.expected" "$(BUILD_DIR)/porffor/node-parity.actual"

.PHONY: porffor-bcrypt-check
porffor-bcrypt-check: porffor-compiler porffor-patches
	mkdir -p "$(BUILD_DIR)/porffor"
	$(PORF) native $(PORFFOR_OPT) "--alias:bcryptjs=$(PASEO)/node_modules/bcryptjs/index.js" "$(ROOT)/native/porffor/bcrypt-smoke.mjs" -o "$(BUILD_DIR)/porffor/bcrypt-smoke$(EXE)"
	"$(BUILD_DIR)/porffor/bcrypt-smoke$(EXE)"

.PHONY: porffor-event-loop-delay-check
porffor-event-loop-delay-check: porffor-compiler
	mkdir -p "$(BUILD_DIR)/porffor"
	$(PORF) native $(PORFFOR_OPT) "$(ROOT)/native/porffor/event-loop-delay-smoke.mjs" -o "$(BUILD_DIR)/porffor/event-loop-delay-smoke$(EXE)"
	"$(BUILD_DIR)/porffor/event-loop-delay-smoke$(EXE)"

porffor-terminal-worker: porffor-build porffor-xterm $(PORFFOR_PTY_FILE)
	cd "$(PASEO)" && $(PORF) native $(PORFFOR_OPT) --compress-data $(PORFFOR_TERMINAL_ALIASES) packages/server/src/terminal/terminal-worker-process.ts -o "$(BUILD_DIR)/porffor/paseo-terminal-worker$(EXE)"
	cp -R "$(PASEO)/packages/server/src/terminal/shell-integration" "$(BUILD_DIR)/porffor/"

porffor-terminal-check: porffor-terminal-worker
	cd "$(PASEO)" && $(NODE) --import tsx "$(ROOT)/scripts/porffor-terminal-check.mjs" "$(BUILD_DIR)/porffor/paseo-terminal-worker$(EXE)"

# Needs porffor-deps: the npm packages under Node are the reference.
porffor-xterm-check: porffor-compiler porffor-xterm
	$(PORF) native $(PORFFOR_OPT) $(PORFFOR_TERMINAL_ALIASES) "$(ROOT)/native/porffor/xterm-smoke.mjs" -o "$(BUILD_DIR)/porffor/xterm-smoke$(EXE)"
	cd "$(PASEO)" && $(NODE) --import ../native/porffor/xterm-npm.mjs "$(ROOT)/native/porffor/xterm-smoke.mjs" > "$(BUILD_DIR)/porffor/xterm-smoke.expected"
	"$(BUILD_DIR)/porffor/xterm-smoke$(EXE)" > "$(BUILD_DIR)/porffor/xterm-smoke.actual"
	diff "$(BUILD_DIR)/porffor/xterm-smoke.expected" "$(BUILD_DIR)/porffor/xterm-smoke.actual"

define copy_porffor_assets
mkdir -p "$(1)/assets" "$(1)/opencode/v2"; \
cp -R "$(SERVER_DIST)/builtin-plugins" "$(SERVER_DIST)/skills" "$(SERVER_DIST)/terminal/shell-integration" "$(1)/"; \
cp "$(SERVER_DIST)/server/speech/providers/local/sherpa/assets/silero_vad.onnx" "$(1)/assets/"; \
cp "$(OPENCODE_DIST)/bridge-plugin.bundle.mjs" "$(1)/opencode/"; \
cp "$(OPENCODE_DIST)/v2/bridge-plugin.bundle.mjs" "$(OPENCODE_DIST)/v2/state.mjs" "$(1)/opencode/v2/"; \
cp "$(PASEO)/LICENSE" "$(PASEO)/packages/server/package.json" "$(1)/";
endef

PORFFOR_SPEECH_TARGET := porffor-speech-worker
SHERPA_INCLUDE := $(BUILD_DIR)/porffor/sherpa-include
SHERPA_HEADER := $(SHERPA_INCLUDE)/sherpa-onnx/c-api/c-api.h
SHERPA_HEADER_SHA256 := 584fab7e0a2e5efc2655fcf181f5949bf2fb506fbec0994c042cdf57b3ed277b
ifeq ($(UNAME_S),Darwin)
  SHERPA_PLATFORM_PKG := $(PASEO)/node_modules/sherpa-onnx-$(HOST_NAME)
  PORFFOR_SPEECH_LIB := libpaseo-sherpa.dylib
  PORFFOR_SPEECH_LINK := -fPIC -dynamiclib -Wl,-rpath,@loader_path -Wl,-dead_strip -Wl,-x -pthread
  PORFFOR_SPEECH_LINK_LIBS := -L"$(SHERPA_PLATFORM_PKG)" -lsherpa-onnx-c-api
  PORFFOR_SPEECH_GLOBS := libsherpa-onnx-c-api.dylib libonnxruntime*.dylib
else ifneq ($(EXE),)
  SHERPA_PLATFORM_PKG := $(PASEO)/node_modules/sherpa-onnx-win-x64
  PORFFOR_SPEECH_LIB := libpaseo-sherpa.dll
  PORFFOR_SPEECH_LINK := -shared -Wl,--export-all-symbols -Wl,--gc-sections -s
  PORFFOR_SPEECH_LINK_LIBS := "$(SHERPA_PLATFORM_PKG)/sherpa-onnx-c-api.dll"
  PORFFOR_SPEECH_GLOBS := sherpa-onnx-c-api.dll onnxruntime.dll onnxruntime_providers_shared.dll
endif
# transcribe.cpp: the program that runs it and the manifest of the library that tp downloads for it.
PORFFOR_TRANSCRIBE_DIR := $(BUILD_DIR)/porffor/transcribe-release
PORFFOR_SPEECH_FILES := paseo-speech-worker$(EXE) $(PORFFOR_SPEECH_LIB) $(PORFFOR_SPEECH_GLOBS) paseo-transcribe$(EXE) transcribe.json paseo-tinyasr$(EXE)
ifeq ($(UNAME_S),Linux)
  # A graphics driver needs the system's C library, so this one is dynamic, for glibc 2.28 or newer.
  TRANSCRIBE_CXX := ZIG="$(ZIG)" ZIG_TARGET="$(HOST_TARGET).2.28" "$(ROOT)/scripts/zig-cc.sh" c++
  TRANSCRIBE_LINK := -Wl,--gc-sections -Wl,--as-needed -s -ldl
else ifeq ($(UNAME_S),Darwin)
  TRANSCRIBE_CXX := $(CXX)
  TRANSCRIBE_LINK := -Wl,-dead_strip -Wl,-x
else
  TRANSCRIBE_CXX := $(CXX)
  TRANSCRIBE_LINK := $(if $(EXE),-static -Wl,--gc-sections -s)
endif
PORFFOR_SPEECH_ALIAS := "--alias:./sherpa-onnx-node-loader.js=$(ROOT_NATIVE)/native/sherpa/porffor.ts" \
  "--alias:transcribe-cpp=$(ROOT_NATIVE)/native/transcribe/porffor.ts"
PORFFOR_SPEECH_ENTRY := packages/server/src/server/speech/providers/local/worker-process.ts
define copy_speech_assets
	mkdir -p "$(BUILD_DIR)/porffor/assets"
	cp "$(PASEO)/packages/server/src/server/speech/providers/local/sherpa/assets/silero_vad.onnx" "$(BUILD_DIR)/porffor/assets/"
endef

$(SHERPA_HEADER):
	mkdir -p "$(@D)"
	@set -eu; tmp=$$(mktemp "$(@D)/c-api.h.XXXXXX"); trap 'rm -f "$$tmp"' EXIT; \
	  curl -fsSL --retry 5 https://raw.githubusercontent.com/k2-fsa/sherpa-onnx/v2.0.4/sherpa-onnx/c-api/c-api.h -o "$$tmp"; \
	  printf '%s  %s\n' "$(SHERPA_HEADER_SHA256)" "$$tmp" | $(SHA256SUM) -c -; \
	  mv "$$tmp" "$@"

.PHONY: porffor-transcribe porffor-tinyasr porffor-speech-worker porffor-speech-check
porffor-transcribe:
	mkdir -p "$(BUILD_DIR)/porffor"
	$(NODE) "$(ROOT)/scripts/transcribe-release.ts" $(HOST_NAME) "$(PORFFOR_TRANSCRIBE_DIR)"
	cp "$(PORFFOR_TRANSCRIBE_DIR)/transcribe.json" "$(BUILD_DIR)/porffor/"
	$(TRANSCRIBE_CXX) -std=c++17 -Oz -fno-exceptions -fno-rtti -fno-unwind-tables -fno-asynchronous-unwind-tables -fno-ident -ffunction-sections -fdata-sections -fvisibility=hidden -g0 -I"$(PORFFOR_TRANSCRIBE_DIR)/include" "$(ROOT)/native/transcribe/main.cc" \
	  $(TRANSCRIBE_LINK) -o "$(BUILD_DIR)/porffor/paseo-transcribe$(EXE)"

porffor-tinyasr:
	mkdir -p "$(BUILD_DIR)/porffor"
	CARGO_TARGET_DIR="$(BUILD_DIR_NATIVE)/tinyasr-target" $(SINGLE_RUST_ENV) $(CARGO) build --release --locked \
	  --manifest-path "$(ROOT_NATIVE)/native/tinyasr/Cargo.toml" --target "$(SINGLE_RUST_TARGET)"
	cp "$(BUILD_DIR_NATIVE)/tinyasr-target/$(SINGLE_RUST_TARGET)/release/paseo-tinyasr$(EXE)" "$(BUILD_DIR)/porffor/paseo-tinyasr$(EXE)"

porffor-speech-worker: porffor-transcribe porffor-tinyasr
ifeq ($(UNAME_S),Linux)
# Its libraries are published for glibc only, so the system's compiler links this one, with the
# static C library.
GLIBC_LIBS := $(BUILD_DIR)/static/$(HOST_TARGET)-$(STATIC_KEY)
$(GLIBC_LIBS)/.ready:
	CC="$(CC)" "$(ROOT)/scripts/static-libs.sh" "$(GLIBC_LIBS)" libuv openssl zlib brotli zstd sherpa-onnx
	touch "$@"

porffor-speech-worker: PORF_ENV = PKG_CONFIG_PATH= PKG_CONFIG_LIBDIR="$(GLIBC_LIBS)/lib/pkgconfig" \
  HOST_CC="$(CC)" HOST_CXX="$(CXX)" CC="$(ROOT)/scripts/zig-cc.sh" CXX="$(ROOT)/scripts/zig-cc.sh c++" CC_FLAGS=-DPORF_FFI_LINKED \
  CC_LIBS="-static -Wl,--start-group $(GLIBC_LIBS)/speech.o $(GLIBC_LIBS)/sherpa_shim.o $(GLIBC_LIBS)/lib/*.a -Wl,--end-group -lstdc++ -lm"
porffor-speech-worker: porffor-build $(SHERPA_HEADER) $(GLIBC_LIBS)/.ready
	$(CC) -Os -ffunction-sections -fdata-sections -fno-unwind-tables -fno-asynchronous-unwind-tables -fno-ident -fvisibility=hidden -c "$(ROOT)/native/static/speech.c" -o "$(GLIBC_LIBS)/speech.o"
	$(CXX) -std=c++17 -Os -ffunction-sections -fdata-sections -fno-ident -fvisibility=hidden -I"$(SHERPA_INCLUDE)" -c "$(ROOT)/native/sherpa/sherpa_shim.cc" -o "$(GLIBC_LIBS)/sherpa_shim.o"
	cd "$(PASEO)" && $(PORF) native $(PORFFOR_OPT) --compress-data $(PORFFOR_SPEECH_ALIAS) $(PORFFOR_SPEECH_ENTRY) -o "$(BUILD_DIR)/porffor/paseo-speech-worker"
	$(copy_speech_assets)
else
porffor-speech-worker: porffor-build $(SHERPA_HEADER)
	$(CXX) -std=c++17 -Os -ffunction-sections -fdata-sections -fno-ident $(PORFFOR_SPEECH_LINK) -I"$(SHERPA_INCLUDE)" "$(ROOT)/native/sherpa/sherpa_shim.cc" \
	  $(PORFFOR_SPEECH_LINK_LIBS) -o "$(BUILD_DIR)/porffor/$(PORFFOR_SPEECH_LIB)"
	cp -P $(addprefix "$(SHERPA_PLATFORM_PKG)"/,$(PORFFOR_SPEECH_GLOBS)) "$(BUILD_DIR)/porffor/"
	cd "$(PASEO)" && $(PORF) native $(PORFFOR_OPT) --compress-data $(PORFFOR_SPEECH_ALIAS) $(PORFFOR_SPEECH_ENTRY) -o "$(BUILD_DIR)/porffor/paseo-speech-worker$(EXE)"
	$(copy_speech_assets)
endif

# A recording through the paseo-transcribe and libtranscribe of an installed release, on every platform.
TRANSCRIBE_CHECK_DIR := $(BUILD_DIR)/porffor/transcribe-check
TRANSCRIBE_CHECK_MODEL := https://huggingface.co/handy-computer/whisper-tiny.en-gguf/resolve/9dd46e00ef0577e354e658c07b3ac5580e9cd211/whisper-tiny.en-Q4_K_M.gguf
TRANSCRIBE_CHECK_SAMPLE := https://raw.githubusercontent.com/handy-computer/transcribe.cpp/fcdf11ce393741db1bf7a84c9d3b6d74c6684866/samples/jfk.wav
.PHONY: porffor-transcribe-check
porffor-transcribe-check: porffor-compiler
	@test -n "$(PORFFOR_TEST_RELEASE)" || { echo "set PORFFOR_TEST_RELEASE to an installed release's folder" >&2; exit 1; }
	mkdir -p "$(TRANSCRIBE_CHECK_DIR)"
	curl -fsSL --retry 5 "$(TRANSCRIBE_CHECK_MODEL)" -o "$(TRANSCRIBE_CHECK_DIR)/model.gguf"
	curl -fsSL --retry 5 "$(TRANSCRIBE_CHECK_SAMPLE)" -o "$(TRANSCRIBE_CHECK_DIR)/jfk.wav"
	cd "$(TRANSCRIBE_CHECK_DIR)" && printf '%s  %s\n' \
	  3bfa6200aa12a21409445401f7871b5c733546dc45a29eb4871fcb3c7954e08b model.gguf \
	  59dfb9a4acb36fe2a2affc14bacbee2920ff435cb13cc314a08c13f66ba7860e jfk.wav | $(SHA256SUM) -c -
	$(PORF) native $(PORFFOR_OPT) "$(ROOT)/scripts/porffor-transcribe-check.mjs" -o "$(PORFFOR_TEST_RELEASE)/transcribe-check$(EXE)"
	"$(PORFFOR_TEST_RELEASE)/transcribe-check$(EXE)" "$(TRANSCRIBE_CHECK_DIR)/jfk.wav" "$(TRANSCRIBE_CHECK_DIR)/model.gguf"

# A recording through the paseo-tinyasr binary of an installed release, on every platform.
TINYASR_CHECK_DIR := $(BUILD_DIR)/porffor/tinyasr-check
TINYASR_CHECK_BASE := https://huggingface.co/TelegramMessenger/TinyASR/resolve/0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239/models
.PHONY: porffor-tinyasr-check
porffor-tinyasr-check:
	@test -n "$(PORFFOR_TEST_RELEASE)" || { echo "set PORFFOR_TEST_RELEASE to an installed release's folder" >&2; exit 1; }
	mkdir -p "$(TINYASR_CHECK_DIR)"
	curl -fsSL --retry 5 "$(TINYASR_CHECK_BASE)/en-ru-uk.tzf.gz" -o "$(TINYASR_CHECK_DIR)/en-ru-uk.tzf.gz"
	curl -fsSL --retry 5 "$(TINYASR_CHECK_BASE)/silero_vad.onnx.gz" -o "$(TINYASR_CHECK_DIR)/silero_vad.onnx.gz"
	curl -fsSL --retry 5 "$(TRANSCRIBE_CHECK_SAMPLE)" -o "$(TINYASR_CHECK_DIR)/jfk.wav"
	cd "$(TINYASR_CHECK_DIR)" && printf '%s  %s\n' \
	  5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53 en-ru-uk.tzf.gz \
	  4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13 silero_vad.onnx.gz \
	  59dfb9a4acb36fe2a2affc14bacbee2920ff435cb13cc314a08c13f66ba7860e jfk.wav | $(SHA256SUM) -c -
	gzip -dfk "$(TINYASR_CHECK_DIR)/en-ru-uk.tzf.gz"
	gzip -dfk "$(TINYASR_CHECK_DIR)/silero_vad.onnx.gz"
	$(NODE) "$(ROOT)/scripts/porffor-tinyasr-check.mjs" "$(PORFFOR_TEST_RELEASE)/paseo-tinyasr$(EXE)" "$(TINYASR_CHECK_DIR)/jfk.wav" "$(TINYASR_CHECK_DIR)/en-ru-uk.tzf" "$(TINYASR_CHECK_DIR)/silero_vad.onnx"

porffor-speech-check: porffor-compiler
	$(PORF) native $(PORFFOR_OPT) "$(ROOT)/scripts/porffor-speech-check.mjs" -o "$(BUILD_DIR)/porffor/speech-check$(EXE)"
	PATH="$(PORFFOR_TEST_RUNTIME_PATH)" "$(BUILD_DIR)/porffor/speech-check$(EXE)" "$(PORFFOR_TEST_SPEECH_WORKER)" $(if $(PORFFOR_SPEECH_MODELS),"$(abspath $(PORFFOR_SPEECH_MODELS))")

porffor-worker: porffor-build porffor-terminal-worker $(PORFFOR_SPEECH_TARGET)
	cd "$(PASEO)" && $(PORF) native $(PORFFOR_WORKER_OPT) $(PORFFOR_TERMINAL_ALIASES) packages/server/src/server/daemon-worker.ts -o "$(BUILD_DIR)/porffor/paseo-worker$(EXE)"
	@set -eu; $(call copy_porffor_assets,$(BUILD_DIR)/porffor)
	$(MAKE) porffor-plugin-runtime PASEO_IS_BUILT=1
	@if [ -n "$(EXE)" ]; then \
	  for dll in "$$(dirname "$$(command -v clang || command -v gcc)")/libsqlite3-0.dll" /clang64/bin/libsqlite3-0.dll /ucrt64/bin/libsqlite3-0.dll /mingw64/bin/libsqlite3-0.dll; do \
	    if [ -f "$$dll" ]; then cp "$$dll" "$(BUILD_DIR)/porffor/libsqlite3-0.dll"; break; fi; \
	  done; \
	fi

# Lets a native daemon compile external plugins without Node.js: Paseo's plugin compiler, Porffor
# compiled by itself, and the sources both need.
.PHONY: porffor-plugin-runtime
porffor-plugin-runtime: PLUGIN_RUNTIME := $(BUILD_DIR)/porffor/plugin-runtime
porffor-plugin-runtime: PLUGIN_RUNTIME_NATIVE := $(BUILD_DIR_NATIVE)/porffor/plugin-runtime
porffor-plugin-runtime: PORFFOR_DEPS_NATIVE := $(if $(EXE),$(shell cygpath -m "$(USERPROFILE)"),$(HOME))/.cache/porffor/deps
porffor-plugin-runtime: porffor-build
	$(NODE) "$(PASEO)/packages/server/scripts/build-plugin-runtime.mjs" --outdir "$(PLUGIN_RUNTIME_NATIVE)" \
	  --porffor-deps "$(PORFFOR_DEPS_NATIVE)" --revision "$(PORFFOR_KEY)"
	cd "$(PASEO)" && $(PORF) native $(PORFFOR_OPT) --compress-data packages/server/src/server/plugins/compiler-worker-native.ts -o "$(PLUGIN_RUNTIME)/paseo-plugin-compiler$(EXE)"
	cd "$(PORFFOR_DIR)" && $(PORF) native -O2 -s -j=$(PORFFOR_JOBS) --compress-data runtime/index.js -o "$(PLUGIN_RUNTIME)/porf$(EXE)"

porffor-worker-c: porffor-build porffor-xterm
	mkdir -p "$(BUILD_DIR)/porffor"
	cd "$(PASEO)" && $(PORF) c $(PORFFOR_WORKER_OPT) $(PORFFOR_TERMINAL_ALIASES) packages/server/src/server/daemon-worker.ts -o "$(BUILD_DIR)/porffor/paseo-worker.c"

# The Node harness drives the candidate with its real daemon.
PORFFOR_TEST_CLI ?= $(BUILD_DIR)/porffor/paseo-tp$(EXE)
PORFFOR_TEST_RUNTIME_PATH ?= $(if $(EXE),$(PATH),/usr/bin:/bin)
PORFFOR_DAEMON_TEST_FLAGS ?= --terminal-restart
PORFFOR_TEST_SPEECH_WORKER ?= $(BUILD_DIR)/porffor/paseo-speech-worker$(EXE)

.PHONY: porffor-mobile-plugins-check
porffor-mobile-plugins-check:
	cd "$(PASEO)" && $(NODE) --import tsx "$(ROOT)/scripts/porffor-mobile-plugins-check.ts"

.PHONY: porffor-plugin-error-check
# Needs the packages of paseo for esbuild, so it is not one of the smoke checks.
porffor-plugin-error-check: porffor-compiler
	$(NODE) "$(ROOT)/scripts/porffor-plugin-error-check.ts" "$(PORFFOR_DIR)"
	$(NODE) "$(ROOT)/scripts/porffor-plugin-examples-check.ts" "$(PORFFOR_DIR)"

.PHONY: porffor-parity-check porffor-standard-client-check porffor-cli-suite porffor-sqlite-check porffor-async-return-check porffor-call-return-type-check porffor-web-stream-check porffor-stdio-check porffor-signal-check porffor-fs-watch-check porffor-readline-check porffor-child-process-check porffor-generator-gc-check porffor-gc-pause-check
porffor-web-stream-check: porffor-compiler
	mkdir -p "$(BUILD_DIR)/porffor"
	$(PORF) native $(PORFFOR_OPT) "$(ROOT)/scripts/porffor-web-stream-check.mjs" -o "$(BUILD_DIR)/porffor/web-stream-check$(EXE)"
	PATH="$(PORFFOR_TEST_RUNTIME_PATH)" "$(BUILD_DIR)/porffor/web-stream-check$(EXE)"

porffor-stdio-check: porffor-compiler
	mkdir -p "$(BUILD_DIR)/porffor"
	$(PORF) native $(PORFFOR_OPT) "$(ROOT)/scripts/porffor-stdio-check.mjs" -o "$(BUILD_DIR)/porffor/stdio-check$(EXE)"
	$(PYTHON) -c 'import os, subprocess, sys; reader, writer = os.pipe(); os.close(reader); subprocess.run([sys.argv[1]], stdout=writer, check=True); os.close(writer)' "$(BUILD_DIR)/porffor/stdio-check$(EXE)"

porffor-signal-check: porffor-compiler
	mkdir -p "$(BUILD_DIR)/porffor"
	$(PORF) native $(PORFFOR_OPT) "$(ROOT)/native/porffor/signal-smoke.mjs" -o "$(BUILD_DIR)/porffor/signal-smoke$(EXE)"
	"$(BUILD_DIR)/porffor/signal-smoke$(EXE)"

porffor-fs-watch-check: porffor-compiler
	mkdir -p "$(BUILD_DIR)/porffor"
	$(PORF) native $(PORFFOR_OPT) "$(ROOT)/native/porffor/fs-watch-smoke.mjs" -o "$(BUILD_DIR)/porffor/fs-watch-smoke$(EXE)"
	"$(BUILD_DIR)/porffor/fs-watch-smoke$(EXE)"

porffor-readline-check: porffor-compiler
	mkdir -p "$(BUILD_DIR)/porffor"
	$(PORF) native $(PORFFOR_OPT) "$(ROOT)/native/porffor/readline-smoke.mjs" -o "$(BUILD_DIR)/porffor/readline-smoke$(EXE)"
	"$(BUILD_DIR)/porffor/readline-smoke$(EXE)"

porffor-child-process-check: porffor-compiler
	mkdir -p "$(BUILD_DIR)/porffor"
	$(PORF) native $(PORFFOR_OPT) "$(ROOT)/native/porffor/child-process-smoke.mjs" -o "$(BUILD_DIR)/porffor/child-process-smoke$(EXE)"
	"$(BUILD_DIR)/porffor/child-process-smoke$(EXE)"

porffor-generator-gc-check: porffor-compiler
	mkdir -p "$(BUILD_DIR)/porffor"
	$(PORF) native $(PORFFOR_OPT) "$(ROOT)/native/porffor/generator-gc-smoke.mjs" -o "$(BUILD_DIR)/porffor/generator-gc-smoke$(EXE)"
	"$(BUILD_DIR)/porffor/generator-gc-smoke$(EXE)"

# The heap must stay whole while a forked child marks it, under light and heavy allocation.
porffor-gc-pause-check: porffor-compiler
	mkdir -p "$(BUILD_DIR)/porffor"
	$(PORF) native $(PORFFOR_OPT) "$(ROOT)/native/porffor/gc-pause-smoke.mjs" -o "$(BUILD_DIR)/porffor/gc-pause-smoke$(EXE)"
	"$(BUILD_DIR)/porffor/gc-pause-smoke$(EXE)" 40 2000 200
	"$(BUILD_DIR)/porffor/gc-pause-smoke$(EXE)" 60 1500 1000

porffor-async-return-check: porffor-compiler
	mkdir -p "$(BUILD_DIR)/porffor"
	$(PORF) native $(PORFFOR_OPT) "$(ROOT)/scripts/porffor-async-return-check.ts" -o "$(BUILD_DIR)/porffor/async-return-check$(EXE)"
	"$(BUILD_DIR)/porffor/async-return-check$(EXE)"

porffor-call-return-type-check: porffor-compiler
	mkdir -p "$(BUILD_DIR)/porffor"
	$(PORF) native $(PORFFOR_OPT) "$(ROOT)/scripts/porffor-call-return-type-check.ts" -o "$(BUILD_DIR)/porffor/call-return-type-check$(EXE)"
	"$(BUILD_DIR)/porffor/call-return-type-check$(EXE)"

porffor-sqlite-check: porffor-compiler
	mkdir -p "$(BUILD_DIR)/porffor"
	$(PORF) native $(PORFFOR_OPT) "$(ROOT)/scripts/porffor-sqlite-check.mjs" -o "$(BUILD_DIR)/porffor/sqlite-check$(EXE)"
	@set -eu; dir=$$(mktemp -d); trap 'rm -rf "$$dir"' EXIT; \
	  PATH="$(PORFFOR_TEST_RUNTIME_PATH)" "$(BUILD_DIR)/porffor/sqlite-check$(EXE)" "$$dir/database.db"

porffor-standard-client-check:
	@test -x "$(PORFFOR_TEST_CLI)"
	cd "$(PASEO)" && $(NPM) run build --workspace=@getpaseo/cli
	cd "$(PASEO)" && $(NODE) --import tsx "$(ROOT)/scripts/porffor-standard-client-check.ts" "$(abspath $(PORFFOR_TEST_CLI))"

porffor-parity-check:
	@test -x "$(PORFFOR_TEST_CLI)"
	cd "$(PASEO)" && $(NPM) run build --workspace=@getpaseo/cli
	@set -eu; recording=$$(mktemp); trap 'rm -f "$$recording"' EXIT; \
	  $(PYTHON) scripts/porffor-replay.py record "$$recording" "$(PASEO)/packages/cli/bin/paseo"; \
	  $(PYTHON) scripts/porffor-replay.py replay "$$recording" "$(PORFFOR_TEST_CLI)"
	@python=$$(command -v "$(PYTHON)"); \
	  PATH="$(PORFFOR_TEST_RUNTIME_PATH)" "$$python" scripts/porffor-daemon-check.py "$(PORFFOR_TEST_CLI)" $(PORFFOR_DAEMON_TEST_FLAGS)
	cd "$(PASEO)" && $(NODE) --import tsx "$(ROOT)/scripts/porffor-standard-client-check.ts" "$(abspath $(PORFFOR_TEST_CLI))"
	cd "$(PASEO)" && PASEO_TEST_CLI="$(PORFFOR_TEST_CLI)" $(NODE) --import tsx packages/cli/tests/24-daemon-stop-ownership.test.ts
	cd "$(PASEO)" && PASEO_TEST_CLI="$(PORFFOR_TEST_CLI)" $(NODE) --import tsx packages/cli/tests/48-cursor-inspect.test.ts

porffor-cli-suite:
	@test -x "$(PORFFOR_TEST_CLI)"
	cd "$(PASEO)" && PASEO_TEST_CLI="$(abspath $(PORFFOR_TEST_CLI))" $(NPM) run test:local --workspace=@getpaseo/cli

# Stage Porffor artifacts and assets together, as the supervisor and native
# extensions resolve siblings from their executable directory.
.PHONY: porffor-dist porffor-package
# UI= leaves out the desktop client.
UI ?= $(if $(filter linux-x64,$(HOST_NAME)),tpui-dist)
CARGO ?= cargo
TPUI_TARGET ?= $(BUILD_DIR)/tpui-target
TPUI_GHOSTTY_REVISION := 83fb95624b0439ee660c2679b43b38c8b63769cd
TPUI_GHOSTTY_SOURCE ?= $(BUILD_DIR)/ghostty-$(TPUI_GHOSTTY_REVISION)
TPUI_GHOSTTY_DIR ?= ghostty-vt
TPUI_GHOSTTY_PREFIX ?= $(BUILD_DIR)/$(TPUI_GHOSTTY_DIR)
# On Linux, `zig cc` links the client against a glibc of 2018, so that one build runs on every
# common distribution.
TPUI_ZIG_TARGET ?= $(if $(filter Linux,$(UNAME_S)),$(HOST_TARGET).2.28)$(if $(EXE),x86_64-windows-msvc)
ifeq ($(UNAME_S),Linux)
  TPUI_RUST_TARGET := $(subst -linux-,-unknown-linux-,$(HOST_TARGET))
  TPUI_ZIG_CC := $(ROOT)/scripts/zig-cc.sh
  TPUI_CARGO_ENV := ZIG="$(ZIG)" ZIG_TARGET="$(TPUI_ZIG_TARGET)" \
    CC_$(subst -,_,$(TPUI_RUST_TARGET))="$(TPUI_ZIG_CC)" \
    CARGO_TARGET_$(shell echo "$(TPUI_RUST_TARGET)" | tr a-z- A-Z_)_LINKER="$(TPUI_ZIG_CC)"
  TPUI_CARGO_TARGET := --target $(TPUI_RUST_TARGET)
else ifneq ($(EXE),)
  # Not every Windows has the C runtime of Visual Studio, so the program contains it.
  TPUI_RUST_TARGET := x86_64-pc-windows-msvc
  TPUI_CARGO_ENV := CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS="-C target-feature=+crt-static"
  TPUI_CARGO_TARGET := --target $(TPUI_RUST_TARGET)
endif

TPUI_CODEGEN_UNITS ?= $(or $(CARGO_PROFILE_RELEASE_CODEGEN_UNITS),$(shell nproc 2>/dev/null || sysctl -n hw.ncpu 2>/dev/null || echo "$${NUMBER_OF_PROCESSORS:-16}"))
TPUI_CARGO_ENV += CARGO_PROFILE_RELEASE_CODEGEN_UNITS="$(TPUI_CODEGEN_UNITS)"

.PHONY: tpui-ghostty tpui tpui-check tpui-web tpui-web-check site tpui-wire-check tpui-tree tpui-dist tpui-appimage tpui-flatpak tpui-dmg tpui-exe
# Named by what it was built from, so that another revision or target replaces it.
TPUI_GHOSTTY_BUILT := $(TPUI_GHOSTTY_PREFIX)/.built-$(TPUI_GHOSTTY_REVISION)-$(or $(TPUI_ZIG_TARGET),native)
tpui-ghostty: $(if $(filter file,$(origin TPUI_GHOSTTY_PREFIX)),$(TPUI_GHOSTTY_BUILT),$(TPUI_GHOSTTY_PREFIX)/lib/$(if $(EXE),ghostty-vt-static.lib,libghostty-vt.a))

$(TPUI_GHOSTTY_SOURCE)/.ready:
	mkdir -p "$(TPUI_GHOSTTY_SOURCE)"
	git -C "$(TPUI_GHOSTTY_SOURCE)" init -q
	git -C "$(TPUI_GHOSTTY_SOURCE)" fetch --depth 1 https://github.com/ghostty-org/ghostty.git "$(TPUI_GHOSTTY_REVISION)"
	git -C "$(TPUI_GHOSTTY_SOURCE)" checkout --detach FETCH_HEAD
	touch "$@"

# The source is fetched only for a build.
$(TPUI_GHOSTTY_BUILT):
	$(MAKE) "$(TPUI_GHOSTTY_SOURCE)/.ready"
	cd "$(TPUI_GHOSTTY_SOURCE)" && bash "$(ROOT)/native/ghostty/prefetch-arocc.sh" "$(ZIG)"
	cd "$(TPUI_GHOSTTY_SOURCE)" && $(ZIG) build -Demit-lib-vt=true -Doptimize=ReleaseFast \
	  $(addprefix -Dtarget=,$(TPUI_ZIG_TARGET)) --prefix "$(TPUI_GHOSTTY_PREFIX)"
	rm -f "$(TPUI_GHOSTTY_PREFIX)"/.built-*
	touch "$@"

# The keyboard libraries that src/host.rs loads where the system lacks them, and the runtime of the
# AppImage.
ifeq ($(HOST_NAME),linux-x64)
  TPUI_PARTS := $(BUILD_DIR)/tpui-parts
  TPUI_PARTS_LIST := $(ROOT)/native/tpui/linux/parts.sha256
  TPUI_CARGO_ENV += TPUI_KEYBOARD_LIBRARIES="$(TPUI_PARTS)/usr/lib/x86_64-linux-gnu"
$(TPUI_PARTS)/.ready: $(TPUI_PARTS_LIST)
	rm -rf "$(TPUI_PARTS)"
	mkdir -p "$(TPUI_PARTS)"
	@set -eu; cd "$(TPUI_PARTS)"; while read -r sum url; do \
	  file=$$(basename "$$url"); \
	  curl -fsSL --retry 3 "$$url" -o "$$file"; \
	  printf '%s  %s\n' "$$sum" "$$file" | $(SHA256SUM) -c -; \
	  case "$$file" in *.deb) ar p "$$file" data.tar.xz | tar -xJ ;; esac; \
	done < "$(TPUI_PARTS_LIST)"
	touch "$@"
endif

# TPUI_PGO=1 optimizes for a recorded session, in two builds.
TPUI_BUILD = $(if $(TPUI_PGO),CARGO="$(CARGO)" bun "$(ROOT)/scripts/tpui-pgo.ts" "$(TPUI_TARGET)",$(CARGO) build --release --locked $(TPUI_CARGO_TARGET))
tpui: tpui-ghostty $(addsuffix /.ready,$(TPUI_PARTS))
	mkdir -p "$(BUILD_DIR)/tpui"
	$(PYTHON) scripts/tpui-licenses.py "$(ROOT)/native/ghostty/LICENSE" \
	  $(foreach name,libxkbcommon0 libxcb-xkb1,$(TPUI_PARTS:%="%/usr/share/doc/$(name)/copyright")) > "$(BUILD_DIR)/tpui/tpui-licenses.new"
	@# A newer date alone makes cargo compile the app again.
	cd "$(BUILD_DIR)/tpui" && { cmp -s tpui-licenses.new tpui-licenses.txt || cp tpui-licenses.new tpui-licenses.txt; }
	rm "$(BUILD_DIR)/tpui/tpui-licenses.new"
	cd "$(ROOT)/native/tpui" && TPUI_GHOSTTY_PREFIX="$(TPUI_GHOSTTY_PREFIX)" CARGO_TARGET_DIR="$(TPUI_TARGET)" $(TPUI_CARGO_ENV) \
	  TPUI_LICENSES="$(BUILD_DIR)/tpui/tpui-licenses.txt" $(TPUI_BUILD)
	cp "$(TPUI_TARGET)/$(TPUI_RUST_TARGET)/release/tpui$(EXE)" "$(ROOT)/native/tpui/assets/turbopaseo.desktop" "$(BUILD_DIR)/tpui/"
	cp "$(ROOT)/native/tpui/assets/icons/512x512/tpui.png" "$(BUILD_DIR)/tpui/"

tpui-check: tpui-ghostty
	cd "$(ROOT)/native/tpui" && TPUI_GHOSTTY_PREFIX="$(TPUI_GHOSTTY_PREFIX)" CARGO_TARGET_DIR="$(TPUI_TARGET)" $(CARGO) test --locked
	cd "$(ROOT)/native/tpui/mobile" && CARGO_TARGET_DIR="$(TPUI_TARGET)/mobile" $(CARGO) test --locked

# Experimental WebAssembly browser target (not part of default desktop builds or CI).
tpui-web:
	CARGO_TARGET_DIR="$(TPUI_TARGET)/web" bun "$(ROOT)/native/tpui/web/build.ts" --out "$(BUILD_DIR)/tpui-web"

tpui-web-check:
	cd "$(ROOT)/native/tpui" && CARGO_TARGET_DIR="$(TPUI_TARGET)/web" $(CARGO) test --locked web::

site: tpui-web
	REQUIRE_WEB_APP=1 bun "$(ROOT)/site/build.ts"

.PHONY: docs-check
docs-check:
	bun "$(ROOT)/scripts/verify-docs.ts"
	bun test "$(ROOT)/scripts/verify-docs.test.ts" "$(ROOT)/site/build.test.ts"

TP_WIRE_DIR := $(BUILD_DIR)/tp-wire
tpui-wire-check: tpui-ghostty
	rm -rf "$(TP_WIRE_DIR)"
	bun scripts/tp-wire-fixture.ts write "$(TP_WIRE_DIR)"
	cd "$(ROOT)/native/tpui" && TPUI_GHOSTTY_PREFIX="$(TPUI_GHOSTTY_PREFIX)" CARGO_TARGET_DIR="$(TPUI_TARGET)" \
	  TP1_FIXTURE_IN="$(TP_WIRE_DIR)/tp1.bin" TP3_FIXTURE_IN="$(TP_WIRE_DIR)/tp3.bin" \
	  TP1_C2S_OUT="$(TP_WIRE_DIR)/tp1-c2s.bin" TP3_C2S_OUT="$(TP_WIRE_DIR)/tp3-c2s.bin" $(CARGO) test --locked turbopaseo::
	bun scripts/tp-wire-fixture.ts read "$(TP_WIRE_DIR)"

# What the AppImage and the Flatpak contain.
TPUI_TREE := $(BUILD_DIR)/tpui/tree
tpui-tree: tpui
	rm -rf "$(TPUI_TREE)"
	install -Dm755 "$(BUILD_DIR)/tpui/tpui" -t "$(TPUI_TREE)/bin"
	install -Dm644 "$(ROOT)/native/tpui/assets/turbopaseo.desktop" -t "$(TPUI_TREE)/share/applications"
	install -Dm644 "$(BUILD_DIR)/tpui/tpui-licenses.txt" -t "$(TPUI_TREE)/share/licenses/tpui"
	@set -eu; for size in 16 32 48 64 128 256 512; do \
	  install -Dm644 "$(ROOT)/native/tpui/assets/icons/$${size}x$$size/tpui.png" \
	    -t "$(TPUI_TREE)/share/icons/hicolor/$${size}x$$size/apps"; \
	done

# An installed package asks for the next release by these names (src/releases.rs).
TPUI_PACKAGE = $(DIST_DIR)/tpui-$(HOST_NAME)
define sha256_beside
	cd "$(DIST_DIR)" && $(SHA256SUM) "$(notdir $(1))" > "$(notdir $(1)).sha256"
endef

# An AppImage is its runtime followed by a squashfs of the files.
tpui-appimage: tpui-tree
	@test "$(HOST_NAME)" = linux-x64 || { echo "the AppImage is for linux-x64 only"; exit 1; }
	@mkdir -p "$(DIST_DIR)"
	@set -eu; stage=$$(mktemp -d "$(BUILD_DIR)/tpui/AppDir.XXXXXX"); trap 'rm -rf "$$stage" "$$stage.squashfs"' EXIT; \
	  chmod 755 "$$stage"; \
	  cp -a "$(TPUI_TREE)" "$$stage/usr"; \
	  cp "$$stage/usr/share/applications/turbopaseo.desktop" "$$stage/"; \
	  cp "$$stage/usr/share/icons/hicolor/256x256/apps/tpui.png" "$$stage/"; \
	  ln -s tpui.png "$$stage/.DirIcon"; \
	  ln -s usr/bin/tpui "$$stage/AppRun"; \
	  mksquashfs "$$stage" "$$stage.squashfs" -root-owned -noappend -comp zstd -b 1M -quiet -no-progress; \
	  cat "$(TPUI_PARTS)/runtime-x86_64" "$$stage.squashfs" > "$(TPUI_PACKAGE).AppImage"
	chmod 755 "$(TPUI_PACKAGE).AppImage"
	$(call sha256_beside,$(TPUI_PACKAGE).AppImage)

tpui-flatpak: tpui-tree
	@mkdir -p "$(DIST_DIR)"
	flatpak-builder --force-clean --disable-rofiles-fuse --default-branch=stable --state-dir="$(BUILD_DIR)/flatpak/state" \
	  --repo="$(BUILD_DIR)/flatpak/repo" "$(BUILD_DIR)/flatpak/app" "$(ROOT)/native/tpui/linux/io.github.maci0.tpui.yml"
	flatpak build-bundle --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo \
	  "$(BUILD_DIR)/flatpak/repo" "$(TPUI_PACKAGE).flatpak" io.github.maci0.tpui stable
	$(call sha256_beside,$(TPUI_PACKAGE).flatpak)

# One app for both kinds of Mac. `hdiutil` fails now and then while something else reads the new disk.
tpui-dmg: TPUI_PACKAGE = $(DIST_DIR)/tpui-macos
tpui-dmg:
	@mkdir -p "$(DIST_DIR)"
	TPUI_PROFILE=release TPUI_ARCHS="arm64 x86_64" CARGO_TARGET_DIR="$(TPUI_TARGET)" "$(ROOT)/native/tpui/macos/build.sh"
	@set -eu; stage=$$(mktemp -d); trap 'rm -rf "$$stage"' EXIT; \
	  cp -R "$(TPUI_TARGET)/release/TurboPaseo.app" "$$stage/"; \
	  ln -s /Applications "$$stage/Applications"; \
	  for try in 1 2 3; do \
	    hdiutil create -ov -volname TurboPaseo -srcfolder "$$stage" -format ULFO "$(TPUI_PACKAGE).dmg" && break; \
	    test $$try -lt 3; sleep 5; \
	  done
	$(call sha256_beside,$(TPUI_PACKAGE).dmg)

# The program alone, which tp installs on Linux.
tpui-dist: tpui
	@mkdir -p "$(DIST_DIR)"
	cp "$(BUILD_DIR)/tpui/tpui" "$(TPUI_PACKAGE)"
	$(call sha256_beside,$(TPUI_PACKAGE))

tpui-exe: tpui
	@test -n "$(EXE)" || { echo "the .exe is made on Windows only"; exit 1; }
	@mkdir -p "$(DIST_DIR)"
	cp "$(BUILD_DIR)/tpui/tpui.exe" "$(TPUI_PACKAGE).exe"
	cp "$(BUILD_DIR)/tpui/tpui-licenses.txt" "$(TPUI_PACKAGE)-licenses.txt"
	$(call sha256_beside,$(TPUI_PACKAGE).exe)

.PHONY: tpui-cross-windows
# Zig cannot supply the Windows C and C++ headers to the pinned Ghostty build on Linux.
tpui-cross-windows:
	cd "$(ROOT)/native/tpui" && CARGO_TARGET_DIR="$(TPUI_TARGET)" \
	  $(CARGO) xwin build --release --locked --target x86_64-pc-windows-msvc --bin tpui
	mkdir -p "$(DIST_DIR)"
	cp "$(TPUI_TARGET)/x86_64-pc-windows-msvc/release/tpui.exe" "$(DIST_DIR)/tpui-windows-x64.exe"
	bash scripts/ci-verify-cross.sh x86_64-pc-windows-msvc "$(DIST_DIR)/tpui-windows-x64.exe" gui
	$(call sha256_beside,$(DIST_DIR)/tpui-windows-x64.exe)

# A release has one file for each program: tp, paseo-tp and, on Linux, tpui.
dist: porffor-dist
porffor-dist: porffor-cli porffor-supervisor porffor-worker tp $(UI)
	$(MAKE) porffor-package
	cp "$(BUILD_DIR)/tp-$(HOST_NAME)$(EXE)" "$(DIST_DIR)/"
	$(call sha256_beside,tp-$(HOST_NAME)$(EXE))
	$(if $(MUSL_LIBS),tail -n +1 "$(PORFFOR_DIR)/LICENSE" "$(MUSL_LIBS)/licenses"/* | sed 's|^==> .*/|==> |' > "$(DIST_DIR)/licenses-$(HOST_NAME).txt" && $(NODE) "$(ROOT)/scripts/single-licenses.ts" "$(SINGLE_RUST_TARGET)" >> "$(DIST_DIR)/licenses-$(HOST_NAME).txt")

# Another folder has a bundle that is built already.
PORFFOR_WEB_UI_BUILT := $(PASEO)/packages/server/dist/server/web-ui
PORFFOR_WEB_UI_DIR ?= $(PORFFOR_WEB_UI_BUILT)

.PHONY: porffor-web-ui
porffor-web-ui: $(PASEO)/package.json
ifeq ($(PORFFOR_WEB_UI_DIR),$(PORFFOR_WEB_UI_BUILT))
	cd "$(PASEO)" && $(NPM) run postinstall
	cd "$(PASEO)" && $(NPM) run build:daemon-web-ui
endif
	test -f "$(PORFFOR_WEB_UI_DIR)/index.html"

ifeq ($(UNAME_S),Linux)
  SINGLE_RUST_TARGET := $(subst -linux-,-unknown-linux-,$(MUSL_TARGET))
  SINGLE_RUST_ENV := ZIG="$(ZIG)" ZIG_TARGET="$(MUSL_TARGET)" \
    CC_$(subst -,_,$(SINGLE_RUST_TARGET))="$(ROOT)/scripts/zig-cc.sh"
else ifneq ($(EXE),)
  SINGLE_RUST_TARGET := x86_64-pc-windows-msvc
  SINGLE_RUST_ENV := env -u CC -u CXX CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS="-C target-feature=+crt-static"
else
  SINGLE_RUST_TARGET := $(HOST_TARGET)
  SINGLE_RUST_ENV := MACOSX_DEPLOYMENT_TARGET=13.0
endif

# A lower level is for builds that only get tested.
PACKAGE_LEVEL ?= 19

# Each release bundles its programs and files in one compressed archive.
porffor-package: porffor-web-ui
	@mkdir -p "$(DIST_DIR)"
	@set -eu; \
	  stage=$$(mktemp -d "$(DIST_DIR)/.porffor-package.XXXXXX"); \
	  trap 'rm -rf "$$stage"' EXIT; \
	  dest="$$stage/files"; \
	  $(call copy_porffor_assets,$$dest) \
	  (cd "$(ROOT)/native/tpui/skills" && $(SHA256SUM) */SKILL.md */scripts/*.ts) > "$$dest/tpui-skills.sha256"; \
	  cp -R "$(PORFFOR_WEB_UI_DIR)" "$$dest/web-ui"; \
	  cp -R "$(BUILD_DIR)/porffor/plugin-runtime" "$$dest/"; \
	  $(NODE) "$(ROOT)/scripts/stage-bundled-plugins.ts" "$(ROOT)/plugins" "$$dest/plugins"; \
	  $(if $(filter linux-x64,$(HOST_NAME)),PORF_ENTRY="$(PORFFOR_DIR)/runtime/index.js" $(NODE) "$(ROOT)/scripts/precompile-bundled-plugins.ts" "$$dest";) \
	  cp -P $(addprefix "$(BUILD_DIR)/porffor/",paseo-tp$(EXE) paseo$(EXE) paseo-daemon$(EXE) paseo-worker$(EXE) paseo-terminal-worker$(EXE) $(PORFFOR_PTY_LIB) $(PORFFOR_SPEECH_FILES)) "$$dest/"; \
	  if [ -n "$(EXE)" ]; then \
	    clang_bin=$$(dirname "$$(command -v clang)"); \
	    cp "$$clang_bin/libc++.dll" "$$clang_bin/libunwind.dll" "$$clang_bin/libz-1.dll" "$$dest/"; \
	    cp "$$dest/libc++.dll" "$$dest/libunwind.dll" "$$dest/plugin-runtime/"; \
	    licenses="$$clang_bin/../share/licenses"; \
	    libcxx_license="$$licenses/libc++-runtime/LICENSE"; \
	    if [ ! -f "$$libcxx_license" ]; then libcxx_license="$$licenses/libc++/LICENSE"; fi; \
	    mkdir -p "$$dest/licenses"; \
	    cp "$$libcxx_license" "$$dest/licenses/libc++-LICENSE"; \
	    cp "$$licenses/libunwind/LICENSE" "$$dest/licenses/libunwind-LICENSE"; \
	    cp "$$licenses/zlib/LICENSE" "$$dest/licenses/zlib-LICENSE"; \
	    if [ -f "$(BUILD_DIR)/porffor/libsqlite3-0.dll" ]; then cp "$(BUILD_DIR)/porffor/libsqlite3-0.dll" "$$dest/"; fi; \
	  fi; \
	  $(if $(MUSL_LIBS),cp -R "$(MUSL_LIBS)/licenses" "$$dest/"; cp "$(GLIBC_LIBS)/licenses"/* "$$dest/licenses/"; cp "$(PORFFOR_DIR)/LICENSE" "$$dest/licenses/porffor-LICENSE";) \
	  tar -C "$$dest" -cf - . | zstd -q -$(PACKAGE_LEVEL) --long=23 -T$(PORFFOR_JOBS) -o "$$stage/payload"; \
	  $(SHA256SUM) < "$$stage/payload" | cut -c1-16 > "$$stage/payload-id"; \
	  cd "$$stage"; \
	  payload_dir=$$($(if $(EXE),cygpath -am .,pwd)); \
	  PASEO_TP_PAYLOAD="$$payload_dir/payload" PASEO_TP_PAYLOAD_ID="$$payload_dir/payload-id" \
	    CARGO_TARGET_DIR="$(BUILD_DIR_NATIVE)/launcher-target" $(SINGLE_RUST_ENV) $(CARGO) build --release --locked \
	    --manifest-path "$(ROOT_NATIVE)/native/single/Cargo.toml" --target "$(SINGLE_RUST_TARGET)"; \
	  cp "$(BUILD_DIR_NATIVE)/launcher-target/$(SINGLE_RUST_TARGET)/release/paseo-tp$(EXE)" "$(DIST_DIR_NATIVE)/paseo-tp-$(HOST_NAME)$(EXE)"
	$(call sha256_beside,paseo-tp-$(HOST_NAME)$(EXE))

SERVER_DIST := $(PASEO)/packages/server/dist/server
OPENCODE_DIST := $(SERVER_DIST)/server/agent/providers/opencode

clean:
	rm -f "$(BUILD_DIR)/tp-$(HOST_NAME)$(EXE)"
	rm -rf "$(BUILD_DIR)/porffor" "$(DIST_DIR)"

# Removes ignored build state (node_modules, dist/) in $(PASEO) only; tracked
# and untracked source stays.
distclean: clean
	git -C $(PASEO) clean -fdqX
