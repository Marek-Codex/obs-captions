#include "MiniSettingsDialog.hpp"
#include "PlexusIcons.hpp"
#include "PlexusUi.hpp"
#include "captions_suite_ffi.h"

#include <obs.h>
#include <obs-frontend-api.h>

#include <QAbstractItemView>
#include <QCollator>
#include <QDesktopServices>
#include <QDialogButtonBox>
#include <QFormLayout>
#include <QFrame>
#include <QGroupBox>
#include <QHBoxLayout>
#include <QJsonArray>
#include <QJsonDocument>
#include <QMessageBox>
#include <QMetaObject>
#include <QPointer>
#include <QSizePolicy>
#include <QStringList>
#include <QUrl>
#include <QVBoxLayout>

#include <algorithm>
#include <thread>

namespace {

QString take_rust_string(char *p)
{
    if (!p) return {};
    QString s = QString::fromUtf8(p);
    captions_suite_free_string(p);
    return s;
}

using PlexusUi::configure_combo;
using PlexusUi::make_form;

bool enum_audio_sources_proc(void *param, obs_source_t *src)
{
    auto *names = static_cast<QStringList *>(param);
    const char *name = obs_source_get_name(src);
    if (!name || name[0] == '\0') return true;
    if ((obs_source_get_output_flags(src) & OBS_SOURCE_AUDIO) == 0) return true;
    names->push_back(QString::fromUtf8(name));
    return true;
}

} // namespace

MiniSettingsDialog::MiniSettingsDialog(QWidget *parent)
    : QDialog(parent)
{
    setWindowTitle("OBS Captions Mini");
    setMinimumSize(490, 420);
    resize(530, 455);
    setAttribute(Qt::WA_DeleteOnClose, true);
    build_ui();
    load_from_json(take_rust_string(captions_suite_get_settings_json()));
    apply_status_json(take_rust_string(captions_suite_get_status_json()));
}

void MiniSettingsDialog::showEvent(QShowEvent *event)
{
    QDialog::showEvent(event);
    refresh_source_lists();
    refresh_model_catalog();
    update_model_actions();
}

