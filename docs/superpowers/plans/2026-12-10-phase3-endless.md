# 第 3 階段：無盡生存 實作計畫

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 加上無盡生存模式：每天從家走到便利商店再走回家，難度逐日上升，死亡時結算「你活了 N 天」；全部關卡破完後解鎖，進度存在本機。

**Architecture:** core 新增兩個純邏輯模組：`progress`（存檔內容、解鎖規則、序列化）與 `endless`（一天的兩段路、逐日難度、把難度套到 `LevelDef`）。game 新增 `save`（原生寫檔、wasm 寫 localStorage、測試用記憶體）與 `endless` 外掛（模式切換、畫面文字），沿用現有的 `Playing`／`Dead`／`Cleared` 狀態與死亡畫面，不另開模擬。

**Tech Stack:** Rust 1.100、Bevy 0.20.1、serde + ron（已有）、web-sys `Storage`（只在 wasm32）。

**Spec:** `docs/superpowers/specs/2026-12-08-stay-alive-design.md`（目標第 2 點、非目標第 3 點、分階段交付第 3 項）；issue #6。

## 設計決定（設計文件沒寫、由建置者決定，使用者可事後推翻）

1. **一天＝兩段路**：去程（家 → 便利商店）與回程（便利商店 → 家），各是一個現有關卡的路口。不做新地圖：重用六個關卡的幾何、號誌與車流，教育內容（每種死因的新聞、數據、提示）照舊。
2. **哪一關**：由「這一輪的種子、第幾天、去或回」決定，可重現；同一天的兩段不重複同一關，連續兩段也不重複。
3. **逐日難度**只調車流，不調號誌（第 4 關的綠燈秒數不能再短，否則照提示玩也過不了）：
   - 車流間隔 × `max(0.8, 1 − 0.05 × (天 − 1))`（第 5 天起封頂）。
   - 禮讓機率 × `max(0.7, 1 − 0.05 × (天 − 1))`（第 7 天起封頂）。
   - 車速 × `min(1.15, 1 + 0.02 × (天 − 1))`（第 9 天起封頂）。
   - 第 1 天三個倍率都是 1，等於原關卡。
   - 封頂後的難度，照各關安全提示玩的全知機器人仍要每關 300 局過 ≥ 285 局（95%）；不到就把封頂值放寬，不改公式形狀。原訂 (0.6, 0.5, 1.2) 時第 1–4 關只過 244／214／263／15 局，Task 4 放寬兩輪到 (0.8, 0.7, 1.15)；第 4 關的 15 局另有原因：車速過 15.5 m/s 時煞車距離超過車看號誌的 20 公尺，PR B 已讓車至少在煞車距離外就看號誌。
4. **死亡**：顯示原本的死亡畫面（新聞、數據、提示），多一行「你活了 N 天」（N＝已平安到家的天數，第 1 天就死是 0 天）與最佳紀錄；Enter 從第 1 天重來（新種子）、Esc 回標題。
5. **過了一段**：去程過完顯示「到便利商店了。買完了，該回家了。」；回程過完顯示「第 N 天，平安到家。」Enter 接下一段，Esc 回標題（這一輪結束，不算死亡，不寫最佳紀錄以外的東西）。
6. **解鎖**：關卡模式每一關都過過一次。存檔記「過過的關卡 id」與「無盡生存最佳天數」。標題畫面顯示 `E 無盡生存`，未解鎖時顯示「無盡生存：破完全部關卡後解鎖」，按 E 沒反應。
7. **存檔格式**：RON，`(version: 1, cleared: ["01-right-turn", ...], best_days: 3)`。讀到空的、壞的或版本不認得的存檔一律當作沒有存檔，不 panic、不覆蓋前先不刪舊檔（下次寫入時才覆蓋）。
8. **存檔位置**：原生 Windows `%APPDATA%\stay-alive\progress.ron`；其他平台 `$XDG_DATA_HOME/stay-alive/progress.ron`，沒有時 `$HOME/.local/share/stay-alive/progress.ron`；都找不到就只存在記憶體。先寫 `progress.ron.tmp` 再 rename，寫一半當機不會毀掉舊檔。wasm 用 `localStorage` 的鍵 `stay-alive.progress`。不加新的 crate（不用 `dirs`），只多開 web-sys 的 `Storage` feature。
9. **網頁版**：localStorage 不能用（隱私模式）時只存在記憶體，遊戲照常進行。

## Global Constraints

