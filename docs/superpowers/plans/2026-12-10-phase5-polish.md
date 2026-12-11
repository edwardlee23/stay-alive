# 第 5 階段：設定選單、標題畫面、音效、街景 實作計畫

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 設定選單（FOV 70–100°、走路晃動、音量）、會動的標題畫面、全部自製的程式合成音效、更有台灣味的街景與車輛模型。

**Architecture:** core 加 `settings` 模組（純資料、範圍限制、RON 序列化）與 `World` 的可調視野角；game 加 `settings`（選單、存讀）、`audio`（執行時合成聲音，不放音檔）、`props`（用 Bevy 基本形狀自製的台灣街景與機車、公車）。全部沿用既有狀態機與存檔機制。

**Tech Stack:** Rust 1.100、Bevy 0.20.1（`bevy_audio`）、serde + ron，不加新 crate；若 Bevy 需要額外 feature（例如 `wav`），只在確定 about.toml 的授權清單涵蓋新進的傳遞依賴時才開。

**Spec:** `docs/superpowers/specs/2026-12-08-stay-alive-design.md`（分階段交付第 5 項、「審查後補上的決定」的鏡頭與晃動）；issue #8。

## 設計決定（設計文件沒寫、由建置者決定，使用者可事後推翻）

1. **設定項目**：水平 FOV 70–100°（預設 85，每次 ±5）、走路晃動（預設關）、音量 0–100%（預設 70，每次 ±10）、滑鼠靈敏度 50–200%（預設 100）。
2. **FOV 也改遊戲判定**：`World` 加 `fov` 欄位（預設 `vision::FOV`），`can_see`／`eye_contact` 用它；畫面看得到的範圍和「眼神接觸」判定一致。機器人與關卡測試維持 85°。
3. **存檔**：設定另存，和進度分開，避免壞設定連帶毀進度：原生 `<同資料夾>/settings.ron`，網頁 localStorage 鍵 `stay-alive.settings`；格式 `(version: 1, fov_deg: 85, head_bob: false, volume: 70, mouse: 100)`；壞檔、超出範圍的值夾回範圍或用預設，不 panic。沿用 `SaveStore` 的讀寫與錯誤處理規則。
4. **進入點**：標題按 O 開設定（O 不是遊戲中的鍵），暫停畫面也按 O 開設定，Esc 回上一個畫面。選單用 ↑↓ 選項、←→ 調值，即時生效（FOV 立刻套到鏡頭）。
5. **走路晃動**：開啟時，有在移動才晃；上下振幅 3 公分、每秒 1.8 次（步頻），只動鏡頭不動模擬。
6. **標題畫面**：背景改成第 1 關路口的即時車流（不開行人），鏡頭在路口上空 6 公尺慢慢繞圈（每 60 秒一圈）；標題文字加一行副標「在台灣，過馬路是一種生存遊戲。」；按鍵提示整理成兩欄。
7. **音效全部程式合成**（自製，不放音檔、不需授權）：
   - 引擎聲：每台車一個循環音源，音高隨車速、音量隨距離（Bevy 空間音效）；機車比汽車高頻。
   - 喇叭：駕駛罵人那一刻按喇叭（雙音、0.6 秒）。
   - 行人號誌聲：綠燈時每秒「嗶」一下，閃綠時加快到每秒 4 下（台灣常見的有聲號誌節奏；只是聲音提示，不宣稱是法定規格）。
   - 撞擊：悶悶的一聲「咚」加煞車聲，不做血腥或尖叫。
   - 介面：選單移動、確認各一個短音。
   - 環境音：低音量的城市底噪（濾過的雜訊）。
   - 全部受音量設定控制；音量 0 時不播。
