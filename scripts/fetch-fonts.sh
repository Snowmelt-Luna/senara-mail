#!/usr/bin/env bash
# Fetch OFL font sources used by the "modern business stationery" pairing.
# Full sources live in assets/fonts-src/ (gitignored, ~44 MB); only the
# subsetted woff2 outputs in apps/desktop/public/fonts/ are committed.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SRC="$ROOT/assets/fonts-src"
OUT="$ROOT/apps/desktop/public/fonts"
GF="https://raw.githubusercontent.com/google/fonts/main/ofl"

mkdir -p "$SRC" "$OUT/LICENSES"

fetch() {
  local url="$1" dest="$2"
  if [ -s "$dest" ]; then
    echo "skip  $(basename "$dest") (exists)"
    return
  fi
  echo "fetch $(basename "$dest")"
  curl -fL --retry 3 --retry-delay 2 -o "$dest" "$url"
}

# Latin (Google Fonts, SIL OFL 1.1)
fetch "$GF/instrumentserif/InstrumentSerif-Regular.ttf" "$SRC/InstrumentSerif-Regular.ttf"
fetch "$GF/newsreader/Newsreader%5Bopsz%2Cwght%5D.ttf" "$SRC/Newsreader-VF.ttf"
fetch "$GF/inter/Inter%5Bopsz%2Cwght%5D.ttf" "$SRC/Inter-VF.ttf"

# CJK (Noto Serif/Sans SC = the Google release of Source Han Serif/Sans, SIL OFL 1.1)
fetch "$GF/notoserifsc/NotoSerifSC%5Bwght%5D.ttf" "$SRC/NotoSerifSC-VF.ttf"
fetch "$GF/notosanssc/NotoSansSC%5Bwght%5D.ttf" "$SRC/NotoSansSC-VF.ttf"

# OFL license texts shipped with the app (required by SIL OFL 1.1)
for pair in \
  "instrumentserif:InstrumentSerif" \
  "newsreader:Newsreader" \
  "inter:Inter" \
  "notoserifsc:NotoSerifSC" \
  "notosanssc:NotoSansSC"; do
  dir="${pair%%:*}"; name="${pair##*:}"
  fetch "$GF/$dir/OFL.txt" "$OUT/LICENSES/${name}-OFL.txt"
done

echo "done: sources in $SRC"
