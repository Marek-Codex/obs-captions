#pragma once

#include <QLabel>
#include <QPlainTextEdit>
#include <QPushButton>
#include <QWidget>
#include <deque>
#include <functional>
#include <string>

class PreviewDock : public QWidget {
    Q_OBJECT
public:
    explicit PreviewDock(QWidget *parent = nullptr);

    void set_callbacks(std::function<void()> on_open_settings,
                       std::function<void()> on_toggle_pause);

    void append_caption(const QString &text);
    void set_partial(const QString &text);
    void clear_captions();
    void set_preview_enabled(bool enabled);
    void set_active_streaming(bool active);
    void set_runtime_status(const QString &state, bool healthy, bool captions_off);

private:
    void render_view();
    void apply_border(const QString &border_hex);

    QLabel *status_label_ = nullptr;
    QLabel *activity_label_ = nullptr;
    QPushButton *clear_btn_ = nullptr;
    QPushButton *pause_btn_ = nullptr;
    QPushButton *gear_btn_ = nullptr;
    QPlainTextEdit *display_ = nullptr;

    std::deque<QString> lines_;
    QString partial_;
    bool preview_enabled_ = true;
    bool streaming_active_ = false;
    bool captions_off_ = false;
    std::function<void()> on_open_settings_;
    std::function<void()> on_toggle_pause_;
    static constexpr int kMaxLines = 8;
};
