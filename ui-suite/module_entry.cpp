#include "CaptionOverlaySource.hpp"
#include "PreviewDock.hpp"
#include "SuiteSettingsDialog.hpp"
#include "captions_suite_ffi.h"

#include <callback/calldata.h>
#include <callback/signal.h>
#include <obs-frontend-api.h>
#include <obs-module.h>

#include <QAction>
#include <QDockWidget>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMainWindow>
#include <QMetaObject>
#include <QPointer>

#include <atomic>

#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <string>
static std::wstring g_font_path;
#endif

OBS_DECLARE_MODULE()
OBS_MODULE_USE_DEFAULT_LOCALE("obs-captions-suite", "en-US")

MODULE_EXPORT const char *obs_module_description(void)
{
    return "OBS Captions Suite: local live closed captions (Parakeet TDT v3 & Whisper, Vulkan + CPU)";
}

namespace {

constexpr const char *kSettingsKey = "obs_captions_suite_settings";
constexpr const char *kLegacyKey = "plexus_captions_settings";

PreviewDock *g_dock = nullptr;
QDockWidget *g_dock_wrapper = nullptr;
QPointer<SuiteSettingsDialog> g_dialog;
obs_hotkey_id g_hotkey_toggle = OBS_INVALID_HOTKEY_ID;
obs_hotkey_id g_hotkey_preview = OBS_INVALID_HOTKEY_ID;
std::atomic<bool> g_shutting_down{false};
bool g_has_saved_settings = false;

QString take_rust_str(char *p)
{
    if (!p) return {};
    QString s = QString::fromUtf8(p);
    captions_suite_free_string(p);
    return s;
}

void open_settings_dialog()
{
    if (g_shutting_down) return;
    if (g_dialog) {
        g_dialog->show();
        g_dialog->raise();
        g_dialog->activateWindow();
        return;
    }
    auto *main_win = static_cast<QMainWindow *>(obs_frontend_get_main_window());
    g_dialog = new SuiteSettingsDialog(main_win);
    QObject::connect(g_dialog, &QObject::destroyed, [] { g_dialog = nullptr; });
    g_dialog->show();
}

void emit_signal(const char *name, const char *text, double display_seconds)
{
    signal_handler_t *sh = obs_get_signal_handler();
    if (!sh) return;
    calldata_t data = {};
    calldata_set_string(&data, "text", text);
    calldata_set_float(&data, "display_seconds", display_seconds);
    signal_handler_signal(sh, name, &data);
    calldata_free(&data);
}

void on_rust_event(int kind, const char *payload_utf8, void *)
{
    if (g_shutting_down.load(std::memory_order_acquire)) return;
    const QString payload = payload_utf8 ? QString::fromUtf8(payload_utf8) : QString();
    switch (kind) {
    case CAPTIONS_EVENT_STATUS: {
        const QJsonObject s = QJsonDocument::fromJson(payload.toUtf8()).object();
        if (g_dock) {
            g_dock->set_runtime_status(s["state"].toString(), s["healthy"].toBool(), s["captions_off"].toBool());
        }
        if (g_dialog) {
            QMetaObject::invokeMethod(g_dialog, [payload] {
                if (g_dialog) g_dialog->apply_status_json(payload);
            }, Qt::QueuedConnection);
        }
        break;
    }
    case CAPTIONS_EVENT_CAPTION:
        if (g_dock) g_dock->append_caption(payload);
        break;
    case CAPTIONS_EVENT_PARTIAL:
        if (g_dock) g_dock->set_partial(payload);
        break;
    case CAPTIONS_EVENT_CLEAR_PREVIEW:
        if (g_dock) g_dock->clear_captions();
        CaptionOverlaySource::clear_all();
        break;
    case CAPTIONS_EVENT_PREVIEW_ENABLED:
        if (g_dock) g_dock->set_preview_enabled(payload == "1");
        break;
    case CAPTIONS_EVENT_DOWNLOAD:
        if (g_dialog) {
            QMetaObject::invokeMethod(g_dialog, [payload] {
                if (g_dialog) g_dialog->apply_download_json(payload);
            }, Qt::QueuedConnection);
        }
        break;
    case CAPTIONS_EVENT_OVERLAY_TEXT:
        CaptionOverlaySource::set_partial(payload_utf8);
        break;
    case CAPTIONS_EVENT_OVERLAY_COMMITTED:
        CaptionOverlaySource::push_committed(payload_utf8);
        break;
    case CAPTIONS_EVENT_LEGACY_TEXT: {
        const QJsonObject obj = QJsonDocument::fromJson(payload.toUtf8()).object();
        const QString name = obj["source_name"].toString();
        const QString text = obj["text"].toString();
        if (!name.isEmpty()) {
            obs_source_t *src = obs_get_source_by_name(name.toUtf8().constData());
            if (src) {
                obs_data_t *d = obs_source_get_settings(src);
                obs_data_set_string(d, "text", text.toUtf8().constData());
                obs_source_update(src, d);
                obs_data_release(d);
                obs_source_release(src);
            }
        }
        break;
    }
    case CAPTIONS_EVENT_STREAM_SIGNAL: {
        const QJsonObject obj = QJsonDocument::fromJson(payload.toUtf8()).object();
        const QByteArray txt = obj["text"].toString().toUtf8();
        const double dur = obj["display_seconds"].toDouble(4.5);
        emit_signal("obs_captions_caption", txt.constData(), dur);
        emit_signal("plexus_captions_caption", txt.constData(), dur);
        break;
    }
    case CAPTIONS_EVENT_ACTIVE_CHANGED:
        if (g_dock) g_dock->set_active_streaming(payload == "1");
        break;
    default:
        break;
    }
}

void save_hotkey(obs_data_t *save_data, const char *key, obs_hotkey_id id)
{
    if (id == OBS_INVALID_HOTKEY_ID) return;
    obs_data_array_t *arr = obs_hotkey_save(id);
    obs_data_set_array(save_data, key, arr);
    obs_data_array_release(arr);
}

void load_hotkey(obs_data_t *save_data, const char *key, obs_hotkey_id id)
{
    if (id == OBS_INVALID_HOTKEY_ID) return;
    obs_data_array_t *arr = obs_data_get_array(save_data, key);
    if (arr) {
        obs_hotkey_load(id, arr);
        obs_data_array_release(arr);
    }
}

void on_frontend_save(obs_data_t *save_data, bool saving, void *)
{
    if (!saving) return;
    const QString json = take_rust_str(captions_suite_get_settings_json());
    if (!json.isEmpty()) {
        obs_data_t *obj = obs_data_create_from_json(json.toUtf8().constData());
        if (obj) {
            obs_data_set_obj(save_data, kSettingsKey, obj);
            obs_data_release(obj);
        }
    }
    save_hotkey(save_data, "obs_captions_toggle_hotkey", g_hotkey_toggle);
    save_hotkey(save_data, "obs_captions_preview_hotkey", g_hotkey_preview);
}

void on_frontend_preload(obs_data_t *save_data, bool saving, void *)
{
    if (saving || !save_data) return;
    g_has_saved_settings = false;
    obs_data_t *obj = obs_data_get_obj(save_data, kSettingsKey);
    int is_legacy = 0;
    if (!obj) {
        obj = obs_data_get_obj(save_data, kLegacyKey);
        is_legacy = 1;
    }
    if (obj) {
        const char *json = obs_data_get_json(obj);
        if (json && captions_suite_load_persisted_json(json, is_legacy)) {
            g_has_saved_settings = true;
        }
        obs_data_release(obj);
    }
    load_hotkey(save_data, "obs_captions_toggle_hotkey", g_hotkey_toggle);
    load_hotkey(save_data, "obs_captions_preview_hotkey", g_hotkey_preview);
}

void on_frontend_event(obs_frontend_event event, void *)
{
    switch (event) {
    case OBS_FRONTEND_EVENT_FINISHED_LOADING: {
        g_dock = new PreviewDock(nullptr);
        g_dock->set_callbacks(open_settings_dialog, [] { captions_suite_toggle_enabled(); });
        obs_frontend_add_dock_by_id("obs-captions-preview", "Captions Preview", g_dock);

        if (auto *mw = static_cast<QMainWindow *>(obs_frontend_get_main_window())) {
            g_dock_wrapper = mw->findChild<QDockWidget *>("obs-captions-preview");
        }
        captions_suite_set_event_callback(on_rust_event, nullptr);

        if (auto *act = static_cast<QAction *>(obs_frontend_add_tools_menu_qaction("Captions Suite"))) {
            QObject::connect(act, &QAction::triggered, open_settings_dialog);
        }

        if (g_has_saved_settings) {
            captions_suite_start_saved_async();
        }
        break;
    }
    case OBS_FRONTEND_EVENT_STREAMING_STARTED:
        captions_suite_on_stream_started();
        break;
    case OBS_FRONTEND_EVENT_STREAMING_STOPPED:
        captions_suite_on_stream_stopped();
        break;
    case OBS_FRONTEND_EVENT_RECORDING_STARTED:
        captions_suite_on_recording_started();
        break;
    case OBS_FRONTEND_EVENT_RECORDING_STOPPED:
        captions_suite_on_recording_stopped();
        break;
    case OBS_FRONTEND_EVENT_EXIT:
        g_shutting_down.store(true, std::memory_order_release);
        captions_suite_shutdown();
        if (g_dialog) {
            g_dialog->close();
            g_dialog = nullptr;
        }
        g_dock_wrapper = nullptr;
        g_dock = nullptr;
        break;
    default:
        break;
    }
}

void register_bundled_font()
{
#ifdef _WIN32
    char *font_path = obs_module_file("fonts/OpenDyslexic-Regular.otf");
    if (!font_path) return;
    const int wlen = MultiByteToWideChar(CP_UTF8, 0, font_path, -1, nullptr, 0);
    if (wlen > 1) {
        g_font_path.resize(static_cast<size_t>(wlen - 1));
        MultiByteToWideChar(CP_UTF8, 0, font_path, -1, g_font_path.data(), wlen);
        if (!AddFontResourceExW(g_font_path.c_str(), FR_PRIVATE, nullptr)) {
            g_font_path.clear();
        }
    }
    bfree(font_path);
#endif
}

void unregister_bundled_font()
{
#ifdef _WIN32
    if (!g_font_path.empty()) {
        RemoveFontResourceExW(g_font_path.c_str(), FR_PRIVATE, nullptr);
        g_font_path.clear();
    }
#endif
}

} // namespace

