# 第 4 階段：劇情模式 實作計畫

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 加上劇情模式：三章，各用一個角色（長輩、推嬰兒車的家長、學生）走兩段現有關卡的路，段落之間有短文字串場，章末給一段反思與真實數據。角色的步速、轉頭速度、身體大小與手機分心呈現弱勢族群的風險。

**Architecture:** core 新增 `story` 模組（章節定義、角色、驗證）與角色 `Profile` 常數；`World` 加上手機分心（只有學生章節開啟）；章節內容放在 `assets/story/chapters.ron`，以 `include_str!` 編入。game 新增 `story` 外掛（選章畫面、段落串場、章末反思、手機畫面），沿用 `Playing`／`Dead`／`Cleared` 狀態與死亡畫面，和第 3 階段的 `GameMode` 一樣用 `GameMode::Story(...)` 分流。

**Tech Stack:** Rust 1.100、Bevy 0.20.1、serde + ron + toml（已有），不加新 crate。

**Spec:** `docs/superpowers/specs/2026-12-08-stay-alive-design.md`（目標第 3 點、「劇情模式角色」表、分階段交付第 4 項）；issue #7。

## 設計決定（設計文件沒寫、由建置者決定，使用者可事後推翻）

1. **三章、每章兩段**，重用現有關卡（不做新地圖），每段前一句串場文字，章末一段反思加 2–3 筆數據：
   | 章 | 角色 | 第 1 段 | 第 2 段 |
   |---|---|---|---|
   | 第一章「阿嬤去市場」 | 長輩 | 第 3 關 騎樓 | 第 4 關 綠燈秒數過短 |
   | 第二章「推嬰兒車去打預防針」 | 推嬰兒車的家長 | 第 3 關 騎樓 | 第 6 關 大車轉彎 |
   | 第三章「放學」 | 學生 | 第 1 關 右轉車 | 第 2 關 左轉車 |

   PR A 審查後改：長輩原本走第 1 關，但走得慢、綠燈就走反而錯開第一波右轉車（粗心 600 局死 98，成年人 229），和數據要說的相反。審查改成第 5 關（無號誌斑馬線），粗心玩法長輩確實死得多（438 比 324），但長輩過半條路要 8 秒，比車從畫面外開到斑馬線（約 4.6 秒）還久，只用看得到的資訊的全知機器人 300 局只過 161。車流間隔放長 3 倍也只過 263；要過 285，得同時把步速提高到 0.9、禮讓倍率提高到 4 倍，但禮讓倍率限 ≤ 1（設計決定 9）。所以改挑長輩也死得比較多、又過得去的第 3 關（騎樓被佔、走車道）：粗心 459 比 316，機器人 300。第 3 關也是第二章第 1 段，同一個路口兩章都走。學生沒有步速差，改走第 1 關 → 第 2 關。
2. **角色參數**（`Profile`；成年人是 1.4 m/s、6.0 rad/s、半徑 0.3）：
   - 長輩 `ELDER`：步速 0.8 m/s（閃爍秒數依法以每秒 1 公尺算，高雄對長者路口改用 0.8，見數據）、轉頭 1.5 rad/s、半徑 0.3。
   - 家長 `PARENT`：步速 1.1 m/s、轉頭 4.0 rad/s、半徑 0.4（推嬰兒車，寬 0.8 公尺，騎樓裡 0.7 公尺的縫擠不過去；初稿 0.45，審查後降到 0.4）。
   - 學生 `STUDENT`：同成年人，另有手機分心。
   - 不新增「視野角」差異：鏡頭 FOV 固定 85°，轉頭慢就等於看得慢。
