# 貢獻指南

## 建置與測試

裝好 [rustup](https://rustup.rs/) 即可，Rust 版本由 `rust-toolchain.toml` 決定（1.100）。Linux 另需 Bevy 的系統依賴：`sudo apt-get install libasound2-dev libudev-dev libwayland-dev libxkbcommon-dev`（Debian／Ubuntu）。指令與完整本機檢查見 [AGENTS.md](AGENTS.md)。送 PR 前請先跑完整本機檢查。

## Commit

用 [Conventional Commits](https://www.conventionalcommits.org/)，主旨可用中文，例如 `feat: 加入右轉車禮讓判定`。

## Pull request

歡迎：錯誤修正、可查證的數據更正（附官方來源）、新的真實路口危險型態提案（先用「危險型態提案」表單開 issue 討論）。數據有誤請用「數據更正」表單。

不收：沒有來源的數據、沒有授權的素材、真實事故個案或死者資訊、血腥內容。
