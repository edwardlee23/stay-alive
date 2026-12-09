# stay-alive 第 1 階段實作計畫：骨架、核心與第 1 關

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 建好 repo 骨架（PR #1），再做出能玩的 3D 第一人稱第 1 關「右轉車不停讓」，有號誌、眼神接觸、死亡畫面與網頁版預覽（PR #2）。

**Architecture:** Cargo workspace 兩個 crate。`stay-alive-core` 是不依賴 Bevy 的純邏輯（幾何、號誌、車輛、視野、模擬、關卡與數據載入），全部單元測試。`stay-alive` 是 Bevy 0.20 執行檔，只負責輸入、把 `World` 用 3D 第一人稱畫出來（地面平面座標對應 3D）、狀態切換與畫面。關卡與數據檔用 `include_str!` 編進執行檔，原生與 wasm 走同一條路。

**Tech Stack:** Rust（edition 2024，stable 1.100）、Bevy 0.20.1（3D、glTF）、Kenney CC0 模型、serde、ron、toml、wasm-bindgen-cli、GitHub Actions、GitHub Pages（gh-pages 分支）。

**Spec:** `docs/superpowers/specs/2026-12-08-stay-alive-design.md`

## 範圍

本計畫只涵蓋設計文件「分階段交付」的第 1 階段，另外把網頁版預覽提前到這階段，因為設計規定每個 PR 都要有預覽讓使用者試玩。第 2–6 關、Releases 執行檔、無盡生存、劇情、美術音效各自另寫計畫。

## Global Constraints

- Bevy 版本 `0.20.1`，鎖在 Cargo.lock。
- Rust edition 2024，workspace `resolver = "3"`。
- 介面文字、文件、註解、commit 一律繁體中文（台灣）；程式識別字用英文。
- 授權 MIT。素材只能自製、CC0 或 OFL，每個都列在 `ASSETS.md`（檔名、作者、授權、來源 URL）。
- 不用 Google Street View 截圖、新聞照片。
- 不出現真實死者姓名或可辨識個案細節。死亡畫面不畫血。
- 每筆數據都有 https 來源 URL、資料期間與 `verified_on`（YYYY-MM-DD）；不寫成比來源更誇張的數字。
- 單位：長度公尺、時間秒、角度弧度。core 是地面平面座標 (x, y)，y 朝北；Bevy 3D 對應 (x, 高度, -y)。眼睛高度 1.6 公尺。
- 鏡頭**水平** FOV 85°（`core::vision::FOV`）；Bevy 的 `PerspectiveProjection.fov` 是垂直角，由水平角與視窗比例換算。
- 預設不做走路晃動。
- 模擬固定步長 `DT = 1.0 / 60.0`。
- commit 用 Conventional Commits，主旨可中文。
- noreply email 已在 repo 的 `.git/config` 設好，不要改。

## Review Focus

1. **關卡在某些亂數種子下過不去**（車流把斑馬線塞滿）：玩家預期總有安全空檔。Task 8 的 `level1_is_winnable_for_many_seeds` 用全知機器人跑種子 1..=20 都要過關。
2. **網頁版分頁切到背景再切回來，一次收到好幾秒的時間**：玩家預期角色不會瞬移穿過車子。Task 8 的 `advance_caps_substeps` 限制每次最多 10 個步長。
3. **行人卡進建築或走出地圖**：玩家預期被擋住、不會出界。Task 7 的 `pedestrian_never_enters_blocked_or_leaves_map` 用隨機輸入走 10,000 步驗證。
4. **中文字缺字變成方塊**：玩家預期所有文字正常顯示。Task 9 的 `font_covers_all_game_text` 檢查字型涵蓋所有數據檔與 UI 字串。
5. **網頁版按 Esc 解除游標鎖定、或視窗失去焦點**：玩家預期遊戲暫停，不是角色繼續走進車道。Task 10 的 `focus_loss_pauses` 驗證進入 `Paused` 且模擬時間凍結。

---

## 檔案結構

```
Cargo.toml                      workspace、profile 設定
crates/core/Cargo.toml          stay-alive-core（lib）
crates/core/src/lib.rs          模組宣告、re-export
crates/core/src/geom.rs         V2、Rect、Obb、相交判定、角度差
crates/core/src/rng.rs          可重現的 xorshift 亂數
crates/core/src/signal.rs       號誌時相
crates/core/src/death.rs        DeathKind
crates/core/src/level.rs        LevelDef（RON）與驗證
crates/core/src/vehicle.rs      車輛沿路線行駛、停等、禮讓
crates/core/src/vision.rs       視野錐與遮蔽
crates/core/src/pedestrian.rs   行人移動與轉頭
crates/core/src/sim.rs          World：一步模擬、結果判定
crates/core/src/facts.rs        FactBook（TOML）與驗證
crates/core/tests/level1.rs     真實關卡檔整合測試
crates/game/Cargo.toml          stay-alive（bin）
crates/game/src/main.rs         App 組裝
crates/game/src/state.rs        AppState
crates/game/src/sim_plugin.rs   SimWorld、PedInputRes、FixedUpdate 推進
crates/game/src/input.rs        鍵盤 → PedInputRes
crates/game/src/scene.rs        3D 路口：道路、斑馬線、建築、騎樓、號誌桿
crates/game/src/vehicles.rs     車輛模型與 World 同步
crates/game/src/hud.rs          行人號誌倒數、眼神接觸標記
crates/game/src/screens.rs      標題、死亡、過關畫面
crates/game/src/camera.rs       第一人稱鏡頭、滑鼠/游標鎖定、FOV 換算
crates/game/tests/headless.rs   無頭整合測試
assets/levels/01-right-turn.ron
assets/data/facts.toml
assets/fonts/Cubic_11.ttf
assets/models/kenney/          Kenney CC0 模型（只放用到的 .glb 與 License.txt）
web/index.html                  wasm 載入頁
.github/workflows/ci.yml
.github/workflows/pages.yml
.github/workflows/dependabot-auto-merge.yml
.github/dependabot.yml
```

