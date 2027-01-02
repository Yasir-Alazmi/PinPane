#!/usr/bin/env bash
set -euo pipefail

TAG="${1:-chromium/8125}"
ENCODED_TAG="${TAG//\//%2F}"
OS="$(uname -s)"
ARCH="$(uname -m)"

case "$OS" in
  Darwin)
    if [[ "$ARCH" == "arm64" ]]; then
      ASSET="pdfium-mac-arm64.tgz"
    else
      ASSET="pdfium-mac-x64.tgz"
    fi
    SRC="lib/libpdfium.dylib"
    DST="libpdfium.dylib"
    ;;
  Linux)
    if [[ "$ARCH" == "aarch64" ]]; then
      ASSET="pdfium-linux-arm64.tgz"
    else
      ASSET="pdfium-linux-x64.tgz"
    fi
    SRC="lib/libpdfium.so"
    DST="libpdfium.so"
    ;;
  *)
    echo "Unsupported OS for fetch-pdfium.sh: $OS" >&2
    exit 1
    ;;
esac

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

curl -fL "https://github.com/bblanchon/pdfium-binaries/releases/download/${ENCODED_TAG}/${ASSET}" -o "${TMP_DIR}/${ASSET}"
bash "$(dirname "${BASH_SOURCE[0]}")/verify-pdfium.sh" "${TMP_DIR}/${ASSET}" "$ASSET"
tar -xzf "${TMP_DIR}/${ASSET}" -C "$TMP_DIR"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DEST_DIR="${SCRIPT_DIR}/../src-tauri/resources"
mkdir -p "$DEST_DIR"
cp "${TMP_DIR}/${SRC}" "${DEST_DIR}/${DST}"
# For scripts/licenses.mjs.
mkdir -p "${SCRIPT_DIR}/../target/pdfium-licenses"
cp "${TMP_DIR}/LICENSE" "${TMP_DIR}"/licenses/* "${SCRIPT_DIR}/../target/pdfium-licenses/"
echo "Staged ${DEST_DIR}/${DST}"
