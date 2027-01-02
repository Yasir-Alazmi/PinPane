#!/usr/bin/env bash
# Every check CI runs, in the same order. Needs PDFium: run scripts/fetch-pdfium first.
# PINPANE_TEST_EXCLUDE="crate-a crate-b" skips crates that cannot link locally (tests only, never in CI).
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

exclude=()
for name in ${PINPANE_TEST_EXCLUDE:-}; do
  exclude+=(--exclude "$name")
done

node scripts/check-hidden-text.mjs
pnpm --dir src-ui check
pnpm --dir src-ui build
node scripts/check-start-size.mjs
# The Explorer library stands outside the workspace. The one that ships is the one tested.
if [ "${OS:-}" = "Windows_NT" ]; then
  thumbs=(--locked --manifest-path crates/thumbs/Cargo.toml --target-dir target/thumbs)
  bash scripts/build-thumbs.sh
  cargo clippy "${thumbs[@]}" --all-targets -- -D warnings
  PINPANE_THUMBS_DLL="$PWD/src-tauri/resources/pinpane_thumbs.dll" cargo test "${thumbs[@]}"
fi
cargo clippy --workspace --all-targets --locked -- -D warnings
# The ${a[@]+...} form keeps an empty array working on the bash 3.2 that macOS ships.
cargo test --workspace --locked ${exclude[@]+"${exclude[@]}"}

echo "check.sh passed. Test crates excluded: ${PINPANE_TEST_EXCLUDE:-none}"