---

### Task 1: Repo 骨架（PR #1）

**Files:**
- Create: `Cargo.toml`, `crates/core/{Cargo.toml,src/lib.rs,src/geom.rs}`, `crates/game/{Cargo.toml,src/main.rs}`, `AGENTS.md`, `CLAUDE.md`（symlink）, `.gitattributes`, `.editorconfig`, `rustfmt.toml`, `ASSETS.md`, `SECURITY.md`, `CONTRIBUTING.md`, `.github/{dependabot.yml,pull_request_template.md,ISSUE_TEMPLATE/bug_report.yml,ISSUE_TEMPLATE/config.yml,workflows/ci.yml,workflows/dependabot-auto-merge.yml}`, `assets/fonts/Cubic_11.ttf`
- Modify: `.gitignore`, `README.md`
- Already present: 設計文件與本計畫

**Interfaces:**
- Produces: `stay_alive_core::geom::V2 { pub x: f32, pub y: f32 }`（`Clone, Copy, Debug, PartialEq, Default, Serialize, Deserialize`），`V2::new(x, y)`, `len()`, `norm()`（零向量回傳零）, `dot(other)`, `angle()`（atan2）, `from_angle(a)`，以及 `Add`, `Sub`, `Mul<f32>`。

- [ ] **Step 1: Workspace**。根 `Cargo.toml`：members `crates/core`, `crates/game`；`[profile.dev] opt-level = 1`、`[profile.dev.package."*"] opt-level = 3`；`[profile.wasm-release] inherits = "release"`, `opt-level = "z"`, `lto = true`, `codegen-units = 1`。core 依賴 `serde`（derive）、`ron`、`toml`（用 `cargo add` 取最新版）。game 依賴 `bevy = "0.20.1"`（預設 features，含 3D 與 glTF）與 core；wasm 需要 `webgl2` feature 才能在多數瀏覽器跑，用 target 專屬依賴加上，並在 AGENTS.md 記一行原因。

- [ ] **Step 2: 寫 V2 失敗測試**（`crates/core/src/geom.rs` 內 `#[cfg(test)]`）

```rust
#[test]
fn v2_basics() {
    let a = V2::new(3.0, 4.0);
    assert_eq!(a.len(), 5.0);
    assert_eq!(a.norm(), V2::new(0.6, 0.8));
    assert_eq!(V2::default().norm(), V2::default());
    assert!((V2::from_angle(std::f32::consts::FRAC_PI_2) - V2::new(0.0, 1.0)).len() < 1e-6);
    assert_eq!((a + V2::new(1.0, 1.0)) * 2.0, V2::new(8.0, 10.0));
}
```

- [ ] **Step 3: 跑 `cargo test -p stay-alive-core`，預期編譯失敗（V2 未定義）。**
- [ ] **Step 4: 實作 V2，跑同一指令預期 PASS。**
- [ ] **Step 5: game 的 `main.rs`**：`DefaultPlugins`，視窗標題 `Stay Alive 台灣過馬路`，1280×720，`Camera3d` 看著一塊灰色地面，畫面中央用 UI 文字用 `assets/fonts/Cubic_11.ttf` 顯示「Stay Alive：台灣過馬路」（`TextFont { font_size: FontSize::Px(48.), .. }`）。字型從 Cubic 11 官方 GitHub release（`ACh-K/Cubic-11`）下載 ttf；確認授權是 OFL-1.1 後把 OFL 全文放 `assets/fonts/OFL.txt`，並寫進 `ASSETS.md`。
- [ ] **Step 6: 本機跑 `cargo run -p stay-alive`**，預期視窗出現、中文不是方塊。截圖用 PrintWindow 依標題找視窗（不用 CopyFromScreen），關掉視窗時只停自己啟動的 PID。
- [ ] **Step 7: Repo 檔案**，依 `creating-a-repo` skill 第 4 步的表格與模板（ci.yml、dependabot.yml、dependabot-auto-merge.yml 的 action 都釘 commit SHA，用 gh api 取最新）。ci.yml 的 job 名稱必須是 `check`（已設為 main 的必要檢查），`timeout-minutes: 30`，步驟：`sudo apt-get install -y libasound2-dev libudev-dev libwayland-dev libxkbcommon-dev` → `rustup target add wasm32-unknown-unknown` → `Swatinem/rust-cache`（釘 SHA）→ `cargo fmt --all --check` → `cargo clippy --workspace --all-targets -- -D warnings` → `cargo test --workspace` → `cargo check -p stay-alive --target wasm32-unknown-unknown`。dependabot 生態系 `cargo` 與 `github-actions`。AGENTS.md（繁中）章節：專案是什麼、Commands（上面四個 cargo 指令，以及完整本機檢查 = 四個依序跑）、絕對不做（Global Constraints 的禁止項）、Rules、合併/發佈/依賴更新、Repository layout（上方檔案結構）、Phase status。CLAUDE.md 依 skill 做 symlink 並確認 `git ls-files -s CLAUDE.md` 以 120000 開頭。`.gitignore` 加 `/.claude/`, `/.playwright-mcp/`, `.env`, `.dev.vars`, `/web/pkg/`, `/dist/`。README 加 CI 與 license badge。
- [ ] **Step 8: 跑完整本機檢查**（fmt、clippy、test、wasm check），全部通過。
- [ ] **Step 9: Commit、push、開 PR #1**，依 `landing-a-pull-request` 合併。合併後開 CodeQL default setup 並做 `creating-a-repo` 第 5 步驗證。