8. **街景與車輛模型**（全部用 Bevy 基本形狀自製，不加外部模型）：
   - 機車：車身、座墊、前後輪、把手、騎士與安全帽（取代現在的方塊）；違停機車同一個模型。
   - 公車：車窗帶、車輪、前方路線牌（只顯示號碼樣式的色塊，不寫真實路線或客運名稱）。
   - 建築加台灣元素：鐵窗、頂樓加蓋鐵皮屋、冷氣室外機、直立招牌（純色板，不寫字、不用真實品牌）。
   - 路面：路緣紅線（禁止停車）與黃線、騎樓前的機車停車格白線、電線桿與電線。
   - 攤販加遮陽棚，雜物改成紙箱堆。
   - 所有新增物件不改模擬的碰撞範圍（只裝飾；擋路與擋視線仍只看關卡檔），除非物件本來就對應關卡裡的道具。
9. **效能**：網頁版要順。新模型共用 mesh 與材質 handle；街景裝飾每關一次生成，不每幀生成。

## Global Constraints

- 介面文字、註解、commit 一律繁體中文（台灣）；識別字英文；Conventional Commits。
- `stay-alive-core` 不依賴 Bevy；`stay-alive` 只負責輸入、畫面、聲音、狀態切換與存檔 I/O。
- 素材只能自製、CC0 或 OFL；這階段全部自製，不新增第三方素材（ASSETS.md 加一行說明音效與新模型是程式產生）。
- 不畫血，撞擊音不做尖叫或血腥效果；不出現真實品牌、客運名稱或可辨識店家。
- 預設不做走路晃動（AGENTS.md 規則）；FOV 換算沿用 `vertical_fov`。
- 遊戲會顯示的新字串全部進 `ui_strings()`。
- 完整本機檢查四步全過才開 PR；網頁版建置（`cargo check -p stay-alive --target wasm32-unknown-unknown`）要過，音效在 wasm 不能 panic。

## Review Focus

1. 壞的或超出範圍的設定檔（`fov_deg: 300`、`volume: -5`、亂碼、缺欄位）：夾回範圍或預設，遊戲能啟動。→ Task 1 測試。
2. 改 FOV 之後「眼神接觸」與畫面不一致（例如 70° 時看不到的駕駛仍算對上眼）。→ Task 1、Task 2 測試。
3. 設定畫面從暫停進出後回到 Playing：模擬不能在設定畫面裡偷跑，按鍵不穿透。→ Task 3 測試。
4. 音量 0、或瀏覽器還沒允許播放：不播、不 panic。→ Task 5 測試。
5. 新模型讓網頁版明顯變慢：每關生成的實體數有上限測試（例如每關裝飾 ≤ 800 個實體），mesh 與材質共用。→ Task 7 測試。

---

## PR A：設定與標題畫面（Task 1–4）

### Task 1：core `settings` 與 World 視野角
**Files:** Create `crates/core/src/settings.rs`；Modify `lib.rs`、`sim.rs`、`vision.rs`。
**Produces:** `#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)] pub struct Settings { pub fov_deg: u32, pub head_bob: bool, pub volume: u32, pub mouse: u32 }`；`Default`（85、false、70、100）；`from_ron(&str) -> Settings`（壞檔回預設、超出範圍夾回）、`to_ron`、`fov_rad()`；常數 `FOV_RANGE = 70..=100`、`VOLUME_RANGE = 0..=100`、`MOUSE_RANGE = 50..=200`。`World::set_fov(&mut self, rad: f32)`，`can_see` 改吃 fov 參數。
- [x] 測試：`settings_roundtrip`、`settings_clamp`（300→100、-5 不合法→預設或 0）、`settings_garbage_default`、`narrow_fov_hides_side_driver`（行人視線偏離車身最近一點 38°：85° 看得到也對得上眼、70° 都不行（40° 的情境由 vision.rs 的 narrow_fov_hides_side_target 驗））。先失敗再實作。

### Task 2：設定存讀與套用
**Files:** Modify `crates/game/src/save.rs`（`SettingsRes`、`settings.ron`／`stay-alive.settings`）、`camera.rs`（FOV、晃動）、`input.rs`（滑鼠靈敏度）、`sim_plugin.rs`（建 World 時 `set_fov`）。
- [x] 測試：`fov_setting_changes_projection`、`fov_setting_changes_world`、`head_bob_off_by_default`、`head_bob_only_when_moving`、`settings_saved_separately`（壞設定檔不影響進度）。