- 介面文字、註解、commit 一律繁體中文（台灣）；識別字英文；Conventional Commits。
- `stay-alive-core` 不依賴 Bevy，全部單元測試；`stay-alive` 只負責輸入、畫面、狀態切換與存檔 I/O。
- 模擬固定步長 `DT = 1.0 / 60.0`；單位公尺、秒、弧度。
- 遊戲會顯示的每個新字串都要進 `ui_strings()`，由 `crates/game/tests/font.rs` 確認 Cubic 11 有這些字。
- 不出現真實死者、不畫血；這階段不新增數據（「你活了 N 天」不是統計）。
- 完整本機檢查四步（fmt、clippy `-D warnings`、`cargo test --workspace`、wasm32 check）全過才開 PR。

## Review Focus

1. 壞掉或舊版的存檔檔案（空檔、亂碼、`version: 2`、cleared 裡有不存在的關卡 id）：遊戲要能啟動，當作沒有存檔或忽略未知 id。→ Task 1 測試。
2. 解鎖後才新增第 7 關：舊存檔只過了 6 關，無盡生存要重新鎖上（解鎖規則看「目前所有關卡」）。→ Task 1 測試。
3. 封頂難度下某一關變得不可能過：機器人門檻抓。→ Task 4 測試。
4. 死在回程時天數算錯（應是已完成的天數，不含今天）。→ Task 3、Task 6 測試。
5. 無盡生存中途 Esc 回標題再進關卡模式：關卡模式的過關不能被當成無盡生存的一段，反之亦然。→ Task 6 測試。

---

## PR A：存檔與解鎖（Task 1–2）

### Task 1：core `progress` 模組

**Files:** Create `crates/core/src/progress.rs`；Modify `crates/core/src/lib.rs`（`pub mod progress;`）。

**Interfaces — Produces:**
- `#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)] pub struct Progress { pub cleared: BTreeSet<String>, pub best_days: u32 }`
- `pub const PROGRESS_VERSION: u32 = 1;`
- `impl Progress { pub fn from_ron(s: &str) -> Progress; pub fn to_ron(&self) -> String; pub fn mark_cleared(&mut self, level_id: &str) -> bool /* 新過的才回 true */; pub fn endless_unlocked(&self) -> bool; pub fn record_days(&mut self, days: u32) -> bool /* 破紀錄才回 true */ }`
- 序列化外層帶 `version`：`(version: 1, cleared: [...], best_days: N)`。

- [ ] **Step 1：寫失敗的測試**（同檔 `#[cfg(test)]`）：
  - `roundtrip`：mark 兩關、record 3 天，`from_ron(&p.to_ron()) == p`。
  - `garbage_is_empty`：`""`、`"亂碼"`、`"(version: 2, cleared: [], best_days: 9)"` 都回 `Progress::default()`。
  - `unlock_needs_every_level`：mark 前 `level_count() - 1` 關的 id → false；再 mark 最後一關 → true；多一個不存在的 id `"99-x"` 不影響結果。
  - `unlock_uses_current_levels`：只含 `"01-right-turn"`…`"05-no-signal"` 加 `"99-x"`（共 6 個 id）→ false（第 6 關沒過）。
  - `record_days_keeps_best`：record 3 → true，record 2 → false 且 best 仍 3，record 5 → true。
  - `mark_cleared_reports_new`：同一 id 第二次回 false。
- [ ] **Step 2**：`cargo test -p stay-alive-core progress` → 編譯失敗（模組不存在）。
- [ ] **Step 3**：實作。`endless_unlocked` 對 `0..level_count()` 每關 `load_level_at(i)` 的 id 檢查都在 `cleared` 裡。
- [ ] **Step 4**：同指令全過。
- [ ] **Step 5**：commit `feat(core): 進度存檔與無盡生存解鎖規則`。

### Task 2：game 存檔 I/O 與關卡模式記錄過關、標題顯示解鎖

**Files:** Create `crates/game/src/save.rs`；Modify `crates/game/src/lib.rs`（外掛、字串）、`crates/game/src/screens.rs`（標題）、`crates/game/Cargo.toml`（wasm 的 web-sys 加 `"Storage"` feature）、`crates/game/tests/headless.rs`、`crates/game/tests/font.rs`（若 `ui_strings()` 在別處，跟著改）。

