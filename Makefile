# Native Paseo builds.
.DEFAULT_GOAL := porffor-cli
#
# The paseo submodule tracks maci0/paseo (0.23.0-tp). Dependency patches live in
# patches/porffor-node-modules/. Outputs land in builds/ and dist/.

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
PORF ?= $(NODE) --max-old-space-size=8192 $(if $(EXE),,--stack-size=4096) --experimental-import-text $(PORFFOR_DIR)/runtime/index.js
PORFFOR_JOBS ?= 4
# CLI and helper workers use uncompressed -Oz for small binaries and demand-paged startup.
PORFFOR_OPT ?= -Oz -s -j=$(PORFFOR_JOBS)
# Supervisor uses uncompressed -Os to keep startup runtime init fast without LZ4 overhead.
PORFFOR_SUPERVISOR_OPT ?= -Os -s -j=$(PORFFOR_JOBS)
# Main worker keeps -O2 on hot units and compressed static data (direct-MEM LZ4 + cold-unit -Oz in patch 21).
PORFFOR_WORKER_OPT ?= -O2 -s -j=$(PORFFOR_JOBS) --compress-data
NPM ?= npm
NODE ?= node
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
BUILD_DIR_NATIVE := $(if $(EXE),$(shell cygpath -m "$(BUILD_DIR)"),$(BUILD_DIR))

ifndef HOST_TARGET
  $(error unsupported host $(UNAME_S)/$(UNAME_M); set HOST_TARGET and HOST_NAME)
endif

.PHONY: help host daemon tp tp-check dist FORCE patches paseo-build paseo-deps paseo-check clean distclean

.PHONY: porffor-compiler porffor-latest porffor-smoke
porffor-compiler: $(PORFFOR_DIR)/.ready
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
  porffor-async-return-check porffor-sqlite-check porffor-web-stream-check porffor-stdio-check \
  porffor-fs-watch-check porffor-readline-check porffor-child-process-check porffor-generator-gc-check \
  porffor-node-parity-check

host: porffor-cli

daemon: porffor-supervisor porffor-worker

help:
	@echo "host binary:  $(HOST_NAME)  ($(HOST_TARGET))"
	@echo "output dir:   $(BUILD_DIR)"
	@echo
	@echo "make                  Porffor CLI ($(BUILD_DIR)/porffor/paseo)"
	@echo "make host             link the Porffor CLI"
	@echo "make daemon           link the Porffor supervisor, daemon and terminal worker"
	@echo "make tp               Porffor install manager ($(BUILD_DIR)/tp-$(HOST_NAME))"
	@echo "make tpui             desktop client (Rust 1.98 or newer), TPUI_PGO=1 for a faster one in two builds"
	@echo "make tpui-check       its tests"
	@echo "make tpui-wire-check  its wire format against the paseo submodule"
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
	@echo "make dist             Porffor archive and checksum in $(DIST_DIR)"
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

# tp is compiled directly by Porffor from its TypeScript entry point.
tp: $(BUILD_DIR)/tp-$(HOST_NAME)$(EXE)

$(BUILD_DIR)/tp-$(HOST_NAME)$(EXE): $(ROOT)/tp/index.ts porffor-compiler FORCE
	mkdir -p "$(BUILD_DIR)"
	printf 'export const VERSION = "%s";\n' "$$(git -C "$(ROOT)" describe --tags --always 2>/dev/null || echo unknown)" > "$(ROOT)/tp/version.ts"
	$(PORF) native $(PORFFOR_OPT) "$<" -o "$@"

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

porffor-build: porffor-compiler porffor-patches
	$(MAKE) paseo-build

porffor-cli: porffor-build
	mkdir -p "$(BUILD_DIR)/porffor"
	cd "$(PASEO)" && $(PORF) native $(PORFFOR_OPT) packages/cli/src/index.ts -o "$(BUILD_DIR)/porffor/paseo$(EXE)"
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
else
  PORFFOR_PTY_LIB := libpaseo-pty.so
  PORFFOR_PTY_LINK := -shared
  PORFFOR_PTY_FLAGS := -pthread -fPIC
  PORFFOR_PTY_LIBS := -lutil