### Task 3：設定選單
**Files:** Create `crates/game/src/settings_menu.rs`；Modify `state.rs`（`AppState::Settings`，記住從哪來）、`screens.rs`、`lib.rs`（字串）。
- 字串：`SETTINGS_HINT="O 設定"`、`SETTINGS_TITLE="設定"`、`SETTINGS_FOV="視野 {}°"`、`SETTINGS_BOB="走路晃動　{}"`、`SETTINGS_ON="開"`、`SETTINGS_OFF="關"`、`SETTINGS_VOLUME="音量 {}%"`、`SETTINGS_MOUSE="滑鼠靈敏度 {}%"`、`SETTINGS_KEYS="↑↓ 選擇　←→ 調整　Esc 返回"`。
- [x] 測試：`title_o_opens_settings_and_esc_returns`、`pause_o_opens_settings_and_returns_to_pause`（模擬時間不前進）、`settings_keys_adjust_and_save`、`settings_keys_do_not_leak`（←→ 不轉頭、Esc 不連退兩層）。

### Task 4：標題畫面
**Files:** Modify `screens.rs`、`camera.rs`、`sim_plugin.rs`（標題時跑沒有行人的車流）、`lib.rs`（`GAME_SUBTITLE="在台灣，過馬路是一種生存遊戲。"`）。
- [x] 測試：`title_runs_traffic_without_pedestrian`（標題 10 秒內車有移動、不會有死亡或過關狀態切換）、`title_camera_orbits`、`leaving_title_restores_player_camera`。
- 截圖：標題、設定（標題進入與暫停進入）、FOV 70 與 100 對照。開 PR A（`Refs #8`）。

### PR A 實作時的偏離計畫

- **`settings_clamp` 的 `volume: -5`**：夾回 0（數值先用有號整數讀進來再夾回範圍），不是整份回預設；缺的欄位個別用預設值，只有亂碼、型別錯、缺版本號或版本不認得時整份回預設。
- **測試位置**：`fov_setting_changes_projection`、`head_bob_off_by_default`、`head_bob_only_when_moving` 是 `camera.rs` 的單元測試（直接跑 `fit_fov` 系統與 `HeadBob`），其餘在 `headless.rs`。core 的 `narrow_fov_hides_side_driver` 在 `sim.rs`，另有 `vision.rs` 的 `narrow_fov_hides_side_target`。多加的測試：`settings_missing_fields_use_default`、`o_held_from_other_screen_does_not_open_settings`、`release_o_and_enter_same_frame_opens_settings`、`settings_menu_shows_values`、`title_shows_subtitle`、`title_after_death_shows_first_level`、`title_orbit_stays_clear_of_buildings`、`settings_store_sits_next_to_progress`、`mouse_setting_scales_turn` 等。
- **`SaveStore::LocalStorage` 帶鍵**：改成 `LocalStorage(&'static str)`，進度與設定共用同一套讀寫；設定位置另放在 `SettingsStore` resource（預設由進度位置推出，進度讀取出錯改存記憶體時，設定照樣讀寫自己的檔案）。
- **滑鼠靈敏度每次 ±10%**（計畫沒寫步長）；走路晃動 ←→ 都切換開關；每次調整都立刻存檔。
- **標題背景**：行人放在地圖外（-1000, -1000），不改 core。每次進標題時，場景不是第 1 關或這一局已經結束（死亡、過關、劇情章末經選章回來）就換回第 1 關的新車流（Round 加一，清掉舊車輛模型）；開機第一次進標題不換。鏡頭繞第 1 關路口中央 (20, 26)、半徑 10 公尺（計畫沒寫半徑；14 公尺會貼近建築），標題疊層由 0.55 調淡到 0.35 才看得到車流。行人在地圖外時（選關、選章、開場、關於）鏡頭也用繞圈鏡頭，背景車流也照跑（行人在地圖外且不在遊玩或暫停時推進）。
- **走路晃動看輸入**：有前後或左右移動輸入（`PedInputRes` 的 forward／strafe 非 0）就算在移動，不看位置變化（高更新率時有些幀模擬沒走，用位置判斷會一直歸零）。
- **設定疊層 0.85**：比暫停畫面（0.6）暗，從暫停進來時文字壓在明亮街景上也讀得清楚。
- **按鍵提示兩欄**：`CONTROLS` 改成三行（「W A S D 移動」「滑鼠或 Q E 轉頭」「Esc 暫停」）放左欄，右欄是 T、E（或解鎖說明）、I、O。暫停畫面加一行「O 設定」。
- **debug 環境變數**：加 `STAY_ALIVE_DEBUG_PAUSE`、`STAY_ALIVE_DEBUG_SETTINGS` 方便截圖（只對 START 直接開的第一局生效）。
- **README 提前補**：操作表的 O 與設定存檔位置在 PR A 就寫進 README；PR C 的 README 任務其他部分照舊。AGENTS.md 的鏡頭規則改成「水平 FOV 預設 85°（設定可調 70–100°）」。

