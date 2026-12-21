#include "SuiteSettingsDialog.hpp"
#include "PlexusIcons.hpp"
#include "PlexusUi.hpp"
#include "captions_suite_ffi.h"

#include <obs.h>
#include <obs-frontend-api.h>

#include <QAbstractItemView>
#include <QCollator>
#include <QDesktopServices>
#include <QDialogButtonBox>
#include <QFileDialog>
#include <QFormLayout>
#include <QFrame>
#include <QGroupBox>
#include <QHBoxLayout>
#include <QHeaderView>
#include <QInputDialog>
#include <QJsonArray>
#include <QJsonDocument>
#include <QMessageBox>
#include <QMetaObject>
#include <QPointer>
#include <QRadioButton>
#include <QScrollArea>
#include <QSizePolicy>
#include <QStackedWidget>
#include <QStringList>
#include <QUrl>
#include <QVBoxLayout>

#include <algorithm>
#include <cstring>
#include <thread>

namespace {

constexpr int kSourceKindAudio = 0;
constexpr int kSourceKindText = 1;

QString take_rust_string(char *p)
{
    if (!p) return {};
    QString s = QString::fromUtf8(p);
    captions_suite_free_string(p);
    return s;
}

using PlexusUi::configure_combo;
using PlexusUi::make_form;

struct EnumSourcesCtx {
    int kind = kSourceKindAudio;
    QStringList names;
};

bool enum_sources_proc(void *param, obs_source_t *src)
{
    auto *ctx = static_cast<EnumSourcesCtx *>(param);
    const char *name = obs_source_get_name(src);
    if (!name || name[0] == '\0') return true;

    if (ctx->kind == kSourceKindAudio) {
        if ((obs_source_get_output_flags(src) & OBS_SOURCE_AUDIO) == 0) return true;
    } else if (ctx->kind == kSourceKindText) {
        const char *id = obs_source_get_unversioned_id(src);
        if (!id || (std::strncmp(id, "text_gdiplus", 12) != 0 &&
                    std::strncmp(id, "text_ft2_source", 15) != 0)) {
            return true;
        }
    }

    ctx->names.push_back(QString::fromUtf8(name));
    return true;
}

QWidget *wrap_scroll(QWidget *content)
{
    auto *scroll = new QScrollArea;
    scroll->setWidgetResizable(true);
    scroll->setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
    scroll->setFrameShape(QFrame::NoFrame);
    scroll->setWidget(content);
    return scroll;
}

} // namespace

SuiteSettingsDialog::SuiteSettingsDialog(QWidget *parent)
    : QDialog(parent)
{
    setWindowTitle("OBS Captions Suite — Settings");
    setMinimumSize(720, 520);
    resize(780, 560);
    setAttribute(Qt::WA_DeleteOnClose, true);
    build_ui();
    load_from_json(take_rust_string(captions_suite_get_settings_json()));
    apply_status_json(take_rust_string(captions_suite_get_status_json()));
}

void SuiteSettingsDialog::showEvent(QShowEvent *event)
{
    QDialog::showEvent(event);
    refresh_source_lists();
    refresh_model_catalog();
    update_model_actions();
}

void SuiteSettingsDialog::build_ui()
{
    auto *root = new QVBoxLayout(this);
    root->setContentsMargins(0, 0, 0, 0);
    root->setSpacing(0);

    // Body: 160px Plexus sidebar + page stack
    auto *body = new QHBoxLayout;
    body->setContentsMargins(0, 0, 0, 0);
    body->setSpacing(0);

    auto *nav = new QListWidget;
    nav->setFixedWidth(160);
    nav->setFrameShape(QFrame::NoFrame);
    nav->setFocusPolicy(Qt::NoFocus);
    nav->setStyleSheet(PlexusUi::navListStyle());

    for (const char *label : {"Audio", "Model & Engine", "Outputs", "Text & Filters", "Advanced", "About"}) {
        nav->addItem(label);
    }

    auto *pages = new QStackedWidget;
    pages->addWidget(wrap_scroll(make_audio_page()));
    pages->addWidget(wrap_scroll(make_model_page()));
    pages->addWidget(wrap_scroll(make_outputs_page()));
    pages->addWidget(wrap_scroll(make_filters_page()));
    pages->addWidget(wrap_scroll(make_advanced_page()));
    pages->addWidget(wrap_scroll(make_about_page()));

    connect(nav, &QListWidget::currentRowChanged, pages, &QStackedWidget::setCurrentIndex);
    nav->setCurrentRow(0);

    body->addWidget(nav);
    body->addWidget(pages, 1);
    root->addLayout(body, 1);

    // Footer separator + action bar
    auto *sep = new QFrame;
    sep->setFrameShape(QFrame::HLine);
    sep->setFrameShadow(QFrame::Sunken);
    root->addWidget(sep);

    auto *bar = new QHBoxLayout;
    bar->setContentsMargins(10, 7, 10, 8);
    feedback_label_ = new QLabel("Choose a source and model, then click Apply.");
    feedback_label_->setStyleSheet(PlexusUi::mutedStyle());
    feedback_label_->setSizePolicy(QSizePolicy::Ignored, QSizePolicy::Preferred);
    feedback_label_->setMinimumWidth(0);
    bar->addWidget(feedback_label_, 1);

    auto *reset_btn = new QPushButton("Reset");
    reset_btn->setIcon(PlexusIcons::make(PlexusIcons::Kind::Reset, 12, PlexusUi::tokens().accent));
    reset_btn->setIconSize(QSize(12, 12));
    reset_btn->setFlat(true);
    reset_btn->setCursor(Qt::PointingHandCursor);
    reset_btn->setStyleSheet(PlexusUi::linkButtonStyle());
    connect(reset_btn, &QPushButton::clicked, this, &SuiteSettingsDialog::reset_to_defaults);
    bar->addWidget(reset_btn);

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

    populate_sources(audio_source_combo_, kSourceKindAudio);
    populate_sources(mute_source_combo_, kSourceKindAudio);
    populate_sources(legacy_src_combo_, kSourceKindText);
    refresh_model_catalog();
    update_control_states();
}

