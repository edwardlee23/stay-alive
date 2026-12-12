# stay-alive

在台灣過馬路求生的 3D 第一人稱遊戲，以 Rust 與 Bevy 0.20 開發。用真實的事故型態與統計數據推廣交通安全，也諷刺「行人地獄」的現況。玩家每死一次，死亡畫面會依序顯示諷刺新聞標題、真實統計與來源、一條安全提示。設計文件在 `docs/superpowers/specs/`，實作計畫在 `docs/superpowers/plans/`。

## Commands

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo check -p stay-alive --target wasm32-unknown-unknown
```

**完整本機檢查**＝上面四個指令依序跑，全部通過才算過。CI 的 `check` job 跑這四個，另外每次跑 `bash scripts/check-web-size-test.sh`（用假 wasm 測大小預算腳本，不用建置；本機改到 `scripts/check-web-size.sh` 時也要跑它）；PR 改到依賴或授權設定時另加授權清單檢查（見下方「合併、發佈與依賴更新」），改到依賴、Rust 版本或網頁建置腳本時另加網頁版大小預算檢查（見下方「網頁版大小與效能預算」）。

Rust 版本由 `rust-toolchain.toml` 釘在 1.100，本機與 CI 用同一版；升級 Rust 用獨立的 PR。

執行遊戲：`cargo run -p stay-alive`。第一次編譯 Bevy 需要數分鐘。

建置網頁版：`bash scripts/build-web.sh`，產物在 `dist/`（wasm-opt 後約 24 MB）。需要與 `Cargo.lock` 裡 `wasm-bindgen` 同版本的 wasm-bindgen-cli（`cargo install wasm-bindgen-cli --version <版本> --locked`）與 binaryen 的 wasm-opt（`npm install -g binaryen`）；未最佳化的 wasm 超過 60 MB，所以 `wasm-opt -Oz` 是必要步驟。本機試玩：在 `dist/` 起靜態伺服器（`python -m http.server --directory dist`）再開瀏覽器。

### 網頁版大小與效能預算

- **大小預算**：`bash scripts/check-web-size.sh` 量 `dist/stay_alive_bg.wasm` 的原始大小與 `gzip -9` 後大小，超過就失敗。預算：原始 26,000,000 bytes、gzip 後 8,250,000 bytes（量測值往上約 5%）。CI 的必要檢查 `check` job 在 PR 改到 `Cargo.lock`、`Cargo.toml`、`crates/*/Cargo.toml`、`rust-toolchain.toml`、`scripts/build-web.sh` 或 `scripts/check-web-size.sh` 時（判斷方式與授權清單檢查相同），建一次網頁版並跑這支腳本，超標就不能合併；Dependabot 的依賴升級也在這裡擋下，不會等到 main 部署才失敗。沒改到就跳過，免得每個 PR 多花十幾分鐘的 wasm-release LTO 建置；所以只改遊戲程式或素材的 PR 不在 `check` 檢查大小，由 `pages.yml` 的 build job（同 repo 的 PR 與 main，在 `build-web.sh` 之後）檢查，超標時部署失敗。要確認超過時會失敗：`WASM_BUDGET_BYTES=1 bash scripts/check-web-size.sh`。預算要調高時改腳本裡的預設值與這裡，並在 PR 寫原因與前後數字。
- **貼圖預算**：`bash scripts/check-texture-size.sh` 量 `assets/textures/` 底下所有檔案的總大小，上限 2,000,000 bytes，超過就失敗。貼圖不在 wasm 裡，但網頁版玩家一樣要下載。CI 的 `check` job 每次都跑（不用建置）。要確認超過時會失敗：`TEXTURE_BUDGET_BYTES=1 bash scripts/check-texture-size.sh`。量測值（2026-12-12，第一批三張 512×512）：1,294,682 bytes。
- **量測值**（2026-12-11，issue #54 的字型子集化）：子集化前 27,516,911 bytes（gzip 8,475,767）；子集化後 24,903,331 bytes（gzip 7,866,423）；合併第 7–10 關、觸控、輪椅章節、安全評分與夜間關卡後 25,081,417 bytes（gzip 7,920,466），預算仍留約 3.7%／4.2%。
- **字型子集**：遊戲內嵌的 `assets/fonts/stay-alive-pixel.ttf` 是 Cubic 11 只含遊戲用字的子集（約 800 字、180 KB；完整字型 2.6 MB）。字集是可列印 ASCII、facts.toml、關卡標題與簡介、介面字串、chapters.ron，加上 core 與 game 原始碼（含子目錄，跳過註解與 `#[cfg(test)]` 標記的項目）字串與字元字面值裡的非 ASCII 字（`\u{…}` 跳脫會解碼），寫在 `assets/fonts/charset.txt`。畫面文字有增減時 `crates/game/tests/font.rs` 會失敗，執行 `uv run scripts/subset-font.py`（uv 依腳本開頭釘的 fonttools 版本安裝）重產字集與子集，兩個都 commit。字集裡有 Cubic 11 本身沒有的字時腳本列出那些字並失敗，要改用別的字。
- **畫面效能**：`scripts/measure-fps.js` 是 Playwright 的 page 函式。先 `bash scripts/build-web.sh`，再 `python -m http.server 8765 --bind 127.0.0.1 --directory dist`，用 Playwright 執行它（例如 Playwright MCP 的 `browser_run_code_unsafe` 指定 `filename`）。它在 1280×720 的視窗分別量標題畫面（背景車流）、第 3 關（裝飾最多）、第 4 關（車流最多）各 10 秒，以 requestAnimationFrame 間隔算平均 FPS 與 1% low（最慢 1% 幀的平均）。自動化瀏覽器的數字不等於玩家的筆電，只當前後比較的相對基準；改到畫面、模型或裝飾數量的 PR 可以量一次寫進 PR。
- **FPS 基準**（2026-12-11，Windows 11、NVIDIA 獨顯、Playwright MCP 開的 Chrome 158 有畫面模式，跑一次）：標題畫面平均 190.0／1% low 91.9；第 3 關 163.4／34.0；第 4 關 179.2／19.5。平均受螢幕更新率限制；1% low 偏低多半是進關後載入模型的頓點，之後要處理熱點時再細分。

## 絕對不做

- 不出現真實死者姓名或可辨識的個案細節，不嘲弄受害者。諷刺對象是制度、駕駛文化與道路設計。
- 死亡畫面不畫血。
- 不用 Google Street View 截圖、新聞照片，或任何沒有授權的字型、模型、音效。
- 數據不寫成比來源更誇張的數字；沒有來源的數字不進遊戲。
- 不改 `.git/config` 裡的 noreply email。
- AI 生成的素材不得像真實店家招牌、商標、車牌、真人或新聞照片，圖裡不能有文字（招牌文字照舊由程式畫）。

## Rules

- 介面文字、文件、註解、commit 一律繁體中文（台灣）；程式識別字用英文。commit 用 Conventional Commits，主旨可中文。
- `stay-alive-core` 是純邏輯，不依賴 Bevy，全部單元測試；`stay-alive` 只負責輸入、3D 畫面與狀態切換。
- 單位：長度公尺、時間秒、角度弧度。core 是地面平面座標 (x, y)，y 朝北；Bevy 3D 對應 (x, 高度, -y)。眼睛高度 1.6 公尺（輪椅使用者坐姿 1.2 公尺，見 `Profile::eye_height`）。
- 鏡頭水平 FOV 預設 85°（設定可調 70–100°）；Bevy 的 `PerspectiveProjection.fov` 是垂直角，要由水平角與視窗比例換算。預設不做走路晃動。
- 模擬固定步長 `DT = 1.0 / 60.0`。
- 素材只能自製、CC0、OFL 或 AI 生成，每個都列在 `ASSETS.md`。自製以外的第三方素材記檔名、作者、授權、來源 URL。
- AI 生成（使用者 2026-12-12 在 issue #64 決定）：只用於貼圖，由 `scripts/gen-texture.py` 呼叫 Antigravity CLI（`agy`，Nano Banana）產生，提示詞放在 `assets/textures/prompts/<名稱>.txt`。`ASSETS.md` 每張記檔名、工具與模型（含版本）、生成日期、提示詞檔路徑與檢查紀錄（檢查者與檢查方式）。每張產生後由 Claude Code 或擁有者檢查原圖與 2×2 拼接預覽（使用者授權合併不等試玩，所以 Claude Code 檢查即可）：像真實店家招牌、商標、車牌、真人或新聞照片，圖裡有字，或拼接有明顯接縫就重產。重跑同一個提示詞不保證得到同一張圖，所以 commit 的是圖本身，提示詞檔只當紀錄。
- 貼圖放 `assets/textures/`，由 AssetServer 在執行時讀（不用 `include_bytes!`，不佔 wasm 預算），取樣設成重複、UV 依世界座標換算（`crates/game/src/textures.rs`）；讀不到時材質維持純色，不 panic。
- 字型、關卡與數據檔用 `include_bytes!`／`include_str!` 編進執行檔，原生與 wasm 走同一條路，不依賴執行時的 assets 目錄。
- 內嵌的是子集字型 `assets/fonts/stay-alive-pixel.ttf`，不是完整的 `Cubic_11.ttf`；新增畫面文字後執行 `uv run scripts/subset-font.py`（見上方「網頁版大小與效能預算」）。
- 每筆數據都要有 https 來源 URL、資料期間與 `verified_on`（YYYY-MM-DD）。
- 網頁版需要 Bevy 的 `webgl2` feature：多數瀏覽器還沒有 WebGPU。只加在 wasm32 target 的依賴上。
- 觸控只在摸過螢幕（或網頁版主要指標是觸控）後才出現按鈕與改變輸入，之後改用真的滑鼠就關掉（網頁版主要指標是觸控時（手機、平板），滑鼠事件（觸控筆或外接滑鼠）不會關掉觸控，遊玩也不鎖游標）；有手指按著或剛觸控過時不採用滑鼠移動量（網頁版 winit 把觸控也送成滑鼠移動）；觸控按鈕送出各畫面已有的按鍵，不另寫畫面邏輯，只用鍵鼠時行為不變。新畫面或新按鍵要在 `touch.rs` 的 `buttons_for` 補上對應的按鈕。

## 合併、發佈與依賴更新

- 每個變更在自己的 worktree 與分支上做，經 PR 合併到 `main`，只用 squash merge。
- `main` 的必要檢查是 CI 的 `check` job。
- `pages.yml` 把網頁版部署到 `gh-pages` 分支：`main` 放根目錄（https://edwardlee23.github.io/stay-alive/），同 repo 的 PR 放 `pr-<編號>/` 並在 PR 留預覽連結，PR 關閉時刪掉。fork 與 Dependabot 的 PR 不部署（Dependabot 由 `GITHUB_TOKEN` 合併，關閉時不會觸發清理）；每週日與手動觸發時重新部署根目錄，跟上 Dependabot 合併後的 main。同一個 PR（或 main）的部署與清理共用 concurrency group `pages-<編號>`（`pages-main`）依序執行；跨 PR 同時推送靠不強制推送的 rebase 重試。PR 已關閉就不部署。
- 每個 PR 都部署網頁版預覽供試玩（第 1 階段 PR #2 起）；合併不等使用者試玩，自我審查與 `check` 通過就合併（使用者 2026-12-09 決定）。
- Dependabot 每週檢查 cargo 與 GitHub Actions；minor 與 patch 在 CI 通過後自動合併，major 由人審。0.x 版本的 minor 號與 0.0.x 的任何升級都是破壞性改版，也由人審；Bevy 的 minor 升級不由 Dependabot 提議，當成計畫中的遷移來做。
- Dependabot 的 PR 由 `GITHUB_TOKEN` 自動合併，這種 push 不會在 `main` 觸發 CI。這些 commit 只有 PR 上的 `check` 驗證過。
- 發佈：`crates/core` 與 `crates/game` 的 `version` 改成新版號（例如 `0.2.0`），經 PR 合併後在 `main` 推 tag `v<版號>`（`git tag v0.2.0 origin/main && git push origin v0.2.0`）。`release.yml` 先檢查 tag 與 `crates/game/Cargo.toml` 的 version 相同、跑完整本機檢查那四步，再在 `windows-latest`、`ubuntu-24.04` 用 `--release` 建執行檔（Linux 釘 24.04：`ubuntu-latest` 的 glibc 太新，舊發行版跑不起來；建置步驟設 `CARGO_PROFILE_RELEASE_STRIP=true` strip 執行檔，Linux 另用 `file` 確認已 strip，不寫進 `[profile.release]` 以免 `wasm-release` 跟著變），打包成 `stay-alive-v<版號>-windows-x64.zip` 與 `stay-alive-v<版號>-linux-x64.tar.gz`（執行檔、`assets/`（不含只當子集化來源的 `assets/fonts/Cubic_11.ttf`）、LICENSE、ASSETS.md、README.md、THIRD_PARTY_LICENSES.txt），用 `GITHUB_TOKEN` 的 `gh release create` 發到 https://github.com/edwardlee23/stay-alive/releases 。任何一步失敗就不發佈。
- 第三方 crate 授權聲明 `THIRD_PARTY_LICENSES.txt` 不手寫也不 commit：`release.yml` 在各平台建置後用 cargo-about 0.9.3（`cargo install cargo-about --version 0.9.3 --locked --features cli`）依 `Cargo.lock` 產生，涵蓋該平台依賴圖中的 crate（含建置期依賴與 proc-macro，也列出本專案自己的兩個 crate），不含 dev-dependencies：`cargo about generate -m crates/game/Cargo.toml --locked --fail --target <triple> -o THIRD_PARTY_LICENSES.txt about.hbs`。允許的授權清單在 `about.toml` 的 `accepted`，依賴的授權無法只用清單裡的授權滿足時產生失敗、不發佈；新依賴帶來新授權時先確認能接受再加進清單。本機可用同一個指令預覽。CI 的 `check` job 在 PR 改到 `Cargo.lock`、`Cargo.toml`、`crates/*/Cargo.toml`、`about.toml` 或 `about.hbs` 時，也用同一個指令（兩個平台各一次、輸出丟掉）檢查授權清單，沒改到就跳過；所以 Dependabot 帶進新授權的 PR 不會自動合併，不必等打 tag 才發現。
- Kenney 模型由 Bevy 的 AssetServer 在執行時從執行檔旁的 `assets/` 讀（`cargo run` 時靠 `.cargo/config.toml` 的 `BEVY_ASSET_ROOT` 指到 repo 根目錄），所以發佈檔要帶 `assets/`，解開後執行檔與 `assets/` 留在同一個資料夾。
- 改到 `release.yml`、`about.toml` 或 `about.hbs` 的 PR 也會跑同樣的檢查與建置，壓縮檔上傳成 artifact（保留 1 天）供下載驗證，不發佈。`release.yml` 的檢查 job 叫 `release-check`，不與必要檢查 `check` 同名：branch protection 只認名字，同名時 PR 上會有兩個 `check`。

## Repository layout

```
Cargo.toml                      workspace、profile 設定
about.toml                      cargo-about 設定：允許的第三方授權清單
about.hbs                       THIRD_PARTY_LICENSES.txt 的範本
crates/core/Cargo.toml          stay-alive-core（lib）
crates/core/src/lib.rs          模組宣告、re-export
crates/core/src/geom.rs         V2、Rect、Obb、相交判定、角度差
crates/core/src/rng.rs          可重現的 xorshift 亂數
crates/core/src/signal.rs       號誌時相
crates/core/src/death.rs        DeathKind（第 7–9 關加違停擋視線、無人行道、倒車；第 10 關加夜間無照明）
crates/core/src/level.rs        LevelDef（RON）與驗證、違停廂型車（擋視線也擋駕駛視線）、倒車路線、高低差（curbs：輪椅上下不了的路緣）與斜坡（ramps：只畫警示帶）、路邊（shoulders：沒有人行道時照設計只能走的地方，安全評分不算走進車道）、夜間（night：路燈清單）
crates/core/src/vehicle.rs      車輛沿路線行駛、停等、禮讓；倒車出停車格（停著、倒車燈、倒車中 s 遞減、車尾死角）、依階段預測車身（predicted_obb）；夜間駕駛只看得到被照亮的行人，看過的會記得
crates/core/src/vision.rs       視野錐（視角由呼叫端給）與遮蔽；夜間的路燈、車燈照明判定與看車燈的距離
crates/core/src/pedestrian.rs   行人移動與轉頭、Profile（步速、轉頭、身寬、眼高、要不要斜坡）
crates/core/src/progress.rs     Progress（存檔內容、RON 序列化）、每關最佳安全評分與無盡生存解鎖規則（解鎖過就記住，新增關卡不重新上鎖）
crates/core/src/settings.rs     Settings：視野角、走路晃動、音量、滑鼠靈敏度（RON；壞檔用預設、超出範圍夾回）
crates/core/src/score.rs        Score：關卡模式的安全評分（等綠燈、不走進車道、不搶在車前；不計時）
crates/core/src/sim.rs          World：一步模擬、結果判定、記錄安全評分
crates/core/src/facts.rs        FactBook（TOML）與驗證
crates/core/src/endless.rs      無盡生存：逐日難度（只調車流）、每天去程與回程挑關
crates/core/src/story.rs        劇情模式：章節定義（RON）、角色（Role → Profile、手機；長輩、家長、學生、輪椅使用者）與驗證
crates/core/tests/support/robots.rs  關卡測試共用的機器人策略、各關全知機器人與 policy_for、run_robot、tally（各測試以 #[path] 引入）
crates/core/tests/level1.rs     真實關卡檔整合測試
crates/core/tests/level2.rs     第 2 關（左轉車）整合測試
crates/core/tests/level3.rs     第 3 關（騎樓被佔）整合測試
crates/core/tests/level4.rs     第 4 關（綠燈秒數過短）整合測試
crates/core/tests/level5.rs     第 5 關（無號誌斑馬線）整合測試
crates/core/tests/level6.rs     第 6 關（大車轉彎：內輪差與死角）整合測試
crates/core/tests/level7.rs     第 7 關（違停擋視線）整合測試
crates/core/tests/level8.rs     第 8 關（路口無人行道）整合測試
crates/core/tests/level9.rs     第 9 關（倒車出停車格）整合測試
crates/core/tests/level10.rs    第 10 關（夜間無照明）整合測試
crates/core/tests/levels.rs     關卡清單：全部能載入、id 遞增、每個死因都有文案
crates/core/tests/score.rs      安全評分：每關全知機器人過關都拿滿分、不看號誌直走會扣分
crates/core/tests/endless.rs    無盡生存封頂難度：每關全知機器人仍過得去、粗心玩法比第 1 天更容易死
crates/core/tests/story.rs      劇情每章每段照角色的全知機器人過得去、長輩、家長與輪椅使用者的粗心玩法不比成年人安全太多（每段死亡至少成年人的九成）
crates/game/Cargo.toml          stay-alive（bin）
crates/game/src/lib.rs          GamePlugin、介面文字、內嵌字型
crates/game/src/main.rs         App 組裝、debug 建置的情境環境變數
crates/game/src/state.rs        AppState
crates/game/src/save.rs         SaveStore、ProgressRes、SettingsRes：進度與設定分開讀寫（原生寫檔、網頁版 localStorage）、關卡模式記錄過關與最佳安全評分
crates/game/src/endless.rs      GameMode：無盡生存的開始、過關與死亡按鍵、最佳紀錄、HUD 與畫面文字
crates/game/src/story.rs        劇情模式：標題 T、選章、開場、段落推進、死亡重走、章末記錄、依角色建世界與 HUD 標題
crates/game/src/levels.rs       CurrentLevel、選關與結束畫面按鍵、LevelScoped 換關重建
crates/game/src/sim_plugin.rs   SimWorld、PedInputRes、CursorLocked；Update 呼叫 World::advance，切換暫停、死亡、過關；標題背景的車流、套用設定的視野角
crates/game/src/input.rs        鍵盤與滑鼠（加上觸控搖桿與拖曳）→ PedInputRes、暫停畫面按鍵、游標鎖定（網頁版看 pointer lock；觸控啟用時不鎖）
crates/game/src/touch.rs        觸控（手機與平板）：各畫面的觸控按鈕送出同一個按鍵、遊玩中左半虛擬搖桿右半拖曳轉頭、按鈕與搖桿圖示
crates/game/src/scene.rs        3D 路口：道路（柏油貼圖）、人行道（地磚貼圖）、斑馬線、建築、騎樓、號誌桿、路緣石（高低差）、斜坡警示帶；產生道具模型與街景裝飾、夜間的天空與路燈
crates/game/src/vehicles.rs     車輛模型與 World 同步、眼神接觸標記、倒車燈、夜間車燈（照亮路面的聚光燈最多 4 個）（汽車用 Kenney 模型，機車與公車用 props）
crates/game/src/textures.rs     AI 生成貼圖：AssetServer 讀 assets/textures/（重複取樣、補 mipmap）、讀到才套上路面／人行道／牆面的共用材質（讀不到維持純色）、依世界座標算 UV
crates/game/src/props.rs        自製模型（共用網格與材質）：機車與騎士、公車、攤販、紙箱堆、違停廂型車，台灣街景裝飾（鐵窗、冷氣、直立招牌、頂樓加蓋、紅黃線（違停廂型車靠著的路緣畫紅線）、機車格、電線桿）
crates/game/src/hud.rs          行人號誌倒數、關卡標題、準心、駕駛罵聲、學生章節的手機畫面
crates/game/src/screens.rs      標題、選關（含每關最佳評分）、選章、劇情開場、暫停、死亡、過關（含安全評分）與章末畫面
crates/game/src/settings_menu.rs  設定選單：標題與暫停的 O、↑↓ 選項 ←→ 調值、存檔、Esc 回原畫面
crates/game/src/about.rs        關於數據頁：列出 facts.toml 全部數據與來源
crates/game/src/audio.rs        音效：執行時合成（引擎、喇叭、號誌、撞擊、介面、環境音），音量依設定
crates/game/src/camera.rs       第一人稱鏡頭（眼高依角色）、輪椅的手、FOV 換算（依設定）、走路晃動、標題畫面繞圈鏡頭、地面與 3D 座標換算
crates/game/tests/headless.rs   無頭整合測試
crates/game/tests/font.rs       字型測試：遊戲會顯示的字都要在子集字型裡、子集只含 charset.txt、不用保留名稱
.cargo/config.toml              BEVY_ASSET_ROOT 指向 repo 根目錄（cargo run／test 讀 assets/）
scripts/build-web.sh            網頁版建置（wasm-bindgen、wasm-opt）到 dist/
scripts/check-web-size.sh       網頁版 wasm 大小（原始與 gzip）預算檢查，pages.yml 建置後與 ci.yml 的 check job（改到依賴、Rust 版本或網頁建置腳本時）執行
scripts/check-web-size-test.sh  check-web-size.sh 的自我測試（假 wasm；預算不合法或超標要失敗），ci.yml 的 check job 每次都跑
scripts/check-texture-size.sh   assets/textures/ 總大小預算檢查（2,000,000 bytes），ci.yml 的 check job 每次執行
scripts/gen-texture.py          用 agy（Nano Banana）依提示詞產生貼圖，縮小、壓縮後放進 assets/textures/（uv run，Pillow）
scripts/subset-font.py          產生字集 charset.txt 與子集字型 stay-alive-pixel.ttf（uv run，fonttools）
scripts/measure-fps.js          網頁版 FPS 量測（Playwright 的 page 函式）
scripts/record-gif.mjs          重錄 README 的遊玩 GIF：Playwright 開網頁版玩第 7 關到被撞，ffmpeg 剪成 GIF（用法見檔頭註解）
docs/media/gameplay.gif         README 開頭的遊玩錄影（600 px、10 fps、約 13 秒，5 MiB 以下，超過時腳本以失敗結束；2026-12-12 加了貼圖後重錄）；README 用 raw.githubusercontent.com 的絕對網址嵌入，發佈包不帶 docs/ 也不會破圖；用 scripts/record-gif.mjs 重錄
assets/levels/01-right-turn.ron
assets/levels/02-left-turn.ron
assets/levels/03-arcade.ron
assets/levels/04-short-green.ron
assets/levels/05-no-signal.ron
assets/levels/06-big-vehicle.ron
assets/levels/07-parked-van.ron
assets/levels/08-no-sidewalk.ron
assets/levels/09-reversing.ron
assets/levels/10-night.ron
assets/data/facts.toml
assets/story/chapters.ron       劇情模式四章的角色、段落、串場文字、章末與手機訊息
assets/fonts/Cubic_11.ttf       完整字型，只當子集化的來源，不編進執行檔，發佈包與網頁版 dist/ 也不帶
assets/fonts/stay-alive-pixel.ttf  Cubic 11 的子集（改名 Stay Alive Pixel），遊戲內嵌的字型
assets/fonts/charset.txt        子集字型的字集，由 crates/game/tests/font.rs 的 write_charset 產生
assets/fonts/OFL.txt
assets/textures/                AI 生成的貼圖（asphalt.png 柏油路面、arcade-tile.png 騎樓地磚、wall-tile.png 二丁掛外牆，512×512），執行時讀
assets/textures/prompts/        每張貼圖的提示詞檔（紀錄用）
assets/models/kenney/          Kenney CC0 模型（只放用到的 .glb、Textures/colormap.png 與 License.txt）
web/index.html                  wasm 載入頁（viewport 禁止縮放、觸控不捲動）
.github/workflows/ci.yml
.github/workflows/pages.yml
.github/workflows/release.yml   推 v* tag 時建 Windows、Linux 執行檔並發到 GitHub Releases
.github/workflows/dependabot-auto-merge.yml
.github/dependabot.yml
```

## Phase status

- 第 1 階段：PR #1 骨架完成。PR #2 核心與第 1 關「右轉車不停讓」完成。
- 第 2 階段完成：PR #3、#4、#5 已合併（第 2–6 關、選關、關於數據）。
- 第 3 階段完成：PR #36（存檔與解鎖）、#37（無盡生存 core）、#39（無盡生存遊玩）已合併。
- 第 4 階段完成：PR #41（劇情模式 core）、#42（劇情模式遊玩：選章、開場、段落推進、手機畫面）已合併。
- 第 5 階段完成：PR #44（設定選單與標題畫面）、#45（程式合成音效）、#46（自製機車、公車與台灣街景裝飾）已合併。
- 關卡追加：PR #60（第 7–9 關：違停擋視線、路口無人行道、倒車出停車格）、#61（第 10 關夜間無照明，設計見 `docs/superpowers/specs/2026-12-11-night-level-design.md`）已合併。
- 功能追加：PR #56（網頁版手機與平板的觸控操作）、#57（劇情模式輪椅使用者章節：高低差與斜坡）、#58（關卡模式安全評分與每關最佳紀錄）、#59（網頁版字型子集化與 wasm 大小預算）、#62（README 遊玩 GIF）、#83（AI 生成的台灣街景貼圖與素材規則）已合併。
- v0.6.0 已發佈（PR #63 版號改成 0.6.0）。
