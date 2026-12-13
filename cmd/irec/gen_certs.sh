#!/bin/sh
set -eu
umask 077

cert_dir="${IREC_CERT_DIR:-certs}"
mkdir -p "$cert_dir"
staging=$(mktemp -d)
trap 'rm -rf -- "$staging"' EXIT

openssl req -x509 -newkey rsa:2048 -nodes -days 3650 \
    -keyout "$staging/ca.key" -out "$staging/ca.crt" -subj "/CN=irec demo CA" \
    -addext "basicConstraints=critical,CA:TRUE" \
    -addext "keyUsage=critical,keyCertSign,cRLSign"
openssl req -new -newkey rsa:2048 -nodes -keyout "$staging/server.key" \
    -out "$staging/server.csr" -subj "/CN=recovery"
cat > "$staging/server.ext" <<'EOF'
basicConstraints=critical,CA:FALSE
keyUsage=critical,digitalSignature,keyEncipherment
extendedKeyUsage=serverAuth
subjectAltName=DNS:recovery,DNS:localhost,IP:127.0.0.1
EOF
openssl x509 -req -in "$staging/server.csr" -days 365 \
    -CA "$staging/ca.crt" -CAkey "$staging/ca.key" -CAcreateserial \
    -extfile "$staging/server.ext" -out "$staging/server.crt"

install -m 644 "$staging/ca.crt" "$staging/server.crt" "$cert_dir"
install -m 600 "$staging/server.key" "$cert_dir"