bool obs_module_load(void)
{
    g_shutting_down = false;
    captions_suite_init();
    CaptionOverlaySource::register_type();
    register_bundled_font();

    if (signal_handler_t *sh = obs_get_signal_handler()) {
        signal_handler_add(sh, "void obs_captions_caption(string text, float display_seconds)");
        signal_handler_add(sh, "void plexus_captions_caption(string text, float display_seconds)");
    }

    obs_frontend_add_preload_callback(on_frontend_preload, nullptr);
    obs_frontend_add_save_callback(on_frontend_save, nullptr);
    obs_frontend_add_event_callback(on_frontend_event, nullptr);

    g_hotkey_toggle = obs_hotkey_register_frontend(
        "obs_captions_suite.toggle",
        "Toggle Captions Suite",
        [](void *, obs_hotkey_id, obs_hotkey_t *, bool pressed) {
            if (pressed) captions_suite_toggle_enabled();
        },
        nullptr);

    g_hotkey_preview = obs_hotkey_register_frontend(
        "obs_captions_suite.toggle_preview",
        "Toggle Captions Preview Dock",
        [](void *, obs_hotkey_id, obs_hotkey_t *, bool pressed) {
            if (pressed && g_dock_wrapper) {
                g_dock_wrapper->setVisible(!g_dock_wrapper->isVisible());
            }
        },
        nullptr);

    blog(LOG_INFO, "[obs-captions-suite] Loaded v1.1.4 (Plexus Forge)");
    return true;
}

void obs_module_unload(void)
{
    g_shutting_down.store(true, std::memory_order_release);
    obs_frontend_remove_preload_callback(on_frontend_preload, nullptr);
    obs_frontend_remove_save_callback(on_frontend_save, nullptr);
    obs_frontend_remove_event_callback(on_frontend_event, nullptr);

    if (g_hotkey_toggle != OBS_INVALID_HOTKEY_ID) {
        obs_hotkey_unregister(g_hotkey_toggle);
        g_hotkey_toggle = OBS_INVALID_HOTKEY_ID;
    }
    if (g_hotkey_preview != OBS_INVALID_HOTKEY_ID) {
        obs_hotkey_unregister(g_hotkey_preview);
        g_hotkey_preview = OBS_INVALID_HOTKEY_ID;
    }
    captions_suite_shutdown();
    if (g_dialog) {
        g_dialog->close();
        g_dialog = nullptr;
    }
    unregister_bundled_font();
    blog(LOG_INFO, "[obs-captions-suite] Unloaded.");
}
