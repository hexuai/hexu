// C surface over a precompiled libtranscribe that is opened at run time, so building needs only its header.
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <string>
#ifdef _WIN32
#include <windows.h>
#define TX_EXPORT extern "C" __declspec(dllexport)
#else
#include <dlfcn.h>
#define TX_EXPORT extern "C" __attribute__((visibility("default")))
#endif
#include "transcribe.h"

#define TX_SYMBOLS(X)                                                                        \
  X(transcribe_status_string) X(transcribe_version) X(transcribe_init_backends)              \
  X(transcribe_device_count) X(transcribe_device_get) X(transcribe_device_info_init)         \
  X(transcribe_device_get_info) X(transcribe_model_load_params_init)                         \
  X(transcribe_model_load_file) X(transcribe_model_free) X(transcribe_session_params_init)   \
  X(transcribe_session_init) X(transcribe_session_free) X(transcribe_run_params_init)        \
  X(transcribe_run) X(transcribe_full_text)

namespace {
#define TX_DECLARE(name) decltype(&::name) p_##name = nullptr;
TX_SYMBOLS(TX_DECLARE)
std::string last_error;

struct Model {
  transcribe_model *model = nullptr;
  transcribe_session *session = nullptr;
};

int fail(const std::string &message) {
  last_error = message;
  return 0;
}

int check(transcribe_status status, const char *what) {
  return status == TRANSCRIBE_OK ? 1 : fail(std::string(what) + ": " + p_transcribe_status_string(status));
}

bool find_gpu(transcribe_device_t *out) {
  for (auto wanted : {TRANSCRIBE_DEVICE_TYPE_GPU, TRANSCRIBE_DEVICE_TYPE_IGPU}) {
    for (int i = 0; i < p_transcribe_device_count(); i++) {
      transcribe_device_info info;
      p_transcribe_device_info_init(&info);
      auto device = p_transcribe_device_get(i);
      if (p_transcribe_device_get_info(device, &info) == TRANSCRIBE_OK && info.device_type == wanted) {
        *out = device;
        return true;
      }
    }
  }
  return false;
}
}  // namespace

TX_EXPORT int tx_last_error(char *out, uint64_t size) {
  return std::snprintf(out, size, "%s", last_error.c_str());
}

/** Loads libtranscribe and its ggml backends from `dir`. `version` must match, as the ABI may change. */
TX_EXPORT int tx_open(const char *dir, const char *version) {
  static bool open = false;
  if (open) return 1;
#ifdef _WIN32
  std::string path = std::string(dir) + "\\transcribe.dll";
  HMODULE library = LoadLibraryExA(path.c_str(), nullptr, LOAD_WITH_ALTERED_SEARCH_PATH);
  if (!library) return fail("cannot load " + path);
#define TX_LOAD(name) \
  if (!(p_##name = reinterpret_cast<decltype(p_##name)>(GetProcAddress(library, #name)))) return fail("missing " #name);
#else
#ifdef __APPLE__
  std::string path = std::string(dir) + "/libtranscribe.dylib";
#else
  std::string path = std::string(dir) + "/libtranscribe.so";
#endif
  void *library = dlopen(path.c_str(), RTLD_NOW | RTLD_GLOBAL);
  if (!library) return fail(dlerror());
#define TX_LOAD(name) \
  if (!(p_##name = reinterpret_cast<decltype(p_##name)>(dlsym(library, #name)))) return fail("missing " #name);
#endif
  TX_SYMBOLS(TX_LOAD)
  if (std::strcmp(p_transcribe_version(), version) != 0) {
    return fail(std::string("libtranscribe is ") + p_transcribe_version() + ", expected " + version);
  }
  if (!check(p_transcribe_init_backends(dir), "backends")) return 0;
  open = true;
  return 1;
}

/** `device`: 0 picks automatically, 1 prefers a GPU, 2 forces the CPU. */
TX_EXPORT void *tx_model_load(const char *path, int32_t device) {
  transcribe_model_load_params params;
  p_transcribe_model_load_params_init(&params);
  if (device == 2) params.backend = TRANSCRIBE_BACKEND_CPU;
  if (device == 1) find_gpu(&params.device);
  auto *result = new Model();
  if (!check(p_transcribe_model_load_file(path, &params, &result->model), "load model")) {
    delete result;
    return nullptr;
  }
  transcribe_session_params session;
  p_transcribe_session_params_init(&session);
  if (!check(p_transcribe_session_init(result->model, &session, &result->session), "session")) {
    p_transcribe_model_free(result->model);
    delete result;
    return nullptr;
  }
  return result;
}

/** Returns the text's length in bytes, or -1. The text is copied if it fits with its terminator. */
TX_EXPORT int tx_transcribe(void *handle, const float *pcm, int32_t samples, const char *language,
                            char *out, uint64_t size) {
  auto *model = static_cast<Model *>(handle);
  transcribe_run_params params;
  p_transcribe_run_params_init(&params);
  if (*language) params.language = language;
  if (!check(p_transcribe_run(model->session, pcm, samples, &params), "transcribe")) return -1;
  const char *text = p_transcribe_full_text(model->session);
  size_t length = std::strlen(text);
  if (length < size) std::memcpy(out, text, length + 1);
  return static_cast<int>(length);
}

TX_EXPORT void tx_model_free(void *handle) {
  auto *model = static_cast<Model *>(handle);
  p_transcribe_session_free(model->session);
  p_transcribe_model_free(model->model);
  delete model;
}