endif

$(BUILD_DIR)/porffor/$(PORFFOR_PTY_LIB): $(ROOT)/native/pty/pty.c
	mkdir -p "$(BUILD_DIR)/porffor"
	$(CC) -std=c11 -O2 -Wall -Wextra $(PORFFOR_PTY_FLAGS) $(PORFFOR_PTY_LINK) "$<" $(PORFFOR_PTY_LIBS) -o "$@"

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
porffor-pty-check: porffor-compiler $(BUILD_DIR)/porffor/$(PORFFOR_PTY_LIB)
	$(PORF) native $(PORFFOR_OPT) "$(ROOT)/native/porffor/pty-smoke.mjs" -o "$(BUILD_DIR)/porffor/pty-smoke$(EXE)"
	"$(BUILD_DIR)/porffor/pty-smoke$(EXE)"

ifeq ($(EXE),)
.PHONY: porffor-pty-bench
porffor-pty-bench: porffor-compiler $(BUILD_DIR)/porffor/$(PORFFOR_PTY_LIB)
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

porffor-terminal-worker: porffor-build porffor-xterm $(BUILD_DIR)/porffor/$(PORFFOR_PTY_LIB)
	cd "$(PASEO)" && $(PORF) native $(PORFFOR_OPT) $(PORFFOR_TERMINAL_ALIASES) packages/server/src/terminal/terminal-worker-process.ts -o "$(BUILD_DIR)/porffor/paseo-terminal-worker$(EXE)"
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
  PORFFOR_SPEECH_LINK := -fPIC -dynamiclib -Wl,-rpath,@loader_path -pthread
  PORFFOR_SPEECH_LINK_LIBS := -L"$(SHERPA_PLATFORM_PKG)" -lsherpa-onnx-c-api
  PORFFOR_SPEECH_GLOBS := libsherpa-onnx-c-api.dylib libonnxruntime*.dylib
else ifneq ($(EXE),)
  SHERPA_PLATFORM_PKG := $(PASEO)/node_modules/sherpa-onnx-win-x64
  PORFFOR_SPEECH_LIB := libpaseo-sherpa.dll
  PORFFOR_SPEECH_LINK := -shared -Wl,--export-all-symbols
  PORFFOR_SPEECH_LINK_LIBS := "$(SHERPA_PLATFORM_PKG)/sherpa-onnx-c-api.dll"
  PORFFOR_SPEECH_GLOBS := sherpa-onnx-c-api.dll onnxruntime.dll onnxruntime_providers_shared.dll
else
  SHERPA_PLATFORM_PKG := $(PASEO)/node_modules/sherpa-onnx-$(HOST_NAME)
  PORFFOR_SPEECH_LIB := libpaseo-sherpa.so
  PORFFOR_SPEECH_LINK := -fPIC -shared -Wl,-rpath,'$$ORIGIN' -pthread
  PORFFOR_SPEECH_LINK_LIBS := -L"$(SHERPA_PLATFORM_PKG)" -lsherpa-onnx-c-api
  PORFFOR_SPEECH_GLOBS := libsherpa-onnx-c-api.so libonnxruntime.so
endif
PORFFOR_TRANSCRIBE_LIB := $(subst sherpa,transcribe,$(PORFFOR_SPEECH_LIB))
PORFFOR_TRANSCRIBE_DIR := $(BUILD_DIR)/porffor/transcribe-release
PORFFOR_SPEECH_FILES := paseo-speech-worker$(EXE) $(PORFFOR_SPEECH_LIB) $(PORFFOR_TRANSCRIBE_LIB) transcribe.json

