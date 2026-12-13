-- 0001_init.sql
-- Схема vision: журнал обработки кадров, камеры, ключи, модели, аудит.
-- Ограничения:
--   идентификатор события назначается до записи,
--          уникальна пара «событие + номер попытки».
--   камеру с журналом нельзя удалить, только деактивировать.
--   в api_keys только SHA-256 хеш и префикс, открытый ключ не хранится.
--   изображения только для сбойных кадров и отобранных примеров.

CREATE TABLE cameras (
    id              BIGSERIAL PRIMARY KEY,
    external_id     TEXT NOT NULL UNIQUE,          -- идентификатор из конфигурации
    kind            TEXT NOT NULL CHECK (kind IN ('rtsp', 'gige')),
    display_name    TEXT NOT NULL DEFAULT '',
    part_type       TEXT NOT NULL DEFAULT '',      -- тип детали (если задан)
    calibration     JSONB NOT NULL DEFAULT '{}'::jsonb,
    settings_version INTEGER NOT NULL DEFAULT 1,   -- optimistic locking
    active          BOOLEAN NOT NULL DEFAULT TRUE, -- деактивация вместо удаления
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE scan_events (
    id              BIGSERIAL PRIMARY KEY,         -- назначается до записи
    camera_id       BIGINT NOT NULL REFERENCES cameras(id),
    frame_index     BIGINT NOT NULL,               -- порядковый номер кадра камеры
    captured_at     TIMESTAMPTZ NOT NULL,          -- время получения кадра
    state           TEXT NOT NULL CHECK (state IN (
                        'blurred',
                        'no_candidate',
                        'invalid_geometry',
                        'recovery_pending',
                        'decoded',
                        'decoded_after_recovery',
                        'unreadable',
                        'recovery_timeout',
                        'error'
                    )),
    corners         JSONB,                          -- четыре угла в координатах кадра
    code            TEXT,                           -- содержимое кода при успехе
    code_encoding   TEXT CHECK (code_encoding IN ('utf8', 'hex', 'base64')),
    model_version   INTEGER,                        -- версия модели на момент обработки
    settings_version INTEGER,                       -- версия настроек на момент обработки
    recovery_request_id TEXT,                       -- идентификатор запроса восстановления
    duration_ms     INTEGER,                        -- время обработки кадра
    image_path      TEXT,                           -- путь к изображению (только сбойные кадры)
    error_message   TEXT,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (camera_id, frame_index, state)
);

CREATE INDEX idx_scan_events_camera_time ON scan_events (camera_id, captured_at);
CREATE INDEX idx_scan_events_state ON scan_events (state);

CREATE TABLE decode_attempts (
    id              BIGSERIAL PRIMARY KEY,
    event_id        BIGINT NOT NULL REFERENCES scan_events(id),
    attempt_number  INTEGER NOT NULL,               -- порядковый номер попытки
    transform       TEXT NOT NULL,                  -- преобразование: original, rotate90, ...
    success         BOOLEAN NOT NULL,
    duration_ms     INTEGER NOT NULL,
    error_message   TEXT,
    UNIQUE (event_id, attempt_number)               -- пара «событие + номер попытки»
);

CREATE TABLE camera_health (
    camera_id       BIGINT NOT NULL REFERENCES cameras(id),
    checked_at      TIMESTAMPTZ NOT NULL,
    reachable       BOOLEAN NOT NULL,
    reason          TEXT,
    PRIMARY KEY (camera_id, checked_at)
);

CREATE TABLE settings_audit (
    id              BIGSERIAL PRIMARY KEY,
    object          TEXT NOT NULL,                  -- объект: camera, detection, ...
    object_id       BIGINT,
    key_prefix      TEXT,                           -- префикс ключа, которым выполнено изменение
    old_value       JSONB NOT NULL,
    new_value       JSONB NOT NULL,
    changed_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE api_keys (
    id              BIGSERIAL PRIMARY KEY,
    key_prefix      CHAR(8) NOT NULL,               -- первые символы для отображения
    key_hash        CHAR(64) NOT NULL,              -- SHA-256 хеш, открытый ключ не хранится
    role            TEXT NOT NULL CHECK (role IN ('operator', 'engineer', 'admin')),
    owner_label     TEXT NOT NULL DEFAULT '',       -- рабочее место или сотрудник
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at      TIMESTAMPTZ,
    revoked_at      TIMESTAMPTZ,
    last_used_at    TIMESTAMPTZ
);

CREATE UNIQUE INDEX idx_api_keys_hash ON api_keys (key_hash);

-- Область действия ключа: камеры, доступные по ключу.
-- Пустая связь при режиме «все камеры» означает отсутствие доступа.
CREATE TABLE camera_keys (
    key_id          BIGINT NOT NULL REFERENCES api_keys(id),
    camera_id       BIGINT NOT NULL REFERENCES cameras(id),
    PRIMARY KEY (key_id, camera_id)
);

CREATE TABLE model_versions (
    id              BIGSERIAL PRIMARY KEY,
    version         INTEGER NOT NULL UNIQUE,
    checksum        TEXT NOT NULL,                  -- контрольная сумма файла
    file_path       TEXT NOT NULL,
    input_shape     TEXT NOT NULL,                  -- форма входа
    output_shape    TEXT NOT NULL,                  -- форма выхода
    published_at    TIMESTAMPTZ,                    -- NULL — не опубликована
    published_by    CHAR(8),                        -- префикс ключа администратора
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE diagnostic_files (
    id              BIGSERIAL PRIMARY KEY,
    path            TEXT NOT NULL,
    checksum        TEXT NOT NULL,
    retention_days  INTEGER NOT NULL DEFAULT 30,    -- политика
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Запросы на дообучение от инженера: не запускают обучение в сервисе.
CREATE TABLE retrain_requests (
    id              BIGSERIAL PRIMARY KEY,
    event_ids       BIGINT[] NOT NULL,              -- отобранные события
    requested_by    CHAR(8) NOT NULL,               -- префикс ключа инженера
    comment         TEXT NOT NULL DEFAULT '',
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    fulfilled_at    TIMESTAMPTZ
);