# stay-alive

[![CI](https://github.com/edwardlee23/stay-alive/actions/workflows/ci.yml/badge.svg)](https://github.com/edwardlee23/stay-alive/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)

在台灣過馬路求生的 3D 第一人稱遊戲。用真實的事故型態與統計數據推廣交通安全，也諷刺「行人地獄」的現況。以 Rust 與 [Bevy](https://bevy.org) 開發。

> 開發中。目前有關卡模式第 1–6 關、無盡生存與劇情模式。

## 遊戲內容

你是一個想走過馬路的行人。綠燈不代表安全：右轉車不停讓、騎樓被佔、綠燈秒數不夠、大車的視線死角，每一種都是台灣路口真實存在的危險。

- **第一人稱視角**：從行人的眼睛高度看路口，被車身、建築、違停擋住的東西就是看不見，要自己轉頭確認。
- **台灣街景**：騎樓、違停機車、攤販、鐵窗、冷氣室外機、直立招牌、頂樓加蓋、紅黃線、機車停車格與電線桿；機車騎士與公車都是用基本形狀自製的模型（招牌不寫字，不出現真實品牌或路線）。
- **每死一次，學到一件事**：死亡畫面先給你一則諷刺的「新聞標題」，接著是這種事故的真實統計、資料來源，以及一條具體的安全提示。
- **三種模式**：
  - **關卡模式**：每關一種真實路口危險型態。
  - **無盡生存**：每天走去便利商店再走回家，看你能活幾天。
  - **劇情模式**：用長輩、推嬰兒車的家長、學生三個角色，各走兩段路。

## 關卡

| 關卡 | 危險型態 |
|---|---|
| 第 1 關：右轉車 | 綠燈過馬路，右轉車不停讓 |
| 第 2 關：左轉車 | 對向左轉車切過斑馬線 |
| 第 3 關：騎樓 | 騎樓被違停與攤販堵死，只能走到車道邊 |
| 第 4 關：大路口 | 綠燈秒數走不完八線道，要停在中央安全島 |
| 第 5 關：無號誌斑馬線 | 沒有紅綠燈的斑馬線，車子多半不停 |
| 第 6 關：大車轉彎 | 公車右轉時車尾往內切過路口邊緣，大車的視野死角又多 |

## 劇情模式

標題畫面按 T 開選章，按 1–3 開始一章，一開始就能玩。每章用一個角色走兩段現有關卡的路，段落之前有一句串場文字，章末是一段反思與真實數據。

| 章 | 角色 | 走的路 |
|---|---|---|
| 第一章「阿嬤去市場」 | 長輩：走得慢（每秒 0.8 公尺）、轉頭慢 | 第 3 關騎樓 → 第 4 關大路口 |
| 第二章「推嬰兒車去打預防針」 | 推嬰兒車的家長：走得慢一點、身體連嬰兒車比較寬，騎樓的縫擠不過去 | 第 3 關騎樓 → 第 6 關大車轉彎 |
| 第三章「放學」 | 學生：手機每隔一陣子就響，拿起來時畫面下方被訊息蓋住、和駕駛對不上眼，按 F 收起 | 第 1 關右轉車 → 第 2 關左轉車 |

死了 Enter 重走同一段；玩完的章節在選章畫面標「已完成」，存在本機進度裡。劇情模式的過關不算關卡模式的過關。

## 操作

| 按鍵 | 功能 |
|---|---|
| WASD | 移動 |
| 滑鼠、Q／E | 轉頭（網頁版先點畫面鎖定游標） |
| Esc | 暫停 |
| Enter | 標題畫面進選關、開始；過關後進下一關，死亡後重玩；無盡生存過關後走下一段，死亡後從第 1 天重來；劇情模式開場後開始、過關後走下一段、死亡後重走同一段、章末回選章 |
| R | 過關後重玩同一關 |
| E | 標題畫面開始無盡生存（破完全部關卡後解鎖） |
| T | 標題畫面開劇情模式的選章畫面 |
| F | 劇情模式學生章節：收起手機 |
| 數字鍵 | 選關畫面直接開該編號的關卡；選章畫面開始該章 |
| I | 標題畫面開「關於數據」，列出遊戲用到的每筆數據與來源 |
| O | 標題或暫停畫面開設定（視野角、走路晃動、音量、滑鼠靈敏度；↑↓ 選項、←→ 調整、Esc 返回） |

## 原則

- 所有數據都附官方或可查證的來源與查證日期，不誇大。
- 不使用真實死者的姓名或個案細節；諷刺的對象是制度、駕駛文化與道路設計，不是受害者。
- 素材只用自製、CC0 或 OFL 授權的內容。

## 遊玩

網頁版：https://edwardlee23.github.io/stay-alive/ （每個 PR 的預覽在 `pr-<編號>/`）。

Windows、Linux 執行檔：到 [Releases](https://github.com/edwardlee23/stay-alive/releases) 下載最新版的 `stay-alive-v<版號>-windows-x64.zip` 或 `stay-alive-v<版號>-linux-x64.tar.gz`，解開後執行資料夾裡的 `stay-alive.exe`（Windows）或 `stay-alive`（Linux）。執行檔要和同資料夾的 `assets/` 放在一起，3D 模型從那裡讀。這個平台依賴圖中每個 Rust crate（含建置期依賴）的授權列在同資料夾的 `THIRD_PARTY_LICENSES.txt`。Linux 版在 Ubuntu 24.04 建置，需要 glibc 2.39 以上（Ubuntu 24.04、Debian 13、Fedora 40 以後），以及 ALSA、udev、Wayland 或 X11 的執行函式庫（一般桌面發行版都有）。

進度（過過的關卡、無盡生存最佳紀錄、玩完的劇情章節）存在本機：Windows 是 `%APPDATA%\stay-alive\progress.ron`，其他平台是 `$XDG_DATA_HOME/stay-alive/progress.ron`（沒設 `XDG_DATA_HOME` 時是 `~/.local/share/stay-alive/progress.ron`）；網頁版存在瀏覽器的 localStorage（鍵 `stay-alive.progress`），隱私模式下關掉所有隱私視窗後就沒了。設定和進度分開存：原生版是同資料夾的 `settings.ron`，網頁版是 localStorage 鍵 `stay-alive.settings`；設定檔壞掉時用預設值，不影響進度。破完全部關卡後，在標題畫面按 E 開始無盡生存：每天從家走到便利商店（去程）再走回家（回程），每段是一個關卡的路口；前幾天車流一天比一天密、快、不讓人，第 9 天起封頂；被撞時結算你平安到家了幾天，最佳紀錄也存在本機。

## 開發

需要 [rustup](https://rustup.rs/)；Rust 版本由 `rust-toolchain.toml` 釘在 1.100。Linux 另需 Bevy 的系統依賴：`sudo apt-get install libasound2-dev libudev-dev libwayland-dev libxkbcommon-dev`（Debian／Ubuntu）。

```bash
cargo run -p stay-alive
```

網頁版用 `bash scripts/build-web.sh` 建置到 `dist/`，所需工具見 [AGENTS.md](AGENTS.md)。

指令、規則與專案結構見 [AGENTS.md](AGENTS.md)。設計文件在 `docs/superpowers/specs/`。

## 授權

程式碼以 [MIT](LICENSE) 授權。第三方素材的來源與授權列在 [ASSETS.md](ASSETS.md)。