$(SHERPA_HEADER):
	mkdir -p "$(@D)"
	@set -eu; tmp=$$(mktemp "$(@D)/c-api.h.XXXXXX"); trap 'rm -f "$$tmp"' EXIT; \
	  curl -fsSL https://raw.githubusercontent.com/k2-fsa/sherpa-onnx/v2.0.4/sherpa-onnx/c-api/c-api.h -o "$$tmp"; \
	  printf '%s  %s\n' "$(SHERPA_HEADER_SHA256)" "$$tmp" | $(SHA256SUM) -c -; \
	  mv "$$tmp" "$@"

.PHONY: porffor-speech-worker porffor-speech-check
porffor-speech-worker: porffor-build $(SHERPA_HEADER)
	$(CXX) -std=c++17 -O2 $(PORFFOR_SPEECH_LINK) -I"$(SHERPA_INCLUDE)" "$(ROOT)/native/sherpa/sherpa_shim.cc" \
	  $(PORFFOR_SPEECH_LINK_LIBS) -o "$(BUILD_DIR)/porffor/$(PORFFOR_SPEECH_LIB)"
	cp -P $(addprefix "$(SHERPA_PLATFORM_PKG)"/,$(PORFFOR_SPEECH_GLOBS)) "$(BUILD_DIR)/porffor/"
	$(NODE) "$(ROOT)/scripts/transcribe-release.ts" $(HOST_NAME) "$(PORFFOR_TRANSCRIBE_DIR)"
	cp "$(PORFFOR_TRANSCRIBE_DIR)/transcribe.json" "$(BUILD_DIR)/porffor/"
	$(CXX) -std=c++17 -O2 $(PORFFOR_SPEECH_LINK) -I"$(PORFFOR_TRANSCRIBE_DIR)/include" \
	  "$(ROOT)/native/transcribe/shim.cc" $(if $(filter Linux,$(UNAME_S)),-ldl) -o "$(BUILD_DIR)/porffor/$(PORFFOR_TRANSCRIBE_LIB)"
	cd "$(PASEO)" && $(PORF) native $(PORFFOR_OPT) \
	  "--alias:./sherpa-onnx-node-loader.js=$(ROOT_NATIVE)/native/sherpa/porffor.ts" \
	  "--alias:transcribe-cpp=$(ROOT_NATIVE)/native/transcribe/porffor.ts" \
	  packages/server/src/server/speech/providers/local/worker-process.ts -o "$(BUILD_DIR)/porffor/paseo-speech-worker$(EXE)"
	mkdir -p "$(BUILD_DIR)/porffor/assets"
	cp "$(PASEO)/packages/server/src/server/speech/providers/local/sherpa/assets/silero_vad.onnx" "$(BUILD_DIR)/porffor/assets/"

porffor-speech-check: porffor-compiler
	$(PORF) native $(PORFFOR_OPT) "$(ROOT)/scripts/porffor-speech-check.mjs" -o "$(BUILD_DIR)/porffor/speech-check$(EXE)"
	PATH="$(PORFFOR_TEST_RUNTIME_PATH)" "$(BUILD_DIR)/porffor/speech-check$(EXE)" "$(PORFFOR_TEST_SPEECH_WORKER)" $(if $(PORFFOR_SPEECH_MODELS),"$(abspath $(PORFFOR_SPEECH_MODELS))")

porffor-worker: porffor-build porffor-terminal-worker $(PORFFOR_SPEECH_TARGET)
	cd "$(PASEO)" && $(PORF) native $(PORFFOR_WORKER_OPT) $(PORFFOR_TERMINAL_ALIASES) packages/server/src/server/daemon-worker.ts -o "$(BUILD_DIR)/porffor/paseo-worker$(EXE)"
	@set -eu; $(call copy_porffor_assets,$(BUILD_DIR)/porffor)
	$(MAKE) porffor-plugin-runtime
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
	cd "$(PASEO)" && $(PORF) native $(PORFFOR_OPT) packages/server/src/server/plugins/compiler-worker-native.ts -o "$(PLUGIN_RUNTIME)/paseo-plugin-compiler$(EXE)"
	cd "$(PORFFOR_DIR)" && $(PORF) native -O2 -s -j=$(PORFFOR_JOBS) runtime/index.js -o "$(PLUGIN_RUNTIME)/porf$(EXE)"

