#pragma once

#include <string>

namespace CaptionOverlaySource {
void register_type();
void push_committed(const char *text_utf8);
void set_partial(const char *text_utf8);
void clear_all();
} // namespace CaptionOverlaySource