QWidget *SuiteSettingsDialog::make_audio_page()
{
    auto *w = new QWidget;
    auto *lay = new QVBoxLayout(w);
    lay->setContentsMargins(20, 16, 20, 16);
    lay->setSpacing(12);

    auto *form = make_form();

    captions_enabled_chk_ = new QCheckBox("Enable Captions Suite");
    captions_enabled_chk_->setChecked(true);
    audio_source_combo_ = new QComboBox;
    configure_combo(audio_source_combo_, 300);
    primary_label_edit_ = new QLineEdit;
    primary_label_edit_->setPlaceholderText("e.g. Mic (shown only when extra sources are active)");
    primary_label_edit_->setMaxLength(48);

    gate_mode_combo_ = new QComboBox;
    gate_mode_combo_->addItem("Source is unmuted & active in scene (Recommended)", "SourceUnmutedAndActive");
    gate_mode_combo_->addItem("Mute source is unmuted & active (2-PC / mixer)", "MuteSourceActive");
    gate_mode_combo_->addItem("Source is unmuted (even off-scene)", "SourceUnmutedOnly");
    configure_combo(gate_mode_combo_, 380);

    mute_source_combo_ = new QComboBox;
    configure_combo(mute_source_combo_, 300);

    form->addRow("", captions_enabled_chk_);
    form->addRow("Primary source:", audio_source_combo_);
    form->addRow("Primary label:", primary_label_edit_);
    form->addRow("Caption when:", gate_mode_combo_);
    form->addRow("Mute source:", mute_source_combo_);
    lay->addLayout(form);

    connect(gate_mode_combo_, &QComboBox::currentIndexChanged, this, [this](int) { update_control_states(); });

    // Optional aux sources (up to 3)
    auto *aux_box = new QGroupBox("Additional audio sources (optional, up to 3)");
    auto *aux_lay = new QVBoxLayout(aux_box);
    aux_table_ = new QTableWidget(0, 3);
    aux_table_->setHorizontalHeaderLabels({"Source", "Label", "On"});
    aux_table_->verticalHeader()->setVisible(false);
    aux_table_->verticalHeader()->setMinimumSectionSize(36);
    aux_table_->verticalHeader()->setDefaultSectionSize(40);
    aux_table_->horizontalHeader()->setSectionResizeMode(0, QHeaderView::Stretch);
    aux_table_->horizontalHeader()->setSectionResizeMode(1, QHeaderView::Fixed);
    aux_table_->setColumnWidth(1, 120);
    aux_table_->horizontalHeader()->setSectionResizeMode(2, QHeaderView::Fixed);
    aux_table_->setColumnWidth(2, 46);
    aux_table_->setSelectionBehavior(QAbstractItemView::SelectRows);
    aux_table_->setMinimumHeight(110);
    aux_table_->setMaximumHeight(160);
    aux_table_->setStyleSheet(PlexusUi::tableStyle());
    aux_lay->addWidget(aux_table_);

    auto *aux_btns = new QHBoxLayout;
    aux_add_btn_ = new QPushButton("Add source");
    aux_add_btn_->setIcon(PlexusIcons::make(PlexusIcons::Kind::Plus, 12, PlexusUi::tokens().text));
    aux_add_btn_->setFixedHeight(26);
    aux_add_btn_->setStyleSheet(PlexusUi::compactActionButtonStyle());
    aux_remove_btn_ = new QPushButton("Remove");
    aux_remove_btn_->setIcon(PlexusIcons::make(PlexusIcons::Kind::Trash, 12, PlexusUi::tokens().text));
    aux_remove_btn_->setFixedHeight(26);
    aux_remove_btn_->setStyleSheet(PlexusUi::compactActionButtonStyle());
    aux_btns->addWidget(aux_add_btn_);
    aux_btns->addWidget(aux_remove_btn_);
    aux_btns->addStretch();
    aux_lay->addLayout(aux_btns);

    auto *hint = new QLabel("Each extra source is captioned with its label prefix, e.g. <b>Discord: hey everyone</b>.");
    hint->setWordWrap(true);
    hint->setStyleSheet(PlexusUi::mutedStyle());
    aux_lay->addWidget(hint);
    lay->addWidget(aux_box);
    lay->addStretch();

    connect(aux_add_btn_, &QPushButton::clicked, this, [this] {
        if (aux_table_->rowCount() >= 3) return;
        const int row = aux_table_->rowCount();
        aux_table_->insertRow(row);
        auto *cb = new QComboBox;
        configure_combo(cb, 260);
        cb->setStyleSheet("QComboBox { margin: 3px 4px; padding: 2px 8px; min-height: 24px; }");
        populate_sources(cb, kSourceKindAudio);
        aux_table_->setCellWidget(row, 0, cb);
        aux_table_->setItem(row, 1, new QTableWidgetItem("Chat"));
        auto *chk = new QCheckBox;
        chk->setChecked(true);
        auto *cw = new QWidget;
        auto *cl = new QHBoxLayout(cw);
        cl->addWidget(chk);
        cl->setAlignment(Qt::AlignCenter);
        cl->setContentsMargins(0, 0, 0, 0);
        aux_table_->setCellWidget(row, 2, cw);
    });
    connect(aux_remove_btn_, &QPushButton::clicked, this, [this] {
        const int row = aux_table_->currentRow();
        if (row >= 0) aux_table_->removeRow(row);
    });

    return w;
}