porffor-worker-c: porffor-build porffor-xterm
	mkdir -p "$(BUILD_DIR)/porffor"
	cd "$(PASEO)" && $(PORF) c $(PORFFOR_WORKER_OPT) $(PORFFOR_TERMINAL_ALIASES) packages/server/src/server/daemon-worker.ts -o "$(BUILD_DIR)/porffor/paseo-worker.c"

# The Node harness drives the candidate with its real daemon.
PORFFOR_TEST_CLI ?= $(BUILD_DIR)/porffor/paseo$(EXE)
PORFFOR_TEST_RUNTIME_PATH ?= $(if $(EXE),$(PATH),/usr/bin:/bin)
PORFFOR_DAEMON_TEST_FLAGS ?= --terminal-restart
PORFFOR_TEST_SPEECH_WORKER ?= $(BUILD_DIR)/porffor/paseo-speech-worker$(EXE)
PYTHON ?= python3

.PHONY: porffor-parity-check porffor-cli-suite porffor-sqlite-check porffor-async-return-check porffor-web-stream-check porffor-stdio-check porffor-signal-check porffor-fs-watch-check porffor-readline-check porffor-child-process-check porffor-generator-gc-check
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

porffor-async-return-check: porffor-compiler
	mkdir -p "$(BUILD_DIR)/porffor"
	$(PORF) native $(PORFFOR_OPT) "$(ROOT)/scripts/porffor-async-return-check.ts" -o "$(BUILD_DIR)/porffor/async-return-check$(EXE)"
	"$(BUILD_DIR)/porffor/async-return-check$(EXE)"

porffor-sqlite-check: porffor-compiler
	mkdir -p "$(BUILD_DIR)/porffor"
	$(PORF) native $(PORFFOR_OPT) "$(ROOT)/scripts/porffor-sqlite-check.mjs" -o "$(BUILD_DIR)/porffor/sqlite-check$(EXE)"
	@set -eu; dir=$$(mktemp -d); trap 'rm -rf "$$dir"' EXIT; \
	  PATH="$(PORFFOR_TEST_RUNTIME_PATH)" "$(BUILD_DIR)/porffor/sqlite-check$(EXE)" "$$dir/database.db"

porffor-parity-check:
	@test -x "$(PORFFOR_TEST_CLI)"
	cd "$(PASEO)" && $(NPM) run build --workspace=@getpaseo/cli
	@set -eu; recording=$$(mktemp); trap 'rm -f "$$recording"' EXIT; \
	  $(PYTHON) scripts/porffor-replay.py record "$$recording" "$(PASEO)/packages/cli/bin/paseo"; \
	  $(PYTHON) scripts/porffor-replay.py replay "$$recording" "$(PORFFOR_TEST_CLI)"
	@python=$$(command -v "$(PYTHON)"); \
	  PATH="$(PORFFOR_TEST_RUNTIME_PATH)" "$$python" scripts/porffor-daemon-check.py "$(PORFFOR_TEST_CLI)" $(PORFFOR_DAEMON_TEST_FLAGS)
	cd "$(PASEO)" && PASEO_TEST_CLI="$(PORFFOR_TEST_CLI)" $(NODE) --import tsx packages/cli/tests/24-daemon-stop-ownership.test.ts
	cd "$(PASEO)" && PASEO_TEST_CLI="$(PORFFOR_TEST_CLI)" $(NODE) --import tsx packages/cli/tests/48-cursor-inspect.test.ts

porffor-cli-suite:
	@test -x "$(PORFFOR_TEST_CLI)"
	cd "$(PASEO)" && PASEO_TEST_CLI="$(abspath $(PORFFOR_TEST_CLI))" $(NPM) run test:local --workspace=@getpaseo/cli

