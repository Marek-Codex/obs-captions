#include "CaptionOverlaySource.hpp"
#include "captions_suite_ffi.h"

#include <obs-module.h>

#include <algorithm>
#include <mutex>
#include <string>
#include <vector>

namespace {

constexpr const char *kOpenDyslexicFace = "OpenDyslexic";

struct OverlayInstance {
    obs_source_t *self = nullptr;
    obs_source_t *child = nullptr;
    OverlayBuffer *buf = nullptr;
    std::mutex child_mutex;

    int max_lines = 2;
    double linger_time = 5.0;
    int font_size = 40;
    int outline_size = 3;
    int wrap_width = 900;
};

std::mutex g_instances_mutex;
std::vector<OverlayInstance *> g_instances;

void apply_style(OverlayInstance *inst, obs_data_t *settings)
{
    if (!inst) return;
    inst->max_lines = std::clamp(static_cast<int>(obs_data_get_int(settings, "max_lines")), 1, 5);
    inst->linger_time = std::max(0.0, obs_data_get_double(settings, "linger_time"));
    inst->font_size = static_cast<int>(obs_data_get_int(settings, "font_size"));
    inst->outline_size = static_cast<int>(obs_data_get_int(settings, "outline_size"));
    inst->wrap_width = std::max(0, static_cast<int>(obs_data_get_int(settings, "wrap_width")));

    if (inst->buf) {
        captions_overlay_buf_configure(inst->buf, inst->max_lines, inst->linger_time);
    }

    const bool dyslexic = obs_data_get_bool(settings, "dyslexic_font");
    const char *face = dyslexic ? kOpenDyslexicFace : obs_data_get_string(settings, "font_face");
    const bool bold = obs_data_get_bool(settings, "bold");
    const bool italic = obs_data_get_bool(settings, "italic");
    const long long color = obs_data_get_int(settings, "color");
    const bool outline = obs_data_get_bool(settings, "outline");
    const long long outline_color = obs_data_get_int(settings, "outline_color");
    const long long bg_color = obs_data_get_int(settings, "background_color");
    const char *align = obs_data_get_string(settings, "align");

    const bool wrap_on = inst->wrap_width > 0;
    const int line_height = std::max(24, inst->font_size + inst->outline_size * 4);
    const int wrap_h = std::max(64, inst->max_lines * line_height + inst->outline_size * 8);

    std::lock_guard<std::mutex> lock(inst->child_mutex);
    if (!inst->child) return;
    obs_data_t *cd = obs_source_get_settings(inst->child);
    obs_data_t *font = obs_data_create();
    obs_data_set_string(font, "face", face ? face : "Segoe UI");
    obs_data_set_int(font, "size", inst->font_size);
    obs_data_set_int(font, "flags", (bold ? OBS_FONT_BOLD : 0) | (italic ? OBS_FONT_ITALIC : 0));
    obs_data_set_obj(cd, "font", font);
    obs_data_release(font);

    obs_data_set_int(cd, "color", color);
    obs_data_set_bool(cd, "outline", outline);
    obs_data_set_int(cd, "outline_color", outline_color);
    obs_data_set_int(cd, "outline_size", inst->outline_size);
    obs_data_set_bool(cd, "use_custom_color_1", true);
    obs_data_set_int(cd, "custom_color_1", bg_color);
    obs_data_set_bool(cd, "extents", wrap_on);
    obs_data_set_bool(cd, "extents_wrap", wrap_on);
    obs_data_set_int(cd, "extents_cx", wrap_on ? inst->wrap_width : 0);
    obs_data_set_int(cd, "extents_cy", wrap_on ? wrap_h : 0);
    obs_data_set_string(cd, "align", align ? align : "center");
    obs_source_update(inst->child, cd);
    obs_data_release(cd);
}

#ifdef CAPTIONS_MINI_BUILD
constexpr const char *kOverlaySourceId = "obs_captions_mini_overlay";
constexpr const char *kOverlaySourceName = "Caption Overlay (Mini)";
constexpr const char *kOverlayChildName = "obs_captions_mini_overlay_text";
#else
constexpr const char *kOverlaySourceId = "obs_captions_overlay";
constexpr const char *kOverlaySourceName = "Caption Overlay";
constexpr const char *kOverlayChildName = "obs_captions_overlay_text";
#endif

const char *overlay_get_name(void *) { return kOverlaySourceName; }

void *overlay_create(obs_data_t *settings, obs_source_t *source)
{
    auto *inst = new OverlayInstance();
    inst->self = source;
    inst->buf = captions_overlay_buf_create(2, 5.0);

    obs_data_t *child_settings = obs_data_create();
    inst->child = obs_source_create_private("text_gdiplus", kOverlayChildName, child_settings);
    obs_data_release(child_settings);

    apply_style(inst, settings);
    {
        std::lock_guard<std::mutex> lock(g_instances_mutex);
        g_instances.push_back(inst);
    }
    return inst;
}

void overlay_destroy(void *data)
{
    auto *inst = static_cast<OverlayInstance *>(data);
    {
        std::lock_guard<std::mutex> lock(g_instances_mutex);
        g_instances.erase(std::remove(g_instances.begin(), g_instances.end(), inst), g_instances.end());
    }
    {
        std::lock_guard<std::mutex> lock(inst->child_mutex);
        if (inst->child) {
            obs_source_release(inst->child);
            inst->child = nullptr;
        }
    }
    if (inst->buf) {
        captions_overlay_buf_destroy(inst->buf);
        inst->buf = nullptr;
    }
    delete inst;
}

void overlay_update(void *data, obs_data_t *settings)
{
    apply_style(static_cast<OverlayInstance *>(data), settings);
}

void overlay_render(void *data, gs_effect_t *)
{
    auto *inst = static_cast<OverlayInstance *>(data);
    if (!inst) return;
    if (inst->buf) {
        int changed = 0;
        char *text = captions_overlay_buf_poll_text(inst->buf, &changed);
        if (changed && text) {
            std::lock_guard<std::mutex> lock(inst->child_mutex);
            if (inst->child) {
                obs_data_t *cd = obs_source_get_settings(inst->child);
                obs_data_set_string(cd, "text", text);
                obs_source_update(inst->child, cd);
                obs_data_release(cd);
            }
        }
        if (text) captions_suite_free_string(text);
    }
    std::lock_guard<std::mutex> lock(inst->child_mutex);
    if (inst->child) {
        obs_source_video_render(inst->child);
    }
}

uint32_t overlay_width(void *data)
{
    auto *inst = static_cast<OverlayInstance *>(data);
    std::lock_guard<std::mutex> lock(inst->child_mutex);
    return inst->child ? obs_source_get_width(inst->child) : 0;
}

uint32_t overlay_height(void *data)
{
    auto *inst = static_cast<OverlayInstance *>(data);
    std::lock_guard<std::mutex> lock(inst->child_mutex);
    return inst->child ? obs_source_get_height(inst->child) : 0;
}

void overlay_defaults(obs_data_t *s)
{
    obs_data_set_default_string(s, "font_face", "Segoe UI");
    obs_data_set_default_int(s, "font_size", 40);
    obs_data_set_default_bool(s, "bold", true);
    obs_data_set_default_bool(s, "italic", false);
    obs_data_set_default_bool(s, "dyslexic_font", false);
    obs_data_set_default_int(s, "color", 0xFFFFFFFF);
    obs_data_set_default_bool(s, "outline", true);
    obs_data_set_default_int(s, "outline_color", 0xFF000000);
    obs_data_set_default_int(s, "outline_size", 3);
    obs_data_set_default_int(s, "background_color", 0xCC000000);
    obs_data_set_default_string(s, "align", "center");
    obs_data_set_default_int(s, "wrap_width", 900);
    obs_data_set_default_int(s, "max_lines", 2);
    obs_data_set_default_double(s, "linger_time", 5.0);
}

bool dyslexic_modified(obs_properties_t *props, obs_property_t *, obs_data_t *settings)
{
    const bool on = obs_data_get_bool(settings, "dyslexic_font");
    obs_property_t *font = obs_properties_get(props, "font_face");
    if (font) {
        obs_property_set_enabled(font, !on);
        if (on) obs_data_set_string(settings, "font_face", kOpenDyslexicFace);
    }
    return true;
}

obs_properties_t *overlay_properties(void *)
{
    obs_properties_t *p = obs_properties_create();
    obs_property_t *font = obs_properties_add_list(
        p, "font_face", "Font face", OBS_COMBO_TYPE_EDITABLE, OBS_COMBO_FORMAT_STRING);
    for (const char *f : {"Segoe UI", "Arial", "Calibri", "Verdana", "Tahoma", "Trebuchet MS", "Georgia", "OpenDyslexic"}) {
        obs_property_list_add_string(font, f, f);
    }
    obs_properties_add_int_slider(p, "font_size", "Font size", 10, 120, 1);
    obs_properties_add_bool(p, "bold", "Bold");
    obs_properties_add_bool(p, "italic", "Italic");
    obs_property_t *dys = obs_properties_add_bool(p, "dyslexic_font", "Force OpenDyslexic font");
    obs_property_set_modified_callback(dys, dyslexic_modified);

    obs_properties_add_color(p, "color", "Text color");
    obs_properties_add_bool(p, "outline", "Outline");
    obs_properties_add_color(p, "outline_color", "Outline color");
    obs_properties_add_int_slider(p, "outline_size", "Outline thickness", 1, 10, 1);
    obs_properties_add_color(p, "background_color", "Background color");

    obs_property_t *align = obs_properties_add_list(
        p, "align", "Alignment", OBS_COMBO_TYPE_LIST, OBS_COMBO_FORMAT_STRING);
    obs_property_list_add_string(align, "Left", "left");
    obs_property_list_add_string(align, "Center", "center");
    obs_property_list_add_string(align, "Right", "right");

    obs_properties_add_int_slider(p, "wrap_width", "Wrap width (px)", 0, 2400, 20);
    obs_properties_add_int_slider(p, "max_lines", "Max lines", 1, 5, 1);
    obs_properties_add_float_slider(p, "linger_time", "Caption linger (s, 0 = keep)", 0.0, 60.0, 0.5);
    return p;
}

} // namespace