**Interfaces — Produces:**
- `#[derive(Resource)] pub struct ProgressRes(pub Progress);`
- `#[derive(Resource, Clone, Debug)] pub enum SaveStore { File(PathBuf), LocalStorage, Memory(Arc<Mutex<Option<String>>>) }`；`Memory` 真的保存 `Progress::to_ron()` 的文字（`None` 是還沒寫過），clone 共用同一個 `Arc`。`SaveStore::default_for_platform() -> SaveStore`（規則見設計決定 8；wasm 回 `LocalStorage`；找不到位置回 `Memory(Default::default())`）。
- `pub fn load(store: &SaveStore) -> Progress`、`pub fn save(store: &SaveStore, p: &Progress)`（失敗只 `warn!`，不 panic）。
- 外掛：啟動時若沒有 `SaveStore` resource 才插入 `default_for_platform()`（測試可先插 `Memory(Default::default())`），再載入 `ProgressRes`。讀檔時 `ErrorKind::NotFound` 與 `InvalidData`（非 UTF-8 的壞內容）當作沒有存檔，照樣用檔案；其他讀取錯誤 `warn!`，並把 store 換成 `Memory`，這次遊戲不寫回檔案，以免覆蓋舊進度。
- `OnEnter(AppState::Cleared)` 且目前是關卡模式時：`mark_cleared(當前關卡 id)`，回 true 就 `save`。（Task 5 之前只有關卡模式，先直接記。）
- 新字串（`lib.rs` 的 `text`）：`ENDLESS_HINT = "E 無盡生存"`、`ENDLESS_LOCKED = "無盡生存：破完全部關卡後解鎖"`。標題依 `endless_unlocked()` 顯示其一。

- [ ] **Step 1：寫失敗的測試**（headless，用 `SaveStore::Memory`）：
  - `clearing_level_records_progress`：在第 1 關把行人放到終點觸發過關 → `ProgressRes` 含 `"01-right-turn"`，`load(&store).cleared` 也含。
  - `clearing_same_level_again_does_not_save`：過關寫入後把 Memory 內容清成 `None`，再過同一關 → 仍是 `None`。
  - `title_shows_lock_state`：預設進度 → 標題文字含 `ENDLESS_LOCKED`；把全部關卡 id 放進進度後重進標題 → 含 `ENDLESS_HINT`。
  - save.rs 單元測試 `file_store_roundtrip_and_atomic`：在 `std::env::temp_dir()` 下的唯一子資料夾寫入再讀回相等；寫完後 `.tmp` 不存在；目錄不存在時會建立。
  - `unreadable_file_is_default`：檔案內容是亂碼 → `load` 回 default。
  - `memory_store_keeps_progress_across_clones`：存進 clone 出來的 Memory，從原本的讀得回來。
  - `native_dir_rules`：假的環境變數閉包，依 `cfg!(windows)` 驗 `APPDATA`、`XDG_DATA_HOME`、`HOME/.local/share`、空字串當沒設、全無回 `None`。
  - `read_error_falls_back_to_memory`：存檔路徑是資料夾（讀取錯誤但不是 NotFound）→ 進度是 default、store 換成 `Memory`；檔案不存在、或不是 UTF-8 的檔案，照樣用檔案。
- [ ] **Step 2**：跑上述測試 → 失敗。
- [ ] **Step 3**：實作。原生路徑由 `std::env::var_os` 組；wasm 用 `web_sys::window()?.local_storage().ok()??`，任何一步失敗就當作沒有存檔，寫入失敗只 `warn!`，進度只留在這次遊戲。
- [ ] **Step 4**：測試全過；跑完整本機檢查四步。
- [ ] **Step 5**：commit `feat(game): 存檔與標題的無盡生存解鎖提示`；AGENTS.md 的 Repository layout 加 `progress.rs`、`save.rs`，README 寫存檔位置。開 PR A。

## PR B：無盡生存的 core 邏輯（Task 3–4）

### Task 3：core `endless` 模組

**Files:** Create `crates/core/src/endless.rs`；Modify `crates/core/src/lib.rs`。

**Interfaces — Produces:**
- `#[derive(Clone, Copy, Debug, PartialEq)] pub struct Difficulty { pub interval: f32, pub yield_chance: f32, pub speed: f32 }`（都是倍率）。
- `pub fn difficulty(day: u32) -> Difficulty`（day 從 1 起；公式見設計決定 3；day 0 視同 1）。
- `pub fn apply(level: &mut LevelDef, d: Difficulty)`：每個 spawner 的 `interval.0`、`interval.1` 乘 `d.interval`，`yield_chance` 乘 `d.yield_chance`，`speed` 乘 `d.speed`；不動號誌、幾何、`warm_up`。
- `#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum Leg { Outbound, Return }`
- `#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub struct Run { pub seed: u64, pub day: u32, pub leg: Leg }`；`Run::new(seed) -> Run`（day 1、Outbound）。
- `impl Run { pub fn level_index(&self) -> usize; pub fn world(&self) -> World; pub fn after_clear(&mut self); pub fn days_survived(&self) -> u32 }`
  - `level_index`：用 `Rng::new(seed ^ (day as u64) << 1 ^ leg_bit)` 之類的混合挑 `0..level_count()`；同一天回程若與去程同關則取下一個（`(i + 1) % n`）；回程以外，若與前一天回程同關也取下一個。只要 `level_count() >= 2` 就保證相鄰兩段不同。
  - `world`：`load_level_at(level_index)`，seed 加上 `self.seed ^ day ^ leg` 的混合，`apply(difficulty(day))`，`World::new(level, Profile::ADULT)`。
  - `after_clear`：Outbound → Return；Return → 下一天 Outbound。
  - `days_survived`：`day - 1`（不論目前在哪一段）。

