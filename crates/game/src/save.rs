//! 進度與設定存檔的讀寫：原生寫檔、網頁版寫 localStorage、測試只放記憶體。
//! 設定和進度分開存（原生 `settings.ron`、網頁版鍵 `stay-alive.settings`），壞設定不會連帶毀掉進度。
//!
//! 讀寫失敗都不 panic：沒有存檔就從頭開始；讀舊存檔出錯時這次遊戲只存在記憶體（不覆蓋舊檔）；
//! 存檔有讀不懂的內容時，讀得懂的部分照用，開機時先把原檔備份成 `<檔名>.bad`（網頁版另存鍵 `<鍵>.bad`）
//! 再照常寫回，備份失敗就改存記憶體；寫不進去只留警告，遊戲照常進行。

use crate::sim_plugin::SimWorld;
use crate::state::AppState;
use bevy::prelude::*;
use stay_alive_core::progress::Progress;
use stay_alive_core::settings::Settings;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// 目前的進度。
#[derive(Resource)]
pub struct ProgressRes(pub Progress);

/// 目前的設定。
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SettingsRes(pub Settings);

/// 設定存在哪裡；預設跟著進度的位置（同資料夾的 `settings.ron`、網頁版另一個 localStorage 鍵）。
#[derive(Resource, Clone, Debug)]
pub struct SettingsStore(pub SaveStore);

/// 進度存在哪裡。
#[derive(Resource, Clone, Debug)]
pub enum SaveStore {
    /// 原生版的存檔檔案。
    File(PathBuf),
    /// 網頁版的 localStorage；內容是鍵（進度 `stay-alive.progress`、設定 `stay-alive.settings`）。
    LocalStorage(&'static str),
    /// 只存在記憶體（找不到存檔位置、讀舊存檔出錯時、測試時）；關掉遊戲就沒了。
    /// 內容是 `Progress::to_ron` 的文字，`None` 是還沒寫過；clone 出來的共用同一份。
    Memory(Arc<Mutex<Option<String>>>),
}

/// 網頁版 localStorage 存進度的鍵。
const STORAGE_KEY: &str = "stay-alive.progress";
/// 網頁版 localStorage 存設定的鍵。
const SETTINGS_KEY: &str = "stay-alive.settings";

/// 存檔檔名。
const FILE_NAME: &str = "progress.ron";
/// 設定檔檔名，和存檔放同一個資料夾。
const SETTINGS_FILE: &str = "settings.ron";

impl SaveStore {
    /// 這個平台預設的存檔位置：
    /// Windows 是 `%APPDATA%\stay-alive\progress.ron`；其他平台 `$XDG_DATA_HOME/stay-alive/progress.ron`，
    /// 沒有時 `$HOME/.local/share/stay-alive/progress.ron`；都找不到就只存在記憶體。網頁版用 localStorage。
    pub fn default_for_platform() -> SaveStore {
        if cfg!(target_arch = "wasm32") {
            return SaveStore::LocalStorage(STORAGE_KEY);
        }
        match native_dir(|k| std::env::var_os(k)) {
            Some(dir) => SaveStore::File(dir.join("stay-alive").join(FILE_NAME)),
            None => SaveStore::Memory(Default::default()),
        }
    }

