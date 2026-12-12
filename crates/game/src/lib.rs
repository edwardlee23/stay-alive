//! Stay Alive 遊戲層的共用部分，供執行檔與整合測試使用。

mod about;
pub mod audio;
pub mod camera;
pub mod endless;
mod hud;
mod input;
pub mod levels;
pub mod props;
pub mod save;
mod scene;
mod screens;
mod settings_menu;
pub mod sim_plugin;
pub mod state;
mod story;
mod textures;
mod touch;
mod vehicles;

use bevy::prelude::*;

pub use about::{ABOUT_PER_PAGE, AboutPage, about_pages};
pub use audio::{
    DriverShout, ENGINE_VOICES, EngineSlot, Sfx, SoundKind, UiSound, plugin as audio_plugin,
};
pub use camera::{
    TITLE_ORBIT_CENTER, WheelchairHands, ground_to_world, plugin as camera_plugin, vertical_fov,
    yaw_to_rotation,
};
pub use endless::GameMode;
pub use input::plugin as input_plugin;
pub use levels::{CurrentLevel, LevelScoped, LoadedLevel};
pub use props::{Decor, Mat, Prim, PropAssets, vehicle_parts};
pub use save::{ProgressRes, SaveStore, SettingsRes, SettingsStore};
pub use scene::{CurbStone, PedSignalPost, RampBand, StreetLamp, StreetLampLight};
pub use screens::{LevelSelectRoot, design_height, plugin as screens_plugin, select_layout};
pub use settings_menu::{SettingsCursor, SettingsFrom};
pub use sim_plugin::{CursorLocked, Facts, PedInputRes, Round, SimPlugin, SimStep, SimWorld};
pub use state::AppState;
pub use textures::{SceneMaterials, Tex};
pub use touch::{
    TOUCH_FALLBACK_VIEWPORT, TouchButton, TouchButtonUi, TouchButtons, TouchState,
    ui_plugin as touch_ui_plugin,
};
pub use vehicles::{
    Headlight, MAX_HEADLIGHTS, ReverseLight, VehicleTag, plugin as vehicles_plugin,
};