- [ ] **Step 1：寫失敗的測試**（同檔）：
  - `day_one_is_base`：`difficulty(1) == Difficulty { interval: 1.0, yield_chance: 1.0, speed: 1.0 }`，`difficulty(0)` 也是。
  - `difficulty_monotonic_and_capped`：day 1..=40 間 interval 與 yield_chance 不增、speed 不減；`difficulty(5).interval == 0.8`、`difficulty(7).yield_chance == 0.7`、`difficulty(9).speed == 1.15`、`difficulty(40) == difficulty(9)`（實作後的封頂值）（浮點用 1e-6 容差）。
  - `apply_scales_spawners_only`：載入第 1 關，apply 一個 (0.5, 0.5, 2.0)，每個 spawner 對應欄位正確，`signal` 與 `goal` 不變。
  - `legs_alternate_and_days_advance`：`Run::new(7)` after_clear 三次 → day 2、Return；`days_survived` 依序 0,0,1,1。
  - `consecutive_legs_differ`：seed 1..=50、day 1..=20 依序走過所有段，相鄰兩段 `level_index` 都不同；同 seed 重跑結果相同。
  - `every_level_appears`：seed 1..=20、day 1..=20 走過的段涵蓋 `0..level_count()` 每一關。
  - `world_uses_day_difficulty`：`Run { seed: 3, day: 5, leg: Outbound }.world()` 的 level 的第一個 spawner speed ＝ 原關卡 × `difficulty(5).speed`。
- [ ] **Step 2**：`cargo test -p stay-alive-core endless` → 失敗。
- [ ] **Step 3**：實作。
- [ ] **Step 4**：測試全過。
- [ ] **Step 5**：commit `feat(core): 無盡生存的逐日難度與每天兩段路`。

### Task 4：封頂難度下每關仍過得去

**Files:** Create `crates/core/tests/endless.rs`；Modify `crates/core/tests/support/robots.rs`（把 level3 的 `Detour`／`Waypoint`、level4 的 `IslandHopper`、level5 的 `Gapper`、level6 的策略搬進 support，原測試改用 support 的版本，行為不變）。

**Interfaces — Consumes:** Task 3 的 `difficulty`、`apply`；support 的 `run_robot`、`assert_robot_clears`。
**Produces:** `support::robots::policy_for(level: &LevelDef) -> Policy`（依 `level.id` 回該關照安全提示玩的策略）。

- [ ] **Step 1：寫測試** `capped_difficulty_is_still_winnable`：每一關 `apply(difficulty(40))`，seed 1..=300 跑 `policy_for`，過關數 ≥ 285；失敗訊息列出關卡 id 與過關數。另寫 `capped_difficulty_is_harder`：每關粗心玩法（「綠燈就走」；第 5 關用「只按前進」；第 3 關沒有行人號誌，改用「不看後方就往外繞」）在封頂難度的死亡數 ≥ 第 1 天的死亡數（600 局；200 局時差異會被亂數蓋過）。
- [ ] **Step 2**：先只搬策略、跑既有 level*.rs 測試全過（搬移不改行為）。
- [ ] **Step 3**：跑新測試。不到 285 的關卡，依序放寬封頂值（interval 0.6→0.7、yield 0.5→0.6、speed 1.2→1.15），每次改 Task 3 的常數與測試，直到全過；把最後的值寫回本計畫與設計決定。
- [ ] **Step 4**：完整本機檢查四步。
- [ ] **Step 5**：commit `test(core): 封頂難度下每關仍過得去`。開 PR B。

## PR C：無盡生存遊玩（Task 5–6）

### Task 5：game `endless` 外掛

