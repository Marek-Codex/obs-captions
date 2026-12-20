#include "asr_bridge.h"

#include <ggml-backend.h>
#include <parakeet.h>
#include <whisper.h>

#include <algorithm>
#include <cctype>
#include <cstdio>
#include <cstring>
#include <filesystem>
#include <mutex>
#include <string>

#ifdef _WIN32
#ifndef NOMINMAX
#define NOMINMAX
#endif
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#endif

struct AsrHandle {
    whisper_context *whisper = nullptr;
    parakeet_context *parakeet = nullptr;
    int is_parakeet = 0;
    int n_threads = 4;
};

namespace {

std::mutex g_log_mutex;
std::string g_log_partial;
AsrLogCallback g_log_cb = nullptr;

void copy_cstr(char *dst, size_t dst_len, const char *src) {
    if (!dst || dst_len == 0) return;
    if (!src) {
        dst[0] = '\0';
        return;
    }
    std::snprintf(dst, dst_len, "%s", src);
}

void emit_log(int level, const char *msg) {
    AsrLogCallback cb = nullptr;
    {
        std::lock_guard<std::mutex> lock(g_log_mutex);
        cb = g_log_cb;
    }
    if (cb && msg && msg[0] != '\0') {
        cb(level, msg);
    }
}

void ggml_log_trampoline(enum ggml_log_level level, const char *text, void *) {
    if (!text) return;
    std::lock_guard<std::mutex> lock(g_log_mutex);
    g_log_partial += text;
    size_t nl;
    while ((nl = g_log_partial.find('\n')) != std::string::npos) {
        std::string line = g_log_partial.substr(0, nl);
        g_log_partial.erase(0, nl + 1);
        if (line.empty()) continue;
        if (!g_log_cb) continue;
        int lvl = 1;
        if (level == GGML_LOG_LEVEL_ERROR) lvl = 3;
        else if (level == GGML_LOG_LEVEL_WARN) lvl = 2;
        else if (level == GGML_LOG_LEVEL_DEBUG) lvl = 0;
        g_log_cb(lvl, line.c_str());
    }
}

int backend_kind_from_name(const char *reg_name) {
    if (!reg_name) return ASR_BACKEND_CPU;
    std::string s(reg_name);
    std::transform(s.begin(), s.end(), s.begin(),
                   [](unsigned char c) { return static_cast<char>(std::tolower(c)); });
    if (s.find("cuda") != std::string::npos) return ASR_BACKEND_CUDA;
    if (s.find("vulkan") != std::string::npos) return ASR_BACKEND_VULKAN;
    return ASR_BACKEND_CPU;
}

int vulkan_runtime_available_impl() {
#ifdef _WIN32
    HMODULE mod = LoadLibraryW(L"vulkan-1.dll");
    if (!mod) return 0;
    FreeLibrary(mod);
    return 1;
#else
    return 1;
#endif
}

int64_t read_device_used_vram(int gpu_index) {
    int cur = 0;
    const size_t count = ggml_backend_dev_count();
    for (size_t i = 0; i < count; ++i) {
        ggml_backend_dev_t dev = ggml_backend_dev_get(i);
        if (!dev) continue;
        const auto dtype = ggml_backend_dev_type(dev);
        if (dtype != GGML_BACKEND_DEVICE_TYPE_GPU && dtype != GGML_BACKEND_DEVICE_TYPE_IGPU) {
            continue;
        }
        if (cur == gpu_index) {
            size_t free_b = 0;
            size_t total_b = 0;
            ggml_backend_dev_memory(dev, &free_b, &total_b);
            if (total_b == 0) return -1;
            return static_cast<int64_t>(total_b) - static_cast<int64_t>(free_b);
        }
        ++cur;
    }
    return -1;
}

int probe_devices_inner(AsrDeviceInfo *out_devices, int max_devices) {
    if (!out_devices || max_devices <= 0) return 0;
    int written = 0;
    int gpu_index = 0;
    const size_t count = ggml_backend_dev_count();
    for (size_t i = 0; i < count && written < max_devices; ++i) {
        ggml_backend_dev_t dev = ggml_backend_dev_get(i);
        if (!dev) continue;
        const auto dtype = ggml_backend_dev_type(dev);
        if (dtype != GGML_BACKEND_DEVICE_TYPE_GPU && dtype != GGML_BACKEND_DEVICE_TYPE_IGPU) {
            continue;
        }
        ggml_backend_reg_t reg = ggml_backend_dev_backend_reg(dev);
        const char *reg_name = reg ? ggml_backend_reg_name(reg) : "";
        const char *dev_name = ggml_backend_dev_name(dev);
        size_t free_b = 0;
        size_t total_b = 0;
        ggml_backend_dev_memory(dev, &free_b, &total_b);

        AsrDeviceInfo info{};
        info.backend = backend_kind_from_name(reg_name);
        info.gpu_index = gpu_index++;
        info.integrated = (dtype == GGML_BACKEND_DEVICE_TYPE_IGPU) ? 1 : 0;
        info.free_vram = static_cast<uint64_t>(free_b);
        info.total_vram = static_cast<uint64_t>(total_b);
        copy_cstr(info.name, sizeof(info.name), dev_name ? dev_name : "GPU");
        out_devices[written++] = info;
    }
    return written;
}

void *init_model_raw(const char *path, int is_parakeet, int use_gpu, int gpu_device) {
    if (is_parakeet) {
        parakeet_context_params p = parakeet_context_default_params();
        p.use_gpu = (use_gpu != 0);
        p.gpu_device = gpu_device;
        return parakeet_init_from_file_with_params(path, p);
    } else {
        whisper_context_params p = whisper_context_default_params();
        p.use_gpu = (use_gpu != 0);
        p.gpu_device = gpu_device;
        return whisper_init_from_file_with_params(path, p);
    }
}

#ifdef _WIN32
int probe_devices_seh(AsrDeviceInfo *out_devices, int max_devices, int *out_fault) {
    *out_fault = 0;
    __try {
        return probe_devices_inner(out_devices, max_devices);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        *out_fault = 1;
        return 0;
    }
}

void *init_model_seh(const char *path, int is_parakeet, int use_gpu, int gpu_device, int *out_fault) {
    *out_fault = 0;
    __try {
        return init_model_raw(path, is_parakeet, use_gpu, gpu_device);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        *out_fault = 1;
        return nullptr;
    }
}
#endif

} // namespace

