#pragma once
#include <QBuffer>
#include <QJsonArray>
#include <QJsonObject>
#include <QPainter>
#include <QDateTime>

namespace MonitorFixture
{
inline QString jpeg(const QImage &image)
{
    QBuffer buffer;
    buffer.open(QIODevice::WriteOnly);
    image.save(&buffer, "JPEG", 92);
    return QString::fromLatin1(buffer.data().toBase64());
}

// Generated ECC200 test symbol IREC-01. The fixture has no dependency on camera files.
inline QJsonObject frame()
{
    const int bits[] = {10922, 11791, 10392, 11977, 15212, 8329, 9990,
                        9259,  11000, 14323, 14822, 15537, 9604, 16383};
    QImage clean(160, 160, QImage::Format_RGB32);
    clean.fill(Qt::white);
    QPainter draw(&clean);
    for (int y = 0; y < 14; ++y)
        for (int x = 0; x < 14; ++x)
            if (bits[y] & (8192 >> x)) draw.fillRect((x + 1) * 10, (y + 1) * 10, 10, 10, Qt::black);
    draw.end();
    auto crop = clean.scaled(48, 48, Qt::IgnoreAspectRatio, Qt::SmoothTransformation)
                    .scaled(160, 160, Qt::IgnoreAspectRatio, Qt::SmoothTransformation);
    QPainter damage(&crop);
    damage.fillRect(56, 76, 45, 11, QColor(200, 200, 200, 180));
    damage.end();
    QImage scene(960, 600, QImage::Format_RGB32);
    scene.fill(QColor("#474b51"));
    QPainter p(&scene);
    p.setRenderHint(QPainter::Antialiasing);
    p.translate(480, 300);
    p.rotate(-12);
    QLinearGradient metal(-360, -200, 250, 230);
    metal.setColorAt(0, QColor("#878788"));
    metal.setColorAt(0.55, QColor("#ededed"));
    metal.setColorAt(1, QColor("#9b9b9b"));
    p.setBrush(metal);
    p.setPen(QPen(QColor("#292929"), 8));
    p.drawRoundedRect(-340, -196, 680, 392, 46, 46);
    p.setBrush(QColor("#404040"));
    p.setPen(QPen(QColor("#909090"), 10));
    for (int x : {-276, 276})
        for (int y : {-131, 131})
            p.drawEllipse(QPoint(x, y), 27, 27);
    p.drawImage(QRect(-144, -144, 288, 288), crop);
    const auto point = [&](int x, int y) {
        const auto v = p.transform().map(QPoint(x, y));
        return QJsonArray{v.x(), v.y()};
    };
    QJsonObject corners{
        {"tl", point(-126, -126)}, {"tr", point(126, -126)}, {"br", point(126, 126)}, {"bl", point(-126, 126)}};
    p.end();
    QJsonObject timing{{"prepare_us", 3210}, {"detect_us", 21430}, {"rectify_us", 920},
                       {"decode_us", 10400}, {"rpc_us", 86500},    {"reread_us", 2890}};
    QJsonObject mark{{"index", 48},
                     {"slot", 0},
                     {"state", "decoded_after_recovery"},
                     {"confidence", 0.938},
                     {"corners", corners},
                     {"code", "IREC-01"},
                     {"crop", jpeg(crop)},
                     {"restored", jpeg(clean)},
                     {"timings", timing}};
    return {{"available", true}, {"image", jpeg(scene)},
            {"width", 960},      {"height", 600},
            {"index", 48},       {"marks", QJsonArray{mark}},
            {"recovery", mark},  {"mode", "hot"},
            {"fps", 9.7},        {"captured_at", QDateTime::currentMSecsSinceEpoch()}};
}
} // namespace MonitorFixture