# Stage Porffor artifacts and assets together, as the supervisor and native
# extensions resolve siblings from their executable directory.
.PHONY: porffor-dist porffor-package
.NOTPARALLEL: porffor-dist
# UI= omits the desktop client from the archive.
UI ?= $(if $(filter linux-x64,$(HOST_NAME)),tpui)
CARGO ?= cargo
TPUI_TARGET ?= $(BUILD_DIR)/tpui-target
TPUI_GHOSTTY_REVISION := 83fb95624b0439ee660c2679b43b38c8b63769cd
TPUI_GHOSTTY_SOURCE ?= $(BUILD_DIR)/ghostty-$(TPUI_GHOSTTY_REVISION)
TPUI_GHOSTTY_PREFIX ?= $(BUILD_DIR)/ghostty-vt
ZIG ?= zig

.PHONY: tpui-ghostty tpui tpui-check tpui-wire-check
tpui-ghostty: $(TPUI_GHOSTTY_PREFIX)/lib/libghostty-vt.a

$(TPUI_GHOSTTY_SOURCE)/.ready:
	mkdir -p "$(TPUI_GHOSTTY_SOURCE)"
	git -C "$(TPUI_GHOSTTY_SOURCE)" init -q
	git -C "$(TPUI_GHOSTTY_SOURCE)" fetch --depth 1 https://github.com/ghostty-org/ghostty.git "$(TPUI_GHOSTTY_REVISION)"
	git -C "$(TPUI_GHOSTTY_SOURCE)" checkout --detach FETCH_HEAD
	touch "$@"

ifeq ($(origin TPUI_GHOSTTY_PREFIX),file)
$(TPUI_GHOSTTY_PREFIX)/lib/libghostty-vt.a: $(TPUI_GHOSTTY_SOURCE)/.ready
	cd "$(TPUI_GHOSTTY_SOURCE)" && $(ZIG) build -Demit-lib-vt=true -Doptimize=ReleaseFast --prefix "$(TPUI_GHOSTTY_PREFIX)"
endif

# TPUI_PGO=1 optimizes for a recorded session, in two builds.
tpui: tpui-ghostty
ifdef TPUI_PGO
	TPUI_GHOSTTY_PREFIX="$(TPUI_GHOSTTY_PREFIX)" CARGO="$(CARGO)" bun scripts/tpui-pgo.ts "$(TPUI_TARGET)"
else
	cd "$(ROOT)/native/tpui" && TPUI_GHOSTTY_PREFIX="$(TPUI_GHOSTTY_PREFIX)" CARGO_TARGET_DIR="$(TPUI_TARGET)" $(CARGO) build --release --locked
endif
	mkdir -p "$(BUILD_DIR)/tpui"
	cp "$(TPUI_TARGET)/release/tpui" "$(ROOT)/native/tpui/assets/tpui.desktop" "$(BUILD_DIR)/tpui/"
	cp "$(ROOT)/native/tpui/assets/icons/512x512/tpui.png" "$(BUILD_DIR)/tpui/"
	$(PYTHON) scripts/tpui-licenses.py > "$(BUILD_DIR)/tpui/tpui-licenses.txt"

tpui-check: tpui-ghostty
	cd "$(ROOT)/native/tpui" && TPUI_GHOSTTY_PREFIX="$(TPUI_GHOSTTY_PREFIX)" CARGO_TARGET_DIR="$(TPUI_TARGET)" $(CARGO) test --locked

TP_WIRE_DIR := $(BUILD_DIR)/tp-wire
tpui-wire-check: tpui-ghostty
	rm -rf "$(TP_WIRE_DIR)"
	bun scripts/tp-wire-fixture.ts write "$(TP_WIRE_DIR)"
	cd "$(ROOT)/native/tpui" && TPUI_GHOSTTY_PREFIX="$(TPUI_GHOSTTY_PREFIX)" CARGO_TARGET_DIR="$(TPUI_TARGET)" \
	  TP1_FIXTURE_IN="$(TP_WIRE_DIR)/tp1.bin" TP3_FIXTURE_IN="$(TP_WIRE_DIR)/tp3.bin" \
	  TP1_C2S_OUT="$(TP_WIRE_DIR)/tp1-c2s.bin" TP3_C2S_OUT="$(TP_WIRE_DIR)/tp3-c2s.bin" $(CARGO) test --locked turbopaseo::
	bun scripts/tp-wire-fixture.ts read "$(TP_WIRE_DIR)"