QWidget *SuiteSettingsDialog::make_model_page()
{
    auto *w = new QWidget;
    auto *lay = make_form(w);
    lay->setContentsMargins(20, 16, 20, 16);

    model_combo_ = new QComboBox;
    configure_combo(model_combo_, 500);
    model_summary_label_ = new QLabel;
    model_summary_label_->setWordWrap(true);
    model_summary_label_->setStyleSheet(PlexusUi::mutedStyle());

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

    backend_combo_ = new QComboBox;
    backend_combo_->addItem("Auto (Vulkan GPU \xe2\x86\x92 CPU fallback)", "Auto");
    backend_combo_->addItem("Vulkan GPU only", "Vulkan");
    backend_combo_->addItem("CPU only", "Cpu");
    configure_combo(backend_combo_, 380);

    auto *actions = new QHBoxLayout;
    actions->setContentsMargins(0, 0, 0, 0);
    actions->setSpacing(6);
    const auto t = PlexusUi::tokens();
    download_btn_ = new QPushButton("Download");
    download_btn_->setIcon(PlexusIcons::make(PlexusIcons::Kind::Download, 12, t.onAccent));
    download_btn_->setFixedHeight(26);
    download_btn_->setStyleSheet(PlexusUi::accentButtonStyle());
    cancel_btn_ = new QPushButton("Cancel");
    cancel_btn_->setIcon(PlexusIcons::make(PlexusIcons::Kind::Cancel, 12, t.text));
    cancel_btn_->setFixedHeight(26);
    cancel_btn_->setStyleSheet(PlexusUi::compactActionButtonStyle());
    cancel_btn_->setVisible(false);
    redownload_btn_ = new QPushButton("Redownload");
    redownload_btn_->setIcon(PlexusIcons::make(PlexusIcons::Kind::Refresh, 12, t.text));
    redownload_btn_->setFixedHeight(26);
    redownload_btn_->setStyleSheet(PlexusUi::compactActionButtonStyle());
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
    actions->addWidget(redownload_btn_);
    actions->addWidget(delete_btn_);
    actions->addWidget(open_folder_btn_);
    actions->addStretch();

    download_progress_ = new QProgressBar;
    download_progress_->setRange(0, 100);
    download_progress_->setTextVisible(false);
    download_progress_->setFixedHeight(6);
    download_progress_->setStyleSheet(PlexusUi::progressBarStyle());
    download_progress_->setVisible(false);

    model_status_label_ = new QLabel("Checking...");
    model_status_label_->setWordWrap(true);
    active_device_label_ = new QLabel(QString::fromUtf8("\xe2\x80\x94"));
    active_device_label_->setSizePolicy(QSizePolicy::Maximum, QSizePolicy::Fixed);
    active_device_label_->setStyleSheet(PlexusUi::pillStyle(t.muted));

    auto *speed_w = new QWidget;
    auto *speed_l = new QHBoxLayout(speed_w);
    speed_l->setContentsMargins(0, 0, 0, 0);
    speed_l->setSpacing(18);
    speed_group_ = new QButtonGroup(this);
    auto *fast = new QRadioButton("Fast");
    auto *bal = new QRadioButton("Balanced (Recommended)");
    auto *acc = new QRadioButton("Accurate");
    bal->setChecked(true);
    speed_group_->addButton(fast, 0);
    speed_group_->addButton(bal, 1);
    speed_group_->addButton(acc, 2);
    speed_l->addWidget(fast);
    speed_l->addWidget(bal);
    speed_l->addWidget(acc);
    speed_l->addStretch();

    live_partials_chk_ = new QCheckBox("Live partial updates while speaking (recommended)");
    live_partials_chk_->setChecked(true);
    live_partials_chk_->setToolTip("Shows rolling words in Preview & Caption Overlay before your pause ends.");

    translate_chk_ = new QCheckBox("Translate non-English speech to English (Whisper multilingual only)");

    lay->addRow("Model:", model_combo_);
    lay->addRow("", model_summary_label_);
    lay->addRow("Files:", actions);
    lay->addRow("", download_progress_);
    lay->addRow("Status:", model_status_label_);
    lay->addRow("Backend:", backend_combo_);
    lay->addRow("Active device:", active_device_label_);
    lay->addRow("Language:", language_combo_);
    lay->addRow("Response speed:", speed_w);
    lay->addRow("", live_partials_chk_);
    lay->addRow("Translation:", translate_chk_);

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
    connect(redownload_btn_, &QPushButton::clicked, this, [this] {
        const QString id = model_combo_->currentData().toString();
        if (QMessageBox::question(this, "Redownload model",
                                  QString("Remove and redownload %1?").arg(id)) != QMessageBox::Yes) {
            return;
        }
        if (captions_suite_download_model(id.toUtf8().constData(), 1)) {
            download_active_ = true;
            download_progress_->setValue(0);
            download_progress_->setVisible(true);
            model_status_label_->setText("Redownloading...");
            update_model_actions();
        }
    });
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

    return w;
}

