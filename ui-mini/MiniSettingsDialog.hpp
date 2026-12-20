#pragma once

#include <QCheckBox>
#include <QComboBox>
#include <QDialog>
#include <QJsonObject>
#include <QLabel>
#include <QLineEdit>
#include <QProgressBar>
#include <QPushButton>
#include <QShowEvent>

class MiniSettingsDialog : public QDialog {
    Q_OBJECT
public:
    explicit MiniSettingsDialog(QWidget *parent = nullptr);

    void load_from_json(const QString &json_str);
    void apply_status_json(const QString &status_json);
    void apply_download_json(const QString &download_json);

protected:
    void showEvent(QShowEvent *event) override;

private:
    void build_ui();
    void populate_audio_sources(QComboBox *combo, const QString &preserve = {});
    void refresh_source_lists();
    void refresh_model_catalog();
    void update_model_actions();
    void set_feedback(const QString &text, bool healthy);

    QJsonObject gather_json() const;
    void apply_settings_async(bool close_on_ok);

    // Core Mini controls
    QCheckBox *captions_enabled_chk_ = nullptr;
    QComboBox *audio_source_combo_ = nullptr;
    QComboBox *secondary_source_combo_ = nullptr;
    QLineEdit *secondary_label_edit_ = nullptr;

    // Model block
    QComboBox *model_combo_ = nullptr;
    QLabel *model_summary_label_ = nullptr;
    QPushButton *download_btn_ = nullptr;
    QPushButton *cancel_btn_ = nullptr;
    QPushButton *delete_btn_ = nullptr;
    QPushButton *open_folder_btn_ = nullptr;
    QProgressBar *download_progress_ = nullptr;
    QLabel *model_status_label_ = nullptr;
    QLabel *active_device_label_ = nullptr;

    QComboBox *language_combo_ = nullptr;

    // Outputs
    QCheckBox *stream_chk_ = nullptr;
    QCheckBox *overlay_src_chk_ = nullptr;
    QCheckBox *preview_chk_ = nullptr;

    // Footer & state
    QLabel *feedback_label_ = nullptr;
    bool download_active_ = false;
    bool apply_in_flight_ = false;
    QString current_loaded_model_;
    bool model_loaded_ = false;
};
