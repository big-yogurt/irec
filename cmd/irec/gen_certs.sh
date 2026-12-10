#!/bin/sh
set -eu

mkdir -p certs
openssl req -x509 -newkey rsa:2048 -nodes -days 3650 \
    -keyout certs/server.key \
    -out certs/server.crt \
    -subj "/CN=irec" \
    -addext "subjectAltName=DNS:localhost,IP:127.0.0.1"
chmod 600 certs/server.key