3. **手機分心**（只在學生章節）：`World` 有 `phone: Option<Phone>`。開啟時，手機依關卡種子每隔 6–12 秒響一次；響了就「拿起手機」：畫面下方大半被手機訊息蓋住，`eye_contact` 一律 false（低頭看不到駕駛）。按 F 收起手機，計時重來。死亡判定不變。步速不變（`PHONE_SLOWDOWN = 1.0`；初稿 × 0.6，但走得慢在轉彎車關卡反而錯開車流、比較安全，審查後拿掉）：手機的代價只在畫面與眼神接觸。
4. **難度標準**：每章每段，用該角色的 `Profile` 跑全知機器人（學生章節的機器人 0.5 秒後收手機），300 局過 ≥ 285 局，和 #34 一樣。不到時依序：(a) 該段在章節檔裡給車流倍率（沿用 `endless::Difficulty` 與 `endless::apply`，間隔可放長；禮讓倍率限 ≤ 1，見設計決定 9），(b) 長輩步速最多提高到 0.9；不改關卡檔本身，也不改關卡模式與無盡生存的行為。
   第 3 關的機器人（`walker_for`）只用玩家看得到的資訊（場上看得見的車、整條車道），不用世界複本預知未來；假設玩家倒退著走（S 鍵全速後退），一路看著後方來車。其他關沿用的機器人和以前一樣，會讀車輛的禮讓意圖（`yields`）與路線。
   **PR A 結果**：長輩步速維持 0.8。第二章第 1 段（第 3 關）：家長半徑 0.4 時，機器人照身體半徑規劃路線（擠不過柱子與道具之間 0.7 公尺的縫，提早下車道、晚一點回騎樓），走得比成年人慢或身體比較寬的機器人看整條車道上看得見的北上車，仍有還沒開進畫面的機車撞上，300 局過 270；章節檔給這一段 `traffic: (interval: 1.5, yield_chance: 1.0, speed: 1.0)` 後過 286（×2 是 281）。其他段不需要調整。300 局過關數：第一章（3、4 關）300、300；第二章（3、6 關）286、300；第三章（1、2 關）298、299。成年人的機器人行為不變。
   粗心玩法（600 局）長輩、家長每一段的死亡至少是成年人的 0.9 倍：長輩 459／316（3）、600／359（4）；家長 484／221（3，車流 ×1.5）、280／294（6）。學生同速同身材，不比。
5. **死亡**：顯示原本的死亡畫面（新聞、數據、提示），按鍵改成「Enter 重走這一段　　Esc 回標題」。
6. **過了一段**：顯示下一段的串場文字與「Enter 繼續　　Esc 回標題」；最後一段過完顯示章末反思與數據，「Enter 回劇情選單」。
7. **入口**：標題畫面加「T 劇情模式」（S、E、Q、W、A、D 都是遊戲中的移動或轉頭鍵，所以不用 S）。一開始就能玩，不需解鎖。選章畫面列三章，按 1–3 開始，Esc 回標題；玩完的章節標「已完成」。
8. **存檔**：`Progress` 加 `#[serde(default)] story_done: BTreeSet<String>`（章節 id），版本號維持 1，舊存檔照常讀；劇情模式的過關不算關卡模式的過關。
9. **章節檔驗證**：每段的 `level` 要是存在的關卡 id，每個 `fact_ids` 要在 facts.toml，每章 id 唯一，至少一段；`traffic` 的間隔與車速倍率 > 0、禮讓倍率在 0..=1；測試抓。

## 新數據（加進 `assets/data/facts.toml`，2026-12-10 查證，來源都已親自打開確認）

