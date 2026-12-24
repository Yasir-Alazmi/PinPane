#!/usr/bin/env bash
# Every check CI runs, in the same order. Needs PDFium: run scripts/fetch-pdfium first.
# PINPANE_TEST_EXCLUDE="crate-a crate-b" skips crates that cannot link locally (tests only, never in CI).
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

exclude=()
for name in ${PINPANE_TEST_EXCLUDE:-}; do
  exclude+=(--exclude "$name")
done

pnpm --dir src-ui check
pnpm --dir src-ui build
cargo clippy --workspace --all-targets --locked -- -D warnings
# The ${a[@]+...} form keeps an empty array working on the bash 3.2 that macOS ships.
cargo test --workspace --locked ${exclude[@]+"${exclude[@]}"}

echo "check.sh passed. Test crates excluded: ${PINPANE_TEST_EXCLUDE:-none}"