namespace CaptionOverlaySource {

void register_type()
{
    static obs_source_info info{};
    info.id = kOverlaySourceId;
    info.type = OBS_SOURCE_TYPE_INPUT;
    info.output_flags = OBS_SOURCE_VIDEO | OBS_SOURCE_CUSTOM_DRAW;
    info.get_name = overlay_get_name;
    info.create = overlay_create;
    info.destroy = overlay_destroy;
    info.update = overlay_update;
    info.video_render = overlay_render;
    info.get_width = overlay_width;
    info.get_height = overlay_height;
    info.get_properties = overlay_properties;
    info.get_defaults = overlay_defaults;
    obs_register_source(&info);

#ifndef CAPTIONS_MINI_BUILD
    // Hidden compatibility alias so scenes created with old Plexus Captions keep rendering
    // without showing a duplicate entry in OBS's "Sources -> +" menu.
    static obs_source_info legacy_info = info;
    legacy_info.id = "plexus_captions_overlay";
    legacy_info.output_flags = OBS_SOURCE_VIDEO | OBS_SOURCE_CUSTOM_DRAW | OBS_SOURCE_DEPRECATED;
    obs_register_source(&legacy_info);
#endif
}

void push_committed(const char *text_utf8)
{
    if (!text_utf8) return;
    std::lock_guard<std::mutex> lock(g_instances_mutex);
    for (auto *inst : g_instances) {
        if (inst->buf) captions_overlay_buf_push_committed(inst->buf, text_utf8);
    }
}

void set_partial(const char *text_utf8)
{
    std::lock_guard<std::mutex> lock(g_instances_mutex);
    for (auto *inst : g_instances) {
        if (inst->buf) captions_overlay_buf_set_partial(inst->buf, text_utf8 ? text_utf8 : "");
    }
}

void clear_all()
{
    std::lock_guard<std::mutex> lock(g_instances_mutex);
    for (auto *inst : g_instances) {
        if (inst->buf) captions_overlay_buf_clear(inst->buf);
    }
}

} // namespace CaptionOverlaySource