---

PR #2 從這裡開始：新 worktree `phase1-level1`。

### Task 2: 幾何與亂數

**Files:**
- Modify: `crates/core/src/geom.rs`
- Create: `crates/core/src/rng.rs`

**Interfaces:**
- Produces:
  - `Rect { pub min: V2, pub max: V2 }`，`contains(p: V2) -> bool`, `expand(m: f32) -> Rect`, `center() -> V2`
  - `Obb { pub center: V2, pub half: V2, pub angle: f32 }`，`corners() -> [V2; 4]`
  - `circle_hits_obb(c: V2, r: f32, o: &Obb) -> bool`
  - `segment_hits_rect(a: V2, b: V2, r: &Rect) -> bool`（slab 法；端點在內也算）
  - `angle_diff(a: f32, b: f32) -> f32`：`a - b` 換算到 (-π, π]
  - `Rng(u64)`：`Rng::new(seed: u64)`（seed 0 換成固定非零常數）、`next_u64()`（xorshift64*）、`next_f32() -> f32`（[0,1)）、`range(a: f32, b: f32) -> f32`

- [ ] **Step 1: 失敗測試**

```rust
#[test] fn circle_obb() {
    let o = Obb { center: V2::new(0.0, 0.0), half: V2::new(2.0, 1.0), angle: 0.0 };
    assert!(circle_hits_obb(V2::new(2.2, 0.0), 0.3, &o));
    assert!(!circle_hits_obb(V2::new(2.4, 0.0), 0.3, &o));
    let r = Obb { angle: std::f32::consts::FRAC_PI_2, ..o };
    assert!(circle_hits_obb(V2::new(0.0, 2.2), 0.3, &r));
    assert!(!circle_hits_obb(V2::new(2.2, 0.0), 0.3, &r));
}
#[test] fn segment_rect() {
    let r = Rect { min: V2::new(-1.0, -1.0), max: V2::new(1.0, 1.0) };
    assert!(segment_hits_rect(V2::new(-5.0, 0.0), V2::new(5.0, 0.0), &r));
    assert!(!segment_hits_rect(V2::new(-5.0, 2.0), V2::new(5.0, 2.0), &r));
    assert!(segment_hits_rect(V2::new(0.0, 0.0), V2::new(0.5, 0.5), &r));
    assert!(!segment_hits_rect(V2::new(-5.0, 0.0), V2::new(-2.0, 0.0), &r));
}
#[test] fn angle_wraps() {
    use std::f32::consts::PI;
    assert!((angle_diff(0.1, 2.0 * PI - 0.1) - 0.2).abs() < 1e-5);
    assert!((angle_diff(-3.0, 3.0) - (2.0 * PI - 6.0)).abs() < 1e-5);
}
#[test] fn rng_reproducible() {
    let (mut a, mut b) = (Rng::new(7), Rng::new(7));
    for _ in 0..100 { let x = a.next_f32(); assert_eq!(x, b.next_f32()); assert!((0.0..1.0).contains(&x)); }
    let mut z = Rng::new(0); assert_ne!(z.next_u64(), 0);
}
```

- [ ] **Step 2: `cargo test -p stay-alive-core` 預期 FAIL（未定義）。**
- [ ] **Step 3: 實作。**
- [ ] **Step 4: 同指令 PASS。**
- [ ] **Step 5: Commit** `feat(core): 幾何相交與可重現亂數`

### Task 3: 號誌

**Files:** Create `crates/core/src/signal.rs`

**Interfaces:**
- Produces:
  - `enum PedLight { Green, Flashing, Red }`, `enum CarLight { Green, Yellow, Red }`
  - `#[derive(Deserialize)] struct CarPhase { pub green: (f32, f32), pub yellow: f32 }`（綠燈區間 [start, end)，之後黃燈 `yellow` 秒，其餘紅燈）
  - `#[derive(Deserialize)] struct SignalPlan { pub cycle: f32, pub ped_green: (f32, f32), pub ped_flash_last: f32, pub car_groups: Vec<CarPhase> }`
  - `SignalPlan::ped(&self, t: f32) -> PedLight`, `ped_remaining(&self, t: f32) -> Option<f32>`, `car(&self, group: usize, t: f32) -> CarLight`；t 對 cycle 取模。

- [ ] **Step 1: 失敗測試**

```rust
fn plan() -> SignalPlan {
    SignalPlan { cycle: 60.0, ped_green: (0.0, 20.0), ped_flash_last: 8.0,
        car_groups: vec![CarPhase { green: (0.0, 20.0), yellow: 3.0 }] }
}
#[test] fn ped_phases() {
    let p = plan();
    assert_eq!(p.ped(0.0), PedLight::Green);
    assert_eq!(p.ped(12.5), PedLight::Flashing);
    assert_eq!(p.ped(20.0), PedLight::Red);
    assert_eq!(p.ped(61.0), PedLight::Green);
    assert_eq!(p.ped_remaining(5.0), Some(15.0));
    assert_eq!(p.ped_remaining(30.0), None);
}
#[test] fn car_phases() {
    let p = plan();
    assert_eq!(p.car(0, 10.0), CarLight::Green);
    assert_eq!(p.car(0, 21.0), CarLight::Yellow);
    assert_eq!(p.car(0, 23.5), CarLight::Red);
}
```

