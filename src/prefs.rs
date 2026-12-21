//! Per-user default markup, keyed by npub, kept in `<data dir>/markups.json`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;

use tokio::sync::Mutex;

struct Store {
    path: PathBuf,
    map: HashMap<String, f64>,
}

fn store() -> &'static Mutex<Store> {
    static STORE: OnceLock<Mutex<Store>> = OnceLock::new();
    STORE.get_or_init(|| {
        let dir = std::env::var_os("VECTOR_DATA_DIR")
            .filter(|d| !d.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("data"));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("markups.json");
        let map = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Mutex::new(Store { path, map })
    })
}

pub async fn get(npub: &str) -> Option<f64> {
    store().lock().await.map.get(npub).copied()
}

/// `Some(p)` saves a default, `None` clears it.
pub async fn set(npub: &str, pct: Option<f64>) -> Result<(), String> {
    let mut s = store().lock().await;
    match pct {
        Some(p) => s.map.insert(npub.to_string(), p),
        None => s.map.remove(npub),
    };
    let json = serde_json::to_string_pretty(&s.map).map_err(|e| e.to_string())?;
    // Write then rename, so a crash mid-write never leaves a half file.
    let tmp = s.path.with_extension("json.tmp");
    std::fs::write(&tmp, json).map_err(|e| format!("couldn't save: {e}"))?;
    std::fs::rename(&tmp, &s.path).map_err(|e| format!("couldn't save: {e}"))
}
