#!/usr/bin/env bash
# Builds the library that draws file pictures in Explorer and puts it with the app's resources.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

cargo build --release --locked --manifest-path crates/thumbs/Cargo.toml --target-dir target/thumbs
if grep -qi vcruntime140 target/thumbs/release/pinpane_thumbs.dll; then
  echo "The library needs VCRUNTIME140.dll, which a machine may not have." >&2
  exit 1
fi
cp target/thumbs/release/pinpane_thumbs.dll src-tauri/resources/pinpane_thumbs.dll
stat -c '%n: %s bytes' src-tauri/resources/pinpane_thumbs.dll