void MiniSettingsDialog::build_ui()
{
    auto *root = new QVBoxLayout(this);
    root->setContentsMargins(0, 0, 0, 0);
    root->setSpacing(0);

    const auto t = PlexusUi::tokens();
    auto *content = new QWidget;
    auto *lay = new QVBoxLayout(content);
    lay->setContentsMargins(16, 14, 16, 12);
    lay->setSpacing(12);

    // Compact Plexus Forge Signature header card
    auto *hdr_card = new QFrame(content);
    hdr_card->setObjectName("capMiniHeader");
    hdr_card->setFrameShape(QFrame::NoFrame);
    hdr_card->setAttribute(Qt::WA_StyledBackground, true);
    hdr_card->setStyleSheet(PlexusUi::cardFrameStyle("capMiniHeader"));
    auto *hl = new QHBoxLayout(hdr_card);
    hl->setContentsMargins(12, 9, 12, 9);
    hl->setSpacing(8);
    auto *htxt = new QVBoxLayout;
    htxt->setSpacing(1);
    auto *htitle = new QLabel("OBS Captions Mini", hdr_card);
    htitle->setStyleSheet(QString("font-size: 13px; font-weight: 700; color: %1; background: transparent; border: none;")
                              .arg(PlexusUi::css(t.text)));
    auto *hsub = new QLabel(QString::fromUtf8("Local Vulkan / CPU live captions \xc2\xb7 v1.1.3"), hdr_card);
    hsub->setStyleSheet(PlexusUi::mutedStyle(10));
    htxt->addWidget(htitle);
    htxt->addWidget(hsub);
    active_device_label_ = new QLabel(QString::fromUtf8("\xe2\x80\x94"), hdr_card);
    active_device_label_->setSizePolicy(QSizePolicy::Maximum, QSizePolicy::Fixed);
    active_device_label_->setStyleSheet(PlexusUi::pillStyle(t.muted));
    hl->addLayout(htxt, 1);
    hl->addWidget(active_device_label_, 0, Qt::AlignVCenter);
    lay->addWidget(hdr_card);

    auto *form = make_form();

    captions_enabled_chk_ = new QCheckBox("Enable Captions Mini");
    captions_enabled_chk_->setChecked(true);
    form->addRow("", captions_enabled_chk_);

    audio_source_combo_ = new QComboBox;
    configure_combo(audio_source_combo_, 300);
    form->addRow("Microphone:", audio_source_combo_);

    auto *sec_row = new QHBoxLayout;
    sec_row->setContentsMargins(0, 0, 0, 0);
    sec_row->setSpacing(6);
    secondary_source_combo_ = new QComboBox;
    configure_combo(secondary_source_combo_, 280);
    secondary_label_edit_ = new QLineEdit;
    secondary_label_edit_->setPlaceholderText("Label (e.g. Discord)");
    secondary_label_edit_->setMaxLength(24);
    secondary_label_edit_->setMaximumWidth(140);
    secondary_label_edit_->setEnabled(false);
    sec_row->addWidget(secondary_source_combo_, 1);
    sec_row->addWidget(secondary_label_edit_);
    form->addRow("2nd source (opt.):", sec_row);

    model_combo_ = new QComboBox;
    configure_combo(model_combo_, 460);
    form->addRow("Model:", model_combo_);

    model_summary_label_ = new QLabel;
    model_summary_label_->setWordWrap(true);
    model_summary_label_->setStyleSheet(PlexusUi::mutedStyle());
    form->addRow("", model_summary_label_);

    auto *actions = new QHBoxLayout;
    actions->setContentsMargins(0, 0, 0, 0);
    actions->setSpacing(6);
    download_btn_ = new QPushButton("Download");
    download_btn_->setIcon(PlexusIcons::make(PlexusIcons::Kind::Download, 12, t.onAccent));
    download_btn_->setFixedHeight(26);
    download_btn_->setStyleSheet(PlexusUi::accentButtonStyle());
    cancel_btn_ = new QPushButton("Cancel");
    cancel_btn_->setIcon(PlexusIcons::make(PlexusIcons::Kind::Cancel, 12, t.text));
    cancel_btn_->setFixedHeight(26);
    cancel_btn_->setStyleSheet(PlexusUi::compactActionButtonStyle());
    cancel_btn_->setVisible(false);
    delete_btn_ = new QPushButton("Delete");
    delete_btn_->setIcon(PlexusIcons::make(PlexusIcons::Kind::Trash, 12, t.err));
    delete_btn_->setFixedHeight(26);
    delete_btn_->setStyleSheet(PlexusUi::tintButtonStyle(t.err));
    open_folder_btn_ = new QPushButton("Folder");
    open_folder_btn_->setIcon(PlexusIcons::make(PlexusIcons::Kind::Folder, 12, t.text));
    open_folder_btn_->setFixedHeight(26);
    open_folder_btn_->setStyleSheet(PlexusUi::compactActionButtonStyle());

    actions->addWidget(download_btn_);
    actions->addWidget(cancel_btn_);
    actions->addWidget(delete_btn_);
    actions->addWidget(open_folder_btn_);
    actions->addStretch();
    form->addRow("Files:", actions);

    download_progress_ = new QProgressBar;
    download_progress_->setRange(0, 100);
    download_progress_->setTextVisible(false);
    download_progress_->setFixedHeight(6);
    download_progress_->setStyleSheet(PlexusUi::progressBarStyle());
    download_progress_->setVisible(false);
    form->addRow("", download_progress_);

    model_status_label_ = new QLabel("Checking...");
    model_status_label_->setWordWrap(true);
    form->addRow("Status:", model_status_label_);

    language_combo_ = new QComboBox;
    struct LangEntry { const char *code; const char *label; };
    const LangEntry langs[] = {
        {"", "Auto-detect"}, {"en", "English"}, {"fr", "French"}, {"de", "German"},
        {"es", "Spanish"}, {"it", "Italian"}, {"pt", "Portuguese"}, {"nl", "Dutch"},
        {"pl", "Polish"}, {"ru", "Russian"}, {"ja", "Japanese"}, {"zh", "Chinese"},
        {"ko", "Korean"}, {"ar", "Arabic"}, {"hi", "Hindi"}, {"tr", "Turkish"},
    };
    for (const auto &l : langs) language_combo_->addItem(l.label, QString(l.code));
    configure_combo(language_combo_, 220);
    form->addRow("Language:", language_combo_);

    lay->addLayout(form);

    // Compact Outputs group
    auto *out_box = new QGroupBox("Show captions in");
    auto *out_lay = new QVBoxLayout(out_box);
    out_lay->setContentsMargins(12, 10, 12, 10);
    out_lay->setSpacing(6);

    stream_chk_ = new QCheckBox("Embedded stream captions (Twitch / RTMP CEA-608)");
    stream_chk_->setChecked(true);
    overlay_src_chk_ = new QCheckBox("Caption Overlay (Mini) scene source");
    overlay_src_chk_->setChecked(true);
    auto *ov_tip = new QLabel("Sources \xe2\x86\x92 <b>+</b> \xe2\x86\x92 <b>Caption Overlay (Mini)</b>");
    ov_tip->setContentsMargins(22, 0, 0, 2);
    ov_tip->setStyleSheet(PlexusUi::mutedStyle());
    preview_chk_ = new QCheckBox("Captions Mini Preview dock");
    preview_chk_->setChecked(true);

    out_lay->addWidget(stream_chk_);
    out_lay->addWidget(overlay_src_chk_);
    out_lay->addWidget(ov_tip);
    out_lay->addWidget(preview_chk_);
    lay->addWidget(out_box);
    lay->addStretch();

    root->addWidget(content, 1);

    // Footer separator + action bar
    auto *sep = new QFrame;
    sep->setFrameShape(QFrame::HLine);
    sep->setFrameShadow(QFrame::Sunken);
    root->addWidget(sep);

    auto *bar = new QHBoxLayout;
    bar->setContentsMargins(12, 7, 12, 8);
    feedback_label_ = new QLabel("Pick a mic, download a model, and click Apply.");
    feedback_label_->setStyleSheet(PlexusUi::mutedStyle());
    feedback_label_->setSizePolicy(QSizePolicy::Ignored, QSizePolicy::Preferred);
    feedback_label_->setMinimumWidth(0);
    bar->addWidget(feedback_label_, 1);

    auto *bbox = new QDialogButtonBox(QDialogButtonBox::Ok | QDialogButtonBox::Apply | QDialogButtonBox::Cancel);
    if (auto *ok = bbox->button(QDialogButtonBox::Ok)) {
        ok->setFixedHeight(28);
        ok->setStyleSheet(PlexusUi::accentButtonStyle());
    }
    if (auto *ap = bbox->button(QDialogButtonBox::Apply)) {
        ap->setFixedHeight(28);
        ap->setStyleSheet(PlexusUi::compactActionButtonStyle());
    }
    if (auto *ca = bbox->button(QDialogButtonBox::Cancel)) {
        ca->setFixedHeight(28);
        ca->setStyleSheet(PlexusUi::compactActionButtonStyle());
    }

    connect(bbox->button(QDialogButtonBox::Ok), &QPushButton::clicked, this, [this] { apply_settings_async(true); });
    connect(bbox->button(QDialogButtonBox::Apply), &QPushButton::clicked, this, [this] { apply_settings_async(false); });
    connect(bbox, &QDialogButtonBox::rejected, this, &QDialog::reject);
    bar->addWidget(bbox);
    root->addLayout(bar);

    connect(secondary_source_combo_, &QComboBox::currentIndexChanged, this, [this](int) {
        secondary_label_edit_->setEnabled(secondary_source_combo_->currentText() != "(none)");
    });
    connect(model_combo_, &QComboBox::currentIndexChanged, this, [this](int) { update_model_actions(); });
    connect(download_btn_, &QPushButton::clicked, this, [this] {
        const QString id = model_combo_->currentData().toString();
        if (captions_suite_download_model(id.toUtf8().constData(), 0)) {
            download_active_ = true;
            download_progress_->setValue(0);
            download_progress_->setVisible(true);
            model_status_label_->setText("Starting download...");
            update_model_actions();
        }
    });
    connect(cancel_btn_, &QPushButton::clicked, this, [] { captions_suite_cancel_download(); });
    connect(delete_btn_, &QPushButton::clicked, this, [this] {
        const QString id = model_combo_->currentData().toString();
        if (QMessageBox::question(this, "Delete model",
                                  QString("Delete the downloaded file for %1?").arg(id)) != QMessageBox::Yes) {
            return;
        }
        captions_suite_delete_model(id.toUtf8().constData());
        refresh_model_catalog();
        update_model_actions();
    });
    connect(open_folder_btn_, &QPushButton::clicked, this, [] {
        const QString dir = take_rust_string(captions_suite_get_models_dir());
        QDesktopServices::openUrl(QUrl::fromLocalFile(dir));
    });

    populate_audio_sources(audio_source_combo_);
    populate_audio_sources(secondary_source_combo_);
    refresh_model_catalog();
    update_model_actions();
}

