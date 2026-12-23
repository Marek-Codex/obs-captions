#pragma once
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Callback kinds emitted from the Rust runtime to the thin Qt UI / OBS shell. */
typedef enum CaptionsUiEventKind {
    CAPTIONS_EVENT_STATUS = 0,          /* payload = JSON { ok, healthy, captions_off, state, device, message } */
    CAPTIONS_EVENT_CAPTION = 1,         /* payload = UTF-8 committed caption line */
    CAPTIONS_EVENT_PARTIAL = 2,         /* payload = UTF-8 active partial caption line (empty = clear) */
    CAPTIONS_EVENT_CLEAR_PREVIEW = 3,   /* payload = "" */
    CAPTIONS_EVENT_PREVIEW_ENABLED = 4, /* payload = "1" or "0" */
    CAPTIONS_EVENT_DOWNLOAD = 5,        /* payload = JSON { model_id, active, done, ok, progress, speed_mbps, message } */
    CAPTIONS_EVENT_OVERLAY_TEXT = 6,    /* payload = UTF-8 combined overlay text (committed + optional partial) */
    CAPTIONS_EVENT_LEGACY_TEXT = 7,     /* payload = JSON { source_name, text } */
    CAPTIONS_EVENT_STREAM_SIGNAL = 8,   /* payload = JSON { text, display_seconds } */
    CAPTIONS_EVENT_ACTIVE_CHANGED = 9,  /* payload = "1" or "0" (streaming active) */
    CAPTIONS_EVENT_OVERLAY_COMMITTED = 10, /* payload = UTF-8 committed line for Caption Overlay */
} CaptionsUiEventKind;

typedef void (*CaptionsUiEventCallback)(int kind, const char *payload_utf8, void *user_data);

/* Lifecycle */
void captions_suite_init(void);
void captions_suite_shutdown(void);
void captions_suite_set_event_callback(CaptionsUiEventCallback cb, void *user_data);

/* Free any heap-allocated UTF-8 JSON string returned by captions_suite_* functions. */
void captions_suite_free_string(char *ptr);

/* Settings (JSON UTF-8, versioned schema) */
char *captions_suite_get_settings_json(void);
char *captions_suite_get_defaults_json(void);
char *captions_suite_get_status_json(void);
char *captions_suite_apply_settings_json(const char *settings_json_utf8);
void captions_suite_start_saved_async(void);
int captions_suite_load_persisted_json(const char *saved_json_utf8, int is_legacy_plexus);
void captions_suite_toggle_enabled(void);

/* Frontend lifecycle hooks forwarded from module_entry.cpp */
void captions_suite_on_stream_started(void);
void captions_suite_on_stream_stopped(void);
void captions_suite_on_recording_started(void);
void captions_suite_on_recording_stopped(void);

/* Models catalog & downloader (pure-Rust HTTPS via ureq, no libcurl.dll) */
char *captions_suite_get_models_json(void);
char *captions_suite_get_models_dir(void);
int captions_suite_download_model(const char *model_id_utf8, int force_redownload);
void captions_suite_cancel_download(void);
int captions_suite_delete_model(const char *model_id_utf8);

/* Overlay buffer helper shared by ui-suite/CaptionOverlaySource.cpp */
typedef struct OverlayBuffer OverlayBuffer;
OverlayBuffer *captions_overlay_buf_create(int max_lines, double linger_sec);
void captions_overlay_buf_destroy(OverlayBuffer *buf);
void captions_overlay_buf_configure(OverlayBuffer *buf, int max_lines, double linger_sec);
void captions_overlay_buf_push_committed(OverlayBuffer *buf, const char *text_utf8);
void captions_overlay_buf_set_partial(OverlayBuffer *buf, const char *text_utf8);
void captions_overlay_buf_clear(OverlayBuffer *buf);
/* Returns newly allocated UTF-8 string if display text changed since last poll (including linger expire), else NULL. */
char *captions_overlay_buf_poll_text(OverlayBuffer *buf, int *out_changed);

#ifdef __cplusplus
}
#endif
