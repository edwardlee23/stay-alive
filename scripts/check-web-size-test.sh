#!/usr/bin/env bash
# check-web-size.sh 的自我測試：用 1000 bytes 的假 wasm 確認預算不合法或超標時失敗、合法且沒超標時通過。
# 用法：bash scripts/check-web-size-test.sh（CI 的 check job 每次都跑，不需要建網頁版）。
set -euo pipefail

script="$(dirname "$0")/check-web-size.sh"
dist=$(mktemp -d)
trap 'rm -rf "$dist"' EXIT
head -c 1000 /dev/zero > "$dist/stay_alive_bg.wasm"

failed=0
# expect <預期 exit code> <環境變數設定…>
expect() {
  local want=$1
  shift
  local got=0
  env "$@" bash "$script" "$dist" > /dev/null 2>&1 || got=$?
  if [ "$got" -ne "$want" ]; then
    echo "::error::$*：預期 exit $want，實際 $got" >&2
    failed=1
  fi
}

expect 0 X=1
expect 0 WASM_BUDGET_BYTES=1000
expect 1 WASM_BUDGET_BYTES=1
expect 1 WASM_GZIP_BUDGET_BYTES=1
expect 1 WASM_BUDGET_BYTES=1e1
expect 1 WASM_BUDGET_BYTES=26_000_000
expect 1 WASM_BUDGET_BYTES=1.5
expect 1 WASM_GZIP_BUDGET_BYTES=-5
expect 1 WASM_BUDGET_BYTES=99999999999999999999999
expect 1 WASM_GZIP_BUDGET_BYTES=1000000000000000

if [ "$failed" -eq 0 ]; then
  echo "check-web-size.sh 自我測試通過"
fi
exit "$failed"