void MiniSettingsDialog::populate_audio_sources(QComboBox *combo, const QString &preserve)
{
    if (!combo) return;
    QStringList names;
    obs_enum_sources(enum_audio_sources_proc, &names);

    QCollator collator;
    collator.setCaseSensitivity(Qt::CaseInsensitive);
    std::sort(names.begin(), names.end(),
              [&collator](const QString &a, const QString &b) { return collator.compare(a, b) < 0; });

    combo->clear();
    combo->addItem("(none)");
    for (const QString &name : names) {
        combo->addItem(name);
    }
    if (!preserve.isEmpty() && preserve != "(none)" && combo->findText(preserve) < 0) {
        combo->addItem(preserve);
    }
}

void MiniSettingsDialog::refresh_source_lists()
{
    auto restore = [this](QComboBox *cb) {
        const QString saved = cb->currentText();
        populate_audio_sources(cb, saved);
        const int idx = cb->findText(saved);
        if (idx >= 0) cb->setCurrentIndex(idx);
    };
    restore(audio_source_combo_);
    restore(secondary_source_combo_);
    secondary_label_edit_->setEnabled(secondary_source_combo_->currentText() != "(none)");
}

void MiniSettingsDialog::refresh_model_catalog()
{
    const QString prev = model_combo_->currentData().toString();
    const QString raw = take_rust_string(captions_suite_get_models_json());
    const QJsonArray arr = QJsonDocument::fromJson(raw.toUtf8()).array();

    model_combo_->blockSignals(true);
    model_combo_->clear();
    for (const auto &v : arr) {
        const QJsonObject obj = v.toObject();
        const QString id = obj["id"].toString();
        const bool dl = obj["downloaded"].toBool();
        const QString label = obj["display_name"].toString() + (dl ? "  [Downloaded]" : "");
        model_combo_->addItem(label, id);
        const int idx = model_combo_->count() - 1;
        model_combo_->setItemData(idx, obj["tooltip"].toString(), Qt::ToolTipRole);
        model_combo_->setItemData(idx, obj, Qt::UserRole + 1);
    }
    const int sel = prev.isEmpty() ? 0 : model_combo_->findData(prev);
    model_combo_->setCurrentIndex(sel >= 0 ? sel : 0);
    model_combo_->blockSignals(false);
}

