#pragma once
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct AsrHandle AsrHandle;

typedef enum AsrBackendKind {
    ASR_BACKEND_CPU = 0,
    ASR_BACKEND_VULKAN = 1,
    ASR_BACKEND_CUDA = 2,
} AsrBackendKind;

typedef struct AsrDeviceInfo {
    int backend;          /* AsrBackendKind */
    int gpu_index;        /* index within ggml GPU devices */
    int integrated;       /* 1 if iGPU, 0 if discrete GPU */
    uint64_t free_vram;
    uint64_t total_vram;
    char name[128];
} AsrDeviceInfo;

typedef struct AsrLoadReport {
    int ok;               /* 1 on success, 0 on failure */
    int active_backend;   /* AsrBackendKind actually used */
    int on_gpu;           /* 1 if VRAM delta verified GPU placement */
    int fell_back_to_cpu; /* 1 if GPU init failed and CPU retry succeeded */
    int64_t vram_delta_bytes;
    char device_name[128];
    char error[256];
} AsrLoadReport;

typedef void (*AsrLogCallback)(int level, const char *message);
typedef void (*AsrSegmentCallback)(
    const char *text_utf8,
    float avg_token_prob,
    float no_speech_prob,
    void *user_data);

/* level: 0=debug, 1=info, 2=warn, 3=error */
void asr_install_log_callback(AsrLogCallback cb);
int asr_vulkan_compiled(void);
int asr_vulkan_runtime_present(void);
int asr_probe_devices(AsrDeviceInfo *out_devices, int max_devices);

AsrHandle *asr_load_model(
    const char *model_path_utf8,
    int is_parakeet,
    int use_gpu,
    int gpu_device,
    int allow_cpu_fallback,
    int n_threads,
    AsrLoadReport *out_report);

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
    void *user_data);

void asr_free_model(AsrHandle *handle);

#ifdef __cplusplus
}
#endif
