#!/usr/bin/env bash
# Subset the fetched font sources into woff2 files for the desktop app.
# Requires: pip install fonttools brotli
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SRC="$ROOT/assets/fonts-src"
OUT="$ROOT/apps/desktop/public/fonts"
CHARS="$ROOT/scripts/charset-3500.txt"

mkdir -p "$OUT"

# Latin subset: basic latin + latin-1 + general punctuation
LATIN_U="U+0020-007E,U+00A0-00FF,U+2000-206F"
# CJK punctuation, full-width forms, and the 3755 GB2312 level-1 hanzi from CHARS
CJK_U="U+0020-007E,U+00A0-00FF,U+2010-2027,U+3000-303F,U+FF00-FFEF"

subset_woff2() {
  local input="$1" output="$2" unicodes="$3"
  python -m fontTools.subset "$input" \
    --text-file="$CHARS" \
    --unicodes="$unicodes" \
    --flavor=woff2 \
    --layout-features='*' \
    --glyph-names \
    --symbol-cmap \
    --notdef-outline \
    --recommended-glyphs \
    --output-file="$output"
  printf '  %-34s %s\n' "$(basename "$output")" "$(du -h "$output" | cut -f1)"
}

echo "subsetting fonts -> $OUT"
subset_woff2 "$SRC/InstrumentSerif-Regular.ttf" "$OUT/InstrumentSerif-Regular.woff2" "$LATIN_U"
subset_woff2 "$SRC/Newsreader-VF.ttf" "$OUT/Newsreader-VF.woff2" "$LATIN_U"
subset_woff2 "$SRC/Inter-VF.ttf" "$OUT/Inter-VF.woff2" "$LATIN_U"
subset_woff2 "$SRC/NotoSerifSC-VF.ttf" "$OUT/SourceHanSerifSC-VF.woff2" "$CJK_U"
subset_woff2 "$SRC/NotoSansSC-VF.ttf" "$OUT/SourceHanSansSC-VF.woff2" "$CJK_U"
echo "done"