## PR B：音效（Task 5–6）

### Task 5：合成器與音源
**Files:** Create `crates/game/src/audio.rs`。用 Bevy 的自訂音源（實作 `Decodable`／rodio `Source`，或在啟動時把 PCM 寫成 WAV 位元組交給 `AudioSource`——後者需要 `wav` feature，先確認授權清單）合成設計決定 7 的聲音；所有播放乘上音量設定。
- [x] 測試（純函式）：`tone_has_expected_length_and_peak`、`horn_is_two_tone`、`engine_pitch_rises_with_speed`、`volume_zero_spawns_nothing`（headless）。

### Task 6：接上遊戲事件
**Files:** Modify `vehicles.rs`（引擎聲音源掛在車上、空間音效）、`hud.rs`（駕駛罵人 → 喇叭）、`scene.rs`（號誌聲隨 `PedLight`）、`sim_plugin.rs`（死亡 → 撞擊聲）、選單（介面音）。
- [x] 測試：`signal_beep_rate_follows_light`、`horn_on_driver_shout`、`crash_sound_on_death_once`、`no_audio_in_headless_without_plugin`（AudioPlugin 不在時不 panic）。
- ASSETS.md 註明音效為程式合成。開 PR B（`Refs #8`）。

### PR B 實作時的偏離計畫