- `ped-walk-speed-rule`：「行人綠燈的閃爍秒數（讓已走上斑馬線的人走完全程或走到安全島的時間），依法以每秒 1 公尺計算；學童眾多的地點用每秒 0.8 公尺。」（第 231 條的 V 只用在閃光綠燈的清道秒數，審查後改寫）— 全國法規資料庫：道路交通標誌標線號誌設置規則第 231 條，https://law.moj.gov.tw/LawClass/LawSingle.aspx?pcode=K0040014&flno=231
- `kaohsiung-elderly-walk-speed`：「高雄市在長者常通行或長者事故率高的 630 處路口，把行人秒數改以每秒 0.8 公尺計算。」— 中央社（2023-04-30，引高雄市交通局），https://www.cna.com.tw/news/aloc/202304300091.aspx
- `sidewalk-coverage-2023`：「2023 年底，全國市區道路設有人行道的比例只有 38.04%，兩年只多 1.36 個百分點。」— 立法院預算中心：內政部所屬 114 年度預算評估報告，https://www.ly.gov.tw/Pages/Detail.aspx?nodeid=55725&pid=244791
- `arcade-unevenness-taichung`：「臺中市都發局指出，騎樓高低不平，推娃娃車不便、推輪椅困難，老人走路容易跌倒。」— 臺中市政府都市發展局：騎樓整平與性別友善之促進（2021-08），PDF 網址見草稿
- `mobility-aid-sidewalk-exemption`：「法律寫明：坐輪椅等行動輔具的人，因人行道有障礙物而不走人行道，不罰。」— 道路交通管理處罰條例第 78 條，https://law.moj.gov.tw/LawClass/LawSingle.aspx?pcode=K0040012&flno=78
- `child-ped-casualties-2024`：「2024 年 14 歲以下的行人事故死傷 1,233 人；靖娟基金會分析，67% 的肇因在車輛，以未停讓行人為主。」— 中時新聞網（2025-01-14，引靖娟兒童安全文教基金會；民間分析）
- `walking-phone-survey-2019`：「國發會 2019 年的手機使用調查：每 100 人中有 37 人次會邊走路邊滑手機。」— 中央社（2020-02-15，引國家發展委員會調查），https://www.cna.com.tw/news/ahel/202002150050.aspx

完整欄位（period、原文摘錄、完整 URL）在實作時從查證草稿照抄。已有的 `elderly-ped-share-2024`（65 歲以上占行人死者 74.3%）直接引用。查不到、不放：官方的兒少「行人」死傷數、邊走邊滑手機的事故統計、推嬰兒車事故統計。

## 劇本（照抄進 chapters.ron；使用者可事後改）

**第一章「阿嬤去市場」**（`elder-market`）
- 開場：「七十八歲，每天早上走路去市場。醫生說，多走路對身體好。」
- 第 1 段（第 3 關）前：「騎樓被機車和攤販佔了，只能走車道。車流的空檔，是替走得快的人留的。」
- 第 2 段（第 4 關）前：「回家要過大馬路。綠燈閃了，阿嬤才走到一半。」
- 章末：「買到青菜了。明天還要再走一次。」數據：`elderly-ped-share-2024`、`ped-walk-speed-rule`、`kaohsiung-elderly-walk-speed`

**第二章「推嬰兒車去打預防針」**（`parent-stroller`）
- 開場：「寶寶兩個月大，今天要打預防針。診所在三條街外。」
- 第 1 段前：「騎樓被機車和攤販佔了，縫太窄，嬰兒車過不去，只能推上車道。」
- 第 2 段前：「公車要轉彎了。駕駛座那麼高，看得到嬰兒車嗎？」
- 章末：「寶寶打完針，哭了一路。你也想哭。」數據：`sidewalk-coverage-2023`、`arcade-unevenness-taichung`、`mobility-aid-sidewalk-exemption`

**第三章「放學」**（`student-home`）
- 開場：「國中二年級，走路回家。手機一直在震。」
- 第 1 段（第 1 關）前：「綠燈了。右轉的車，也在等這個綠燈。」
- 第 2 段（第 2 關）前：「又一個綠燈。對向要左轉的車，也在看綠燈。」
- 章末：「到家了。新聞說，要行人別滑手機。」數據：`child-ped-casualties-2024`、`walking-phone-survey-2019`
- 手機訊息（輪流顯示）：「媽：到哪了？」「班群：明天數學小考考哪裡？」「媽：順便買醬油」「同學：你看這個影片哈哈哈」「導師：放學直接回家」