- [ ] **Step 2–4: 跑 FAIL → 實作 → PASS（`cargo test -p stay-alive-core signal`）。**
- [ ] **Step 5: Commit** `feat(core): 行人與車輛號誌時相`

### Task 4: DeathKind 與關卡格式

**Files:** Create `crates/core/src/death.rs`, `crates/core/src/level.rs`, `assets/levels/01-right-turn.ron`

**Interfaces:**
- Produces:
  - `#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)] #[serde(rename_all = "snake_case")] enum DeathKind { RightTurnNoYield, LeftTurnNoYield, ArcadeBlocked, ShortGreen, NoPedSignal, BlindSpot }`
  - `enum VehicleKind { Car, Scooter, Bus }`（serde snake_case），`half_extents(self) -> V2`：Car (2.25, 0.9)、Scooter (0.95, 0.35)、Bus (6.0, 1.25)
  - `struct Spawner { pub kind: VehicleKind, pub route: Vec<V2>, pub speed: f32, pub interval: (f32, f32), pub yield_chance: f32, pub signal_group: usize, pub stop_line: f32, pub death: DeathKind }`（`stop_line` 是沿路線距離）
  - `struct LevelDef { pub id: String, pub title: String, pub intro: String, pub size: V2, pub start: V2, pub goal: Rect, pub blocked: Vec<Rect>, pub sidewalks: Vec<Rect>, pub crosswalks: Vec<Rect>, pub occluders: Vec<Rect>, pub signal: SignalPlan, pub spawners: Vec<Spawner>, pub seed: u64 }`（地圖範圍 (0,0)..size）
  - `fn load_level(text: &str) -> Result<LevelDef, LevelError>`：解析後驗證；`LevelError` 有 `Parse(String)`, `Invalid(String)`，訊息繁中。
- 驗證規則：route 至少 2 點；`0.0 <= yield_chance <= 1.0`；`signal_group < signal.car_groups.len()`；interval.0 > 0 且 <= interval.1；start 與 goal 中心在地圖內且不在 blocked 內。

**第 1 關內容（`01-right-turn.ron`）：** 地圖 40×40。南北向主幹道 x∈[13,27]（14 公尺），東西向支道 y∈[22,30]。四角是建築（blocked + occluders），建築與路之間 3 公尺人行道。行人起點 (10.5, 18)（西南角人行道），終點 Rect (28.5,16)-(31,20)（東南角人行道）。斑馬線在主幹道南側 Rect (13,16)-(27,20)。號誌 cycle 60：行人綠燈 (0,20)、閃 8 秒；car group 0（支道東西向，與行人同時綠燈）green (0,20) yellow 3；car group 1（主幹道南北向）green (24,56) yellow 3。Spawner：
1. 支道東行右轉進主幹道南行（從西邊進、在 x≈24 右轉往南，穿過斑馬線）：Car、speed 9、interval (4,9)、yield_chance 0.45、group 0、stop_line 設在支道停止線、death right_turn_no_yield。
2. 同上路線的 Scooter：speed 11、interval (3,7)、yield_chance 0.3。
3–4. 主幹道南北直行（Car，speed 13，interval (3,8)，yield_chance 1.0，group 1，stop_line 在斑馬線前，death no_ped_signal）：玩家闖紅燈時的危險。
title「第 1 關：右轉車」，intro「綠燈了，可以走了吧？」，seed 1。路線座標由實作者依上述幾何決定，右轉弧線用 4–6 點折線。

- [ ] **Step 1: 失敗測試**（level.rs 內）：`load_level` 讀一段最小合法 RON 成功；`yield_chance: 1.5` 回傳 `Err(LevelError::Invalid(_))`；`signal_group: 5` 回傳 Invalid；route 一點回傳 Invalid。
- [ ] **Step 2: `crates/core/tests/level1.rs` 失敗測試**：`load_level(include_str!("../../../assets/levels/01-right-turn.ron"))` 成功，且至少一個 spawner 的 death 是 `RightTurnNoYield`、其路線穿過第一個 crosswalk（任一路段 `segment_hits_rect`）。
- [ ] **Step 3–5: FAIL → 實作與寫關卡檔 → `cargo test -p stay-alive-core` PASS。**
- [ ] **Step 6: Commit** `feat(core): 關卡格式與第 1 關資料`

### Task 5: 車輛

**Files:** Create `crates/core/src/vehicle.rs`

**Interfaces:**
- Consumes: Task 2–4 型別。
- Produces:
  - `struct Vehicle { pub kind: VehicleKind, pub route: Vec<V2>, pub s: f32, pub speed: f32, pub cruise: f32, pub yields: bool, pub signal_group: usize, pub stop_line: f32, pub death: DeathKind, pub braking: bool }` —— `s` 是**前保險桿**沿路線的距離。
  - `Vehicle::from_spawner(sp: &Spawner, yields: bool) -> Vehicle`（s = 0，speed = cruise = sp.speed）
  - `pose(&self) -> (V2, f32)`：車身中心（路線上 s − half.x 處）與車頭方向
  - `obb(&self) -> Obb`, `back_s(&self) -> f32`, `finished(&self) -> bool`（車尾過路線終點）
  - `route_len(route: &[V2]) -> f32`, `point_at(route: &[V2], s: f32) -> (V2, f32)`（s 超出兩端時沿首尾路段延伸）
  - `struct VehicleCtx<'a> { pub light: CarLight, pub ped_pos: V2, pub crosswalks: &'a [Rect], pub leader_back: Option<f32> }`
  - `step(&mut self, dt: f32, ctx: &VehicleCtx)`