- **做法**：自訂音源 `Synth`（實作 `Decodable`，單聲道 22050 Hz、啟動時合成一次），不開 Bevy 的 `wav` feature，不加新依賴。全部集中在 `crates/game/src/audio.rs`，`vehicles.rs`、`scene.rs` 不動；`sim_plugin.rs` 只在網頁版解除滑鼠鎖定而暫停時寫 `UiSound`。死亡的撞擊聲掛 `OnEnter(AppState::Dead)`，號誌聲看 `SimWorld` 的 `ped_light()`，HUD 只多寫一個 `DriverShout` 訊息。
- **引擎聲不是每台車一個音源**：固定 4 個循環音源（`ENGINE_VOICES`）分給離聽者（第一人稱鏡頭）最近的 4 台車，原本分到的車還在最近 4 台內就不換，位置跟車、播放速度（音高）跟車速；機車、汽車、公車用同一段循環音、不同播放速度（機車 1.9 倍、公車 0.7 倍）。距離衰減用 Bevy 空間音效（縮放 0.2：5 公尺內全音量、20 公尺約 6%）。車流停著（暫停、死亡、過關、從暫停進的設定）時引擎靜音；標題與其他選單的背景車流照樣有引擎聲。
- **喇叭、號誌聲、撞擊、介面音不做空間音效**（直接播）；號誌聲只在遊玩中響。介面音由各畫面的按鍵處理在真的處理到按鍵時寫一個 `UiSound` 訊息（`Move`：移動、翻頁、調整、Esc 暫停或回上一個畫面；`Confirm`：確認、開始、繼續、重來），`audio.rs` 收到才發聲；沒處理的鍵（例如標題的數字鍵）不響。網頁版瀏覽器自己解除滑鼠鎖定而暫停時，比照 Esc 暫停也響。
- **單次音效自己計時移除**：用 `PlaybackSettings::ONCE` 加上自己的倒數，播完（長度加 0.25 秒）移除；沒有 Bevy AudioPlugin 的無頭測試也一樣產生、移除。音量調到 0 時正在播的全部移除，調回來時循環音重新產生。
- **網頁版**：`web/index.html` 在 `<head>` 的一般 script（比模組 script 先執行，wasm 的 JS 膠水程式載入前）換掉 `AudioContext`，記下 Bevy（cpal）建立的 context，在按鍵或點擊時 `resume()`；之前音效照常排隊、沒有聲音，不 panic。驗證：`scripts/build-web.sh` 建置後用 Playwright 開頁，攔截記到 Bevy 的 1 個 context；Playwright 的 Chromium 預設允許自動播放、一開始就是 running，所以手動 `suspend()` 後按方向鍵，`resume()` 被呼叫、變回 running。
- **測試**：`signal_beep_rate_follows_light` 是 `audio.rs` 的純函式測試（10 秒內綠燈 10 下、閃綠 40 下），`tone_has_expected_length_and_peak` 等也在 `audio.rs`；`volume_zero_spawns_nothing`、`horn_on_driver_shout`、`crash_sound_on_death_once`、`no_audio_in_headless_without_plugin` 在 `headless.rs`。多加的測試：`loops_are_seamless`、`one_shots_are_short_and_in_range`、`engine_voices_keep_their_vehicle`、`decoder_plays_every_sample_once`、`volume_to_zero_stops_playing_sounds`、`engine_voices_are_capped`、`engine_voices_follow_nearest_vehicles`（分到的車就是離聽者最近的 4 台；拿掉距離排序會失敗）、`paused_engines_have_no_vehicle`（暫停時所有音源都沒分到車；暫停時照樣分配會失敗）、`menu_keys_click`、`title_ignores_unhandled_keys_silently`、`level_select_digit_clicks`、`cleared_r_clicks`、`esc_pause_and_esc_back_both_click`、`esc_and_cursor_unlock_together_click_once`（Esc 與網頁版解除滑鼠鎖定同時發生時只響一次）。
- **其他改動**：`UiSound` 由寫入它的外掛各自註冊（`SimPlugin`、`about.rs`、`input.rs` 的外掛，重複註冊無妨），無頭測試只加其中一個也不會缺訊息；`settings_menu.rs` 的 `settings_keys` 改成 `pub(crate)`，介面音排在它之後（調音量時用調整後的音量發聲）；`endless.rs` 的 `title_endless_key` 多一個參數，加上 `clippy::too_many_arguments` 的 allow；`lib.rs` 匯出 `DriverShout`、`ENGINE_VOICES`、`EngineSlot`、`Sfx`、`SoundKind`、`UiSound`、`audio_plugin` 給測試用；`AGENTS.md` 的 layout 加上 `audio.rs`。

## PR C：街景與車輛模型（Task 7–8）

### Task 7：機車、公車、攤販模型
**Files:** Create `crates/game/src/props.rs`（共用 mesh／材質的模型建構函式）；Modify `vehicles.rs`、`scene.rs`。
- [x] 測試：`scooter_model_fits_hitbox`（模型外框不超出 core 的車身 ±10 公分）、`bus_model_fits_hitbox`、`models_share_handles`（同類模型重複生成不新增 mesh／材質）。

### Task 8：台灣街景裝飾
**Files:** Modify `scene.rs`、`props.rs`。依設計決定 8 加鐵窗、頂樓加蓋、冷氣室外機、直立招牌、紅黃線、機車格、電線桿與電線。
- [x] 測試：`decor_does_not_block`（裝飾不進 `walk_blocked`／`sight_blocked`；關卡與劇情測試數字不變）、`decor_entity_budget`（每關 ≤ 800）、`decor_avoids_crosswalks_and_goal`。
- 截圖：六關各一張、網頁版一張。README、AGENTS.md（layout、Phase status：第 5 階段完成）。開 PR C（`Closes #8`）。