**介面字串**（`lib.rs`，全部進 `ui_strings()`）：
- `STORY_HINT="T 劇情模式"`、`STORY_SELECT_TITLE="劇情模式"`、`STORY_SELECT_KEYS="1–3 選章　　Esc 回標題"`、`STORY_DONE="已完成"`
- `STORY_HUD="{}　{}／{}"`（章名、第幾段、共幾段）
- `STORY_NEXT_KEYS="Enter 繼續　　Esc 回標題"`、`STORY_END_KEYS="Enter 回劇情選單"`、`STORY_DEAD_KEYS="Enter 重走這一段　　Esc 回標題"`
- `PHONE_HINT="F 收起手機"`、角色名「長輩」「推嬰兒車的家長」「學生」

## Global Constraints

- 介面文字、註解、commit 一律繁體中文（台灣）；識別字英文；Conventional Commits。
- `stay-alive-core` 不依賴 Bevy，全部單元測試；`stay-alive` 只負責輸入、畫面、狀態切換與存檔 I/O。
- 模擬固定步長 `DT = 1.0 / 60.0`；單位公尺、秒、弧度。
- 每筆新數據都有 https 來源、資料期間、`verified_on`；文字不比來源誇張。不出現真實死者或可辨識個案，不畫血；諷刺對象是制度與駕駛文化，不嘲弄受害者，也不把責任推給行人（手機章節的章末數據要點出車輛肇因）。
- 遊戲會顯示的每個新字串（含 chapters.ron 全部文字、手機訊息）都要過字型覆蓋測試。
- 完整本機檢查四步全過才開 PR。

## Review Focus

1. 角色參數讓某段變得不可能過（長輩 0.8 m/s 走第 4 關、嬰兒車半徑 0.4 卡在第 3 關）：機器人門檻抓。→ Task 3。
2. 手機分心在非學生章節、關卡模式、無盡生存出現：`phone` 預設關閉。→ Task 2、Task 6 測試。
3. 舊存檔（沒有 `story_done`）讀進來：照常讀，劇情進度是空的。→ Task 1 測試。
4. 劇情模式中途 Esc 回標題再進關卡或無盡模式：GameMode 回 `Levels`，角色回成年人，手機關閉。→ Task 6 測試。
5. 章節檔引用了不存在的關卡或數據 id：載入驗證失敗，測試抓。→ Task 1 測試。

---

## PR A：core（Task 1–3）

### Task 1：章節檔與 `story` 模組、新數據、存檔欄位

**Files:** Create `crates/core/src/story.rs`、`assets/story/chapters.ron`；Modify `crates/core/src/lib.rs`、`crates/core/src/pedestrian.rs`（角色常數）、`crates/core/src/progress.rs`、`assets/data/facts.toml`。

**Interfaces — Produces:**
- `Profile::ELDER`、`Profile::PARENT`、`Profile::STUDENT`（值見設計決定 2）。
- `#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)] pub enum Role { Elder, Parent, Student }`，`impl Role { pub fn profile(self) -> Profile; pub fn has_phone(self) -> bool /* 只有 Student */; pub fn name(self) -> &'static str }`
- `pub struct StoryLeg { pub level: String, pub before: String, #[serde(default)] pub traffic: Option<Difficulty> }`（`Difficulty` 需加 `Deserialize`）
- `pub struct Chapter { pub id: String, pub title: String, pub role: Role, pub intro: String, pub legs: Vec<StoryLeg>, pub ending: String, pub fact_ids: Vec<String> }`
- `pub struct Story { pub chapters: Vec<Chapter>, pub phone_messages: Vec<String> }`
- `pub fn load_story() -> Result<Story, StoryError>`（讀 `include_str!` 的 chapters.ron 並驗證設計決定 9）
- `Progress` 加 `story_done: BTreeSet<String>` 與 `pub fn mark_story_done(&mut self, id: &str) -> bool`。