QWidget *SuiteSettingsDialog::make_outputs_page()
{
    auto *w = new QWidget;
    auto *lay = new QVBoxLayout(w);
    lay->setContentsMargins(20, 16, 20, 16);
    lay->setSpacing(8);

    auto *head = new QLabel("Send captions to (pick any combination):");
    head->setStyleSheet("font-weight: bold;");
    lay->addWidget(head);

    // Embedded CEA-608/708
    stream_chk_ = new QCheckBox("Embedded stream captions (CEA-608/708 — Twitch / RTMP)");
    stream_chk_->setChecked(true);
    lay->addWidget(stream_chk_);
    stream_sub_ = new QWidget;
    auto *sf = make_form(stream_sub_);
    sf->setContentsMargins(24, 2, 0, 8);
    rec_captions_chk_ = new QCheckBox("Also embed captions in local recordings (.mkv / .mp4)");
    cea_lines_spin_ = new QSpinBox;
    cea_lines_spin_->setRange(1, 4);
    cea_lines_spin_->setValue(2);
    cea_lines_spin_->setMaximumWidth(110);
    cea_linger_spin_ = new QDoubleSpinBox;
    cea_linger_spin_->setRange(1.5, 10.0);
    cea_linger_spin_->setSingleStep(0.5);
    cea_linger_spin_->setValue(4.5);
    cea_linger_spin_->setSuffix(" s");
    cea_linger_spin_->setMaximumWidth(110);
    sf->addRow("", rec_captions_chk_);
    sf->addRow("Lines per packet (32 chars/line):", cea_lines_spin_);
    sf->addRow("Max display duration:", cea_linger_spin_);
    lay->addWidget(stream_sub_);

    // Caption Overlay source
    overlay_src_chk_ = new QCheckBox("Caption Overlay source");
    overlay_src_chk_->setChecked(true);
    lay->addWidget(overlay_src_chk_);
    auto *ov_tip = new QLabel("Add via Sources \xe2\x86\x92 <b>+</b> \xe2\x86\x92 <b>Caption Overlay</b>, then style fonts/colors there.");
    ov_tip->setWordWrap(true);
    ov_tip->setContentsMargins(24, 0, 0, 4);
    ov_tip->setStyleSheet(PlexusUi::mutedStyle());
    lay->addWidget(ov_tip);

    // Existing OBS Text source
    legacy_txt_chk_ = new QCheckBox("Existing OBS Text source (legacy)");
    lay->addWidget(legacy_txt_chk_);
    legacy_sub_ = new QWidget;
    auto *lf = make_form(legacy_sub_);
    lf->setContentsMargins(24, 2, 0, 8);
    legacy_src_combo_ = new QComboBox;
    configure_combo(legacy_src_combo_, 280);
    legacy_lines_spin_ = new QSpinBox;
    legacy_lines_spin_->setRange(1, 5);
    legacy_lines_spin_->setValue(2);
    legacy_lines_spin_->setMaximumWidth(110);
    lf->addRow("Text source:", legacy_src_combo_);
    lf->addRow("Visible lines:", legacy_lines_spin_);
    lay->addWidget(legacy_sub_);

    // Preview Dock
    preview_chk_ = new QCheckBox("Captions Preview dock");
    preview_chk_->setChecked(true);
    lay->addWidget(preview_chk_);

    // YouTube Live Caption Ingest
    youtube_chk_ = new QCheckBox("YouTube Live HTTP caption ingest");
    lay->addWidget(youtube_chk_);
    youtube_sub_ = new QWidget;
    auto *yf = make_form(youtube_sub_);
    yf->setContentsMargins(24, 2, 0, 8);
    youtube_url_edit_ = new QLineEdit;
    youtube_url_edit_->setPlaceholderText("https://upload.youtube.com/closedcaption?cid=...");
    yf->addRow("Ingest URL:", youtube_url_edit_);
    lay->addWidget(youtube_sub_);

    // Session transcript file
    transcript_chk_ = new QCheckBox("Session transcript file (SRT / TXT)");
    lay->addWidget(transcript_chk_);
    transcript_sub_ = new QWidget;
    auto *tf = make_form(transcript_sub_);
    tf->setContentsMargins(24, 2, 0, 8);
    transcript_fmt_combo_ = new QComboBox;
    transcript_fmt_combo_->addItem("SRT (subtitles with timestamps)", "Srt");
    transcript_fmt_combo_->addItem("TXT (plain text)", "Txt");
    configure_combo(transcript_fmt_combo_, 260);
    transcript_folder_edit_ = new QLineEdit;
    auto *tr_row = new QHBoxLayout;
    tr_row->setContentsMargins(0, 0, 0, 0);
    auto *tr_browse = new QPushButton("Browse...");
    tr_browse->setIcon(PlexusIcons::make(PlexusIcons::Kind::Folder, 12, PlexusUi::tokens().text));
    tr_browse->setFixedHeight(26);
    tr_browse->setStyleSheet(PlexusUi::compactActionButtonStyle());
    tr_row->addWidget(transcript_folder_edit_, 1);
    tr_row->addWidget(tr_browse);
    tf->addRow("Format:", transcript_fmt_combo_);
    tf->addRow("Folder:", tr_row);
    lay->addWidget(transcript_sub_);

    // Live text file
    live_file_chk_ = new QCheckBox("Live running text file");
    lay->addWidget(live_file_chk_);
    live_file_sub_ = new QWidget;
    auto *lvf = make_form(live_file_sub_);
    lvf->setContentsMargins(24, 2, 0, 8);
    live_file_mode_combo_ = new QComboBox;
    live_file_mode_combo_->addItem("Overwrite latest lines (for OBS / widgets)", "Overwrite");
    live_file_mode_combo_->addItem("Append full log", "Append");
    configure_combo(live_file_mode_combo_, 320);
    live_file_lines_spin_ = new QSpinBox;
    live_file_lines_spin_->setRange(1, 5);
    live_file_lines_spin_->setValue(2);
    live_file_lines_spin_->setMaximumWidth(110);
    live_file_edit_ = new QLineEdit;
    auto *lv_row = new QHBoxLayout;
    lv_row->setContentsMargins(0, 0, 0, 0);
    auto *lv_browse = new QPushButton("Browse...");
    lv_browse->setIcon(PlexusIcons::make(PlexusIcons::Kind::Folder, 12, PlexusUi::tokens().text));
    lv_browse->setFixedHeight(26);
    lv_browse->setStyleSheet(PlexusUi::compactActionButtonStyle());
    lv_row->addWidget(live_file_edit_, 1);
    lv_row->addWidget(lv_browse);
    lvf->addRow("Mode:", live_file_mode_combo_);
    lvf->addRow("Rolling lines:", live_file_lines_spin_);
    lvf->addRow("File:", lv_row);
    lay->addWidget(live_file_sub_);

    lay->addStretch();

    for (QCheckBox *cb : {stream_chk_, legacy_txt_chk_, youtube_chk_, transcript_chk_, live_file_chk_}) {
        connect(cb, &QCheckBox::toggled, this, [this](bool) { update_control_states(); });
    }
    connect(live_file_mode_combo_, &QComboBox::currentIndexChanged, this, [this](int) { update_control_states(); });
    connect(tr_browse, &QPushButton::clicked, this, [this] {
        const QString d = QFileDialog::getExistingDirectory(this, "Transcript Folder", transcript_folder_edit_->text());
        if (!d.isEmpty()) transcript_folder_edit_->setText(d);
    });
    connect(lv_browse, &QPushButton::clicked, this, [this] {
        const QString p = QFileDialog::getSaveFileName(this, "Live Caption File", live_file_edit_->text(), "Text files (*.txt)");
        if (!p.isEmpty()) live_file_edit_->setText(p);
    });

    return w;
}