    /// 和這個進度存檔對應的設定存檔：同資料夾的 `settings.ron`、網頁版另一個鍵；
    /// 記憶體存檔對應另一份新的記憶體。
    pub fn settings_store(&self) -> SaveStore {
        match self {
            SaveStore::File(path) => SaveStore::File(path.with_file_name(SETTINGS_FILE)),
            SaveStore::LocalStorage(_) => SaveStore::LocalStorage(SETTINGS_KEY),
            SaveStore::Memory(_) => SaveStore::Memory(Default::default()),
        }
    }
}

/// 放 stay-alive 資料夾的上層目錄；空字串的環境變數當作沒設。
fn native_dir(var: impl Fn(&str) -> Option<std::ffi::OsString>) -> Option<PathBuf> {
    let get = |k: &str| var(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    if cfg!(windows) {
        get("APPDATA")
    } else {
        get("XDG_DATA_HOME").or_else(|| get("HOME").map(|h| h.join(".local").join("share")))
    }
}

/// 寫入時先寫的暫存檔：`progress.ron.tmp`。
fn tmp_path(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(".tmp");
    PathBuf::from(s)
}

/// 備份讀不懂的存檔：`progress.ron.bad`。
fn bad_path(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(".bad");
    PathBuf::from(s)
}

/// 讀存檔的原始文字與它是否原封不動（沒有換掉壞字元）；`Ok(None)` 是還沒有存檔（檔案不存在）。
fn read_raw(store: &SaveStore) -> std::io::Result<Option<(String, bool)>> {
    match store {
        SaveStore::File(path) => match std::fs::read(path) {
            // 不是 UTF-8：壞內容（設計決定 7），換掉壞字元後交給解析，並標記不是原封不動，開機時先備份原檔。
            Ok(bytes) => Ok(Some(match String::from_utf8(bytes) {
                Ok(s) => (s, true),
                Err(e) => (String::from_utf8_lossy(e.as_bytes()).into_owned(), false),
            })),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        },
        SaveStore::LocalStorage(key) => Ok(local_storage_get(key).map(|s| (s, true))),
        SaveStore::Memory(slot) => Ok(lock(slot).clone().map(|s| (s, true))),
    }
}

/// 記憶體存檔的鎖；別的執行緒 panic 過也照樣拿來用（內容只是一段文字）。
fn lock(slot: &Mutex<Option<String>>) -> std::sync::MutexGuard<'_, Option<String>> {
    slot.lock().unwrap_or_else(|e| e.into_inner())
}

/// 讀進度；沒有存檔、讀不到或內容壞掉都回沒有進度。
pub fn load(store: &SaveStore) -> Progress {
    read_raw(store)
        .ok()
        .flatten()
        .map_or_else(Progress::default, |(s, _)| Progress::from_ron(&s))
}

/// 寫進度；失敗只留警告。檔案先寫暫存檔再改名，寫一半當機不會毀掉舊檔。
pub fn save(store: &SaveStore, p: &Progress) {
    write_text(store, &p.to_ron());
}

/// 讀設定；沒有設定檔、讀不到或內容壞掉都回預設值，超出範圍的值夾回範圍。
pub fn load_settings(store: &SaveStore) -> Settings {
    read_raw(store)
        .ok()
        .flatten()
        .map_or_else(Settings::default, |(s, _)| Settings::from_ron(&s))
}

/// 寫設定；和寫進度一樣，失敗只留警告。
pub fn save_settings(store: &SaveStore, s: &Settings) {
    write_text(store, &s.to_ron());
}

/// 把文字寫進存檔位置；失敗只留警告，遊戲照常進行。
fn write_text(store: &SaveStore, text: &str) {
    match store {
        SaveStore::File(path) => {
            if let Err(e) = write_file(path, text) {
                warn!("存檔寫入失敗（{}）：{e}", path.display());
            }
        }
        SaveStore::LocalStorage(key) => {
            if !local_storage_set(key, text) {
                warn!("存檔寫入 localStorage（{key}）失敗，只留在這次遊戲");
            }
        }
        SaveStore::Memory(slot) => *lock(slot) = Some(text.to_string()),
    }
}

fn write_file(path: &Path, content: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = tmp_path(path);
    std::fs::write(&tmp, content)?;
    std::fs::rename(&tmp, path)
}

#[cfg(target_arch = "wasm32")]
fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

#[cfg(target_arch = "wasm32")]
fn local_storage_get(key: &str) -> Option<String> {
    storage()?.get_item(key).ok()?
}

#[cfg(target_arch = "wasm32")]
fn local_storage_set(key: &str, s: &str) -> bool {
    storage().is_some_and(|st| st.set_item(key, s).is_ok())
}

#[cfg(not(target_arch = "wasm32"))]
fn local_storage_get(_: &str) -> Option<String> {
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn local_storage_set(_: &str, _: &str) -> bool {
    false
}

/// 開機時讀進度。讀取出錯（不是「沒有存檔」）時，這次遊戲改存記憶體，
/// 不寫回原來的位置，以免用空進度覆蓋讀不到的舊進度。
fn open(store: SaveStore) -> (SaveStore, Progress) {
    open_with(store, Progress::from_ron_checked)
}

/// 開機時讀存檔：沒有存檔用預設值；讀取出錯時改存記憶體，不覆蓋原來的檔案。
/// 內容有讀不懂的部分（parse 回報不完整）時，讀得懂的照用，先備份原檔再照常寫回；備份失敗改存記憶體。
fn open_with<T: Default>(store: SaveStore, parse: fn(&str) -> (T, bool)) -> (SaveStore, T) {
    match read_raw(&store) {
        Ok(None) => (store, T::default()),
        Ok(Some((raw, lossless))) => {
            let (v, intact) = parse(&raw);
            if intact && lossless {
                return (store, v);
            }
            match backup(&store, &raw) {
                Ok(()) => {
                    warn!("存檔有壞的內容（{store:?}）：存檔先另存成 .bad 備份，其他部分照用");
                    (store, v)
                }
                Err(e) => {
                    warn!("存檔有壞的內容（{store:?}），備份失敗：{e}；這次遊戲的變更不會寫回");
                    (SaveStore::Memory(Default::default()), v)
                }
            }
        }
        Err(e) => {
            warn!("讀取存檔失敗（{store:?}）：{e}；這次遊戲的變更不會寫回");
            (SaveStore::Memory(Default::default()), T::default())
        }
    }
}

/// 把讀不懂的存檔原樣備份：檔案複製成 `<檔名>.bad`、網頁版另存到鍵 `<鍵>.bad`；
/// 記憶體存檔關掉遊戲就沒了，不備份。
fn backup(store: &SaveStore, raw: &str) -> std::io::Result<()> {
    match store {
        SaveStore::File(path) => std::fs::copy(path, bad_path(path)).map(|_| ()),
        SaveStore::LocalStorage(key) => {
            if local_storage_set(&format!("{key}.bad"), raw) {
                Ok(())
            } else {
                Err(std::io::Error::other("localStorage 寫入失敗"))
            }
        }
        SaveStore::Memory(_) => Ok(()),
    }
}

/// 存檔外掛：建 App 時就載入進度與設定（標題畫面在 Startup 之前就要用）。
/// 已經有 SaveStore（例如測試先插入 Memory）就沿用，否則用平台預設的位置；
/// 設定的位置同理，沒有 SettingsStore 時跟著進度的位置。
pub(crate) fn plugin(app: &mut App) {
    let store = app
        .world_mut()
        .remove_resource::<SaveStore>()
        .unwrap_or_else(SaveStore::default_for_platform);
    // 先依原本的進度位置決定設定位置：進度讀不到改存記憶體時，設定照樣讀寫自己的檔案。
    let settings_store = app
        .world_mut()
        .remove_resource::<SettingsStore>()
        .map_or_else(|| store.settings_store(), |s| s.0);
    let (store, progress) = open(store);
    let (settings_store, settings) = open_with(settings_store, Settings::from_ron_checked);
    app.insert_resource(store)
        .insert_resource(ProgressRes(progress))
        .insert_resource(SettingsStore(settings_store))
        .insert_resource(SettingsRes(settings))
        .add_systems(
            OnEnter(AppState::Cleared),
            record_clear.run_if(crate::endless::is_levels),
        );
}

/// 關卡模式過關時記下這一關與這次的安全評分；第一次過或評分破紀錄才寫檔。
/// 無盡生存與劇情模式的過關不算。
pub(crate) fn record_clear(
    world: Res<SimWorld>,
    mut progress: ResMut<ProgressRes>,
    store: Res<SaveStore>,
) {
    let id = &world.0.level().id;
    let first = progress.0.mark_cleared(id);
    let best = progress.0.record_score(id, world.0.score());
    if first || best {
        save(&store, &progress.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    /// temp_dir 下每次都不同的子資料夾（還不存在）。
    fn unique_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "stay-alive-test-{tag}-{}-{nanos}",
            std::process::id()
        ))
    }

    #[test]
    fn file_store_roundtrip_and_atomic() {
        let root = unique_dir("roundtrip");
        // 多一層不存在的目錄：save 要自己建。
        let path = root.join("nested").join("progress.ron");
        assert!(!root.exists());
        let store = SaveStore::File(path.clone());
        let mut p = Progress::default();
        p.mark_cleared("01-right-turn");
        p.record_days(4);
        save(&store, &p);
        assert!(path.exists(), "應該寫出 {}", path.display());
        assert!(!tmp_path(&path).exists(), "寫完後不該留下 .tmp");
        assert_eq!(load(&store), p);
        // 再寫一次（覆蓋舊檔）也一樣。
        p.record_days(7);
        save(&store, &p);
        assert_eq!(load(&store), p);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn unreadable_file_is_default() {
        let root = unique_dir("garbage");
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("progress.ron");
        std::fs::write(&path, "亂碼").unwrap();
        assert_eq!(load(&SaveStore::File(path)), Progress::default());
        // 檔案不存在也一樣。
        assert_eq!(
            load(&SaveStore::File(root.join("missing.ron"))),
            Progress::default()
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn settings_store_sits_next_to_progress() {
        let dir = PathBuf::from("C:/x/stay-alive");
        let s = SaveStore::File(dir.join("progress.ron")).settings_store();
        assert!(
            matches!(s, SaveStore::File(ref p) if *p == dir.join("settings.ron")),
            "{s:?}"
        );
        assert!(matches!(
            SaveStore::LocalStorage(STORAGE_KEY).settings_store(),
            SaveStore::LocalStorage(SETTINGS_KEY)
        ));
        // 記憶體存檔：設定另一份，寫設定不會蓋掉進度。
        let progress = SaveStore::Memory(Default::default());
        let settings = progress.settings_store();
        save(&progress, &Progress::default());
        save_settings(&settings, &Settings::default());
        assert_eq!(load(&progress), Progress::default());
        assert_eq!(load_settings(&settings), Settings::default());
    }

    #[test]
    fn memory_store_keeps_progress_across_clones() {
        let store = SaveStore::Memory(Default::default());
        assert_eq!(load(&store), Progress::default());
        let mut p = Progress::default();
        p.mark_cleared("01-right-turn");
        p.record_days(3);
        save(&store.clone(), &p);
        assert_eq!(load(&store), p);
    }

    /// 假的環境變數：只有 vars 裡列出的有值。
    fn fake_env(vars: &[(&str, &str)]) -> Option<PathBuf> {
        let vars: Vec<(String, String)> = vars
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        native_dir(move |k| {
            vars.iter()
                .find(|(name, _)| name == k)
                .map(|(_, v)| std::ffi::OsString::from(v))
        })
    }

    #[test]
    fn native_dir_rules() {
        assert_eq!(fake_env(&[]), None, "什麼都沒設就沒有存檔位置");
        if cfg!(windows) {
            assert_eq!(
                fake_env(&[
                    ("APPDATA", "C:/a"),
                    ("XDG_DATA_HOME", "C:/x"),
                    ("HOME", "C:/h")
                ]),
                Some(PathBuf::from("C:/a"))
            );
            assert_eq!(fake_env(&[("APPDATA", "")]), None, "空字串當作沒設");
            // Windows 不看 XDG 與 HOME。
            assert_eq!(
                fake_env(&[("XDG_DATA_HOME", "C:/x"), ("HOME", "C:/h")]),
                None
            );
        } else {
            assert_eq!(
                fake_env(&[("XDG_DATA_HOME", "/x"), ("HOME", "/h"), ("APPDATA", "/a")]),
                Some(PathBuf::from("/x"))
            );
            assert_eq!(
                fake_env(&[("HOME", "/h")]),
                Some(PathBuf::from("/h").join(".local").join("share"))
            );
            assert_eq!(
                fake_env(&[("XDG_DATA_HOME", ""), ("HOME", "/h")]),
                Some(PathBuf::from("/h").join(".local").join("share")),
                "空的 XDG_DATA_HOME 當作沒設"
            );
            assert_eq!(fake_env(&[("XDG_DATA_HOME", ""), ("HOME", "")]), None);
            // 其他平台不看 APPDATA。
            assert_eq!(fake_env(&[("APPDATA", "/a")]), None);
        }
    }

    /// 存檔路徑讀得出錯（這裡是個資料夾）但不是「不存在」：這次遊戲改存記憶體，不覆蓋舊檔。
    #[test]
    fn read_error_falls_back_to_memory() {
        let root = unique_dir("readerr");
        let path = root.join("progress.ron");
        std::fs::create_dir_all(&path).unwrap();
        let (store, p) = open(SaveStore::File(path.clone()));
        assert_eq!(p, Progress::default());
        assert!(matches!(store, SaveStore::Memory(_)), "{store:?}");
        // 檔案不存在只是還沒有存檔：照樣用檔案。
        let missing = root.join("missing.ron");
        let (store, _) = open(SaveStore::File(missing.clone()));
        assert!(
            matches!(store, SaveStore::File(ref f) if *f == missing),
            "{store:?}"
        );
        // 不是 UTF-8 的壞檔是壞內容，不是讀取錯誤：當作沒有存檔，照樣用檔案；原檔先原樣備份，下次寫入時才覆蓋。
        let garbled = root.join("garbled.ron");
        std::fs::write(&garbled, [0xff, 0xfe, 0x00, 0x80]).unwrap();
        let (store, p) = open(SaveStore::File(garbled.clone()));
        assert_eq!(p, Progress::default());
        assert!(
            matches!(store, SaveStore::File(ref f) if *f == garbled),
            "{store:?}"
        );
        assert_eq!(
            std::fs::read(bad_path(&garbled)).unwrap(),
            [0xff, 0xfe, 0x00, 0x80]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 存檔只壞一筆評分：讀得懂的進度照用，開機時先把原檔備份成 `.bad`，之後過關寫檔也不會弄丟原檔內容。
    #[test]
    fn damaged_save_is_backed_up_before_overwrite() {
        let root = unique_dir("damaged");
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("progress.ron");
        let original = r#"(version: 1, cleared: ["01-right-turn"], best_days: 3, best_scores: {"01-right-turn": (red_light: -1)})"#;
        std::fs::write(&path, original).unwrap();
        let (store, mut p) = open(SaveStore::File(path.clone()));
        assert!(p.cleared.contains("01-right-turn"));
        assert_eq!(p.best_days, 3);
        assert!(
            matches!(store, SaveStore::File(ref f) if *f == path),
            "{store:?}"
        );
        // 過關寫檔（record_clear 做的事）。
        p.mark_cleared("02-left-turn");
        save(&store, &p);
        assert_eq!(
            std::fs::read_to_string(bad_path(&path)).unwrap(),
            original,
            "原檔內容要留在備份裡"
        );
        let back = load(&store);
        assert!(back.cleared.contains("01-right-turn") && back.cleared.contains("02-left-turn"));
        assert_eq!(back.best_days, 3);
        // 完整的存檔不留備份。
        let good = root.join("good.ron");
        save(&SaveStore::File(good.clone()), &back);
        let (_, again) = open(SaveStore::File(good.clone()));
        assert_eq!(again, back);
        assert!(!bad_path(&good).exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 有不是 UTF-8 的位元組但換掉後 RON 仍讀得懂：也算不完整，先原樣備份，之後存檔才不會弄丟原始位元組。
    #[test]
    fn lossy_utf8_save_is_backed_up() {
        let root = unique_dir("lossy");
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("progress.ron");
        let mut original = br#"(version: 1, cleared: ["01-right-turn", "x"#.to_vec();
        original.push(0xff);
        original.extend_from_slice(br#""], best_days: 3)"#);
        std::fs::write(&path, &original).unwrap();
        let (store, p) = open(SaveStore::File(path.clone()));
        assert!(p.cleared.contains("01-right-turn"));
        assert_eq!(p.best_days, 3);
        assert!(
            matches!(store, SaveStore::File(ref f) if *f == path),
            "{store:?}"
        );
        save(&store, &p);
        assert_eq!(
            std::fs::read(bad_path(&path)).expect("應該備份成 .bad"),
            original
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 設定檔同樣：只壞視野角時音量與滑鼠保留，原檔先備份再讓設定選單覆蓋。
    #[test]
    fn damaged_settings_are_backed_up() {
        let root = unique_dir("damaged-settings");
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("settings.ron");
        let original = "(version: 1, fov_deg: 90.5, volume: 30, mouse: 150)";
        std::fs::write(&path, original).unwrap();
        let (store, s) = open_with(SaveStore::File(path.clone()), Settings::from_ron_checked);
        assert_eq!((s.volume, s.mouse), (30, 150));
        assert!(
            matches!(store, SaveStore::File(ref f) if *f == path),
            "{store:?}"
        );
        save_settings(&store, &s);
        assert_eq!(std::fs::read_to_string(bad_path(&path)).unwrap(), original);
        assert_eq!(load_settings(&store), s);
        let _ = std::fs::remove_dir_all(&root);
    }
}