void MiniSettingsDialog::update_model_actions()
{
    const QJsonObject meta = model_combo_->currentData(Qt::UserRole + 1).toJsonObject();
    const QString id = model_combo_->currentData().toString();
    const bool dl = meta["downloaded"].toBool();

    model_summary_label_->setText(meta["summary"].toString());

    download_btn_->setVisible(!download_active_ && !dl);
    download_btn_->setEnabled(!download_active_ && !dl);
    cancel_btn_->setVisible(download_active_);
    delete_btn_->setVisible(!download_active_ && dl);
    delete_btn_->setEnabled(!download_active_ && dl);
    open_folder_btn_->setVisible(true);

    if (download_active_) return;
    if (!dl) {
        model_status_label_->setText("Not downloaded yet.");
    } else if (model_loaded_ && current_loaded_model_ == id) {
        model_status_label_->setText("Loaded and ready.");
    } else {
        model_status_label_->setText("Downloaded. Click Apply to load.");
    }
}

void MiniSettingsDialog::load_from_json(const QString &json_str)
{
    const QJsonObject o = QJsonDocument::fromJson(json_str.toUtf8()).object();

    captions_enabled_chk_->setChecked(o["captions_enabled"].toBool(true));
    const QString src = o["audio_source_name"].toString();
    populate_audio_sources(audio_source_combo_, src);
    int i = audio_source_combo_->findText(src);
    audio_source_combo_->setCurrentIndex(i >= 0 ? i : 0);

    const QJsonArray aux = o["aux_sources"].toArray();
    if (!aux.isEmpty()) {
        const QJsonObject first = aux[0].toObject();
        const QString sec_src = first["source_name"].toString();
        populate_audio_sources(secondary_source_combo_, sec_src);
        const int si = secondary_source_combo_->findText(sec_src);
        secondary_source_combo_->setCurrentIndex(si >= 0 ? si : 0);
        secondary_label_edit_->setText(first["label"].toString());
    } else {
        populate_audio_sources(secondary_source_combo_);
        secondary_source_combo_->setCurrentIndex(0);
        secondary_label_edit_->clear();
    }
    secondary_label_edit_->setEnabled(secondary_source_combo_->currentText() != "(none)");

    refresh_model_catalog();
    const QString model_id = o["model_name"].toString("parakeet-tdt-0.6b-v3-q8_0");
    current_loaded_model_ = model_id;
    i = model_combo_->findData(model_id);
    if (i < 0) {
        model_combo_->addItem(model_id + " (legacy)", model_id);
        i = model_combo_->count() - 1;
    }
    model_combo_->setCurrentIndex(i);

    i = language_combo_->findData(o["language"].toString("en"));
    language_combo_->setCurrentIndex(i >= 0 ? i : 0);

    stream_chk_->setChecked(o["stream_enabled"].toBool(true));
    overlay_src_chk_->setChecked(o["overlay_source_enabled"].toBool(true));
    preview_chk_->setChecked(o["preview_enabled"].toBool(true));

    update_model_actions();
}