QWidget *SuiteSettingsDialog::make_filters_page()
{
    auto *w = new QWidget;
    auto *lay = new QVBoxLayout(w);
    lay->setContentsMargins(20, 16, 20, 16);
    lay->setSpacing(10);

    // Find / replace rules
    auto *rep_box = new QGroupBox("Word && phrase replacements");
    auto *rep_lay = new QVBoxLayout(rep_box);
    filter_table_ = new QTableWidget(0, 2);
    filter_table_->setHorizontalHeaderLabels({"Find", "Replace With"});
    filter_table_->verticalHeader()->setVisible(false);
    filter_table_->verticalHeader()->setDefaultSectionSize(30);
    filter_table_->horizontalHeader()->setStretchLastSection(true);
    filter_table_->setMaximumHeight(120);
    filter_table_->setStyleSheet(PlexusUi::tableStyle());
    rep_lay->addWidget(filter_table_);
    auto *rb = new QHBoxLayout;
    auto *add_f = new QPushButton("Add rule");
    add_f->setIcon(PlexusIcons::make(PlexusIcons::Kind::Plus, 12, PlexusUi::tokens().text));
    add_f->setFixedHeight(26);
    add_f->setStyleSheet(PlexusUi::compactActionButtonStyle());
    auto *rem_f = new QPushButton("Remove");
    rem_f->setIcon(PlexusIcons::make(PlexusIcons::Kind::Trash, 12, PlexusUi::tokens().text));
    rem_f->setFixedHeight(26);
    rem_f->setStyleSheet(PlexusUi::compactActionButtonStyle());
    rb->addWidget(add_f);
    rb->addWidget(rem_f);
    rb->addStretch();
    rep_lay->addLayout(rb);
    lay->addWidget(rep_box);

    connect(add_f, &QPushButton::clicked, this, [this] {
        const int r = filter_table_->rowCount();
        filter_table_->insertRow(r);
        filter_table_->setItem(r, 0, new QTableWidgetItem(""));
        filter_table_->setItem(r, 1, new QTableWidgetItem(""));
        filter_table_->editItem(filter_table_->item(r, 0));
    });
    connect(rem_f, &QPushButton::clicked, this, [this] {
        const int r = filter_table_->currentRow();
        if (r >= 0) filter_table_->removeRow(r);
    });

    // Custom vocabulary (used by BOTH Parakeet fuzzy matcher and Whisper prompts!)
    auto *voc_box = new QGroupBox("Custom vocabulary && names");
    auto *voc_lay = new QVBoxLayout(voc_box);
    vocab_edit_ = new QPlainTextEdit;
    vocab_edit_->setMaximumHeight(85);
    vocab_edit_->setPlaceholderText("One name, game term, or handle per line (e.g. MarekCodex, Plexus Forge). Works for both Parakeet fuzzy-fix and Whisper prompts.");
    voc_lay->addWidget(vocab_edit_);
    lay->addWidget(voc_box);

    auto *style_form = make_form();
    text_case_combo_ = new QComboBox;
    text_case_combo_->addItem("Normal", "Normal");
    text_case_combo_->addItem("ALL CAPS (broadcast style)", "Uppercase");
    text_case_combo_->addItem("lowercase", "Lowercase");
    configure_combo(text_case_combo_, 240);
    style_form->addRow("Capitalization:", text_case_combo_);
    lay->addLayout(style_form);

    nst_chk_ = new QCheckBox("Show non-speech event tags (e.g. [laughter], [music])");
    lay->addWidget(nst_chk_);

    // Profanity filter
    auto *pf_box = new QGroupBox("Profanity filter");
    auto *pf_lay = new QVBoxLayout(pf_box);
    profanity_chk_ = new QCheckBox("Enable profanity filter");
    pf_lay->addWidget(profanity_chk_);

    auto *pf_form = make_form();
    profanity_mode_combo_ = new QComboBox;
    profanity_mode_combo_->addItem("Full Replace", "FullReplace");
    profanity_mode_combo_->addItem("Asterisk (F***)", "Asterisk");
    profanity_mode_combo_->addItem("Cartoon (F@#$ing)", "Cartoon");
    profanity_mode_combo_->addItem("First-Dash (F---ing)", "FirstDash");
    profanity_mode_combo_->addItem("Random Symbols (F#%!ing)", "RandomSymbols");
    profanity_mode_combo_->setCurrentIndex(1);
    configure_combo(profanity_mode_combo_, 240);
    profanity_custom_edit_ = new QLineEdit("[REDACTED]");
    pf_form->addRow("Mode:", profanity_mode_combo_);
    pf_form->addRow("Custom replacement:", profanity_custom_edit_);
    pf_lay->addLayout(pf_form);

    profanity_words_list_ = new QListWidget;
    profanity_words_list_->setMaximumHeight(68);
    pf_lay->addWidget(new QLabel("Extra words to filter:"));
    pf_lay->addWidget(profanity_words_list_);

    auto *pb = new QHBoxLayout;
    profanity_add_btn_ = new QPushButton("Add word");
    profanity_add_btn_->setIcon(PlexusIcons::make(PlexusIcons::Kind::Plus, 12, PlexusUi::tokens().text));
    profanity_add_btn_->setFixedHeight(26);
    profanity_add_btn_->setStyleSheet(PlexusUi::compactActionButtonStyle());
    profanity_remove_btn_ = new QPushButton("Remove");
    profanity_remove_btn_->setIcon(PlexusIcons::make(PlexusIcons::Kind::Trash, 12, PlexusUi::tokens().text));
    profanity_remove_btn_->setFixedHeight(26);
    profanity_remove_btn_->setStyleSheet(PlexusUi::compactActionButtonStyle());
    pb->addWidget(profanity_add_btn_);
    pb->addWidget(profanity_remove_btn_);
    pb->addStretch();
    pf_lay->addLayout(pb);

    connect(profanity_chk_, &QCheckBox::toggled, this, [this](bool) { update_control_states(); });
    connect(profanity_add_btn_, &QPushButton::clicked, this, [this] {
        bool ok = false;
        const QString word = QInputDialog::getText(this, "Add word", "Word (4+ chars):", QLineEdit::Normal, "", &ok);
        if (ok && !word.trimmed().isEmpty()) profanity_words_list_->addItem(word.trimmed());
    });
    connect(profanity_remove_btn_, &QPushButton::clicked, this, [this] {
        for (auto *item : profanity_words_list_->selectedItems()) delete item;
    });

    lay->addWidget(pf_box);
    lay->addStretch();
    return w;
}

QWidget *SuiteSettingsDialog::make_advanced_page()
{
    auto *w = new QWidget;
    auto *lay = make_form(w);
    lay->setContentsMargins(20, 16, 20, 16);
    lay->setVerticalSpacing(12);

    vad_slider_ = new QSlider(Qt::Horizontal);
    vad_slider_->setRange(10, 90);
    vad_slider_->setValue(50);
    vad_label_ = new QLabel("0.50");
    auto *vw = new QHBoxLayout;
    vw->setContentsMargins(0, 0, 0, 0);
    vw->addWidget(vad_slider_, 1);
    vw->addWidget(vad_label_);
    connect(vad_slider_, &QSlider::valueChanged, this, [this](int v) {
        vad_label_->setText(QString::number(v / 100.0, 'f', 2));
    });

    nst_thold_spin_ = new QDoubleSpinBox;
    nst_thold_spin_->setRange(0.10, 0.95);
    nst_thold_spin_->setSingleStep(0.05);
    nst_thold_spin_->setValue(0.60);
    nst_thold_spin_->setMaximumWidth(110);

    cpu_threads_spin_ = new QSpinBox;
    cpu_threads_spin_->setRange(1, 16);
    cpu_threads_spin_->setValue(4);
    cpu_threads_spin_->setMaximumWidth(110);

    lay->addRow("VAD sensitivity:", vw);
    auto *vad_hint = new QLabel("Pure-Rust Earshot neural VAD (no ONNX Runtime DLL). Lower picks up softer speech; higher ignores background noise. Default 0.50.");
    vad_hint->setWordWrap(true);
    vad_hint->setStyleSheet(PlexusUi::mutedStyle());
    lay->addRow("", vad_hint);

    lay->addRow("No-speech threshold (Whisper):", nst_thold_spin_);
    lay->addRow("CPU threads:", cpu_threads_spin_);

    return w;
}

