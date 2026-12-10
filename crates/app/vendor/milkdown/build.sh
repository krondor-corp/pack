#!/usr/bin/env bash
# Rebuild the vendored editor bundle: static/milkdown/{milkdown.js,milkdown.css,
# chunks, *.woff2}. Needs node + npm; the output is committed so cargo builds
# don't. Mermaid and the code-block grammars are split into chunks that load
# on first use.
set -euo pipefail
cd "$(dirname "$0")"
npm ci --no-audit --no-fund
out=../../static/milkdown
rm -rf "$out"
npx esbuild entry.js --bundle --minify --format=esm --target=es2022 --splitting \
  --loader:.woff2=file --loader:.woff=file --loader:.ttf=file \
  --asset-names='[name]-[hash]' --chunk-names='chunks/[name]-[hash]' \
  --outdir="$out" --entry-names=milkdown \
  --legal-comments=none
# Keep only woff2 (every browser the app targets): drop the woff/ttf fallbacks.
rm -f "$out"/*.woff "$out"/*.ttf
perl -pi -e 's/,url\("[^"]+"\) format\("(?:woff|truetype)"\)//g' "$out/milkdown.css"
du -sh "$out" "$out/milkdown.js" "$out/milkdown.css"
