//! `.ffa` family files (ADR 0013 §6): UTF-8 JSON with a `family`
//! definition, its type catalog, materials and an optional preview.
//!
//! | Version | What changed |
//! |---|---|
//! | 1 | M7 wave 5: definition, catalog, materials, preview |
//! | 2 | `symbolic_lines` in the definition (ADR 0013 amendment *symbolic lines*); a version 1 reader refuses the file instead of dropping them on save |
//!
//! Lengths are mm and angles radians; unknown keys are ignored; a file
//! with a newer `format_version` fails with
//! `ferro.family.unsupported_version`, a bad schema with
//! `ferro.family.invalid_definition`. Writing keeps the file's own
//! `app_version`, so reading and writing back gives the same bytes.

use crate::IoError;
use ferro_core::model::family::{CatalogType, FamilyDefinition, FamilyPackage};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Current `.ffa` format version.
pub const FFA_FORMAT_VERSION: u32 = 2;

/// The `format` tag of a family file.
pub const FFA_FORMAT: &str = "ferro-family";

/// A newer `.ffa` than this app reads.
pub const UNSUPPORTED_VERSION: &str = "ferro.family.unsupported_version";
/// A file that is not a valid family file.
pub const INVALID_DEFINITION: &str = "ferro.family.invalid_definition";

/// Largest preview image kept (bytes of the data URL).
pub const PREVIEW_LIMIT: usize = 64 * 1024 * 4 / 3 + 64;

/// A parsed `.ffa` file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FamilyFile {
    pub format: String,
    pub format_version: u32,
    pub app_version: String,
    pub family: FamilyDefinition,
    #[serde(default)]
    pub types: Vec<CatalogType>,
    /// Material bodies as in `.fro.json`, matched on load by uid, then name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub materials: Vec<Value>,
    /// A PNG data URL of at most 256 × 256 px and 64 KB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
}

impl FamilyFile {
    /// A file for a family and its catalog, written by this app.
    pub fn new(package: FamilyPackage) -> FamilyFile {
        FamilyFile {
            format: FFA_FORMAT.into(),
            format_version: FFA_FORMAT_VERSION,
            app_version: env!("CARGO_PKG_VERSION").into(),
            family: package.family,
            types: package.types,
            materials: Vec::new(),
            preview: None,
        }
    }

    /// The family and its catalog, as `load_family` takes them.
    pub fn package(&self) -> FamilyPackage {
        FamilyPackage {
            family: self.family.clone(),
            types: self.types.clone(),
        }
    }
}

/// One migration step of the `.ffa` format, on raw JSON.
type Step = fn(&mut Value) -> Result<(), IoError>;

/// `STEPS[i]` migrates `.ffa` version `i + 1` to `i + 2`.
const STEPS: [Step; (FFA_FORMAT_VERSION - 1) as usize] = [migrate_ffa_v1_to_v2];

/// 1 → 2: additive (`symbolic_lines`); a version 1 family has none.
fn migrate_ffa_v1_to_v2(_root: &mut Value) -> Result<(), IoError> {
    Ok(())
}

/// Parse `.ffa` text.
///
/// # Errors
/// `ferro.family.invalid_definition` (not JSON, not a family file, a bad
/// schema, a definition that breaks the rules, an oversized preview),
/// `ferro.family.unsupported_version` (a newer format).
pub fn read_ffa(text: &str) -> Result<FamilyFile, IoError> {
    let bad = |m: String| IoError::new(INVALID_DEFINITION, m);
    if !text.trim_start().starts_with('{') {
        return Err(bad("a family file is JSON and starts with {".into()));
    }
    let mut root: Value = serde_json::from_str(text).map_err(|e| bad(e.to_string()))?;
    if root["format"] != FFA_FORMAT {
        return Err(bad(
            "not a Ferro family file (format is not ferro-family)".into()
        ));
    }
    let ver = root["format_version"].as_u64().unwrap_or(0);
    if ver == 0 {
        return Err(bad("the family file has no format version".into()));
    }
    if ver > FFA_FORMAT_VERSION as u64 {
        return Err(IoError::new(
            UNSUPPORTED_VERSION,
            format!(
                "this family was saved by a newer Ferro (format {ver}, this app reads up to {FFA_FORMAT_VERSION}); please update Ferro"
            ),
        ));
    }
    for step in &STEPS[(ver - 1) as usize..] {
        step(&mut root)?;
    }
    root["format_version"] = Value::from(FFA_FORMAT_VERSION);
    let file: FamilyFile = serde_json::from_value(root).map_err(|e| bad(e.to_string()))?;
    file.family
        .validate()
        .map_err(|e| IoError::new(e.code, e.message))?;
    if file
        .preview
        .as_ref()
        .is_some_and(|p| p.len() > PREVIEW_LIMIT)
    {
        return Err(bad("the preview is larger than 64 KB".into()));
    }
    Ok(file)
}