QWidget *SuiteSettingsDialog::make_about_page()
{
    const auto t = PlexusUi::tokens();
    auto *w = new QWidget;
    auto *outer = new QVBoxLayout(w);
    outer->setContentsMargins(20, 18, 20, 18);

    auto *card = new QFrame(w);
    card->setObjectName("capAboutCard");
    card->setFrameShape(QFrame::NoFrame);
    card->setAttribute(Qt::WA_StyledBackground, true);
    card->setStyleSheet(PlexusUi::cardFrameStyle("capAboutCard"));
    auto *lay = new QVBoxLayout(card);
    lay->setContentsMargins(18, 16, 18, 16);
    lay->setSpacing(10);

    auto *head = new QHBoxLayout;
    auto *title = new QLabel("OBS Captions Suite", card);
    title->setStyleSheet(QString("font-size: 17px; font-weight: 700; color: %1; background: transparent; border: none;")
                             .arg(PlexusUi::css(t.accent)));
    auto *pill = new QLabel(QString::fromUtf8("v1.1.2 \xc2\xb7 Plexus Forge"), card);
    pill->setStyleSheet(PlexusUi::pillStyle(t.accent));
    head->addWidget(title);
    head->addStretch();
    head->addWidget(pill);
    lay->addLayout(head);

    auto *desc = new QLabel(
        "Local live closed captions for OBS Studio 33+ powered by a pure-Rust pipeline "
        "and statically linked Parakeet TDT v3 / Whisper (Vulkan GPU + CPU fallback).\n\n"
        "Zero cloud API keys, zero ONNX Runtime, zero libcurl, zero Qt6Svg.",
        card);
    desc->setWordWrap(true);
    desc->setStyleSheet("background: transparent; border: none;");
    lay->addWidget(desc);

    auto *links = new QLabel(
        "<b>Built by MarekCodex (Plexus Forge) for the Codex Plexus community</b><br>"
        "<a href=\"https://marekcodex.tv\">marekcodex.tv</a> &middot; "
        "<a href=\"https://twitch.tv/marekcodex\">Twitch</a> &middot; "
        "<a href=\"https://ko-fi.com/marekcodex\">Ko-fi</a> &middot; "
        "<a href=\"https://github.com/Marek-Codex\">GitHub</a>",
        card);
    links->setOpenExternalLinks(true);
    links->setWordWrap(true);
    links->setStyleSheet("background: transparent; border: none;");
    lay->addWidget(links);

    outer->addWidget(card);
    outer->addStretch();
    return w;
}

void SuiteSettingsDialog::populate_sources(QComboBox *combo, int kind, const QString &preserve)
{
    if (!combo) return;
    EnumSourcesCtx ctx;
    ctx.kind = kind;
    obs_enum_sources(enum_sources_proc, &ctx);

    QCollator collator;
    collator.setCaseSensitivity(Qt::CaseInsensitive);
    std::sort(ctx.names.begin(), ctx.names.end(),
              [&collator](const QString &a, const QString &b) { return collator.compare(a, b) < 0; });

    combo->clear();
    combo->addItem("(none)");
    for (const QString &name : ctx.names) {
        combo->addItem(name);
    }
    if (!preserve.isEmpty() && preserve != "(none)" && combo->findText(preserve) < 0) {
        combo->addItem(preserve);
    }
}

void SuiteSettingsDialog::refresh_source_lists()
{
    auto restore = [this](QComboBox *cb, int kind) {
        const QString saved = cb->currentText();
        populate_sources(cb, kind, saved);
        const int idx = cb->findText(saved);
        if (idx >= 0) cb->setCurrentIndex(idx);
    };
    restore(audio_source_combo_, kSourceKindAudio);
    restore(mute_source_combo_, kSourceKindAudio);
    restore(legacy_src_combo_, kSourceKindText);
    for (int r = 0; r < aux_table_->rowCount(); ++r) {
        if (auto *cb = qobject_cast<QComboBox *>(aux_table_->cellWidget(r, 0))) {
            restore(cb, kSourceKindAudio);
        }
    }
}

void SuiteSettingsDialog::refresh_model_catalog()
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
    int sel = prev.isEmpty() ? 0 : model_combo_->findData(prev);
    model_combo_->setCurrentIndex(sel >= 0 ? sel : 0);
    model_combo_->blockSignals(false);
}