- 行為（數值固定）：
  - 目標停車點取以下最小者，沒有就以 cruise 前進：
    - 號誌：light 不是 Green、`s < stop_line`、且 `stop_line - s < 20.0` → 停在 stop_line。黃燈且已在 stop_line 前 3 公尺內就不停。
    - 禮讓：`yields` 且行人在任一 crosswalk 的 `expand(1.0)` 內，且前方 12 公尺內（每 0.5 公尺取樣路線點）有點進入該 crosswalk → 停在第一個進入點前 1.5 公尺。已經壓進斑馬線就不停。
    - 跟車：leader_back 存在 → 停在 leader_back − 2.0。
  - 加速 3 m/s²，減速最多 6 m/s²；速度用 `min(cruise, sqrt(2·6·max(0, stop - s)))` 再受加速度限制。減速中 `braking = true`。
  - 不禮讓的車完全忽略行人。

- [ ] **Step 1: 失敗測試**（用一條直線路線 (0,0)→(60,0)、crosswalk Rect (30,-5)-(34,5)，每步 `DT`）：
  - `yielding_car_stops_before_crosswalk`：行人在 (32,0)，綠燈，跑 10 秒；全程 `point_at(s).0.x <= 30.0`，最後 speed < 0.05。
  - `non_yielding_car_drives_through`：同上但 yields=false；10 秒後 s > 60，期間 speed 從未低於 cruise − 0.01。
  - `red_light_stops_at_stop_line`：stop_line 25、light Red、無行人（ped_pos 遠處）；10 秒後 s ∈ [24.8, 25.1]。
  - `follower_keeps_gap`：leader_back = Some(20.0)；10 秒後 s <= 18.05。
  - `finishes_route`：綠燈、無行人，20 秒後 finished()。
- [ ] **Step 2–4: FAIL → 實作 → `cargo test -p stay-alive-core vehicle` PASS。**
- [ ] **Step 5: Commit** `feat(core): 車輛行駛、停等與禮讓`

### Task 6: 視野

**Files:** Create `crates/core/src/vision.rs`

**Interfaces:**
- Produces: `pub const FOV: f32 = 85°（弧度，水平）`, `pub const RANGE: f32 = 40.0`；`fn can_see(eye: V2, look: f32, target: &Obb, occluders: &[Rect]) -> bool`：目標中心或四角任一點在 RANGE 內、與 look 的 `angle_diff` 絕對值 <= FOV/2、且 eye→點的線段不碰任何 occluder，就算看得到。

- [ ] **Step 1: 失敗測試**（eye (0,0)，目標 Car 大小的 Obb）：正前方 10 公尺 → true；正後方 → false；正前方 50 公尺 → false；中間有大牆完全擋住 → false；牆只擋住中心但一角露出 → true；在 50° 側邊（四角全在 FOV 外）→ false。
- [ ] **Step 2–4: FAIL → 實作 → PASS。**
- [ ] **Step 5: Commit** `feat(core): 視野錐與遮蔽判定`

### Task 7: 行人

**Files:** Create `crates/core/src/pedestrian.rs`

**Interfaces:**
- Produces:
  - `struct Profile { pub walk_speed: f32, pub turn_speed: f32, pub radius: f32 }`，`Profile::ADULT = { 1.4, 6.0, 0.3 }`（turn_speed 單位 rad/s，限制滑鼠轉頭速度；之後長輩用較小值）
  - `struct PedInput { pub forward: f32, pub strafe: f32, pub turn: f32 }`：forward/strafe ∈ [-1, 1]（strafe +1 往右）；turn 是這一步想轉的角度（弧度，正值往左＝逆時針），來自滑鼠或 Q/E；Default 全零
  - `struct Pedestrian { pub pos: V2, pub yaw: f32, pub profile: Profile }`，`new(pos, yaw, profile)`（yaw 0 = 朝東）
  - `step(&mut self, dt: f32, input: &PedInput, size: V2, blocked: &[Rect])`
- 行為：先轉向，yaw += turn 夾在 ±turn_speed·dt；再移動，方向 = forward·from_angle(yaw) + strafe·from_angle(yaw − π/2)，長度超過 1 就正規化，乘 walk_speed·dt；先試 x 再試 y，該軸移動後圓（radius）碰 blocked 或出界就取消該軸。

- [ ] **Step 1: 失敗測試**：
  - `walks_at_profile_speed`：yaw 0、forward 1 走 1 秒 → x 增加 1.4（±0.01）；forward 1 + strafe 1 → 速度仍是 1.4。
  - `turn_is_rate_limited`：一步要求 turn = 1.0 → yaw 只增加 6.0·DT；strafe 1、yaw 0 → 往 −y（南）走。
  - `pedestrian_never_enters_blocked_or_leaves_map`：地圖 40×40、中央 blocked (15,15)-(25,25)，Rng(3) 每 30 步換隨機方向，跑 10,000 步；每步斷言圓心與 blocked 距離 >= radius − 1e-4，且 radius <= x <= 40 − radius（y 同）。
- [ ] **Step 2–4: FAIL → 實作 → PASS。**
- [ ] **Step 5: Commit** `feat(core): 行人移動與轉頭`

### Task 8: 模擬 World

**Files:** Create `crates/core/src/sim.rs`；Modify `crates/core/tests/level1.rs`

