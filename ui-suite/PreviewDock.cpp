#include "PreviewDock.hpp"
#include "PlexusIcons.hpp"
#include "PlexusUi.hpp"

#include <QHBoxLayout>
#include <QMetaObject>
#include <QTextCursor>
#include <QVBoxLayout>

PreviewDock::PreviewDock(QWidget *parent)
    : QWidget(parent)
{
    auto *root = new QVBoxLayout(this);
    root->setContentsMargins(6, 5, 6, 6);
    root->setSpacing(4);

    auto *header = new QHBoxLayout;
    header->setContentsMargins(0, 0, 0, 0);
    header->setSpacing(4);

    status_label_ = new QLabel(QString::fromUtf8("\xe2\x97\x8f Not configured"), this);
    status_label_->setStyleSheet(
        QString("color: %1; font-size: 11px; font-weight: bold;")
            .arg(PlexusUi::css(PlexusUi::tokens().warn)));

    activity_label_ = new QLabel("Open Settings to start", this);
    activity_label_->setStyleSheet(PlexusUi::mutedStyle(10));
    activity_label_->setAlignment(Qt::AlignRight | Qt::AlignVCenter);

    clear_btn_ = new QPushButton(this);
    clear_btn_->setIcon(PlexusIcons::make(PlexusIcons::Kind::Trash, 12, PlexusUi::tokens().text));
    clear_btn_->setIconSize(QSize(12, 12));
    clear_btn_->setToolTip("Clear preview");
    clear_btn_->setStyleSheet(PlexusUi::iconButtonStyle());
    clear_btn_->setFixedSize(24, 22);
    connect(clear_btn_, &QPushButton::clicked, this, [this] { clear_captions(); });

    pause_btn_ = new QPushButton(this);
    pause_btn_->setIcon(PlexusIcons::make(PlexusIcons::Kind::Pause, 12, PlexusUi::tokens().text));
    pause_btn_->setIconSize(QSize(12, 12));
    pause_btn_->setToolTip("Pause / resume captions");
    pause_btn_->setStyleSheet(PlexusUi::iconButtonStyle());
    pause_btn_->setFixedSize(24, 22);
    connect(pause_btn_, &QPushButton::clicked, this, [this] {
        if (on_toggle_pause_) on_toggle_pause_();
    });

    gear_btn_ = new QPushButton(this);
    gear_btn_->setIcon(PlexusIcons::make(PlexusIcons::Kind::Gear, 12, PlexusUi::tokens().text));
    gear_btn_->setIconSize(QSize(12, 12));
    gear_btn_->setToolTip("Open caption settings");
    gear_btn_->setStyleSheet(PlexusUi::iconButtonStyle());
    gear_btn_->setFixedSize(24, 22);
    connect(gear_btn_, &QPushButton::clicked, this, [this] {
        if (on_open_settings_) on_open_settings_();
    });

    header->addWidget(status_label_);
    header->addStretch();
    header->addWidget(activity_label_);
    header->addWidget(clear_btn_);
    header->addWidget(pause_btn_);
    header->addWidget(gear_btn_);

    display_ = new QPlainTextEdit(this);
    display_->setReadOnly(true);
    display_->setPlaceholderText("Captions will appear here once speech is detected.");
    apply_border(PlexusUi::css(PlexusUi::tokens().line));

    root->addLayout(header);
    root->addWidget(display_, 1);
}

void PreviewDock::set_callbacks(std::function<void()> on_open_settings,
                                std::function<void()> on_toggle_pause)
{
    on_open_settings_ = std::move(on_open_settings);
    on_toggle_pause_ = std::move(on_toggle_pause);
}

void PreviewDock::apply_border(const QString &border_hex)
{
    const auto t = PlexusUi::tokens();
    display_->setStyleSheet(QString(
                                "QPlainTextEdit { background: %1; color: %2; border: 1.5px solid %3; "
                                "border-radius: 4px; font-size: 13px; padding: 5px; }")
                                .arg(PlexusUi::css(t.sunken), PlexusUi::css(t.text), border_hex));
}

void PreviewDock::render_view()
{
    if (!preview_enabled_) {
        display_->clear();
        display_->setPlaceholderText("Preview output is disabled in Outputs settings.");
        return;
    }
    QString combined;
    for (const auto &line : lines_) {
        if (!combined.isEmpty()) combined += '\n';
        combined += line;
    }
    if (!partial_.isEmpty()) {
        if (!combined.isEmpty()) combined += '\n';
        combined += partial_ + QString::fromUtf8(" \xe2\x80\xa6");
    }
    display_->setPlainText(combined);
    QTextCursor c = display_->textCursor();
    c.movePosition(QTextCursor::End);
    display_->setTextCursor(c);
}

void PreviewDock::append_caption(const QString &text)
{
    QMetaObject::invokeMethod(this, [this, text] {
        if (!preview_enabled_) return;
        partial_.clear();
        lines_.push_back(text);
        while (static_cast<int>(lines_.size()) > kMaxLines)
            lines_.pop_front();
        render_view();
        activity_label_->setText(streaming_active_ ? "Streaming live" : "Captions flowing");
    }, Qt::QueuedConnection);
}

void PreviewDock::set_partial(const QString &text)
{
    QMetaObject::invokeMethod(this, [this, text] {
        if (!preview_enabled_) return;
        partial_ = text;
        render_view();
    }, Qt::QueuedConnection);
}

void PreviewDock::clear_captions()
{
    QMetaObject::invokeMethod(this, [this] {
        lines_.clear();
        partial_.clear();
        render_view();
    }, Qt::QueuedConnection);
}

void PreviewDock::set_preview_enabled(bool enabled)
{
    QMetaObject::invokeMethod(this, [this, enabled] {
        preview_enabled_ = enabled;
        if (!enabled) {
            lines_.clear();
            partial_.clear();
            activity_label_->setText("Preview off");
        }
        render_view();
    }, Qt::QueuedConnection);
}

void PreviewDock::set_active_streaming(bool active)
{
    QMetaObject::invokeMethod(this, [this, active] {
        streaming_active_ = active;
        if (!captions_off_)
            activity_label_->setText(active ? "Streaming live" : "Listening");
    }, Qt::QueuedConnection);
}

void PreviewDock::set_runtime_status(const QString &state, bool healthy, bool captions_off)
{
    QMetaObject::invokeMethod(this, [this, state, healthy, captions_off] {
        captions_off_ = captions_off;
        const auto t = PlexusUi::tokens();
        const QString col = PlexusUi::css(healthy ? t.ok : (captions_off ? t.muted : t.warn));
        status_label_->setText(QString::fromUtf8("\xe2\x97\x8f %1").arg(state));
        status_label_->setStyleSheet(QString("color: %1; font-size: 11px; font-weight: bold;").arg(col));
        apply_border(col);

        pause_btn_->setIcon(PlexusIcons::make(
            captions_off ? PlexusIcons::Kind::Play : PlexusIcons::Kind::Pause, 12, t.text));

        if (captions_off) {
            activity_label_->setText("Paused");
        } else if (!healthy) {
            activity_label_->setText("Check settings");
        } else if (lines_.empty() && preview_enabled_) {
            activity_label_->setText(streaming_active_ ? "Streaming live" : "Listening");
        }
    }, Qt::QueuedConnection);
}
