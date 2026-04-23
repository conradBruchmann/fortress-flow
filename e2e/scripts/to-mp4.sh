#!/usr/bin/env bash
# Convert the Playwright .webm recordings into .mp4 suitable for docs / web.
# Uses ffmpeg. Output: ./output/mp4/<spec>.mp4
set -euo pipefail

cd "$(dirname "$0")/.."
mkdir -p output/mp4

find output/raw -name "*.webm" -print0 | while IFS= read -r -d '' src; do
  name="$(basename "$(dirname "$src")")"
  dst="output/mp4/${name}.mp4"
  echo "→ $dst"
  ffmpeg -y -loglevel error -i "$src" \
    -c:v libx264 -pix_fmt yuv420p -crf 23 -preset medium \
    -vf "scale=1280:-2" \
    -movflags +faststart \
    "$dst"
done

echo "done — output in ./output/mp4/"