**Interfaces:**
- Consumes: Task 2–7。
- Produces:
  - `pub const DT: f32 = 1.0 / 60.0; pub const MAX_SUBSTEPS: u32 = 10;`
  - `enum Outcome { Running, Cleared { time: f32 }, Dead { kind: DeathKind, time: f32 } }`
  - `struct World { pub level: LevelDef, pub time: f32, pub ped: Pedestrian, pub vehicles: Vec<Vehicle>, pub outcome: Outcome, /* 私有：rng、各 spawner 下次生成時間、vehicle 所屬 spawner index、累積時間 */ }`
  - `World::new(level: LevelDef, profile: Profile) -> World`（rng = Rng::new(level.seed)；每個 spawner 第一次生成時間 = rng.range(interval)）
  - `step(&mut self, input: &PedInput) -> &Outcome`：一個 DT
  - `advance(&mut self, elapsed: f32, input: &PedInput) -> &Outcome`：累積時間，最多跑 MAX_SUBSTEPS 個 step，多的時間丟掉
  - `ped_light(&self) -> PedLight`, `ped_remaining(&self) -> Option<f32>`
  - `vehicle_visible(&self, i: usize) -> bool`（`can_see(ped.pos, ped.yaw, &vehicles[i].obb(), &level.occluders)`）
  - `eye_contact(&self, i: usize) -> bool`：看得到且 `vehicles[i].braking` 或 speed < 0.5
- step 順序：outcome 不是 Running 就直接回傳 → 行人移動 → 到時間的 spawner 生成（同 spawner 上一台的 back_s < 2.0 就延後到下一步；yields = rng.next_f32() < yield_chance；下次時間 = 現在 + rng.range(interval)）→ 每台車用自己的 group 燈號、同 spawner 前車的 back_s 當 leader 來 step → 移除 finished → 行人圓碰任一車 obb：`Dead { kind: 該車 death }` → 行人中心在 goal 內：Cleared → time += DT。

- [ ] **Step 1: 失敗測試**（sim.rs 內用程式建的小關卡 helper）：
  - `walking_into_non_yielding_car_dies`：一條必經路線、yield_chance 0、玩家走上車道 → Dead { kind: RightTurnNoYield }。
  - `standing_on_sidewalk_survives`：不動 60 秒 → Running。
  - `reaching_goal_clears`：沒有 spawner，直走到 goal → Cleared。
  - `terminal_outcome_is_sticky`：Dead 後再 step 100 次，outcome 與 time 不變。
  - `same_seed_same_world`：同關卡同輸入跑 30 秒，兩個 World 的車輛數與每台 s 相同。
  - `advance_caps_substeps`：advance(5.0) 後 time <= 10·DT + 1e-6。
- [ ] **Step 2: `tests/level1.rs` 加 `level1_is_winnable_for_many_seeds`**：對 seed 1..=20，全知機器人（用 turn 先面向目標再 forward 前進）在起點等，條件「ped_light 是 Green 且 ped_remaining >= 12、且沒有任何車的 obb 與斑馬線 `expand(4.0)` 相交」成立時，先走到斑馬線西端再直走到 goal 中心；途中若有不禮讓車距行人 < 6 公尺就停步。斷言 180 秒內 Cleared。過不了就調關卡的 interval 或 yield_chance，不改測試。
- [ ] **Step 3–5: FAIL → 實作 → `cargo test -p stay-alive-core` PASS。**
- [ ] **Step 6: Commit** `feat(core): 模擬 World 與第 1 關可過關測試`

### Task 9: 數據檔與死亡文案

**Files:** Create `crates/core/src/facts.rs`, `assets/data/facts.toml`；Modify `crates/game/Cargo.toml`（dev-dependency `ttf-parser`）；Create `crates/game/tests/font.rs`

**Interfaces:**
- Produces:
  - `struct Fact { pub id: String, pub text: String, pub source_name: String, pub source_url: String, pub period: String, pub verified_on: String }`
  - `struct DeathCopy { pub kind: DeathKind, pub headlines: Vec<String>, pub fact_ids: Vec<String>, pub tip: String }`
  - `struct FactBook { pub facts: Vec<Fact>, pub deaths: Vec<DeathCopy> }`，TOML 用 `[[facts]]` 與 `[[deaths]]`
  - `load_factbook(text: &str) -> Result<FactBook, FactError>`；`death(&self, kind) -> Option<&DeathCopy>`, `fact(&self, id) -> Option<&Fact>`
  - `pub const FACTS_TOML: &str = include_str!("../../../assets/data/facts.toml");`
- 驗證：fact id 不重複；source_url 以 `https://` 開頭；verified_on 是 YYYY-MM-DD；每個 DeathCopy 的 headlines 非空、fact_ids 都找得到、tip 非空。

**內容：**
- 數據：先到交通部道安資訊查詢平台（`https://roadsafety.tw`）、交通部新聞稿或警政署統計查證下列數字，用官方頁面當 source_url；官方查不到才引用媒體轉述交通部的報導，source_name 寫「媒體名（引交通部）」。查證後數字不同，以查到的為準。
  - `ped-deaths-2024`：2024 年全國行人交通事故死亡 366 人，約七成為 65 歲以上。
  - `no-yield-share-2024h1`：2024 年上半年行人死亡事故中，22.6% 肇因是車輛未依規定讓行人。
  - `no-yield-fine`：汽機車不讓行人優先通過，最高罰 6,000 元（道路交通管理處罰條例）。