dist: porffor-dist
porffor-dist: porffor-cli porffor-supervisor porffor-worker tp $(UI)
	$(MAKE) porffor-package
	cp "$(BUILD_DIR)/tp-$(HOST_NAME)$(EXE)" "$(DIST_DIR)/"
	cd "$(DIST_DIR)" && $(SHA256SUM) "tp-$(HOST_NAME)$(EXE)" > "tp-$(HOST_NAME)$(EXE).sha256"

PASEO_VERSION = $(shell $(NODE) -p 'require(process.argv[1]).version' "$(PASEO)/packages/server/package.json")
PORFFOR_PACKAGE_NAME = paseo-$(PASEO_VERSION)-porffor-$(HOST_NAME)
PORFFOR_WEB_UI_DIR ?= $(PASEO)/packages/server/dist/server/web-ui

.PHONY: porffor-web-ui
porffor-web-ui: $(PASEO)/package.json
	cd "$(PASEO)" && $(NPM) run postinstall
	cd "$(PASEO)" && $(NPM) run build:daemon-web-ui
	test -f "$(PORFFOR_WEB_UI_DIR)/index.html"

porffor-package: porffor-web-ui
	@mkdir -p "$(DIST_DIR)"
	@set -eu; \
	  stage=$$(mktemp -d "$(DIST_DIR)/.porffor-package.XXXXXX"); \
	  trap 'rm -rf "$$stage"' EXIT; \
	  dest="$$stage/$(PORFFOR_PACKAGE_NAME)"; \
	  $(call copy_porffor_assets,$$dest) \
	  cp -R "$(PORFFOR_WEB_UI_DIR)" "$$dest/web-ui"; \
	  cp -R "$(BUILD_DIR)/porffor/plugin-runtime" "$$dest/"; \
	  cp -P $(addprefix "$(BUILD_DIR)/porffor/",paseo$(EXE) paseo-daemon$(EXE) paseo-worker$(EXE) paseo-terminal-worker$(EXE) $(PORFFOR_PTY_LIB) $(PORFFOR_SPEECH_FILES)) $(if $(PORFFOR_SPEECH_GLOBS),$(addprefix "$(BUILD_DIR)/porffor"/,$(PORFFOR_SPEECH_GLOBS))) "$$dest/"; \
	  if [ -n "$(EXE)" ] && [ -f "$(BUILD_DIR)/porffor/libsqlite3-0.dll" ]; then cp "$(BUILD_DIR)/porffor/libsqlite3-0.dll" "$$dest/"; fi; \
	  if [ -n "$(UI)" ]; then cp "$(BUILD_DIR)/tpui/"tpui* "$$dest/"; fi; \
	  cd "$$stage"; \
	  tar -czf "$(PORFFOR_PACKAGE_NAME).tar.gz" "$(PORFFOR_PACKAGE_NAME)"; \
	  $(SHA256SUM) "$(PORFFOR_PACKAGE_NAME).tar.gz" > "$(PORFFOR_PACKAGE_NAME).tar.gz.sha256"; \
	  mv "$(PORFFOR_PACKAGE_NAME).tar.gz" "$(PORFFOR_PACKAGE_NAME).tar.gz.sha256" "$(DIST_DIR)/"

SERVER_DIST := $(PASEO)/packages/server/dist/server
OPENCODE_DIST := $(SERVER_DIST)/server/agent/providers/opencode

clean:
	rm -f "$(BUILD_DIR)/tp-$(HOST_NAME)$(EXE)"
	rm -rf "$(BUILD_DIR)/porffor" "$(DIST_DIR)"

# Removes ignored build state (node_modules, dist/) in $(PASEO) only; tracked
# and untracked source stays.
distclean: clean
	git -C $(PASEO) clean -fdqX
