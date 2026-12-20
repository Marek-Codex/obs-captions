#pragma once

#include <QButtonGroup>
#include <QCheckBox>
#include <QComboBox>
#include <QDialog>
#include <QDoubleSpinBox>
#include <QJsonObject>
#include <QLabel>
#include <QLineEdit>
#include <QListWidget>
#include <QPlainTextEdit>
#include <QProgressBar>
#include <QPushButton>
#include <QShowEvent>
#include <QSlider>
#include <QSpinBox>
#include <QTableWidget>

class SuiteSettingsDialog : public QDialog {
    Q_OBJECT
public:
    explicit SuiteSettingsDialog(QWidget *parent = nullptr);

    void load_from_json(const QString &json_str);
    void apply_status_json(const QString &status_json);
    void apply_download_json(const QString &download_json);

protected:
    void showEvent(QShowEvent *event) override;

private:
    void build_ui();
    QWidget *make_audio_page();
    QWidget *make_model_page();
    QWidget *make_outputs_page();
    QWidget *make_filters_page();
    QWidget *make_advanced_page();
    QWidget *make_about_page();

    void populate_sources(QComboBox *combo, int kind, const QString &preserve = {});
    void refresh_source_lists();
    void refresh_model_catalog();
    void update_model_actions();
    void update_control_states();
    void set_feedback(const QString &text, bool healthy);

    QJsonObject gather_json() const;
    void apply_settings_async(bool close_on_ok);
    void reset_to_defaults();

    // Audio page
    QCheckBox *captions_enabled_chk_ = nullptr;
    QComboBox *audio_source_combo_ = nullptr;
    QLineEdit *primary_label_edit_ = nullptr;
    QComboBox *gate_mode_combo_ = nullptr;
    QComboBox *mute_source_combo_ = nullptr;
    QTableWidget *aux_table_ = nullptr;
    QPushButton *aux_add_btn_ = nullptr;
    QPushButton *aux_remove_btn_ = nullptr;

    // Model & Engine page
    QComboBox *model_combo_ = nullptr;
    QLabel *model_summary_label_ = nullptr;
    QComboBox *language_combo_ = nullptr;
    QComboBox *backend_combo_ = nullptr;
    QPushButton *download_btn_ = nullptr;
    QPushButton *cancel_btn_ = nullptr;
    QPushButton *redownload_btn_ = nullptr;
    QPushButton *delete_btn_ = nullptr;
    QPushButton *open_folder_btn_ = nullptr;
    QProgressBar *download_progress_ = nullptr;
    QLabel *model_status_label_ = nullptr;
    QLabel *active_device_label_ = nullptr;
    QButtonGroup *speed_group_ = nullptr;
    QCheckBox *live_partials_chk_ = nullptr;
    QCheckBox *translate_chk_ = nullptr;

    // Outputs page
    QCheckBox *stream_chk_ = nullptr;
    QWidget *stream_sub_ = nullptr;
    QCheckBox *rec_captions_chk_ = nullptr;
    QSpinBox *cea_lines_spin_ = nullptr;
    QDoubleSpinBox *cea_linger_spin_ = nullptr;
    QCheckBox *overlay_src_chk_ = nullptr;
    QCheckBox *legacy_txt_chk_ = nullptr;
    QWidget *legacy_sub_ = nullptr;
    QComboBox *legacy_src_combo_ = nullptr;
    QSpinBox *legacy_lines_spin_ = nullptr;
    QCheckBox *preview_chk_ = nullptr;
    QCheckBox *youtube_chk_ = nullptr;
    QWidget *youtube_sub_ = nullptr;
    QLineEdit *youtube_url_edit_ = nullptr;
    QCheckBox *transcript_chk_ = nullptr;
    QWidget *transcript_sub_ = nullptr;
    QComboBox *transcript_fmt_combo_ = nullptr;
    QLineEdit *transcript_folder_edit_ = nullptr;
    QCheckBox *live_file_chk_ = nullptr;
    QWidget *live_file_sub_ = nullptr;
    QLineEdit *live_file_edit_ = nullptr;
    QComboBox *live_file_mode_combo_ = nullptr;
    QSpinBox *live_file_lines_spin_ = nullptr;

    // Text & Filters page
    QTableWidget *filter_table_ = nullptr;
    QPlainTextEdit *vocab_edit_ = nullptr;
    QComboBox *text_case_combo_ = nullptr;
    QCheckBox *nst_chk_ = nullptr;
    QCheckBox *profanity_chk_ = nullptr;
    QComboBox *profanity_mode_combo_ = nullptr;
    QLineEdit *profanity_custom_edit_ = nullptr;
    QListWidget *profanity_words_list_ = nullptr;
    QPushButton *profanity_add_btn_ = nullptr;
    QPushButton *profanity_remove_btn_ = nullptr;

    // Advanced page
    QSlider *vad_slider_ = nullptr;
    QLabel *vad_label_ = nullptr;
    QDoubleSpinBox *nst_thold_spin_ = nullptr;
    QSpinBox *cpu_threads_spin_ = nullptr;

    // Footer & state
    QLabel *feedback_label_ = nullptr;
    bool download_active_ = false;
    bool apply_in_flight_ = false;
    QString current_loaded_model_;
    bool model_loaded_ = false;
};