/// 介面上寫死的文字。
pub(crate) mod text {
    pub const WINDOW_TITLE: &str = "Stay Alive 台灣過馬路";
    pub const GAME_TITLE: &str = "Stay Alive：台灣過馬路";
    pub const GAME_SUBTITLE: &str = "在台灣，過馬路是一種生存遊戲。";
    /// 標題畫面左欄的操作說明，每行一個鍵位（畫面上逐行分開排）。
    pub const CONTROLS: &str = "W A S D 移動\n滑鼠或 Q E 轉頭\nEsc 暫停";
    pub const PRESS_START: &str = "按 Enter 開始";
    pub const ABOUT_HINT: &str = "I 關於數據";
    pub const ENDLESS_HINT: &str = "E 無盡生存";
    pub const ENDLESS_LOCKED: &str = "無盡生存：破完全部關卡後解鎖";
    pub const ENDLESS_AT_STORE: &str = "到便利商店了。買完了，該回家了。";
    pub const ENDLESS_HOME: &str = "第 {} 天，平安到家。";
    pub const ENDLESS_NEXT_KEYS: &str = "Enter 繼續走　　Esc 回標題";
    pub const ENDLESS_SURVIVED: &str = "你活了 {} 天。";
    pub const ENDLESS_BEST: &str = "最佳紀錄：{} 天";
    pub const ENDLESS_DEAD_KEYS: &str = "Enter 從第 1 天重來　　Esc 回標題";
    pub const ENDLESS_HUD: &str = "無盡生存　第 {} 天　{}";
    pub const ENDLESS_OUTBOUND: &str = "去程";
    pub const ENDLESS_RETURN: &str = "回程";
    pub const STORY_HINT: &str = "T 劇情模式";
    pub const STORY_SELECT_TITLE: &str = "劇情模式";
    pub const STORY_SELECT_KEYS: &str = "1–4 選章　　Esc 回標題";
    /// 選章畫面的一列：數字鍵、章名、角色名。
    pub const STORY_ROW: &str = "{}　{}（{}）";
    pub const STORY_DONE: &str = "已完成";
    pub const STORY_HUD: &str = "{}　{}／{}";
    pub const STORY_NEXT_KEYS: &str = "Enter 繼續　　Esc 回標題";
    pub const STORY_END_KEYS: &str = "Enter 回劇情選單";
    pub const STORY_DEAD_KEYS: &str = "Enter 重走這一段　　Esc 回標題";
    pub const PHONE_HINT: &str = "F 收起手機";
    pub const SETTINGS_HINT: &str = "O 設定";
    pub const SETTINGS_TITLE: &str = "設定";
    pub const SETTINGS_FOV: &str = "視野 {}°";
    pub const SETTINGS_BOB: &str = "走路晃動　{}";
    pub const SETTINGS_ON: &str = "開";
    pub const SETTINGS_OFF: &str = "關";
    pub const SETTINGS_VOLUME: &str = "音量 {}%";
    pub const SETTINGS_MOUSE: &str = "滑鼠靈敏度 {}%";
    pub const SETTINGS_KEYS: &str = "↑↓ 選擇　←→ 調整　Esc 返回";
    pub const ABOUT_TITLE: &str = "關於數據";
    pub const ABOUT_NOTE: &str = "遊戲裡的每個數字都來自下列公開資料。";
    pub const ABOUT_PAGE: &str = "第 {} / {} 頁　　← → 翻頁　　Esc 回標題";
    pub const LEVEL_SELECT: &str = "選擇關卡";
    pub const LEVEL_SELECT_KEYS: &str =
        "上下鍵或 W S 選擇　Enter 開始　數字鍵直接玩（0：第 10 關）　Esc 回標題";
    pub const PAUSED: &str = "暫停";
    pub const RESUME: &str = "點一下滑鼠或按 Enter 繼續";
    pub const DRIVER_QUOTE: &str = "「{}」";
    pub const NEWS_PREFIX: &str = "【即時新聞】";
    pub const FACTS_HEADING: &str = "真實數據";
    pub const SOURCE: &str = "來源：{}（{}；查證 {}）";
    pub const TIP: &str = "安全提示：{}";
    pub const DEAD_KEYS: &str = "Enter 再試一次　　Esc 回標題";
    pub const CLEARED: &str = "過關！";
    pub const CLEAR_TIME: &str = "花了 {} 秒走到對面";
    pub const CLEARED_SUB: &str = "今天運氣不錯。明天呢？";
    pub const CLEARED_KEYS: &str = "Enter 再玩一次　　Esc 回標題";
    pub const CLEARED_KEYS_NEXT: &str = "Enter 下一關　　R 再玩一次　　Esc 回標題";
    pub const ALL_CLEARED: &str = "最後一關也活下來了。明天還要出門。";
    /// 過關畫面的安全評分：得分、滿分。只評安全行為，不計時。
    pub const SCORE: &str = "安全評分 {}／{}";
    /// 過關畫面與選關畫面的這一關最佳安全評分。
    pub const SCORE_BEST: &str = "最佳安全評分 {}／{}";
    /// 評分項目做到了：項目名稱。
    pub const SCORE_OK: &str = "○　{}";
    /// 評分項目沒做到：項目名稱、違規次數。
    pub const SCORE_MISS: &str = "×　{}（{} 次）";
    pub const SCORE_RED_LIGHT: &str = "等綠燈才踏上斑馬線";
    pub const SCORE_ROAD: &str = "不走進車道";
    pub const SCORE_CLOSE_CALL: &str = "不搶在行駛中的車前面";
    pub const PED_GREEN: &str = "行人綠燈";
    pub const PED_FLASHING: &str = "綠燈閃爍";
    pub const PED_RED: &str = "行人紅燈";
    pub const PED_NONE: &str = "沒有行人號誌";
    pub const SECONDS: &str = "{} 秒";
    pub const DIGITS: &str = "0123456789.";
    /// 觸控按鈕（網頁版的手機與平板）。
    pub const TOUCH_START: &str = "開始";
    pub const TOUCH_STORY: &str = "劇情模式";
    pub const TOUCH_ENDLESS: &str = "無盡生存";
    pub const TOUCH_ABOUT: &str = "關於數據";
    pub const TOUCH_SETTINGS: &str = "設定";
    pub const TOUCH_BACK: &str = "返回";
    pub const TOUCH_TITLE: &str = "回標題";
    pub const TOUCH_PAUSE: &str = "暫停";
    pub const TOUCH_RESUME: &str = "繼續";
    pub const TOUCH_RETRY: &str = "再試一次";
    pub const TOUCH_RESTART: &str = "從頭再來";
    pub const TOUCH_NEXT_LEVEL: &str = "下一關";
    pub const TOUCH_REPLAY: &str = "再玩一次";
    pub const TOUCH_CONTINUE: &str = "繼續走";
    pub const TOUCH_STORY_MENU: &str = "劇情選單";
    pub const TOUCH_PREV_PAGE: &str = "上一頁";
    pub const TOUCH_NEXT_PAGE: &str = "下一頁";
    pub const TOUCH_PHONE: &str = "收起手機";
    pub const TOUCH_UP: &str = "↑";
    pub const TOUCH_DOWN: &str = "↓";
    pub const TOUCH_LEFT: &str = "←";
    pub const TOUCH_RIGHT: &str = "→";

