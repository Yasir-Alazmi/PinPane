#!/usr/bin/env bash
# verify-pdfium.sh <downloaded file> <asset name>: stops when the file is not the one in pdfium.sha256.
set -euo pipefail
want="$(awk -v name="$2" '$2 == name { print $1 }' "$(dirname "${BASH_SOURCE[0]}")/pdfium.sha256")"
found="$(shasum -a 256 < "$1" | cut -d ' ' -f 1)"
if [ -z "$want" ] || [ "$want" != "$found" ]; then
  echo "$2 is not the PDFium we trust: expected '${want}', found '${found}'. A new PDFium needs new lines in scripts/pdfium.sha256." >&2
  exit 1
fi
