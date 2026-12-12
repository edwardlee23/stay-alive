#!/usr/bin/env bash
# 建置網頁版到 dist/：wasm → wasm-bindgen → 複製載入頁與 assets/。
# 需要與 Cargo.lock 裡 wasm-bindgen 同版本的 wasm-bindgen-cli，以及 binaryen 的 wasm-opt
# （npm install -g binaryen）；可用 WASM_BINDGEN、WASM_OPT 指定執行檔路徑。
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(awk '$0 == "name = \"wasm-bindgen\"" { getline; gsub(/version = |"/, ""); print; exit }' Cargo.lock)
wasm_bindgen=${WASM_BINDGEN:-wasm-bindgen}
if [ "$("$wasm_bindgen" --version 2>/dev/null)" != "wasm-bindgen $version" ]; then
  echo "需要 wasm-bindgen-cli $version：cargo install wasm-bindgen-cli --version $version --locked" >&2
  exit 1
fi
wasm_opt=${WASM_OPT:-wasm-opt}
if ! "$wasm_opt" --version > /dev/null 2>&1; then
  echo "需要 binaryen 的 wasm-opt：npm install -g binaryen" >&2
  exit 1
fi

cargo build -p stay-alive --profile wasm-release --target wasm32-unknown-unknown

rm -rf dist
"$wasm_bindgen" --target web --no-typescript --out-dir dist --out-name stay_alive \
  "${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/wasm-release/stay-alive.wasm"
# 未最佳化的 wasm 超過 60 MB；-Oz 約縮到四成。
"$wasm_opt" -Oz -o dist/stay_alive_bg.opt.wasm dist/stay_alive_bg.wasm
mv dist/stay_alive_bg.opt.wasm dist/stay_alive_bg.wasm
cp web/index.html dist/
cp -R assets dist/
# 完整字型只當子集化的來源，網頁版用編進 wasm 的子集，不必放上 gh-pages（OFL.txt 留著）。
rm dist/assets/fonts/Cubic_11.ttf
du -sh dist
# 大小預算另外檢查：bash scripts/check-web-size.sh（pages.yml 建置後與 ci.yml 的 check job
# 在 PR 改到依賴、Rust 版本或網頁建置腳本時執行）。
