#!/usr/bin/env bash
# 量網頁版 wasm 的大小（原始與 gzip -9 後），超過預算就失敗。
# 用法：bash scripts/check-web-size.sh [dist 目錄]（預設 dist）
# 預算可用 WASM_BUDGET_BYTES、WASM_GZIP_BUDGET_BYTES 覆寫，例如設很小來確認超過時會失敗。
# 預算值與調整方式見 AGENTS.md 的「網頁版大小與效能預算」。
set -euo pipefail

dist=${1:-dist}
wasm="$dist/stay_alive_bg.wasm"
# 預算：量測值往上留約 5% 空間（量測值見 AGENTS.md）。
budget=${WASM_BUDGET_BYTES:-26000000}
gzip_budget=${WASM_GZIP_BUDGET_BYTES:-8250000}

for b in "$budget" "$gzip_budget"; do
  # 最多 15 位，遠低於 bash 64 位元整數上限；太長的數字 [ -gt ] 會回 2 而被當成沒超標。
  if ! [[ $b =~ ^[0-9]{1,15}$ ]]; then
    echo "預算「$b」必須是 15 位以內的非負整數（bytes，不能有底線、小數或科學記號）" >&2
    exit 1
  fi
done

if [ ! -f "$wasm" ]; then
  echo "找不到 $wasm：先執行 bash scripts/build-web.sh" >&2
  exit 1
fi

size=$(wc -c < "$wasm" | tr -d ' ')
gzip_size=$(gzip -9 -c "$wasm" | wc -c | tr -d ' ')
mib() { awk -v b="$1" 'BEGIN { printf "%.2f MiB", b / 1048576 }'; }

echo "wasm：$size bytes（$(mib "$size")），預算 $budget bytes（$(mib "$budget")）"
echo "wasm gzip -9：$gzip_size bytes（$(mib "$gzip_size")），預算 $gzip_budget bytes（$(mib "$gzip_budget")）"

failed=0
if [ "$size" -gt "$budget" ]; then
  echo "::error::wasm 超過大小預算：$size > $budget bytes" >&2
  failed=1
fi
if [ "$gzip_size" -gt "$gzip_budget" ]; then
  echo "::error::wasm（gzip）超過大小預算：$gzip_size > $gzip_budget bytes" >&2
  failed=1
fi
exit "$failed"
