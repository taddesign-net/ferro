use crate::{failure, INVALID_CENTRAL};
use ferro_core::model::Uid;
use ferro_core::ops::{Failure, PROJECT_SETTINGS_KEY};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// An owner: user name and local copy uid, so one person on two machines is two owners.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Owner {
    pub user: String,
    pub local_copy: Uid,
}

impl fmt::Display for Owner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.user, self.local_copy)
    }
}

/// What ownership is held on (ADR 0020 §3.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OwnershipKey {
    /// An element or a relationship row, by uid.
    Uid(Uid),
    /// A user workset: `workset/<uid>`.
    Workset(Uid),
    /// The project standards workset: `workset/standards`.
    Standards,
    /// A view's workset: `workset/view/<uid>`.
    ViewWorkset(Uid),
    /// A family's workset: `workset/family/<uid>`.
    FamilyWorkset(Uid),
    /// The document-level settings: `project_settings` (ADR 0020 §12).
    ProjectSettings,
}

impl fmt::Display for OwnershipKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OwnershipKey::Uid(u) => write!(f, "{u}"),
            OwnershipKey::Workset(u) => write!(f, "workset/{u}"),
            OwnershipKey::Standards => write!(f, "workset/standards"),
            OwnershipKey::ViewWorkset(u) => write!(f, "workset/view/{u}"),
            OwnershipKey::FamilyWorkset(u) => write!(f, "workset/family/{u}"),
            OwnershipKey::ProjectSettings => f.write_str(PROJECT_SETTINGS_KEY),
        }
    }
}

impl FromStr for OwnershipKey {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let uid = |u: &str| Uid::from_str(u).map_err(|_| format!("bad ownership key {s:?}"));
        let parts: Vec<&str> = s.split('/').collect();
        match parts.as_slice() {
            [k] if *k == PROJECT_SETTINGS_KEY => Ok(OwnershipKey::ProjectSettings),
            [u] => uid(u).map(OwnershipKey::Uid),
            ["workset", "standards"] => Ok(OwnershipKey::Standards),
            ["workset", u] => uid(u).map(OwnershipKey::Workset),
            ["workset", "view", u] => uid(u).map(OwnershipKey::ViewWorkset),
            ["workset", "family", u] => uid(u).map(OwnershipKey::FamilyWorkset),
            _ => Err(format!("bad ownership key {s:?}")),
        }
    }
}

impl Serialize for OwnershipKey {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for OwnershipKey {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

impl OwnershipKey {
    /// File stem under `locks/`: the key with `/` written as `+`.
    pub fn file_stem(&self) -> String {
        self.to_string().replace('/', "+")
    }

    /// The key a `locks/` file stem names.
    pub fn from_file_stem(stem: &str) -> Result<OwnershipKey, String> {
        stem.replace('+', "/").parse()
    }
}

/// One `locks/<key>.json` file: who owns the key and since when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnershipRecord {
    pub key: OwnershipKey,
    pub owner: Owner,
    /// Unix time in seconds when ownership was taken.
    pub since: u64,
}

impl OwnershipRecord {
    pub(crate) fn to_bytes(&self) -> Result<Vec<u8>, Failure> {
        serde_json::to_vec(self).map_err(|e| failure(INVALID_CENTRAL, e.to_string()))
    }

    pub(crate) fn from_bytes(bytes: &[u8], key: OwnershipKey) -> Option<OwnershipRecord> {
        let r: OwnershipRecord = serde_json::from_slice(bytes).ok()?;
        (r.key == key).then_some(r)
    }
}

#[cfg(test)]
#[path = "ownership_tests.rs"]
mod tests;
