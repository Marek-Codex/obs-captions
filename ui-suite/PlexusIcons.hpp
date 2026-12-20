#pragma once

#include <QColor>
#include <QIcon>
#include <QPainter>
#include <QPainterPath>
#include <QPixmap>

// Pure QPainter vector icons — zero Qt6Svg.dll runtime dependency.
namespace PlexusIcons {

enum class Kind {
    Download,
    Refresh,
    Trash,
    Plus,
    Folder,
    Reset,
    Gear,
    Pause,
    Play,
    Cancel,
};

inline QIcon make(Kind kind, int px, const QColor &color)
{
    const qreal dpr = 2.0;
    QPixmap pm(qRound(px * dpr), qRound(px * dpr));
    pm.setDevicePixelRatio(dpr);
    pm.fill(Qt::transparent);

    QPainter p(&pm);
    p.setRenderHint(QPainter::Antialiasing, true);
    const qreal s = static_cast<qreal>(px);
    QPen pen(color, 1.5, Qt::SolidLine, Qt::RoundCap, Qt::RoundJoin);
    p.setPen(pen);
    p.setBrush(Qt::NoBrush);

    switch (kind) {
    case Kind::Download: {
        p.drawLine(QPointF(s * 0.5, s * 0.16), QPointF(s * 0.5, s * 0.66));
        QPainterPath arrow;
        arrow.moveTo(s * 0.30, s * 0.48);
        arrow.lineTo(s * 0.50, s * 0.68);
        arrow.lineTo(s * 0.70, s * 0.48);
        p.drawPath(arrow);
        p.drawLine(QPointF(s * 0.20, s * 0.84), QPointF(s * 0.80, s * 0.84));
        break;
    }
    case Kind::Refresh: {
        p.drawArc(QRectF(s * 0.18, s * 0.18, s * 0.64, s * 0.64), 35 * 16, 295 * 16);
        QPainterPath head;
        head.moveTo(s * 0.72, s * 0.16);
        head.lineTo(s * 0.78, s * 0.34);
        head.lineTo(s * 0.60, s * 0.33);
        p.drawPath(head);
        break;
    }
    case Kind::Trash: {
        p.drawLine(QPointF(s * 0.20, s * 0.28), QPointF(s * 0.80, s * 0.28));
        p.drawLine(QPointF(s * 0.40, s * 0.16), QPointF(s * 0.60, s * 0.16));
        QPainterPath body;
        body.moveTo(s * 0.28, s * 0.28);
        body.lineTo(s * 0.32, s * 0.84);
        body.lineTo(s * 0.68, s * 0.84);
        body.lineTo(s * 0.72, s * 0.28);
        p.drawPath(body);
        break;
    }
    case Kind::Plus: {
        p.drawLine(QPointF(s * 0.5, s * 0.20), QPointF(s * 0.5, s * 0.80));
        p.drawLine(QPointF(s * 0.20, s * 0.5), QPointF(s * 0.80, s * 0.5));
        break;
    }
    case Kind::Folder: {
        QPainterPath f;
        f.moveTo(s * 0.14, s * 0.32);
        f.lineTo(s * 0.40, s * 0.32);
        f.lineTo(s * 0.48, s * 0.40);
        f.lineTo(s * 0.86, s * 0.40);
        f.lineTo(s * 0.86, s * 0.80);
        f.lineTo(s * 0.14, s * 0.80);
        f.closeSubpath();
        p.drawPath(f);
        break;
    }
    case Kind::Reset: {
        p.drawArc(QRectF(s * 0.20, s * 0.20, s * 0.60, s * 0.60), 150 * 16, -260 * 16);
        QPainterPath head;
        head.moveTo(s * 0.16, s * 0.24);
        head.lineTo(s * 0.22, s * 0.44);
        head.lineTo(s * 0.40, s * 0.36);
        p.drawPath(head);
        break;
    }
    case Kind::Gear: {
        p.drawEllipse(QPointF(s * 0.5, s * 0.5), s * 0.17, s * 0.17);
        p.drawEllipse(QPointF(s * 0.5, s * 0.5), s * 0.31, s * 0.31);
        for (int i = 0; i < 4; ++i) {
            p.save();
            p.translate(s * 0.5, s * 0.5);
            p.rotate(i * 45.0);
            p.drawLine(QPointF(0, -s * 0.41), QPointF(0, -s * 0.31));
            p.drawLine(QPointF(0, s * 0.31), QPointF(0, s * 0.41));
            p.restore();
        }
        break;
    }
    case Kind::Pause: {
        p.setPen(Qt::NoPen);
        p.setBrush(color);
        p.drawRoundedRect(QRectF(s * 0.26, s * 0.20, s * 0.18, s * 0.60), 1.5, 1.5);
        p.drawRoundedRect(QRectF(s * 0.56, s * 0.20, s * 0.18, s * 0.60), 1.5, 1.5);
        break;
    }
    case Kind::Play: {
        p.setPen(Qt::NoPen);
        p.setBrush(color);
        QPainterPath tri;
        tri.moveTo(s * 0.30, s * 0.20);
        tri.lineTo(s * 0.80, s * 0.50);
        tri.lineTo(s * 0.30, s * 0.80);
        tri.closeSubpath();
        p.drawPath(tri);
        break;
    }
    case Kind::Cancel: {
        p.drawLine(QPointF(s * 0.24, s * 0.24), QPointF(s * 0.76, s * 0.76));
        p.drawLine(QPointF(s * 0.76, s * 0.24), QPointF(s * 0.24, s * 0.76));
        break;
    }
    }

    return QIcon(pm);
}

} // namespace PlexusIcons
