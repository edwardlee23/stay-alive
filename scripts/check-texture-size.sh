#!/usr/bin/env bash
# 量 assets/textures/ 底下所有檔案（貼圖與提示詞檔）的總大小，超過預算就失敗。
# 貼圖由 AssetServer 在執行時讀，不在 wasm 裡，但網頁版玩家一樣要下載，所以另設預算。
# 用法：bash scripts/check-texture-size.sh [貼圖目錄]（預設 assets/textures）
# 預算可用 TEXTURE_BUDGET_BYTES 覆寫，例如設很小來確認超過時會失敗。
# 預算值與調整方式見 AGENTS.md 的「網頁版大小與效能預算」。
set -euo pipefail

dir=${1:-assets/textures}
budget=${TEXTURE_BUDGET_BYTES:-2000000}

if [ ! -d "$dir" ]; then
  echo "找不到 $dir" >&2
  exit 1
fi

total=0
while IFS= read -r -d '' f; do
  size=$(wc -c < "$f" | tr -d ' ')
  total=$((total + size))
done < <(find "$dir" -type f -print0)

echo "貼圖：$total bytes，預算 $budget bytes"
if [ "$total" -gt "$budget" ]; then
  echo "::error::assets/textures/ 超過大小預算：$total > $budget bytes" >&2
  exit 1
fi