/// Write `.ffa` text: pretty JSON with a final newline.
///
/// # Errors
/// `ferro.io.json` when the definition cannot be encoded.
pub fn write_ffa(file: &FamilyFile) -> Result<String, IoError> {
    let mut s = serde_json::to_string_pretty(file)?;
    s.push('\n');
    Ok(s)
}

/// Read an `.ffa` file from disk.
///
/// # Errors
/// `ferro.io.file` and the codes of [`read_ffa`].
pub fn load_ffa(path: &Path) -> Result<FamilyFile, IoError> {
    read_ffa(&std::fs::read_to_string(path)?)
}

/// Write an `.ffa` file to disk.
///
/// # Errors
/// `ferro.io.file` and the codes of [`write_ffa`].
pub fn save_ffa(path: &Path, file: &FamilyFile) -> Result<(), IoError> {
    std::fs::write(path, write_ffa(file)?)?;
    Ok(())
}

/// Folders searched for a `library` id, in order: the user library first
/// (it overrides bundled content, ADR 0013 §12), then `$FERRO_LIBRARY` and
/// the app resources. Compiled-in families are found after all of them.
pub fn library_roots() -> Vec<PathBuf> {
    let mut sources = crate::library::library_sources();
    sources.sort_by_key(|r| r.source != crate::library::LibrarySource::User);
    sources.into_iter().map(|r| r.path).collect()
}