QJsonObject MiniSettingsDialog::gather_json() const
{
    // Start from canonical v3 defaults so every hidden option stays optimal & valid.
    QJsonObject o = QJsonDocument::fromJson(take_rust_string(captions_suite_get_defaults_json()).toUtf8()).object();
    o["captions_enabled"] = captions_enabled_chk_->isChecked();
    o["audio_source_name"] = audio_source_combo_->currentText() == "(none)" ? "" : audio_source_combo_->currentText();
    const QString sec = secondary_source_combo_->currentText();
    if (!sec.isEmpty() && sec != "(none)") {
        const QString raw_label = secondary_label_edit_->text().trimmed();
        const QString lbl = raw_label.isEmpty() ? sec : raw_label;
        o["aux_sources"] = QJsonArray{QJsonObject{
            {"source_name", sec},
            {"label", lbl},
            {"enabled", true},
        }};
    } else {
        o["aux_sources"] = QJsonArray{};
    }
    o["model_name"] = model_combo_->currentData().toString();
    o["language"] = language_combo_->currentData().toString();
    o["stream_enabled"] = stream_chk_->isChecked();
    o["overlay_source_enabled"] = overlay_src_chk_->isChecked();
    o["preview_enabled"] = preview_chk_->isChecked();
    return o;
}

