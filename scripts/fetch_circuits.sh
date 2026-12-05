#!/usr/bin/env bash
set -euo pipefail

DEST_DIR="$(cd "$(dirname "$0")/../frontend/public/circuits" 2>/dev/null || (mkdir -p "$(dirname "$0")/../frontend/public/circuits" && cd "$(dirname "$0")/../frontend/public/circuits") && pwd)"
BASE_URL="https://raw.githubusercontent.com/Privacy-Cash/privacy-cash-sdk/main/circuit2"

curl -fsSL "${BASE_URL}/transaction2.wasm" -o "${DEST_DIR}/transaction2.wasm"
curl -fsSL "${BASE_URL}/transaction2.zkey" -o "${DEST_DIR}/transaction2.zkey"

ls -lh "${DEST_DIR}/transaction2.wasm" "${DEST_DIR}/transaction2.zkey"