**Files:** Create `crates/game/src/endless.rs`；Modify `crates/game/src/sim_plugin.rs`（新一局依模式建世界）、`crates/game/src/levels.rs`（標題 E、死亡與過關按鍵依模式）、`crates/game/src/screens.rs`（死亡與過關畫面的模式文字）、`crates/game/src/hud.rs`（關卡標題列）、`crates/game/src/save.rs`（Task 2 的「記錄過關」只在關卡模式）、`crates/game/src/lib.rs`（字串）。

**Interfaces — Produces:**
- `#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq, Default)] pub enum GameMode { #[default] Levels, Endless(Run) }`
- 開新一局（`start_new_round`）：`Levels` 照舊；`Endless(run)` 用 `run.world()`，`LoadedLevel` 設為 `run.level_index()`（換關照舊重建場景）。
- 標題：解鎖時 E → `GameMode::Endless(Run::new(新種子))`、進 `Playing`；Enter 照舊進選關並把模式設回 `Levels`。種子用 `Round` 的值混合，測試可預期。
- 過關（`Cleared`）在無盡模式：`run.after_clear()`；剛完成回程時 `progress.record_days(run.days_survived())` 有破紀錄就存檔。畫面文字：去程完 → `ENDLESS_AT_STORE`；回程完 → `ENDLESS_HOME`（填入剛完成的天數）。按鍵 `ENDLESS_NEXT_KEYS`：Enter 下一段、Esc 回標題。
- 死亡在無盡模式：死亡畫面照舊，多兩行 `ENDLESS_SURVIVED`（N）與 `ENDLESS_BEST`（最佳）；按鍵 `ENDLESS_DEAD_KEYS`：Enter → 新種子從第 1 天重來；Esc 回標題。死亡時 `record_days(days_survived)`（破紀錄才存）。
- HUD 關卡標題在無盡模式顯示 `ENDLESS_HUD`：填入天數與「去程」／「回程」，再接原關卡標題。
- 回標題時 `GameMode` 設回 `Levels`。
- 新字串（照抄）：
  - `ENDLESS_AT_STORE = "到便利商店了。買完了，該回家了。"`
  - `ENDLESS_HOME = "第 {} 天，平安到家。"`
  - `ENDLESS_NEXT_KEYS = "Enter 繼續走　　Esc 回標題"`
  - `ENDLESS_SURVIVED = "你活了 {} 天。"`
  - `ENDLESS_BEST = "最佳紀錄：{} 天"`
  - `ENDLESS_DEAD_KEYS = "Enter 從第 1 天重來　　Esc 回標題"`
  - `ENDLESS_HUD = "無盡生存　第 {} 天　{}"`、`ENDLESS_OUTBOUND = "去程"`、`ENDLESS_RETURN = "回程"`

- [ ] **Step 1：寫失敗的 headless 測試**（Task 6 列的前 4 個）。
- [ ] **Step 2–4**：實作到測試全過。
- [ ] **Step 5**：commit `feat(game): 無盡生存模式`。

### Task 6：headless 整合測試與文件

**Files:** Modify `crates/game/tests/headless.rs`、`crates/game/tests/font.rs`、`README.md`、`AGENTS.md`。

- [ ] **Step 1：測試**（`SaveStore::Memory`）：
  - `endless_locked_ignores_e`：預設進度，標題按 E → 仍在 Title。
  - `endless_starts_day_one_outbound`：解鎖後按 E → Playing、`GameMode::Endless` 的 day 1、Outbound，`SimWorld` 的關卡 id 等於 `run.level_index()` 那關。
  - `clearing_both_legs_counts_a_day`：把行人放到終點觸發過關兩次（中間 Enter）→ 第二次過關畫面文字含「第 1 天，平安到家。」；`best_days == 1` 且已寫入 Memory store；再 Enter → day 2。
  - `death_on_return_counts_completed_days`：day 2 回程時讓行人被撞（把行人放到車前）→ 死亡畫面含「你活了 1 天。」。
  - `endless_does_not_mark_levels`：無盡模式過關不改 `cleared`；關卡模式過關不改 `best_days`；無盡中途 Esc 回標題再進選關玩第 1 關，過關畫面是關卡模式的文字。
- [ ] **Step 2**：`ui_strings()` 加入 Task 2、Task 5 全部新字串；font 測試過。
- [ ] **Step 3**：README「遊玩」加無盡生存與存檔位置、操作表加 E；AGENTS.md layout 加 `endless.rs`（core、game）、Phase status 改「第 3 階段完成：PR #… 」。
- [ ] **Step 4**：完整本機檢查四步。
- [ ] **Step 5**：commit `test(game): 無盡生存整合測試與文件`。開 PR C。
