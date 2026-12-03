//! File IO for Ferro (outside the pure kernel, D-19).
//!
//! * `.fro`: SQLite container (D-21): elements, project, journal; full and
//!   incremental saves; crash-safe.
//! * `.fro.json`: JSON interchange with the same logical schema; element
//!   references are written as `Uid`s.
//! * OBJ and glTF (GLB) export (D-75, M1); IFC4 export (M3).
//! * [`SystemIds`]: time + random UUID v7 source for apps.

mod export;
mod ffa;
mod fro;
mod ids;
mod ifc;
mod json;
mod library;
mod local_copy;
mod migrate;
mod migrate_openings;

pub use export::{export_glb, export_obj};
pub use ffa::{
    library_roots, load_ffa, read_ffa, resolve_load_family, save_ffa, write_ffa, FamilyFile,
    FFA_FORMAT, FFA_FORMAT_VERSION,
};
pub use fro::{load_fro, save_fro, FroStore};
pub use ids::SystemIds;
pub use ifc::{
    export_ifc, export_ifc_combination, export_ifc_phase, export_ifc_with, ifc_guid, IfcOptions,
};
pub use json::{document_from_json, document_to_json};
pub use library::{
    library_sources, list_library_families, scan_library, user_library_dir, LibraryFailure,
    LibraryFamily, LibraryIndex, LibraryQuery, LibraryRoot, LibrarySource, LibraryType,
    LIBRARY_CACHE,
};
pub use local_copy::{detach_local_copy, load_local_copy, save_local_copy, LocalCopy};
pub use migrate::{migrate, FORMAT_VERSION};

use std::fmt;

/// IO failure with a stable code (`ferro.io.*`).
#[derive(Debug)]
pub struct IoError {
    pub code: &'static str,
    pub message: String,
}

impl IoError {
    pub(crate) fn new(code: &'static str, message: impl Into<String>) -> Self {
        IoError {
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for IoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

impl std::error::Error for IoError {}

impl From<std::io::Error> for IoError {
    fn from(e: std::io::Error) -> Self {
        IoError::new("ferro.io.file", e.to_string())
    }
}
impl From<rusqlite::Error> for IoError {
    fn from(e: rusqlite::Error) -> Self {
        IoError::new("ferro.io.sqlite", e.to_string())
    }
}
impl From<serde_json::Error> for IoError {
    fn from(e: serde_json::Error) -> Self {
        IoError::new("ferro.io.json", e.to_string())
    }
}