- [ ] **Step 1：寫失敗的測試**：`story_file_loads`（三章、每章兩段、role 依設計決定 1）、`story_rejects_unknown_level`、`story_rejects_unknown_fact`、`story_rejects_duplicate_chapter`（用測試字串餵 `parse_story(&str)`）、`role_profiles`（三個角色的數值）、progress 的 `old_save_without_story_loads`（`(version: 1, cleared: ["01-right-turn"], best_days: 2)` 讀得到、`story_done` 空）與 `story_done_roundtrip`。新數據由既有 facts 驗證測試涵蓋（https、日期格式）。
- [ ] **Step 2**：`cargo test -p stay-alive-core` → 編譯失敗。
- [ ] **Step 3**：實作；facts.toml 照查證草稿加 7 筆。
- [ ] **Step 4**：測試全過；commit `feat(core): 劇情模式章節、角色與新數據`。

### Task 2：手機分心

**Files:** Modify `crates/core/src/sim.rs`、`crates/core/src/pedestrian.rs`（`PedInput` 加 `pub put_phone_away: bool`）。

**Interfaces — Produces:** `World::with_phone(self) -> World`（開啟手機；種子取關卡種子），`pub fn phone_up(&self) -> bool`，`pub fn phone_message(&self) -> Option<usize>`（第幾則訊息，game 對到 `Story.phone_messages` 取餘數）。常數 `PHONE_INTERVAL: (f32, f32) = (6.0, 12.0)`、`PHONE_SLOWDOWN: f32 = 1.0`。

- [ ] **Step 1：寫失敗的測試**：`phone_off_by_default`（`World::new` 跑 60 秒從不 phone_up）、`phone_rings_within_interval`（開啟後 12 秒內一定 phone_up）、`phone_keeps_walk_speed`（phone_up 時前進一秒的距離 ≈ 原步速；初稿是 `phone_slows_walk` × 0.6）、`phone_blocks_eye_contact`（同一場景，phone_up 時 `eye_contact` 為 false，收起後恢復）、`put_away_resets`（F 之後 phone_up 為 false，至少 6 秒內不再響）、`phone_is_reproducible`（同種子兩次響的時間相同）。
- [ ] **Step 2–4**：看它失敗、實作、全過；commit `feat(core): 學生章節的手機分心`。

### Task 3：每章每段的難度測試

**Files:** Create `crates/core/tests/story.rs`；Modify `crates/core/tests/support/robots.rs`（新增 `run_robot_as`／`tally_as`，接受 `Profile` 與是否開手機；全知機器人遇到 phone_up 0.5 秒後送 `put_phone_away`；機器人的身體半徑改讀 profile）。

- [ ] **Step 1：寫測試** `every_story_leg_is_winnable`：每章每段，關卡套上該段 `traffic`（有的話），用角色 profile，seed 1..=300 跑 `policy_for`，過關 ≥ 285；失敗訊息列章、段、過關數。另寫 `roles_are_harder`：同一段用「粗心玩法」（同 `capped_difficulty_is_harder`），角色死亡數 ≥ 成年人（600 局）。
  **PR A 實作**：長輩、家長逐段比，死亡至少是成年人的 0.9 倍；學生同速同身材，不比。
- [ ] **Step 2**：跑。不到 285 的段依設計決定 4 調整，最後的值寫回本計畫與 chapters.ron。
- [ ] **Step 3**：關卡測試 level1–6、endless 照過（成年人、無手機行為不變）；commit `test(core): 劇情每段照角色也過得去`。開 PR A（`Refs #7`）。

## PR B：game（Task 4–6）

### Task 4：選章與遊玩流程