/// `load_family` arguments with `path` (an `.ffa` file) or `library` (an id
/// such as `standard/doors/basic_door`, looked up in `roots`) replaced by
/// `family`, the file's content: the edge reads files, `ferro-core` never
/// does (ADR 0013 §7.4). Other arguments pass through.
///
/// # Errors
/// `ferro.io.file` (no such file or library id) and the codes of
/// [`read_ffa`].
pub fn resolve_load_family(args: &Value, roots: &[PathBuf]) -> Result<Value, IoError> {
    let mut out = args.clone();
    let Some(obj) = out.as_object_mut() else {
        return Ok(out);
    };
    let path = if let Some(p) = obj
        .remove("path")
        .and_then(|v| v.as_str().map(PathBuf::from))
    {
        Some(p)
    } else if let Some(id) = obj
        .remove("library")
        .and_then(|v| v.as_str().map(String::from))
    {
        if id.split('/').any(|part| part == ".." || part.is_empty()) {
            return Err(IoError::new(
                "ferro.io.file",
                format!("bad library id {id:?}"),
            ));
        }
        match roots
            .iter()
            .map(|r| r.join(format!("{id}.ffa")))
            .find(|p| p.is_file())
        {
            Some(found) => Some(found),
            None => {
                let pkg = crate::library::compiled_in_family(&id).ok_or_else(|| {
                    IoError::new("ferro.io.file", format!("no library family {id:?}"))
                })?;
                obj.insert("family".into(), serde_json::to_value(pkg)?);
                None
            }
        }
    } else {
        None
    };
    if let Some(p) = path {
        let file = load_ffa(&p)?;
        obj.insert("family".into(), serde_json::to_value(file.package())?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn library() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../library")
    }

    fn ffa_files(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                ffa_files(&p, out);
            } else if p.extension().is_some_and(|x| x == "ffa") {
                out.push(p);
            }
        }
    }

    #[test]
    fn every_library_family_reads_and_writes_back_byte_identical() {
        let mut files = Vec::new();
        ffa_files(&library(), &mut files);
        assert!(files.len() >= 2, "the library ships families");
        for f in files {
            let text = std::fs::read_to_string(&f).unwrap();
            let file = read_ffa(&text).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
            assert_eq!(write_ffa(&file).unwrap(), text, "{}", f.display());
        }
    }

    #[test]
    fn built_in_families_equal_the_library_files() {
        use ferro_core::model::family;
        let door = load_ffa(&library().join("standard/doors/basic_door.ffa")).unwrap();
        assert_eq!(door.package(), family::basic_door().unwrap());
        let window = load_ffa(&library().join("standard/windows/basic_window.ffa")).unwrap();
        assert_eq!(window.package(), family::basic_window().unwrap());
    }

    #[test]
    fn load_family_arguments_read_paths_and_library_ids_at_the_edge() {
        let roots = vec![library()];
        let a = resolve_load_family(
            &serde_json::json!({"library": "standard/doors/basic_door", "values": "keep"}),
            &roots,
        )
        .unwrap();
        assert_eq!(a["family"]["family"]["name"], "Basic Door");
        assert_eq!(a["values"], "keep");
        assert!(a.get("library").is_none());
        let p = library().join("standard/windows/basic_window.ffa");
        let b = resolve_load_family(&serde_json::json!({"path": p}), &[]).unwrap();
        assert_eq!(b["family"]["family"]["name"], "Basic Window");
        for bad in ["standard/../x", "nope/none", ""] {
            let e = resolve_load_family(&serde_json::json!({ "library": bad }), &roots);
            assert_eq!(e.unwrap_err().code, "ferro.io.file", "{bad}");
        }
        let same = serde_json::json!({"family": {"x": 1}});
        assert_eq!(resolve_load_family(&same, &roots).unwrap(), same);
    }

    #[test]
    fn newer_versions_and_bad_files_fail_with_their_codes() {
        let door =
            std::fs::read_to_string(library().join("standard/doors/basic_door.ffa")).unwrap();
        let newer = door.replacen("\"format_version\": 2", "\"format_version\": 3", 1);
        assert_eq!(read_ffa(&newer).unwrap_err().code, UNSUPPORTED_VERSION);
        assert_eq!(
            read_ffa("PK\u{3}\u{4}").unwrap_err().code,
            INVALID_DEFINITION
        );
        assert_eq!(read_ffa("{}").unwrap_err().code, INVALID_DEFINITION);
        let no_ver = door.replacen("\"format_version\": 2,", "", 1);
        assert_eq!(read_ffa(&no_ver).unwrap_err().code, INVALID_DEFINITION);
        let bad_cat = door.replacen("\"doors\"", "\"spaceships\"", 1);
        assert_eq!(read_ffa(&bad_cat).unwrap_err().code, INVALID_DEFINITION);
        let dup = door.replacen("\"name\": \"Height\"", "\"name\": \"Width\"", 1);
        assert_eq!(read_ffa(&dup).unwrap_err().code, INVALID_DEFINITION);
    }

    /// A version 1 file (every family before symbolic lines) reads as the
    /// same family and writes as version 2; nothing else changes. Fixed
    /// Window never gains lines (ADR 0013 amendment *symbolic lines* §9).
    #[test]
    fn a_version_1_file_reads_and_writes_as_version_2() {
        let window =
            std::fs::read_to_string(library().join("standard/windows/fixed_window.ffa")).unwrap();
        let v1 = window.replacen("\"format_version\": 2,", "\"format_version\": 1,", 1);
        assert_ne!(v1, window);
        let file = read_ffa(&v1).unwrap();
        assert_eq!(file.format_version, 2);
        assert!(file.family.symbolic_lines.is_empty());
        assert_eq!(write_ffa(&file).unwrap(), window);
    }

    /// A door swing (a leaf and an arc through a formula point) and a
    /// dashed closed front mark round-trip byte for byte, keys in order and
    /// defaults skipped.
    #[test]
    fn symbolic_lines_round_trip_in_an_ffa() {
        let door =
            std::fs::read_to_string(library().join("standard/doors/basic_door.ffa")).unwrap();
        let mut v: Value = serde_json::from_str(&door).unwrap();
        v["family"]["symbolic_lines"] = serde_json::json!([
            {"name": "swing_leaf", "plane": "plan", "points": [["leaf_left", 0], ["leaf_left", "Width"]]},
            {"name": "swing_arc", "plane": "plan", "points": [
                ["leaf_left", "Width"],
                {"at": ["leaf_right", 0], "through": ["-Width / 2 + Width * cos(45°)", "Width * sin(45°)"]}
            ]},
            {"name": "sash_mark", "plane": "front", "points": [["leaf_left", 0], ["leaf_right", "Height / 2"], ["leaf_left", "Height"]],
             "closed": true, "dashed": true, "detail": ["medium", "fine"]}
        ]);
        let file = read_ffa(&v.to_string()).unwrap();
        assert_eq!(file.family.symbolic_lines.len(), 3);
        let text = write_ffa(&file).unwrap();
        assert!(text.contains("\"symbolic_lines\""));
        let leaf = text.find("\"swing_leaf\"").unwrap();
        assert!(
            !text[leaf..leaf + 200].contains("\"closed\""),
            "defaults skipped"
        );
        let back = read_ffa(&text).unwrap();
        assert_eq!(back, file);
        assert_eq!(write_ffa(&back).unwrap(), text, "byte-equal");
    }

    #[test]
    fn unknown_keys_are_ignored_and_materials_and_preview_kept() {
        let door =
            std::fs::read_to_string(library().join("standard/doors/basic_door.ffa")).unwrap();
        let mut v: Value = serde_json::from_str(&door).unwrap();
        v["future_key"] = Value::from(1);
        v["family"]["future_key"] = Value::from("x");
        v["materials"] =
            serde_json::json!([{"uid": "01934d2c-0000-7000-8000-000000000123", "name": "Oak"}]);
        v["preview"] = Value::from("data:image/png;base64,iVBORw0KGgo=");
        let file = read_ffa(&v.to_string()).unwrap();
        assert_eq!(file.materials.len(), 1);
        assert!(file.preview.is_some());
        let back = read_ffa(&write_ffa(&file).unwrap()).unwrap();
        assert_eq!(back, file);
        assert!(!write_ffa(&file).unwrap().contains("future_key"));
        let mut big = v.clone();
        big["preview"] = Value::from("x".repeat(PREVIEW_LIMIT + 1));
        assert_eq!(
            read_ffa(&big.to_string()).unwrap_err().code,
            INVALID_DEFINITION
        );
    }
}
