//! 進度存檔的讀寫：原生寫檔、網頁版寫 localStorage、測試只放記憶體。
//!
//! 讀寫失敗都不 panic：讀不到當作沒有存檔，寫不進去只留警告，遊戲照常進行。

use crate::sim_plugin::SimWorld;
use crate::state::AppState;
use bevy::prelude::*;
use stay_alive_core::progress::Progress;
use std::path::{Path, PathBuf};

/// 目前的進度。
#[derive(Resource)]
pub struct ProgressRes(pub Progress);

/// 進度存在哪裡。
#[derive(Resource, Clone, Debug)]
pub enum SaveStore {
    /// 原生版的存檔檔案。
    File(PathBuf),
    /// 網頁版的 localStorage（鍵 `stay-alive.progress`）。
    LocalStorage,
    /// 只存在記憶體（找不到存檔位置時、測試時）；關掉遊戲就沒了。
    Memory,
}

/// 網頁版 localStorage 的鍵。
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
const STORAGE_KEY: &str = "stay-alive.progress";

/// 存檔檔名。
const FILE_NAME: &str = "progress.ron";

impl SaveStore {
    /// 這個平台預設的存檔位置：
    /// Windows 是 `%APPDATA%\stay-alive\progress.ron`；其他平台 `$XDG_DATA_HOME/stay-alive/progress.ron`，
    /// 沒有時 `$HOME/.local/share/stay-alive/progress.ron`；都找不到就只存在記憶體。網頁版用 localStorage。
    pub fn default_for_platform() -> SaveStore {
        if cfg!(target_arch = "wasm32") {
            return SaveStore::LocalStorage;
        }
        match native_dir(|k| std::env::var_os(k)) {
            Some(dir) => SaveStore::File(dir.join("stay-alive").join(FILE_NAME)),
            None => SaveStore::Memory,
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

/// 讀進度；沒有存檔、讀不到或內容壞掉都回沒有進度。
pub fn load(store: &SaveStore) -> Progress {
    match store {
        SaveStore::File(path) => std::fs::read_to_string(path)
            .map(|s| Progress::from_ron(&s))
            .unwrap_or_default(),
        SaveStore::LocalStorage => {
            local_storage_get().map_or_else(Progress::default, |s| Progress::from_ron(&s))
        }
        SaveStore::Memory => Progress::default(),
    }
}

/// 寫進度；失敗只留警告。檔案先寫暫存檔再改名，寫一半當機不會毀掉舊檔。
pub fn save(store: &SaveStore, p: &Progress) {
    match store {
        SaveStore::File(path) => {
            if let Err(e) = write_file(path, &p.to_ron()) {
                warn!("存檔寫入失敗（{}）：{e}", path.display());
            }
        }
        SaveStore::LocalStorage => {
            if !local_storage_set(&p.to_ron()) {
                warn!("存檔寫入 localStorage 失敗，進度只留在這次遊戲");
            }
        }
        SaveStore::Memory => {}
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
fn local_storage_get() -> Option<String> {
    storage()?.get_item(STORAGE_KEY).ok()?
}

#[cfg(target_arch = "wasm32")]
fn local_storage_set(s: &str) -> bool {
    storage().is_some_and(|st| st.set_item(STORAGE_KEY, s).is_ok())
}

#[cfg(not(target_arch = "wasm32"))]
fn local_storage_get() -> Option<String> {
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn local_storage_set(_: &str) -> bool {
    false
}

/// 存檔外掛：建 App 時就載入進度（標題畫面在 Startup 之前就要用）。
/// 已經有 SaveStore（例如測試先插入 Memory）就沿用，否則用平台預設的位置。
pub(crate) fn plugin(app: &mut App) {
    if !app.world().contains_resource::<SaveStore>() {
        app.insert_resource(SaveStore::default_for_platform());
    }
    let progress = load(app.world().resource::<SaveStore>());
    app.insert_resource(ProgressRes(progress))
        .add_systems(OnEnter(AppState::Cleared), record_clear);
}

/// 過關時記下這一關；第一次過才寫檔。
fn record_clear(world: Res<SimWorld>, mut progress: ResMut<ProgressRes>, store: Res<SaveStore>) {
    if progress.0.mark_cleared(&world.0.level().id) {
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
}
