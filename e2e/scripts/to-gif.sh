#!/usr/bin/env bash
# Convert the .webm recordings to optimized GIFs (for README embeds).
# Uses ffmpeg's two-pass palettegen for small, crisp output.
set -euo pipefail

cd "$(dirname "$0")/.."
mkdir -p output/gif

find output/raw -name "*.webm" -print0 | while IFS= read -r -d '' src; do
  name="$(basename "$(dirname "$src")")"
  dst="output/gif/${name}.gif"
  palette="output/gif/${name}.palette.png"
  echo "→ $dst"
  # Reduce to 12fps, 800px wide — keeps file sizes reasonable.
  ffmpeg -y -loglevel error -i "$src" \
    -vf "fps=12,scale=800:-1:flags=lanczos,palettegen" "$palette"
  ffmpeg -y -loglevel error -i "$src" -i "$palette" \
    -lavfi "fps=12,scale=800:-1:flags=lanczos [x]; [x][1:v] paletteuse" \
    "$dst"
  rm -f "$palette"
done

echo "done — output in ./output/gif/"