- 文案草稿（PR 描述集中送使用者審）：
  - right_turn_no_yield：headlines「行人疑似未注意右轉來車　送醫不治」「駕駛：轉彎時沒看到人」「警方呼籲：行人過馬路應穿著亮色衣物」；facts `ped-deaths-2024`, `no-yield-share-2024h1`, `no-yield-fine`；tip「綠燈過馬路，也要轉頭看轉彎車。看不到駕駛的眼睛，就當他沒看到你。」
  - no_ped_signal：headlines「行人闖紅燈遭撞　家屬求償恐難」「路口監視器拍下行人違規穿越」；facts `ped-deaths-2024`；tip「行人紅燈時，直行車不會停。等下一個綠燈，別賭秒數。」
  - 其他 4 種 DeathKind 本階段不需要 DeathCopy。

- [ ] **Step 1: 失敗測試**：`real_factbook_is_valid`（FACTS_TOML 載入成功，RightTurnNoYield 與 NoPedSignal 都有 DeathCopy）；`rejects_http_url`；`rejects_unknown_fact_id`；`rejects_bad_date`。
- [ ] **Step 2: `crates/game/tests/font.rs` 的 `font_covers_all_game_text`**：用 ttf-parser 讀 `assets/fonts/Cubic_11.ttf`，把 FACTS_TOML 所有字串、第 1 關的 title/intro、以及 game crate 的 `ui_strings()`（Task 10 定義的 `pub fn ui_strings() -> &'static [&'static str]`，本 Task 先建空陣列）的每個非空白字元檢查 `glyph_index` 存在；失敗訊息列出缺的字。字型缺字就換用字型裡有的字，不換字型。
- [ ] **Step 3–5: FAIL → 查證、寫 facts.toml、實作 → `cargo test --workspace` PASS。**
- [ ] **Step 6: Commit** `feat(core): 事故數據與死亡文案`

### Task 10: Bevy 3D 第一人稱遊戲層

**Files:** Create `crates/game/src/{lib.rs,state.rs,sim_plugin.rs,input.rs,scene.rs,vehicles.rs,camera.rs,hud.rs,screens.rs}`, `crates/game/tests/headless.rs`, `assets/models/kenney/`；Modify `crates/game/src/main.rs`（改成 lib + 薄 main，讓測試能 import）, `ASSETS.md`

**Interfaces:**
- Consumes: core 的 `World`, `load_level`, `load_factbook`, `FACTS_TOML`, `PedInput`, `Profile::ADULT`, `vision::FOV`。
- Produces:
  - `#[derive(States)] enum AppState { #[default] Title, Playing, Paused, Dead, Cleared }`
  - `#[derive(Resource)] struct SimWorld(pub World)`, `#[derive(Resource, Default)] struct PedInputRes(pub PedInput)`, `#[derive(Resource)] struct Facts(pub FactBook)`
  - `struct SimPlugin`：只放邏輯，不碰渲染。OnEnter(Playing)（從 Title、Dead、Cleared 進入時）用 `LEVEL1_RON`（include_str!）建新 World；從 Paused 回來不重建。Update 在 Playing 時呼叫 `world.advance(time.delta_secs(), &input)` 後把 PedInputRes 的 turn 歸零；Outcome 變 Dead/Cleared 就切 state。視窗失去焦點（`WindowFocused { focused: false }`）時 Playing → Paused。
  - `struct GamePlugin`：input、scene、vehicles、camera、hud、screens。
  - `pub fn ground_to_world(p: V2, height: f32) -> Vec3` = (p.x, height, −p.y)；`pub fn yaw_to_rotation(yaw: f32) -> Quat`（core yaw 0 朝東 ＝ Bevy +X）
  - `pub fn vertical_fov(horizontal: f32, aspect: f32) -> f32` = 2·atan(tan(h/2)/aspect)
  - `pub fn ui_strings() -> &'static [&'static str]`：所有寫死的 UI 字串。
- 操作：WASD 移動（W 朝視線方向）；滑鼠左右轉頭（每像素 0.003 弧度，上下只轉鏡頭仰角、夾 ±60°，不進模擬）；Q/E 以 turn_speed 轉頭。標題按 Enter 開始並鎖定游標；Paused 畫面點擊或 Enter 繼續；死亡/過關畫面 Enter 重來、Esc 回標題。
- 場景（`scene.rs`）：從 Kenney「City Kit (Roads)」「City Kit (Commercial)」「Car Kit」（kenney.nl，CC0）挑用到的 .glb，下載解壓到 scratchpad 自己的新資料夾後只複製用到的檔案與 License.txt 進 `assets/models/kenney/`。道路與人行道依 LevelDef 的 rect 用平面網格鋪（顏色同 2D 版：道路 #3a3a3a、人行道 #b8a68a），斑馬線白條紋寬 0.5、間距 0.5；建築用 Kenney 商業建築模型填 blocked rect，臨路一側加騎樓（程式產生的柱子＋天花板，柱距 4 公尺）。行人號誌桿放斑馬線兩端，燈箱用發光材質顯示綠/閃/紅，旁邊用 `Text2d` 或貼圖顯示倒數秒數。機車 Kenney 沒有就用方塊＋圓柱組一台。一盞方向光加環境光，晴天。
- 車輛（`vehicles.rs`）：每台 core Vehicle 對應一個實體，每幀用 `pose()` 更新 Transform；模型依 VehicleKind 選 Kenney 車款，縮放到 half_extents。eye_contact 的車，擋風玻璃上方浮一個小眼睛圖示（兩個白色小球），只有行人看得到時才顯示。
- 鏡頭（`camera.rs`）：Camera3d 在 `ground_to_world(ped.pos, 1.6)`，yaw 來自 ped.yaw，pitch 來自滑鼠；`PerspectiveProjection.fov = vertical_fov(FOV, aspect)`，視窗大小改變時重算。
- HUD：左上行人號誌圖示與 ped_remaining 秒數；右上關卡標題；畫面中央小準心。
- 死亡：鏡頭在 0.6 秒內往側邊倒下並淡出成黑，接著死亡畫面（UI 疊層）：

