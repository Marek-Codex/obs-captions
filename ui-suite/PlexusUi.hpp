#pragma once

#include <QApplication>
#include <QColor>
#include <QPalette>
#include <QString>

namespace PlexusUi {

struct Tokens {
    bool dark = true;
    QColor surface, sunken, hover, line, lineStrong;
    QColor text, muted, faint;
    QColor accent, onAccent;
    QColor ok, warn, err;
};

inline QColor mix(const QColor &a, const QColor &b, qreal t)
{
    const qreal u = 1.0 - t;
    return QColor::fromRgbF(
        a.redF() * u + b.redF() * t,
        a.greenF() * u + b.greenF() * t,
        a.blueF() * u + b.blueF() * t);
}

inline QString css(const QColor &c) { return c.name(QColor::HexRgb); }

inline Tokens tokens()
{
    const QPalette p = qApp ? qApp->palette() : QPalette();
    const QColor window = p.color(QPalette::Window);
    const QColor text = p.color(QPalette::WindowText);

    Tokens t;
    t.dark = window.lightness() < 128;
    t.surface = window;
    t.sunken = mix(window, QColor(0, 0, 0), t.dark ? 0.24 : 0.05);
    t.hover = mix(window, text, t.dark ? 0.10 : 0.08);
    t.line = mix(window, text, t.dark ? 0.18 : 0.22);
    t.lineStrong = mix(window, text, t.dark ? 0.34 : 0.38);
    t.text = text;
    t.muted = mix(text, window, 0.38);
    t.faint = mix(text, window, 0.56);

    // Plexus Forge palette
    t.accent = t.dark ? QColor("#3CA0FF") : QColor("#0F62C4");
    t.onAccent = t.dark ? QColor("#0C2745") : QColor("#FFFFFF");
    t.ok = t.dark ? QColor("#47D7B2") : QColor("#0E8F73");
    t.warn = t.dark ? QColor("#E9A93F") : QColor("#96600A");
    t.err = t.dark ? QColor("#F06B6B") : QColor("#B92B2B");
    return t;
}

inline QString mutedStyle(int px = 11)
{
    return QString("color: %1; font-size: %2px;").arg(css(tokens().muted)).arg(px);
}

inline QString navListStyle()
{
    const Tokens t = tokens();
    return QString(
               "QListWidget { background: %1; border: none; border-right: 1px solid %2; padding: 8px 0 0 0; }"
               "QListWidget::item { padding: 9px 12px; color: %3; border-radius: 4px; margin: 1px 6px; font-size: 12px; }"
               "QListWidget::item:selected { background: %4; color: %5; font-weight: bold; }"
               "QListWidget::item:hover:!selected { background: %6; color: %7; }")
        .arg(css(t.sunken), css(t.line), css(t.muted), css(t.accent), css(t.onAccent), css(t.hover), css(t.text));
}

inline QString accentButtonStyle()
{
    const Tokens t = tokens();
    return QString(
               "QPushButton { background-color: %1; color: %2; font-weight: bold; border-radius: 4px; padding: 5px 18px; border: none; }"
               "QPushButton:hover { background-color: %3; }"
               "QPushButton:disabled { background-color: %4; color: %5; }")
        .arg(css(t.accent), css(t.onAccent), css(t.accent.lighter(115)), css(t.hover), css(t.faint));
}

inline QString linkButtonStyle()
{
    const Tokens t = tokens();
    return QString(
               "QPushButton { color: %1; background: transparent; border: none; padding: 4px 8px; }"
               "QPushButton:hover { color: %2; text-decoration: underline; }")
        .arg(css(t.accent), css(t.accent.lighter(125)));
}

inline QString iconButtonStyle()
{
    const Tokens t = tokens();
    return QString(
               "QPushButton { background: transparent; border: 1px solid transparent; border-radius: 3px; padding: 2px 5px; }"
               "QPushButton:hover { background: %1; border-color: %2; }")
        .arg(css(t.hover), css(t.line));
}

} // namespace PlexusUi