void MiniSettingsDialog::apply_settings_async(bool close_on_ok)
{
    if (apply_in_flight_ || download_active_) return;
    apply_in_flight_ = true;
    set_feedback("Loading model & applying settings...", true);

    const QString payload = QString::fromUtf8(QJsonDocument(gather_json()).toJson(QJsonDocument::Compact));
    const QString target_model = model_combo_->currentData().toString();
    QPointer<MiniSettingsDialog> guard(this);

    std::thread([guard, payload, target_model, close_on_ok] {
        const QString status = take_rust_string(captions_suite_apply_settings_json(payload.toUtf8().constData()));
        QMetaObject::invokeMethod(guard, [guard, status, target_model, close_on_ok] {
            if (!guard) return;
            guard->apply_in_flight_ = false;
            guard->current_loaded_model_ = target_model;
            guard->apply_status_json(status);
            obs_frontend_save();
            const bool ok = QJsonDocument::fromJson(status.toUtf8()).object()["ok"].toBool();
            if (close_on_ok && ok) guard->accept();
        }, Qt::QueuedConnection);
    }).detach();
}

void MiniSettingsDialog::apply_status_json(const QString &status_json)
{
    const QJsonObject s = QJsonDocument::fromJson(status_json.toUtf8()).object();
    const bool healthy = s["healthy"].toBool();
    const bool ok = s["ok"].toBool();
    model_loaded_ = s["model_loaded"].toBool();
    const QString dev = s["active_device"].toString();
    const bool has_gpu = s["on_gpu"].toBool() || s["gpu_detected"].toBool();
    const auto t = PlexusUi::tokens();
    active_device_label_->setText(dev.isEmpty() ? QString::fromUtf8("\xe2\x80\x94") : dev);
    active_device_label_->setStyleSheet(PlexusUi::pillStyle(has_gpu ? t.ok : t.muted));
    set_feedback(s["message"].toString(), healthy || ok);
    update_model_actions();
}

void MiniSettingsDialog::apply_download_json(const QString &download_json)
{
    const QJsonObject d = QJsonDocument::fromJson(download_json.toUtf8()).object();
    const bool active = d["active"].toBool();
    const bool done = d["done"].toBool();
    const bool ok = d["ok"].toBool();
    download_active_ = active;

    if (active) {
        download_progress_->setVisible(true);
        download_progress_->setValue(qRound(d["progress"].toDouble()));
        const double dl = d["downloaded_mb"].toDouble();
        const double tot = d["total_mb"].toDouble();
        const double spd = d["speed_mbps"].toDouble();
        model_status_label_->setText(QString("Downloading %1 / %2 MB (%3 MB/s)")
                                         .arg(dl, 0, 'f', 1)
                                         .arg(tot, 0, 'f', 1)
                                         .arg(spd, 0, 'f', 1));
    } else if (done) {
        download_progress_->setVisible(false);
        refresh_model_catalog();
        if (ok) {
            const QString mic = audio_source_combo_->currentText();
            if (!mic.isEmpty() && mic != "(none)") {
                set_feedback("Downloaded. Loading model...", true);
                model_status_label_->setText("Downloaded. Loading...");
                apply_settings_async(false);
            } else {
                set_feedback("Downloaded. Pick a microphone and click Apply.", true);
                model_status_label_->setText("Downloaded. Pick a microphone and click Apply.");
            }
        } else {
            set_feedback(d["message"].toString(), false);
            model_status_label_->setText(d["message"].toString());
        }
    }
    update_model_actions();
}

void MiniSettingsDialog::set_feedback(const QString &text, bool healthy)
{
    const auto t = PlexusUi::tokens();
    feedback_label_->setText(text);
    feedback_label_->setStyleSheet(QString("color: %1; font-size: 11px;")
                                       .arg(PlexusUi::css(healthy ? t.accent : t.warn)));
}