```
┌──────────────────────────────────────────┐
│  【即時新聞】行人疑似未注意右轉來車　送醫不治     │  ← 隨機一則 headline，報紙樣式
│                                          │
│  真實數據                                  │
│  2024 年全國行人交通事故死亡 366 人……         │  ← fact_ids 逐條
│  來源：交通部（2024 年；查證 2026-12-xx）      │
│                                          │
│  安全提示：綠燈過馬路，也要轉頭看轉彎車……         │
│                                          │
│  Enter 再試一次　　Esc 回標題                │
└──────────────────────────────────────────┘
```

- [ ] **Step 1: 失敗測試**（`tests/headless.rs`，用 `MinimalPlugins` + `StatesPlugin` + `SimPlugin`，`TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(DT))`）：
  - `enters_playing_and_runs`：切到 Playing、update 60 次，SimWorld 的 time > 0.9。
  - `walking_into_traffic_goes_to_dead`：Playing 中把 PedInputRes 設成先轉向東再 forward 1，update 最多 600 次；state 不再是 Playing。
  - `focus_loss_pauses`：Playing 中送 `WindowFocused { focused: false }`，update 後 state 是 Paused；再 update 60 次，SimWorld 的 time 不變。
  - 單元測試 `coordinate_mapping`：`ground_to_world(V2::new(3.0, 4.0), 1.6) == Vec3::new(3.0, 1.6, -4.0)`；yaw 0 的前方向量 ≈ +X，yaw π/2 ≈ −Z。
  - 單元測試 `vertical_fov_conversion`：aspect 1 時等於水平角；85°、16:9 時約 54.3°（±0.2°）。
- [ ] **Step 2–4: FAIL → 實作 → `cargo test --workspace` PASS。**
- [ ] **Step 5: 手動確認**：`cargo run -p stay-alive`，從標題玩到被右轉車撞死、看到死亡畫面、Enter 重來、成功過關各一次；確認被建築擋住的車真的看不到、騎樓有出現。PrintWindow 截圖存在 scratchpad。只停自己啟動的 PID。
- [ ] **Step 6: Commit** `feat(game): 3D 第一人稱第 1 關：號誌、眼神接觸、死亡畫面`

### Task 11: 網頁版與 PR 預覽

**Files:** Create `web/index.html`, `.github/workflows/pages.yml`；Modify `AGENTS.md`, `README.md`

**Interfaces:**
- Consumes: Task 10 的可執行遊戲。
- Produces: 網址 `https://edwardlee23.github.io/stay-alive/`（main）與 `https://edwardlee23.github.io/stay-alive/pr-<編號>/`。

- [ ] **Step 1: 本機 wasm 建置**：`cargo build -p stay-alive --profile wasm-release --target wasm32-unknown-unknown`；安裝與 Cargo.lock 中 `wasm-bindgen` 同版本的 `wasm-bindgen-cli`（`cargo install wasm-bindgen-cli --version <lock 裡的版本> --locked`），輸出到 `dist/`：`wasm-bindgen --target web --no-typescript --out-dir dist --out-name stay_alive <wasm 路徑>`，再複製 `web/index.html` 與 `assets/` 到 `dist/`。Bevy 若需要 getrandom 的 wasm 設定，照編譯錯誤訊息加在 `.cargo/config.toml` 的 wasm target 下。把整串建置寫成 `scripts/build-web.sh`，AGENTS.md 的 Commands 記這支。
- [ ] **Step 2: 本機驗證**：在 dist/ 起靜態伺服器（用自己啟動、記住 PID 的 `npx serve` 或 python `http.server`），用 Playwright 開頁面，等 canvas 出現 5 秒，console 沒有 error，截圖；按 Enter 進入遊戲再截一張，確認 3D 場景有畫出來（不是全黑）。記下 dist/ 總大小寫進 PR 描述；超過 40 MB 就加 `wasm-opt -Oz`（binaryen，用 winget 或 npm 安裝）。完成後停掉該 PID。
- [ ] **Step 3: pages.yml**：
  - `push` 到 main → 建置並部署到 gh-pages 根目錄，保留 `pr-*` 子目錄。
  - `pull_request`（opened/synchronize/reopened）且 head repo 等於本 repo → 部署到 `pr-${{ github.event.number }}/`，並在 PR 留一則（更新同一則）預覽連結留言。
  - `pull_request` closed → 刪除 `pr-<編號>/`。
  - permissions 只給需要的 job `contents: write` 與 `pull-requests: write`；action 釘 SHA；同一個 concurrency group `pages` 不取消進行中的部署，避免 gh-pages 推送互撞。部署可用 `JamesIves/github-pages-deploy-action`（`target-folder` 與 `clean-exclude: pr-*`）。
- [ ] **Step 4: 推上 PR 後**，第一次 gh-pages 分支產生後，用 `gh api -X POST repos/edwardlee23/stay-alive/pages -f source[branch]=gh-pages -f source[path]=/` 開 Pages；用 Playwright 開 PR 預覽網址確認能玩。
- [ ] **Step 5: Commit** `ci: 網頁版建置與 PR 預覽部署`

### PR #2 收尾

- [ ] 完整本機檢查通過；PR 描述列出：預覽連結、全部死亡文案與數據來源（送使用者審）、手動試玩截圖。
- [ ] **使用者試玩通過才合併**（設計決定）。依 `landing-a-pull-request` 合併。