    /// 依序把 template 裡的每個 {} 換成 args。
    pub fn fill(template: &str, args: &[&str]) -> String {
        let mut out = String::new();
        let mut rest = template;
        for a in args {
            match rest.split_once("{}") {
                Some((head, tail)) => {
                    out.push_str(head);
                    out.push_str(a);
                    rest = tail;
                }
                None => break,
            }
        }
        out.push_str(rest);
        out
    }
}

/// 遊戲介面上寫死的文字，字型覆蓋測試會逐字檢查。
pub fn ui_strings() -> &'static [&'static str] {
    use text::*;
    &[
        WINDOW_TITLE,
        GAME_TITLE,
        GAME_SUBTITLE,
        CONTROLS,
        PRESS_START,
        ABOUT_HINT,
        ENDLESS_HINT,
        ENDLESS_LOCKED,
        ENDLESS_AT_STORE,
        ENDLESS_HOME,
        ENDLESS_NEXT_KEYS,
        ENDLESS_SURVIVED,
        ENDLESS_BEST,
        ENDLESS_DEAD_KEYS,
        ENDLESS_HUD,
        ENDLESS_OUTBOUND,
        ENDLESS_RETURN,
        STORY_HINT,
        STORY_SELECT_TITLE,
        STORY_SELECT_KEYS,
        STORY_ROW,
        STORY_DONE,
        STORY_HUD,
        STORY_NEXT_KEYS,
        STORY_END_KEYS,
        STORY_DEAD_KEYS,
        PHONE_HINT,
        SETTINGS_HINT,
        SETTINGS_TITLE,
        SETTINGS_FOV,
        SETTINGS_BOB,
        SETTINGS_ON,
        SETTINGS_OFF,
        SETTINGS_VOLUME,
        SETTINGS_MOUSE,
        SETTINGS_KEYS,
        ABOUT_TITLE,
        ABOUT_NOTE,
        ABOUT_PAGE,
        LEVEL_SELECT,
        LEVEL_SELECT_KEYS,
        PAUSED,
        RESUME,
        DRIVER_QUOTE,
        NEWS_PREFIX,
        FACTS_HEADING,
        SOURCE,
        TIP,
        DEAD_KEYS,
        CLEARED,
        CLEAR_TIME,
        CLEARED_SUB,
        CLEARED_KEYS,
        CLEARED_KEYS_NEXT,
        ALL_CLEARED,
        SCORE,
        SCORE_BEST,
        SCORE_OK,
        SCORE_MISS,
        SCORE_RED_LIGHT,
        SCORE_ROAD,
        SCORE_CLOSE_CALL,
        PED_GREEN,
        PED_FLASHING,
        PED_RED,
        PED_NONE,
        SECONDS,
        DIGITS,
        TOUCH_START,
        TOUCH_STORY,
        TOUCH_ENDLESS,
        TOUCH_ABOUT,
        TOUCH_SETTINGS,
        TOUCH_BACK,
        TOUCH_TITLE,
        TOUCH_PAUSE,
        TOUCH_RESUME,
        TOUCH_RETRY,
        TOUCH_RESTART,
        TOUCH_NEXT_LEVEL,
        TOUCH_REPLAY,
        TOUCH_CONTINUE,
        TOUCH_STORY_MENU,
        TOUCH_PREV_PAGE,
        TOUCH_NEXT_PAGE,
        TOUCH_PHONE,
        TOUCH_UP,
        TOUCH_DOWN,
        TOUCH_LEFT,
        TOUCH_RIGHT,
    ]
}