### PR C 實作時的偏離計畫

- **共用網格只有四個**：方塊、圓柱、球（都是單位大小）與合併成一個網格的鐵窗，每個零件的大小靠 Transform 縮放；材質是 `props::Mat` 列的那一組（43 種），整個遊戲各建一次（`PropAssets`）。模型與裝飾先算成純資料（`Part` 清單），測試直接檢查外框。
- **裝飾的版面也放在 `props.rs`**（`decor`），`scene.rs` 只負責產生實體並提供每格建築的屋頂高度（`building_roofs`；`BUILDINGS` 多一欄取自 .glb 的模型高度）。道具模型的零件與裝飾都是不分層的實體，帶 `Decor` 標記。
- **電線桿只立在走不到的地方**：路緣內側 0.45 公尺的人行道上、離地圖 1.5 公尺以上，不立在騎樓頂下；每 15 公尺一根，人行道往地圖外延伸的盡頭外再各立一根（第 3–5 關整條人行道都有騎樓頂，桿子就立在盡頭外）。同一條路緣線上相鄰的桿子之間拉兩條電線，高 7.9 公尺，每關都至少有一段跨過地圖上空（`decor_has_taiwan_elements` 逐關檢查）。地圖內不多出任何沒有判定的擋路物：`decor_does_not_block` 檢查地圖內 0.05–2.6 公尺高的裝飾都在 `walk_blocked` 裡（實際上地圖內只有路面標線與 3.9 公尺以上的立面裝飾、電線）。
- **機車停車格只畫在離車流路線夠遠的地方**（車身半寬加 0.4 公尺），所以第 3–5 關沒有；路緣線每面輪流紅線、黃線，斑馬線與終點前後 0.3 公尺不畫。
- **頂樓加蓋與水塔只放在地圖 15 公尺內的建築上**：整條延伸的建築都放時第 1 關有 833 個裝飾實體，超過 800 的上限；立面每 4 公尺一組（二樓鐵窗、半數三樓鐵窗、三分之一冷氣、四分之一直立招牌）。
- **違停機車與紙箱堆最高 1.45 公尺**（低於眼睛 1.6 公尺，和 core 不擋視線一致）；攤販仍是 0–2.2 公尺整塊實心，上面加紅白條紋遮陽棚（2.2–2.32 公尺），都不超出關卡檔的範圍（`prop_models_fit_their_rects`）。
- **眼神接觸圖示的高度**：機車 1.9→2.0 公尺、公車 3.4→3.6 公尺（新模型的安全帽與車頂冷氣比較高）。
- **測試**：`scooter_model_fits_hitbox`、`bus_model_fits_hitbox`、`decor_does_not_block`、`decor_avoids_crosswalks_and_goal` 是 `props.rs` 的單元測試；`decor_entity_budget`、`models_share_handles` 在 `headless.rs`。多加 `prop_models_fit_their_rects`、`decor_has_taiwan_elements`。`bus_mesh_follows_obb` 原本檢查單一車身網格的縮放，改成檢查大客車的子實體數等於 `vehicle_parts(Bus, id)` 的零件數、而且有路線牌材質（外框由 `bus_model_fits_hitbox` 檢查）；另加 `scooter_model_matches_parts` 對機車做同樣的檢查（面罩材質）。`bus_model_fits_hitbox` 也斷言前軸在車頭後 2.5 公尺（core 的前懸＝半長 − 軸距 / 2）、後軸再往後一個軸距。
- **引擎聲不受影響**：引擎音源是獨立的 `EngineSlot` 實體、跟著 core 車輛位置走，沒有掛在車輛模型上。
- **截圖**：六關遊玩視角各一張、機車（違停）與公車近看、標題（有騎士的機車）各一張，都是原生版；網頁版只跑 `cargo check --target wasm32-unknown-unknown`，沒有另拍網頁版截圖。
- **沒有新字串**：招牌與路線牌不寫字，`ui_strings()` 不變。
