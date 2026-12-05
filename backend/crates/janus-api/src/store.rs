use janus_auditor::LinkabilityReport;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditHistoryRow {
    pub id: i64,
    pub root_commitment: String,
    pub session_wallet: String,
    pub linked: bool,
    pub hop_distance: Option<u8>,
    pub grade: String,
    pub created_at_unix: i64,
}

pub fn redact_root_commitment(root_wallet: &str) -> String {
    let mut h = Sha256::new();
    h.update(b"janus:audit:");
    h.update(root_wallet.trim().as_bytes());
    let digest = h.finalize();
    let hex_prefix: String = digest[..8].iter().map(|b| format!("{b:02x}")).collect();
    format!("sha256:{hex_prefix}")
}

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

    pub fn save_audit_report(
        &self,
        report: &LinkabilityReport,
        created_at_unix: i64,
    ) -> Result<(), rusqlite::Error> {
        let guard = self.conn.lock().expect("sqlite mutex poisoned");
        let root_commitment = redact_root_commitment(&report.root_wallet);
        let mut redacted = report.clone();
        redacted.root_wallet = root_commitment.clone();
        let report_json = serde_json::to_string(&redacted).unwrap_or_else(|_| "{}".into());
        guard.execute(
            "INSERT INTO audit_reports (root_wallet, session_wallet, linked, hop_distance, grade, report_json, created_at_unix)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                root_commitment,
                report.session_wallet,
                if report.linked { 1i64 } else { 0i64 },
                report.hop_distance.map(|h| h as i64),
                report.grade,
                report_json,
                created_at_unix
            ],
        )?;
        Ok(())
    }

    pub fn list_recent_audits(&self, limit: usize) -> Result<Vec<AuditHistoryRow>, rusqlite::Error> {
        let guard = self.conn.lock().expect("sqlite mutex poisoned");
        let mut stmt = guard.prepare(
            "SELECT id, root_wallet, session_wallet, linked, hop_distance, grade, created_at_unix
             FROM audit_reports ORDER BY id DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |r| {
            let linked_i: i64 = r.get(3)?;
            let hop_i: Option<i64> = r.get(4)?;
            let stored_root: String = r.get(1)?;
            let root_commitment = if stored_root.starts_with("sha256:") {
                stored_root
            } else {
                redact_root_commitment(&stored_root)
            };
            Ok(AuditHistoryRow {
                id: r.get(0)?,
                root_commitment,
                session_wallet: r.get(2)?,
                linked: linked_i != 0,
                hop_distance: hop_i.map(|v| v as u8),
                grade: r.get(5)?,
                created_at_unix: r.get(6)?,
            })
        })?;
        rows.collect()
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