/// 內嵌的介面字型。
#[derive(Resource)]
pub(crate) struct UiFont(pub Handle<Font>);

impl UiFont {
    pub fn at(&self, size: f32) -> TextFont {
        TextFont {
            font: self.0.clone().into(),
            font_size: FontSize::Px(size),
            ..default()
        }
    }
}

/// 標題畫面在第一次狀態轉換（Startup 之前）就要用字型，所以在建 App 時直接載入。
fn insert_font(app: &mut App) {
    if app.world().contains_resource::<UiFont>() {
        return;
    }
    let font = app
        .world_mut()
        .resource_mut::<Assets<Font>>()
        .add(Font::from_bytes(FONT.to_vec()));
    app.insert_resource(UiFont(font));
}

/// 依目前關卡產生場景（道路、建築、號誌桿）與 HUD 關卡名，換關時重建。
/// 只需要素材容器（Mesh、StandardMaterial、Font、WorldAsset），不需要渲染，無頭測試也能用。
pub struct LevelScenePlugin;

impl Plugin for LevelScenePlugin {
    fn build(&self, app: &mut App) {
        insert_font(app);
        app.add_plugins((scene::level_plugin, hud::level_plugin));
    }
}

/// 畫面層：輸入、3D 場景、車輛、鏡頭、HUD 與各畫面。需要視窗與渲染，搭配 SimPlugin 使用。
pub struct GamePlugin;

impl Plugin for GamePlugin {
    fn build(&self, app: &mut App) {
        insert_font(app);
        app.add_plugins(LevelScenePlugin).add_plugins((
            input::plugin,
            scene::plugin,
            vehicles::plugin,
            camera::plugin,
            hud::plugin,
            screens::plugin,
            about::ui_plugin,
            audio::plugin,
            touch::ui_plugin,
        ));
    }
}

/// 字型編進執行檔：原生與 wasm 走同一條路，不依賴執行時的 assets 目錄位置。
/// 用 Cubic 11 只含遊戲用字的子集（`scripts/subset-font.py` 產生），wasm 因此少約 2.5 MB。
/// 公開給測試用遊戲實際內嵌的字型估算字寬。
pub const FONT: &[u8] = include_bytes!("../../../assets/fonts/stay-alive-pixel.ttf");

#[cfg(test)]
mod tests {
    use super::text::fill;

    #[test]
    fn fill_replaces_placeholders_in_order() {
        assert_eq!(fill("來源：{}（{}）", &["甲", "乙"]), "來源：甲（乙）");
        assert_eq!(fill("{} 秒", &["3"]), "3 秒");
    }
}