void SuiteSettingsDialog::update_model_actions()
{
    const QJsonObject meta = model_combo_->currentData(Qt::UserRole + 1).toJsonObject();
    const QString id = model_combo_->currentData().toString();
    const bool dl = meta["downloaded"].toBool();
    const bool can_tr = meta["supports_translation"].toBool();

    model_summary_label_->setText(meta["summary"].toString());
    translate_chk_->setEnabled(can_tr);
    if (!can_tr) translate_chk_->setChecked(false);

    download_btn_->setVisible(!download_active_ && !dl);
    download_btn_->setEnabled(!download_active_ && !dl);
    cancel_btn_->setVisible(download_active_);
    redownload_btn_->setVisible(!download_active_ && dl);
    redownload_btn_->setEnabled(!download_active_ && dl);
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

void SuiteSettingsDialog::update_control_states()
{
    stream_sub_->setVisible(stream_chk_->isChecked());
    legacy_sub_->setVisible(legacy_txt_chk_->isChecked());
    youtube_sub_->setVisible(youtube_chk_->isChecked());
    transcript_sub_->setVisible(transcript_chk_->isChecked());
    live_file_sub_->setVisible(live_file_chk_->isChecked());
    live_file_lines_spin_->setEnabled(live_file_mode_combo_->currentData().toString() == "Overwrite");

    const bool mute_mode = gate_mode_combo_->currentData().toString() == "MuteSourceActive";
    mute_source_combo_->setEnabled(mute_mode);

    const bool pf = profanity_chk_->isChecked();
    profanity_mode_combo_->setEnabled(pf);
    profanity_custom_edit_->setEnabled(pf);
    profanity_words_list_->setEnabled(pf);
    profanity_add_btn_->setEnabled(pf);
    profanity_remove_btn_->setEnabled(pf);
}

void SuiteSettingsDialog::load_from_json(const QString &json_str)
{
    const QJsonObject o = QJsonDocument::fromJson(json_str.toUtf8()).object();

    captions_enabled_chk_->setChecked(o["captions_enabled"].toBool(true));
    const QString src = o["audio_source_name"].toString();
    populate_sources(audio_source_combo_, kSourceKindAudio, src);
    int i = audio_source_combo_->findText(src);
    audio_source_combo_->setCurrentIndex(i >= 0 ? i : 0);
    primary_label_edit_->setText(o["primary_label"].toString());
    i = gate_mode_combo_->findData(o["gate_mode"].toString("SourceUnmutedAndActive"));
    gate_mode_combo_->setCurrentIndex(i >= 0 ? i : 0);
    const QString mute_src = o["mute_source_name"].toString();
    populate_sources(mute_source_combo_, kSourceKindAudio, mute_src);
    i = mute_source_combo_->findText(mute_src);
    mute_source_combo_->setCurrentIndex(i >= 0 ? i : 0);

    aux_table_->setRowCount(0);
    for (const auto &av : o["aux_sources"].toArray()) {
        const QJsonObject ao = av.toObject();
        const int r = aux_table_->rowCount();
        aux_table_->insertRow(r);
        auto *cb = new QComboBox;
        configure_combo(cb, 260);
        cb->setStyleSheet("QComboBox { margin: 3px 4px; padding: 2px 8px; min-height: 24px; }");
        const QString aux_src = ao["source_name"].toString();
        populate_sources(cb, kSourceKindAudio, aux_src);
        const int si = cb->findText(aux_src);
        if (si >= 0) cb->setCurrentIndex(si);
        aux_table_->setCellWidget(r, 0, cb);
        aux_table_->setItem(r, 1, new QTableWidgetItem(ao["label"].toString()));
        auto *chk = new QCheckBox;
        chk->setChecked(ao["enabled"].toBool(true));
        auto *cw = new QWidget;
        auto *cl = new QHBoxLayout(cw);
        cl->addWidget(chk);
        cl->setAlignment(Qt::AlignCenter);
        cl->setContentsMargins(0, 0, 0, 0);
        aux_table_->setCellWidget(r, 2, cw);
    }

    refresh_model_catalog();
    const QString model_id = o["model_name"].toString("parakeet-tdt-0.6b-v3-q8_0");
    current_loaded_model_ = model_id;
    i = model_combo_->findData(model_id);
    if (i < 0) {
        model_combo_->addItem(model_id + " (legacy)", model_id);
        i = model_combo_->count() - 1;
    }
    model_combo_->setCurrentIndex(i);
    i = backend_combo_->findData(o["backend"].toString("Auto"));
    backend_combo_->setCurrentIndex(i >= 0 ? i : 0);
    i = language_combo_->findData(o["language"].toString("en"));
    language_combo_->setCurrentIndex(i >= 0 ? i : 0);

    const QString spd = o["response_speed"].toString("Balanced");
    const int sid = (spd == "Fast") ? 0 : (spd == "Accurate" ? 2 : 1);
    if (auto *btn = speed_group_->button(sid)) btn->setChecked(true);
    live_partials_chk_->setChecked(o["live_partials"].toBool(true));
    translate_chk_->setChecked(o["translate_to_english"].toBool(false));

    stream_chk_->setChecked(o["stream_enabled"].toBool(true));
    rec_captions_chk_->setChecked(o["recording_captions_enabled"].toBool(false));
    cea_lines_spin_->setValue(o["cea608_lines"].toInt(2));
    cea_linger_spin_->setValue(o["cea608_max_linger_sec"].toDouble(4.5));
    overlay_src_chk_->setChecked(o["overlay_source_enabled"].toBool(true));
    legacy_txt_chk_->setChecked(o["legacy_text_enabled"].toBool(false));
    const QString legacy_src = o["overlay_source_name"].toString();
    populate_sources(legacy_src_combo_, kSourceKindText, legacy_src);
    i = legacy_src_combo_->findText(legacy_src);
    legacy_src_combo_->setCurrentIndex(i >= 0 ? i : 0);
    legacy_lines_spin_->setValue(o["overlay_lines"].toInt(2));
    preview_chk_->setChecked(o["preview_enabled"].toBool(true));
    youtube_chk_->setChecked(o["youtube_enabled"].toBool(false));
    youtube_url_edit_->setText(o["youtube_url"].toString());
    transcript_chk_->setChecked(o["transcript_enabled"].toBool(false));
    i = transcript_fmt_combo_->findData(o["transcript_format"].toString("Srt"));
    transcript_fmt_combo_->setCurrentIndex(i >= 0 ? i : 0);
    transcript_folder_edit_->setText(o["transcript_folder"].toString());
    live_file_chk_->setChecked(o["live_txt_enabled"].toBool(false));
    i = live_file_mode_combo_->findData(o["live_txt_mode"].toString("Overwrite"));
    live_file_mode_combo_->setCurrentIndex(i >= 0 ? i : 0);
    live_file_lines_spin_->setValue(o["live_txt_lines"].toInt(2));
    live_file_edit_->setText(o["live_txt_path"].toString());

    filter_table_->setRowCount(0);
    for (const auto &fv : o["word_filters"].toArray()) {
        const QJsonObject fo = fv.toObject();
        const int r = filter_table_->rowCount();
        filter_table_->insertRow(r);
        filter_table_->setItem(r, 0, new QTableWidgetItem(fo["find"].toString()));
        filter_table_->setItem(r, 1, new QTableWidgetItem(fo["replace"].toString()));
    }
    vocab_edit_->setPlainText(o["vocabulary"].toString());
    i = text_case_combo_->findData(o["text_case"].toString("Normal"));
    text_case_combo_->setCurrentIndex(i >= 0 ? i : 0);
    nst_chk_->setChecked(o["show_nst"].toBool(false));

    const QJsonObject pf = o["profanity"].toObject();
    profanity_chk_->setChecked(pf["enabled"].toBool(false));
    i = profanity_mode_combo_->findData(pf["mode"].toString("Asterisk"));
    profanity_mode_combo_->setCurrentIndex(i >= 0 ? i : 1);
    profanity_custom_edit_->setText(pf["custom_replacement"].toString("[REDACTED]"));
    profanity_words_list_->clear();
    for (const auto &wv : pf["extra_words"].toArray()) {
        profanity_words_list_->addItem(wv.toString());
    }

    vad_slider_->setValue(qRound(o["vad_sensitivity"].toDouble(0.50) * 100.0));
    nst_thold_spin_->setValue(o["no_speech_thold"].toDouble(0.60));
    cpu_threads_spin_->setValue(o["cpu_threads"].toInt(4));

    update_model_actions();
    update_control_states();
}

QJsonObject SuiteSettingsDialog::gather_json() const
{
    QJsonObject o;
    o["version"] = 3;
    o["captions_enabled"] = captions_enabled_chk_->isChecked();
    o["audio_source_name"] = audio_source_combo_->currentText() == "(none)" ? "" : audio_source_combo_->currentText();
    o["primary_label"] = primary_label_edit_->text().trimmed();
    o["gate_mode"] = gate_mode_combo_->currentData().toString();
    o["mute_source_name"] = mute_source_combo_->currentText() == "(none)" ? "" : mute_source_combo_->currentText();

    QJsonArray aux;
    for (int r = 0; r < aux_table_->rowCount(); ++r) {
        auto *cb = qobject_cast<QComboBox *>(aux_table_->cellWidget(r, 0));
        auto *lbl = aux_table_->item(r, 1);
        auto *cw = aux_table_->cellWidget(r, 2);
        auto *chk = cw ? cw->findChild<QCheckBox *>() : nullptr;
        const QString name = (cb && cb->currentText() != "(none)") ? cb->currentText() : "";
        if (!name.isEmpty()) {
            aux.append(QJsonObject{
                {"source_name", name},
                {"label", lbl ? lbl->text().trimmed() : ""},
                {"enabled", chk ? chk->isChecked() : true},
            });
        }
    }
    o["aux_sources"] = aux;

    o["model_name"] = model_combo_->currentData().toString();
    o["backend"] = backend_combo_->currentData().toString();
    o["language"] = language_combo_->currentData().toString();
    const int sid = speed_group_->checkedId();
    o["response_speed"] = (sid == 0) ? "Fast" : (sid == 2 ? "Accurate" : "Balanced");
    o["live_partials"] = live_partials_chk_->isChecked();
    o["translate_to_english"] = translate_chk_->isEnabled() && translate_chk_->isChecked();

    o["stream_enabled"] = stream_chk_->isChecked();
    o["recording_captions_enabled"] = rec_captions_chk_->isChecked();
    o["cea608_lines"] = cea_lines_spin_->value();
    o["cea608_max_linger_sec"] = cea_linger_spin_->value();
    o["overlay_source_enabled"] = overlay_src_chk_->isChecked();
    o["legacy_text_enabled"] = legacy_txt_chk_->isChecked();
    o["overlay_source_name"] = legacy_src_combo_->currentText() == "(none)" ? "" : legacy_src_combo_->currentText();
    o["overlay_lines"] = legacy_lines_spin_->value();
    o["preview_enabled"] = preview_chk_->isChecked();
    o["youtube_enabled"] = youtube_chk_->isChecked();
    o["youtube_url"] = youtube_url_edit_->text().trimmed();
    o["transcript_enabled"] = transcript_chk_->isChecked();
    o["transcript_format"] = transcript_fmt_combo_->currentData().toString();
    o["transcript_folder"] = transcript_folder_edit_->text().trimmed();
    o["live_txt_enabled"] = live_file_chk_->isChecked();
    o["live_txt_mode"] = live_file_mode_combo_->currentData().toString();
    o["live_txt_lines"] = live_file_lines_spin_->value();
    o["live_txt_path"] = live_file_edit_->text().trimmed();

    QJsonArray filters;
    for (int r = 0; r < filter_table_->rowCount(); ++r) {
        const QString f = filter_table_->item(r, 0) ? filter_table_->item(r, 0)->text().trimmed() : "";
        const QString rep = filter_table_->item(r, 1) ? filter_table_->item(r, 1)->text() : "";
        if (!f.isEmpty()) filters.append(QJsonObject{{"find", f}, {"replace", rep}});
    }
    o["word_filters"] = filters;
    o["vocabulary"] = vocab_edit_->toPlainText();
    o["text_case"] = text_case_combo_->currentData().toString();
    o["show_nst"] = nst_chk_->isChecked();

    QJsonArray extra;
    for (int i = 0; i < profanity_words_list_->count(); ++i) {
        extra.append(profanity_words_list_->item(i)->text());
    }
    o["profanity"] = QJsonObject{
        {"enabled", profanity_chk_->isChecked()},
        {"mode", profanity_mode_combo_->currentData().toString()},
        {"custom_replacement", profanity_custom_edit_->text()},
        {"extra_words", extra},
    };

    o["vad_sensitivity"] = vad_slider_->value() / 100.0;
    o["no_speech_thold"] = nst_thold_spin_->value();
    o["cpu_threads"] = cpu_threads_spin_->value();
    return o;
}

void SuiteSettingsDialog::apply_settings_async(bool close_on_ok)
{
    if (apply_in_flight_ || download_active_) return;
    apply_in_flight_ = true;
    set_feedback("Loading model & applying settings...", true);

    const QString payload = QString::fromUtf8(QJsonDocument(gather_json()).toJson(QJsonDocument::Compact));
    const QString target_model = model_combo_->currentData().toString();
    QPointer<SuiteSettingsDialog> guard(this);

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

void SuiteSettingsDialog::reset_to_defaults()
{
    load_from_json(take_rust_string(captions_suite_get_defaults_json()));
    set_feedback("Defaults restored. Click Apply to save.", true);
}

void SuiteSettingsDialog::apply_status_json(const QString &status_json)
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

void SuiteSettingsDialog::apply_download_json(const QString &download_json)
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
        set_feedback(d["message"].toString(), ok);
        model_status_label_->setText(d["message"].toString());
        if (ok) apply_settings_async(false);
    }
    update_model_actions();
}

void SuiteSettingsDialog::set_feedback(const QString &text, bool healthy)
{
    const auto t = PlexusUi::tokens();
    feedback_label_->setText(text);
    feedback_label_->setStyleSheet(QString("color: %1; font-size: 11px;")
                                       .arg(PlexusUi::css(healthy ? t.accent : t.warn)));
}
