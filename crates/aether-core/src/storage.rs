use directories::ProjectDirs;
use rusqlite::{params, Connection};
use std::path::{Path, PathBuf};

use crate::{AetherError, Result};

/// SQLite-backed persistence for playback history, resume positions, and bookmarks.
#[derive(Debug)]
pub struct MediaStore {
    conn: Connection,
}

#[derive(Debug, Clone)]
pub struct HistoryEntry {
    pub uri: String,
    pub title: String,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub updated_at: i64,
}

impl MediaStore {
    pub fn default_path() -> Result<PathBuf> {
        let dirs = ProjectDirs::from("io", "aether", "AetherPlayer")
            .ok_or_else(|| AetherError::Config("unable to resolve platform data dir".into()))?;
        Ok(dirs.data_dir().join("aether.db"))
    }

    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        let store = Self { conn };
        store.migrate()?;
        Ok(store)
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        let store = Self { conn };
        store.migrate()?;
        Ok(store)
    }

    fn migrate(&self) -> Result<()> {
        self.conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            CREATE TABLE IF NOT EXISTS playback_history (
                uri TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                position_secs REAL NOT NULL DEFAULT 0.0,
                duration_secs REAL NOT NULL DEFAULT 0.0,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS bookmarks (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                uri TEXT NOT NULL,
                label TEXT NOT NULL,
                position_secs REAL NOT NULL,
                created_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_history_updated ON playback_history(updated_at DESC);
            ",
        )?;
        Ok(())
    }

    pub fn upsert_progress(
        &self,
        uri: &str,
        title: &str,
        position_secs: f64,
        duration_secs: f64,
    ) -> Result<()> {
        let now = chrono::Utc::now().timestamp();
        self.conn.execute(
            "
            INSERT INTO playback_history (uri, title, position_secs, duration_secs, updated_at)
            VALUES (?1, ?2, ?3, ?4, ?5)
            ON CONFLICT(uri) DO UPDATE SET
                title = excluded.title,
                position_secs = excluded.position_secs,
                duration_secs = excluded.duration_secs,
                updated_at = excluded.updated_at
            ",
            params![uri, title, position_secs, duration_secs, now],
        )?;
        Ok(())
    }

    pub fn recent_history(&self, limit: usize) -> Result<Vec<HistoryEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT uri, title, position_secs, duration_secs, updated_at
             FROM playback_history
             ORDER BY updated_at DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |row| {
            Ok(HistoryEntry {
                uri: row.get(0)?,
                title: row.get(1)?,
                position_secs: row.get(2)?,
                duration_secs: row.get(3)?,
                updated_at: row.get(4)?,
            })
        })?;
        let mut entries = Vec::new();
        for row in rows {
            entries.push(row?);
        }
        Ok(entries)
    }
}

#[cfg(test)]
mod tests {
    use super::MediaStore;

    #[test]
    fn history_upsert_and_recent_query() {
        let store = MediaStore::open_in_memory().expect("in-memory sqlite");
        store
            .upsert_progress("/movies/dune.mkv", "Dune", 120.5, 9300.0)
            .expect("insert");
        store
            .upsert_progress("/movies/dune.mkv", "Dune", 450.0, 9300.0)
            .expect("update");
        let recent = store.recent_history(5).expect("query");
        assert_eq!(recent.len(), 1);
        assert_eq!(recent[0].title, "Dune");
        assert!((recent[0].position_secs - 450.0).abs() < 0.01);
    }
}
