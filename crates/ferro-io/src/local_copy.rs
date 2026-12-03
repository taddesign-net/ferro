//! The `worksharing` table of a local copy (ADR 0020 §4.3): central
//! location, local copy uid, user name, last synced seq, closed worksets and
//! the sync base. A `.fro` without the table is not a local copy.

use crate::fro::FroStore;
use crate::json::{document_from_json, document_to_json};
use crate::IoError;
use ferro_core::model::{Document, Uid};
use ferro_core::ops::JournalEntry;
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub(crate) const TABLE: &str =
    "CREATE TABLE IF NOT EXISTS worksharing (key TEXT PRIMARY KEY, value TEXT NOT NULL);";

/// A local copy's link to its central and its sync base (ADR 0020 §4.3).
#[derive(Debug, Clone, PartialEq)]
pub struct LocalCopy {
    /// The central folder, as an absolute path.
    pub central: String,
    /// Made when the local copy is created; half of every owner.
    pub local_copy: Uid,
    pub user: String,
    /// The last central seq this copy has applied.
    pub synced_seq: u64,
    /// Worksets closed in this copy (not loaded, ADR 0020 §2.7).
    pub closed_worksets: Vec<Uid>,
    /// The central state at `synced_seq`; local changes are `diff(sync_base, current)`.
    pub sync_base: Document,
}

#[derive(Serialize, Deserialize)]
struct Link {
    central: String,
    local_copy: Uid,
    user: String,
    synced_seq: u64,
    #[serde(default)]
    closed_worksets: Vec<Uid>,
}

impl LocalCopy {
    fn rows(&self) -> Result<[(&'static str, String); 2], IoError> {
        let link = Link {
            central: self.central.clone(),
            local_copy: self.local_copy,
            user: self.user.clone(),
            synced_seq: self.synced_seq,
            closed_worksets: self.closed_worksets.clone(),
        };
        Ok([
            ("local_copy", serde_json::to_string(&link)?),
            ("sync_base", document_to_json(&self.sync_base)?),
        ])
    }

    fn from_rows(link: &str, sync_base: &str) -> Result<LocalCopy, IoError> {
        let link: Link = serde_json::from_str(link)?;
        Ok(LocalCopy {
            central: link.central,
            local_copy: link.local_copy,
            user: link.user,
            synced_seq: link.synced_seq,
            closed_worksets: link.closed_worksets,
            sync_base: document_from_json(sync_base)?,
        })
    }
}

fn get(conn: &Connection, key: &str) -> Result<Option<String>, IoError> {
    let has_table: bool = conn
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'worksharing'",
            [],
            |_| Ok(true),
        )
        .optional()?
        .unwrap_or(false);
    if !has_table {
        return Ok(None);
    }
    Ok(conn
        .query_row(
            "SELECT value FROM worksharing WHERE key = ?1",
            params![key],
            |r| r.get(0),
        )
        .optional()?)
}

pub(crate) fn read(conn: &Connection) -> Result<Option<LocalCopy>, IoError> {
    match (get(conn, "local_copy")?, get(conn, "sync_base")?) {
        (Some(link), Some(base)) => LocalCopy::from_rows(&link, &base).map(Some),
        (None, None) => Ok(None),
        _ => Err(IoError::new(
            "ferro.io.schema",
            "the worksharing table is incomplete",
        )),
    }
}

pub(crate) fn write(conn: &Connection, local: Option<&LocalCopy>) -> Result<(), IoError> {
    conn.execute_batch(TABLE)?;
    conn.execute("DELETE FROM worksharing", [])?;
    if let Some(l) = local {
        for (k, v) in l.rows()? {
            conn.execute(
                "INSERT INTO worksharing (key, value) VALUES (?1, ?2)",
                params![k, v],
            )?;
        }
    }
    Ok(())
}

/// The raw rows of `path`'s table, to carry over a full save; none when unreadable.
pub(crate) fn raw_rows(path: &Path) -> Vec<(String, String)> {
    let Ok(conn) = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY) else {
        return Vec::new();
    };
    let Ok(mut st) = conn.prepare("SELECT key, value FROM worksharing ORDER BY key") else {
        return Vec::new();
    };
    st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .map(|rows| rows.filter_map(Result::ok).collect())
        .unwrap_or_default()
}

pub(crate) fn write_raw(conn: &Connection, rows: &[(String, String)]) -> Result<(), IoError> {
    for (k, v) in rows {
        conn.execute(
            "INSERT OR REPLACE INTO worksharing (key, value) VALUES (?1, ?2)",
            params![k, v],
        )?;
    }
    Ok(())
}

/// Save a local copy: the document, its journal and its `worksharing` table.
pub fn save_local_copy(
    path: &Path,
    doc: &Document,
    journal: &[JournalEntry],
    local: &LocalCopy,
) -> Result<(), IoError> {
    crate::fro::save_fro_with(path, doc, journal, Some(local))
}

/// The `worksharing` table of `path`; `None` when it is not a local copy.
pub fn load_local_copy(path: &Path) -> Result<Option<LocalCopy>, IoError> {
    if !path.exists() {
        return Err(IoError::new(
            "ferro.io.file",
            format!("{} does not exist", path.display()),
        ));
    }
    FroStore::open(path)?.local_copy()
}

/// Detach a local copy from its central (Revit *Detach from Central*): drop
/// its `worksharing` table; elements and worksets stay.
pub fn detach_local_copy(path: &Path) -> Result<(), IoError> {
    let (doc, journal) = crate::fro::load_fro(path)?;
    crate::fro::save_fro_with(path, &doc, &journal, None)
}
