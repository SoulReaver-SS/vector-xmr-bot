//! Anonymous usage counters: how many times each command ran, per UTC day, split by
//! DM vs Community. No npubs, no chat ids, no amounts, no query text: just counts.
//! Kept in `<data dir>/stats.json`.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use tokio::sync::Mutex;

/// day ("2026-12-21") → key ("convert.dm") → count
type Table = BTreeMap<String, BTreeMap<String, u64>>;

struct Store {
    path: PathBuf,
    table: Table,
}

fn store() -> &'static Mutex<Store> {
    static STORE: OnceLock<Mutex<Store>> = OnceLock::new();
    STORE.get_or_init(|| {
        let dir = std::env::var_os("VECTOR_DATA_DIR")
            .filter(|d| !d.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("data"));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("stats.json");
        let table = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Mutex::new(Store { path, table })
    })
}

/// Today's date in UTC as YYYY-MM-DD, without pulling in a date crate.
fn today() -> String {
    let days = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() / 86_400).unwrap_or(0) as i64;
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Count one use of `what` (e.g. "convert", "convert_error", "intro"), in a DM or a Community.
pub async fn hit(what: &str, in_community: bool) {
    let key = format!("{what}.{}", if in_community { "community" } else { "dm" });
    let mut s = store().lock().await;
    *s.table.entry(today()).or_default().entry(key).or_insert(0) += 1;
    // Best effort: stats must never break a reply.
    if let Ok(json) = serde_json::to_string_pretty(&s.table) {
        let tmp = s.path.with_extension("json.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, &s.path);
        }
    }
}
