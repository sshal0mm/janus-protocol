use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfacSyncInfo {
    pub source: String,
    pub address_count: usize,
    pub synced_at_unix: i64,
}

#[derive(Clone)]
pub struct TelemetryStore {
    conn: Arc<Mutex<Connection>>,
}

impl TelemetryStore {
    pub fn open_file(path: impl AsRef<Path>) -> Result<Self, rusqlite::Error> {
        if let Some(parent) = path.as_ref().parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self, rusqlite::Error> {
        let conn = Connection::open_in_memory()?;
        Self::init(conn)
    }

    fn init(conn: Connection) -> Result<Self, rusqlite::Error> {
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            CREATE TABLE IF NOT EXISTS merkle_snapshots (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                asset TEXT NOT NULL,
                next_index INTEGER NOT NULL,
                root TEXT NOT NULL,
                observed_at_unix INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_merkle_asset_time
                ON merkle_snapshots(asset, observed_at_unix DESC);

            CREATE TABLE IF NOT EXISTS audit_reports (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                root_wallet TEXT NOT NULL,
                session_wallet TEXT NOT NULL,
                linked INTEGER NOT NULL,
                hop_distance INTEGER,
                grade TEXT NOT NULL,
                report_json TEXT NOT NULL,
                created_at_unix INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS ofac_sync_state (
                source TEXT PRIMARY KEY,
                address_count INTEGER NOT NULL,
                synced_at_unix INTEGER NOT NULL
            );

            -- Market chat. Only a pseudonymous handle is stored, never a wallet or vault key.
            CREATE TABLE IF NOT EXISTS comments (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                room TEXT NOT NULL,
                handle TEXT NOT NULL,
                body TEXT NOT NULL,
                created_ms INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_comments_room ON comments(room, id DESC);

            CREATE TABLE IF NOT EXISTS settings (
                k TEXT PRIMARY KEY,
                v TEXT NOT NULL
            );
            ",
        )?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn record_merkle_snapshot(
        &self,
        asset: &str,
        next_index: u64,
        root: &str,
        observed_at_unix: i64,
    ) -> Result<(), rusqlite::Error> {
        let guard = self.conn.lock().expect("sqlite mutex poisoned");
        guard.execute(
            "INSERT INTO merkle_snapshots (asset, next_index, root, observed_at_unix) VALUES (?1, ?2, ?3, ?4)",
            params![asset, next_index as i64, root, observed_at_unix],
        )?;
        Ok(())
    }

    pub fn estimate_velocity_notes_per_min(&self, asset: &str) -> Result<Option<f64>, rusqlite::Error> {
        let guard = self.conn.lock().expect("sqlite mutex poisoned");
        let mut latest_stmt = guard.prepare(
            "SELECT next_index, observed_at_unix FROM merkle_snapshots WHERE asset = ?1 ORDER BY observed_at_unix DESC LIMIT 1",
        )?;
        let mut last_rows = latest_stmt.query(params![asset])?;
        let Some(last) = last_rows.next()? else {
            return Ok(None);
        };
        let last_idx: i64 = last.get(0)?;
        let last_ts: i64 = last.get(1)?;
        drop(last_rows);
        drop(latest_stmt);

        let window_start = last_ts.saturating_sub(1800);
        let mut stmt = guard.prepare(
            "SELECT next_index, observed_at_unix FROM merkle_snapshots WHERE asset = ?1 AND observed_at_unix >= ?2 ORDER BY observed_at_unix ASC LIMIT 1",
        )?;
        let mut first_rows = stmt.query(params![asset, window_start])?;
        let Some(first) = first_rows.next()? else {
            return Ok(None);
        };
        let first_idx: i64 = first.get(0)?;
        let first_ts: i64 = first.get(1)?;

        let dt = last_ts - first_ts;
        if dt <= 0 || last_idx < first_idx {
            return Ok(None);
        }
        let rate = ((last_idx - first_idx) as f64) / ((dt as f64) / 60.0);
        Ok(Some(rate))
    }

    pub fn record_ofac_sync(
        &self,
        source: &str,
        count: usize,
        synced_at_unix: i64,
    ) -> Result<(), rusqlite::Error> {
        let guard = self.conn.lock().expect("sqlite mutex poisoned");
        guard.execute(
            "INSERT OR REPLACE INTO ofac_sync_state (source, address_count, synced_at_unix) VALUES (?1, ?2, ?3)",
            params![source, count as i64, synced_at_unix],
        )?;
        Ok(())
    }

    pub fn list_ofac_sync_state(&self) -> Result<Vec<OfacSyncInfo>, rusqlite::Error> {
        let guard = self.conn.lock().expect("sqlite mutex poisoned");
        let mut stmt = guard.prepare(
            "SELECT source, address_count, synced_at_unix FROM ofac_sync_state ORDER BY synced_at_unix DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            let c: i64 = r.get(1)?;
            Ok(OfacSyncInfo {
                source: r.get(0)?,
                address_count: c as usize,
                synced_at_unix: r.get(2)?,
            })
        })?;
        rows.collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommentRow {
    pub room: String,
    pub id: i64,
    pub handle: String,
    pub body: String,
    pub ts: i64,
}

impl TelemetryStore {
    /// A setting, created with `init` on first read (e.g. a server secret that must stay stable).
    pub fn setting_or_init(&self, key: &str, init: impl FnOnce() -> String) -> Result<String, rusqlite::Error> {
        let guard = self.conn.lock().expect("sqlite mutex poisoned");
        let existing: Option<String> = guard
            .query_row("SELECT v FROM settings WHERE k = ?1", params![key], |r| r.get(0))
            .ok();
        if let Some(v) = existing {
            return Ok(v);
        }
        let v = init();
        guard.execute("INSERT OR IGNORE INTO settings (k, v) VALUES (?1, ?2)", params![key, v])?;
        guard.query_row("SELECT v FROM settings WHERE k = ?1", params![key], |r| r.get(0))
    }

    pub fn insert_comment(&self, room: &str, handle: &str, body: &str, created_ms: i64) -> Result<CommentRow, rusqlite::Error> {
        let guard = self.conn.lock().expect("sqlite mutex poisoned");
        guard.execute(
            "INSERT INTO comments (room, handle, body, created_ms) VALUES (?1, ?2, ?3, ?4)",
            params![room, handle, body, created_ms],
        )?;
        Ok(CommentRow { room: room.to_string(), id: guard.last_insert_rowid(), handle: handle.to_string(), body: body.to_string(), ts: created_ms })
    }

    /// Newest first.
    pub fn list_comments(&self, room: &str, limit: usize) -> Result<Vec<CommentRow>, rusqlite::Error> {
        let guard = self.conn.lock().expect("sqlite mutex poisoned");
        let mut stmt = guard.prepare(
            "SELECT id, handle, body, created_ms FROM comments WHERE room = ?1 ORDER BY id DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![room, limit as i64], |r| {
            Ok(CommentRow { room: room.to_string(), id: r.get(0)?, handle: r.get(1)?, body: r.get(2)?, ts: r.get(3)? })
        })?;
        rows.collect()
    }

    pub fn count_comments(&self, room: &str) -> Result<i64, rusqlite::Error> {
        let guard = self.conn.lock().expect("sqlite mutex poisoned");
        guard.query_row("SELECT COUNT(*) FROM comments WHERE room = ?1", params![room], |r| r.get(0))
    }
}
