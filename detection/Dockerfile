# Многоступенчатая сборка: cargo build в staging, рантайм-образ только с бинарником.
# ВАЖНО: рантайм-образ должен иметь ту же версию GLIBC, что и сборочный.
# rust:1.98 (trixie) даёт GLIBC 2.41, поэтому рантайм — тоже trixie-slim.
FROM rust:1.98 AS build

WORKDIR /app

# Кэшируем зависимости отдельно от кода.
COPY Cargo.toml Cargo.lock build.rs ./
RUN cargo fetch

# build.rs генерирует proto-код (tonic-build) и нужен на каждом билде.
COPY src ./src
COPY proto ./proto
COPY docs/openapi.json ./docs/openapi.json
COPY migrations ./migrations
RUN cargo build --release

FROM debian:trixie-slim

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    libssl3 ffmpeg v4l-utils postgresql-client python3 \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app

COPY --from=build /app/target/release/rdm-vision /app/rdm-vision
COPY migrations /app/migrations
COPY scripts /app/scripts
COPY config.example.json /app/config.example.json

# Каталог данных для локального журнала и диагностических файлов.
RUN mkdir -p /data

EXPOSE 8080

ENTRYPOINT ["/app/rdm-vision"]
CMD ["/app/config.example.json"]