**Files:** Create `crates/game/src/story.rs`；Modify `lib.rs`（字串、外掛）、`endless.rs` 的 `GameMode` 加 `Story { chapter: usize, leg: usize }`、`sim_plugin.rs`（建 World 時依模式選 profile、開手機、套 traffic）、`levels.rs`（關卡模式記錄過關只在 `Levels`，已是）、`state.rs`（加 `AppState::StorySelect`）。
- 標題 T（`just_released`，比照 E 的處理，只接受在標題按下的）→ StorySelect；1–3 開始該章第 1 段；Esc 回標題。
- 開場文字與段落串場：進每段前顯示在 Playing 開頭的覆蓋畫面上，按 Enter 才開始模擬（或沿用 Cleared 畫面顯示「下一段前」文字，實作者擇一並寫進 PR）。
- 死亡、過關、章末依設計決定 5、6；章末 `mark_story_done` 並寫存檔。
- [ ] 測試先寫（Task 6），看失敗，再實作。

**PR B 實作**：開場用新狀態 `AppState::StoryIntro`（章名、角色、開場文字、第 1 段的串場文字，`STORY_NEXT_KEYS`，Enter 開始、Esc 回標題）；之後每段的串場文字放在上一段的過關畫面（沿用 Cleared）。`GameMode::Story { chapter, leg }` 在進過關畫面時推進 leg，最後一段過完 leg 等於段數，過關畫面改顯示章末（章名、反思、數據與來源、「Enter 回劇情選單」；Esc 也回標題，畫面不列）。進選章畫面時模式回 `Levels`。標題 T 排在 E 之後，進選章時模式重設，所以同一幀放開 T、E 或按 Enter 時狀態與模式一致。選章畫面每列用新字串 `STORY_ROW="{}　{}（{}）"`（數字鍵、章名、角色名），玩完的加「已完成」。

### Task 5：手機畫面與 HUD

**Files:** Modify `crates/game/src/hud.rs`、`input.rs`（F → `put_phone_away`，只在 Playing）。
- phone_up 時畫面下方約 60% 被手機蓋住（深色圓角框、訊息文字、底部「F 收起手機」）；收起就消失。
- HUD 標題在劇情模式顯示 `STORY_HUD`（章名、段數），並在右上角顯示角色名。

**PR B 實作**：角色名放在右上標題框的第二行（同一個框，不另開），劇情模式的標題不列關卡名。F 在遊玩中記到模擬真的走了一步才清掉（和滑鼠轉頭量一樣），畫面比模擬快時也不會漏掉。手機畫面在遊玩與暫停中顯示，訊息依 `phone_message()` 對 `phone_messages` 取餘數。

### Task 6：無頭測試與文件

**Files:** Modify `crates/game/tests/headless.rs`、`README.md`、`AGENTS.md`（layout、Phase status）。
- 測試：`title_t_opens_story_select`、`story_chapter_uses_role_profile`（第一章開始後 World 的 profile 是 ELDER）、`story_phone_only_for_student`（第一、二章沒有 phone；第三章有）、`story_death_retries_same_leg`、`story_clear_advances_leg`、`story_end_marks_done_and_saves`、`story_esc_returns_to_levels_mode`（回標題後 GameMode::Levels、再進關卡模式 profile 是 ADULT、沒手機）、`story_clear_does_not_mark_levels`。
- README 加劇情模式段落；AGENTS.md 更新 layout 與「第 4 階段完成」。
- 截圖：選章、第三章手機畫面、章末反思（debug 環境變數可比照 `STAY_ALIVE_DEBUG_ENDLESS` 加 `STAY_ALIVE_DEBUG_STORY=章,段`）。

**PR B 實作**：`STAY_ALIVE_DEBUG_STORY` 另接受 `select`（直接開選章畫面）。除了上列 8 個測試，另加 `title_shows_story_hint`、`story_f_puts_phone_away`、`story_leg_applies_traffic`、`t_held_from_death_screen_does_not_open_story`、`story_intro_esc_returns_to_title`、`release_t_and_enter_same_frame_is_consistent`（同一幀放開 T、E 又按 Enter：進選章、模式是關卡模式）。
- 開 PR B（`Closes #7`）。
