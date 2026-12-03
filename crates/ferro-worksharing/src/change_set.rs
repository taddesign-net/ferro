use crate::{failure, INVALID_CENTRAL};
use ferro_core::model::change::Change;
use ferro_core::model::Uid;
use ferro_core::ops::Failure;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// `format` key of a change set file.
pub const CHANGE_SET_FORMAT: &str = "ferro-change-set";
/// Change set format this crate reads and writes.
pub const CHANGE_SET_FORMAT_VERSION: u32 = 1;

/// Who wrote a change set: user name, local copy uid and the agent, if any.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Author {
    pub user: String,
    pub local_copy: Uid,
    pub agent: Option<String>,
}

/// The changes of one Synchronize with Central (ADR 0020 §5).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChangeSet {
    pub format: String,
    pub format_version: u32,
    pub seq: u64,
    pub uid: Uid,
    pub base_seq: u64,
    pub author: Author,
    /// UTC time, RFC 3339 (`2026-11-24T09:30:00Z`).
    pub time: String,
    pub comment: Option<String>,
    pub changes: Vec<Change>,
    /// Journal entries of the transactions in the set; shown, never replayed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub journal: Vec<Value>,
}

impl ChangeSet {
    /// A format 1 change set; `seq` is set when it is written to a central.
    pub fn new(
        uid: Uid,
        base_seq: u64,
        author: Author,
        time: String,
        comment: Option<String>,
        changes: Vec<Change>,
    ) -> ChangeSet {
        ChangeSet {
            format: CHANGE_SET_FORMAT.into(),
            format_version: CHANGE_SET_FORMAT_VERSION,
            seq: 0,
            uid,
            base_seq,
            author,
            time,
            comment,
            changes,
            journal: Vec::new(),
        }
    }

    /// The JSON written to `changes/<seq>.json`.
    pub fn to_bytes(&self) -> Result<Vec<u8>, Failure> {
        let mut b = serde_json::to_vec_pretty(self)
            .map_err(|e| failure(INVALID_CENTRAL, format!("change set {}: {e}", self.seq)))?;
        b.push(b'\n');
        Ok(b)
    }

    /// Parse and check a change set read as `changes/<seq>.json`.
    pub fn from_bytes(bytes: &[u8], seq: u64) -> Result<ChangeSet, Failure> {
        let bad = |why: String| failure(INVALID_CENTRAL, format!("change set {seq}: {why}"));
        let head: Value = serde_json::from_slice(bytes).map_err(|e| bad(e.to_string()))?;
        if head.get("format").and_then(Value::as_str) != Some(CHANGE_SET_FORMAT) {
            return Err(bad("not a ferro-change-set".into()));
        }
        let version = head.get("format_version").and_then(Value::as_u64);
        if version != Some(u64::from(CHANGE_SET_FORMAT_VERSION)) {
            return Err(bad(format!(
                "format_version {} is not {CHANGE_SET_FORMAT_VERSION}",
                version.map_or("missing".into(), |v| v.to_string())
            )));
        }
        let set: ChangeSet = serde_json::from_value(head).map_err(|e| bad(e.to_string()))?;
        if set.seq != seq {
            return Err(bad(format!("file says seq {}", set.seq)));
        }
        if set.base_seq >= seq {
            return Err(bad(format!("base_seq {} is not before it", set.base_seq)));
        }
        Ok(set)
    }
}
