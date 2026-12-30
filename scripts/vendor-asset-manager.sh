#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
SRC="${BOARDGAMEGROUP_DIR:-../boardgamegroup}/sdk/glue/asset-manager.mjs"
if [ ! -f "$SRC" ]; then
  echo "找不到共用 asset-manager glue，先確認 boardgamegroup repo 在同層" >&2
  exit 1
fi
cp "$SRC" rust/web/asset-manager.mjs
echo "vendored asset-manager.mjs $(sha256sum rust/web/asset-manager.mjs | cut -d' ' -f1)"