extern "C" {

void asr_install_log_callback(AsrLogCallback cb) {
    {
        std::lock_guard<std::mutex> lock(g_log_mutex);
        g_log_cb = cb;
    }
    static std::once_flag once;
    std::call_once(once, [] {
        whisper_log_set(ggml_log_trampoline, nullptr);
        parakeet_log_set(ggml_log_trampoline, nullptr);
    });
}

int asr_vulkan_compiled(void) {
#if defined(OBS_CAPTIONS_HAS_VULKAN)
    return 1;
#else
    return 0;
#endif
}

int asr_vulkan_runtime_present(void) {
    return vulkan_runtime_available_impl();
}

int asr_probe_devices(AsrDeviceInfo *out_devices, int max_devices) {
    if (!out_devices || max_devices <= 0) return 0;
    if (!asr_vulkan_compiled() || !asr_vulkan_runtime_present()) {
        return 0;
    }
#ifdef _WIN32
    int fault = 0;
    int count = probe_devices_seh(out_devices, max_devices, &fault);
    if (fault) {
        emit_log(2, "Vulkan device probe trapped an exception; falling back to CPU.");
        return 0;
    }
    return count;
#else
    return probe_devices_inner(out_devices, max_devices);
#endif
}

AsrHandle *asr_load_model(
    const char *model_path_utf8,
    int is_parakeet,
    int use_gpu,
    int gpu_device,
    int allow_cpu_fallback,
    int n_threads,
    AsrLoadReport *out_report) {
    if (out_report) {
        std::memset(out_report, 0, sizeof(*out_report));
        out_report->active_backend = ASR_BACKEND_CPU;
        copy_cstr(out_report->device_name, sizeof(out_report->device_name), "CPU");
    }
    if (!model_path_utf8 || model_path_utf8[0] == '\0') {
        if (out_report) copy_cstr(out_report->error, sizeof(out_report->error), "Empty model path.");
        return nullptr;
    }

    int effective_gpu = (use_gpu != 0 && asr_vulkan_compiled() && asr_vulkan_runtime_present()) ? 1 : 0;
    AsrDeviceInfo dev_info{};
    int64_t vram_before = -1;
    if (effective_gpu) {
        AsrDeviceInfo devs[8]{};
        const int ndevs = asr_probe_devices(devs, 8);
        if (ndevs <= 0) {
            effective_gpu = 0;
        } else {
            bool found = false;
            for (int i = 0; i < ndevs; ++i) {
                if (devs[i].gpu_index == gpu_device) {
                    dev_info = devs[i];
                    found = true;
                    break;
                }
            }
            if (!found) {
                dev_info = devs[0];
                gpu_device = dev_info.gpu_index;
            }
            vram_before = read_device_used_vram(gpu_device);
        }
    }

    int fault = 0;
#ifdef _WIN32
    void *ctx = init_model_seh(model_path_utf8, is_parakeet, effective_gpu, gpu_device, &fault);
#else
    void *ctx = init_model_raw(model_path_utf8, is_parakeet, effective_gpu, gpu_device);
#endif
    int fell_back = 0;
    if ((!ctx || fault) && effective_gpu && allow_cpu_fallback) {
        emit_log(2, fault
            ? "GPU model init trapped an exception; retrying on CPU."
            : "GPU model init failed; retrying on CPU.");
        effective_gpu = 0;
        fell_back = 1;
        fault = 0;
#ifdef _WIN32
        ctx = init_model_seh(model_path_utf8, is_parakeet, 0, 0, &fault);
#else
        ctx = init_model_raw(model_path_utf8, is_parakeet, 0, 0);
#endif
    }

    if (!ctx || fault) {
        if (out_report) {
            copy_cstr(out_report->error, sizeof(out_report->error),
                      fault ? "ASR runtime crashed during model load." : "Failed to initialize model.");
        }
        return nullptr;
    }

    int verified_on_gpu = 0;
    int64_t vram_delta = 0;
    if (effective_gpu) {
        std::error_code ec;
        const auto file_bytes = static_cast<int64_t>(
            std::filesystem::file_size(std::filesystem::u8path(model_path_utf8), ec));
        const int64_t vram_after = read_device_used_vram(gpu_device);
        if (vram_before >= 0 && vram_after >= 0 && !ec) {
            vram_delta = vram_after - vram_before;
            const int64_t floor_bytes = std::max<int64_t>(int64_t{32} << 20, file_bytes / 4);
            verified_on_gpu = (vram_delta >= floor_bytes) ? 1 : 0;
        } else {
            verified_on_gpu = 1;
        }
    }

    auto *handle = new AsrHandle();
    handle->is_parakeet = is_parakeet ? 1 : 0;
    handle->n_threads = std::max(1, n_threads);
    if (handle->is_parakeet) handle->parakeet = static_cast<parakeet_context *>(ctx);
    else handle->whisper = static_cast<whisper_context *>(ctx);

    if (out_report) {
        out_report->ok = 1;
        out_report->on_gpu = verified_on_gpu;
        out_report->fell_back_to_cpu = fell_back;
        out_report->vram_delta_bytes = vram_delta;
        if (verified_on_gpu) {
            out_report->active_backend = dev_info.backend;
            copy_cstr(out_report->device_name, sizeof(out_report->device_name), dev_info.name);
        } else {
            out_report->active_backend = ASR_BACKEND_CPU;
            copy_cstr(out_report->device_name, sizeof(out_report->device_name),
                      effective_gpu ? "CPU (GPU fallback)" : "CPU");
        }
    }
    return handle;
}

int asr_transcribe(
    AsrHandle *handle,
    const float *samples,
    int n_samples,
    const char *language_utf8,
    const char *initial_prompt_utf8,
    int suppress_nst,
    int translate_to_en,
    float no_speech_thold,
    int n_threads,
    AsrSegmentCallback on_segment,
    void *user_data) {
    if (!handle || !samples || n_samples <= 0 || !on_segment) return -1;
    const int threads = std::max(1, n_threads > 0 ? n_threads : handle->n_threads);

    if (handle->is_parakeet && handle->parakeet) {
        auto params = parakeet_full_default_params(PARAKEET_SAMPLING_GREEDY);
        params.no_context = true;
        params.n_threads = threads;
        if (parakeet_full(handle->parakeet, params, samples, n_samples) != 0) {
            return -2;
        }
        const int n_segs = parakeet_full_n_segments(handle->parakeet);
        for (int i = 0; i < n_segs; ++i) {
            const char *txt = parakeet_full_get_segment_text(handle->parakeet, i);
            if (!txt || txt[0] == '\0') continue;
            const int n_tok = parakeet_full_n_tokens(handle->parakeet, i);
            float avg_p = 1.0f;
            if (n_tok > 0) {
                float sum = 0.0f;
                for (int j = 0; j < n_tok; ++j) {
                    sum += parakeet_full_get_token_p(handle->parakeet, i, j);
                }
                avg_p = sum / static_cast<float>(n_tok);
            }
            on_segment(txt, avg_p, 0.0f, user_data);
        }
        return n_segs;
    }

    if (handle->whisper) {
        whisper_full_params params = whisper_full_default_params(WHISPER_SAMPLING_GREEDY);
        const char *lang = (language_utf8 && language_utf8[0] != '\0') ? language_utf8 : "auto";
        params.language = lang;
        params.initial_prompt = (initial_prompt_utf8 && initial_prompt_utf8[0] != '\0')
            ? initial_prompt_utf8
            : nullptr;
        params.n_threads = threads;
        params.no_context = true;
        params.single_segment = false;
        params.print_progress = false;
        params.print_realtime = false;
        params.print_timestamps = false;
        params.suppress_blank = true;
        params.suppress_nst = (suppress_nst != 0);
        params.no_speech_thold = no_speech_thold;
        params.temperature_inc = 0.0f;
        params.translate = (translate_to_en != 0) && (std::strcmp(lang, "en") != 0);

        if (whisper_full(handle->whisper, params, samples, n_samples) != 0) {
            return -2;
        }
        const int n_segs = whisper_full_n_segments(handle->whisper);
        for (int i = 0; i < n_segs; ++i) {
            const char *txt = whisper_full_get_segment_text(handle->whisper, i);
            if (!txt || txt[0] == '\0') continue;
            const int n_tok = whisper_full_n_tokens(handle->whisper, i);
            float avg_p = 0.0f;
            if (n_tok > 0) {
                float sum = 0.0f;
                for (int j = 0; j < n_tok; ++j) {
                    sum += whisper_full_get_token_p(handle->whisper, i, j);
                }
                avg_p = sum / static_cast<float>(n_tok);
            }
            const float nsp = whisper_full_get_segment_no_speech_prob(handle->whisper, i);
            on_segment(txt, avg_p, nsp, user_data);
        }
        return n_segs;
    }

    return -3;
}

void asr_free_model(AsrHandle *handle) {
    if (!handle) return;
    if (handle->parakeet) {
        parakeet_free(handle->parakeet);
        handle->parakeet = nullptr;
    }
    if (handle->whisper) {
        whisper_free(handle->whisper);
        handle->whisper = nullptr;
    }
    delete handle;
}

} // extern "C"
