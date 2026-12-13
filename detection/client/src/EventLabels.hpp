#pragma once

#include <QHash>
#include <QString>

inline QString eventLabel(const QString &state)
{
    static const QHash<QString, QString> labels {
        {"blurred", "Смазанный кадр"}, {"no_candidate", "Кандидат не найден"},
        {"invalid_geometry", "Геометрия непригодна"}, {"recovery_pending", "Восстанавливается"},
        {"decoded", "Прочитан"}, {"decoded_after_recovery", "Прочитан после восстановления"},
        {"unreadable", "Не прочитан"}, {"recovery_timeout", "Время восстановления истекло"},
        {"error", "Ошибка обработки"},
    };
    return labels.value(state, state);
}

inline QString attemptLabel(const QString &transform)
{
    static const QHash<QString, QString> labels {
        {"original", "Исходное изображение"}, {"contrast", "Усиление контраста"},
        {"binarize", "Бинаризация"}, {"downscale", "Уменьшение вдвое"},
        {"rotate90", "Поворот на 90°"}, {"rotate180", "Поворот на 180°"},
        {"rotate270", "Поворот на 270°"}, {"tight_crop", "Удаление фона вокруг кода"},
        {"local_threshold", "Локальная бинаризация"},
    };
    static const QString original = "unrefined_";
    if (transform.startsWith(original))
    {
        const auto key = transform.mid(original.size());
        return QString("Исходные углы · %1").arg(labels.value(key, key));
    }
    static const QString prefix = "recovered_";
    const bool recovered = transform.startsWith(prefix);
    const auto key = recovered ? transform.mid(prefix.size()) : transform;
    const auto label = labels.value(key, key);
    return recovered ? QString("После восстановления · %1").arg(label) : label;
}
