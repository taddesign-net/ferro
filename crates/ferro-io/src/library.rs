//! The family library (ADR 0013 §12): the bundled packs (compiled-in
//! families and the app resources) and the user library
//! `~/.ferro/families/`, scanned into one index with user-over-bundled
//! precedence by family `uid`, and listed against a project for
//! `list_library_families`.
//!
//! Listing never loads or reloads anything: a library family with a higher
//! `version` than the project's only reports `update_available`.

use crate::ffa::read_ffa;
use crate::IoError;
use ferro_core::model::family::{self as fam, FamilyHost, FamilyPackage};
use ferro_core::model::{Category, Document, Uid};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// File name of the user library's index cache.
pub const LIBRARY_CACHE: &str = ".index.json";

/// Version of the [`LIBRARY_CACHE`] layout; another version is rebuilt.
const CACHE_VERSION: u32 = 1;

/// Deepest folder level scanned below a library root.
const MAX_DEPTH: usize = 6;

/// Where a library family comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LibrarySource {
    /// Shipped with Ferro: compiled-in or in the app resources (read-only).
    Bundled,
    /// The user library `~/.ferro/families/`.
    User,
}

/// A library folder and the source of its families.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoot {
    pub path: PathBuf,
    pub source: LibrarySource,
}

/// A type of a library family with its key sizes in mm.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LibraryType {
    pub name: String,
    /// `ferro.family.width` in mm, if the family has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    /// `ferro.family.height` in mm, if the family has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
}

/// One family of the library index.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LibraryFamily {
    /// The `library` id `load_family` takes (`standard/doors/basic_door`).
    pub id: String,
    pub uid: Uid,
    pub name: String,
    pub category: Category,
    pub host: FamilyHost,
    /// The definition `version` in the library.
    pub version: u32,
    pub source: LibrarySource,
    /// The pack: the first folder of `id`, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack: Option<String>,
    #[serde(default)]
    pub types: Vec<LibraryType>,
    /// A PNG data URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
    /// The `version` of the family with this `uid` in the project, if loaded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_version: Option<u32>,
    /// The library `version` is higher than the project's (*Update available*).
    #[serde(default)]
    pub update_available: bool,
}

/// A library file that could not be read; it is skipped, never fatal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryFailure {
    pub path: String,
    pub code: String,
    pub message: String,
}

/// The merged library: one entry per family `uid`, and the skipped files.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LibraryIndex {
    pub families: Vec<LibraryFamily>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failures: Vec<LibraryFailure>,
}

/// Filters of `list_library_families`; empty fields match everything.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LibraryQuery {
    /// Words that must all appear in the name, id or category (any case).
    pub query: Option<String>,
    pub category: Option<Category>,
    pub host: Option<FamilyHost>,
}

/// The user library folder: `$FERRO_HOME/families`, else `~/.ferro/families`.
pub fn user_library_dir() -> Option<PathBuf> {
    if let Some(h) = std::env::var_os("FERRO_HOME") {
        return Some(PathBuf::from(h).join("families"));
    }
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(|h| PathBuf::from(h).join(".ferro/families"))
}

/// The library folders: `$FERRO_LIBRARY` and the app resources (`library`
/// next to the executable, or `../Resources/library` in a macOS bundle) as
/// bundled, then the user library.
pub fn library_sources() -> Vec<LibraryRoot> {
    let mut out = Vec::new();
    let bundled = |p: PathBuf| LibraryRoot {
        path: p,
        source: LibrarySource::Bundled,
    };
    if let Some(p) = std::env::var_os("FERRO_LIBRARY") {
        out.push(bundled(PathBuf::from(p)));
    }
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(PathBuf::from))
    {
        out.push(bundled(dir.join("resources/library")));
        out.push(bundled(dir.join("../Resources/library")));
    }
    if let Some(user) = user_library_dir() {
        out.push(LibraryRoot {
            path: user,
            source: LibrarySource::User,
        });
    }
    out
}

/// The families compiled into `ferro-core` (doors and windows, furniture,
/// casework, decor, the MEP fittings, accessories, terminals, fixtures and equipment) with their `library` ids under `standard/` and previews.
fn compiled_in() -> Vec<(String, FamilyPackage, Option<String>)> {
    use ferro_core::model::mep::fitting::BUILTIN_FITTINGS;
    let mut out: Vec<(String, &str)> = fam::BUILTIN_DOORS_WINDOWS
        .iter()
        .map(|(d, n, t)| (format!("standard/{d}/{n}"), *t))
        .collect();
    out.extend(
        fam::BUILTIN_FURNITURE
            .iter()
            .map(|(n, t)| (format!("standard/furniture/{n}"), *t)),
    );
    out.extend(
        fam::BUILTIN_CASEWORK
            .iter()
            .map(|(n, t)| (format!("standard/casework/{n}"), *t)),
    );
    out.extend(
        fam::BUILTIN_DECOR
            .iter()
            .map(|(n, t)| (format!("standard/decor/{n}"), *t)),
    );
    out.extend(
        BUILTIN_FITTINGS
            .iter()
            .map(|(d, p, t)| (format!("standard/mep/{d}/{p}"), *t)),
    );
    out.extend(
        fam::BUILTIN_ACCESSORIES
            .iter()
            .map(|(d, n, t)| (format!("standard/mep/{d}/{n}"), *t)),
    );
    out.extend(
        fam::BUILTIN_MEP_TERMINALS
            .iter()
            .chain(&fam::BUILTIN_MEP_EQUIPMENT)
            .map(|(d, n, t)| (format!("standard/{d}/{n}"), *t)),
    );
    out.extend(
        fam::BUILTIN_VN_PACK
            .iter()
            .map(|(d, n, t)| (format!("vn/{d}/{n}"), *t)),
    );
    out.into_iter()
        .filter_map(|(id, t)| {
            let preview = crate::ffa::read_ffa(t).ok().and_then(|f| f.preview);
            fam::builtin(t).map(|p| (id, p, preview))
        })
        .collect()
}

/// The compiled-in family with this `library` id.
pub(crate) fn compiled_in_family(id: &str) -> Option<FamilyPackage> {
    compiled_in()
        .into_iter()
        .find(|(i, _, _)| i == id)
        .map(|(_, p, _)| p)
}

/// A length parameter value of a catalog type (or the parameter default) in mm.
fn key_size(
    pkg: &FamilyPackage,
    values: &BTreeMap<String, fam::FamilyValue>,
    key: &str,
) -> Option<f64> {
    let p = pkg.family.parameter_by_key(key)?;
    let v = values.get(&p.name).or(p.default.as_ref())?;
    fam::value_of(p, v).ok()?.mm()
}

/// The index entry of a family read from `id`.
fn entry(
    id: &str,
    pkg: &FamilyPackage,
    preview: Option<String>,
    source: LibrarySource,
) -> LibraryFamily {
    let types = pkg
        .types
        .iter()
        .map(|t| LibraryType {
            name: t.name.clone(),
            width: key_size(pkg, &t.values, "ferro.family.width"),
            height: key_size(pkg, &t.values, "ferro.family.height"),
        })
        .collect();
    LibraryFamily {
        id: id.into(),
        uid: pkg.family.uid,
        name: pkg.family.name.clone(),
        category: pkg.family.category,
        host: pkg.family.host,
        version: pkg.family.version,
        source,
        pack: id.split_once('/').map(|(p, _)| p.to_string()),
        types,
        preview,
        project_version: None,
        update_available: false,
    }
}

/// `.ffa` files below `dir`, sorted, skipping hidden entries.
fn ffa_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            !p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with('.'))
        })
        .collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            if depth > 0 {
                ffa_files(&p, depth - 1, out);
            }
        } else if p.extension().is_some_and(|x| x == "ffa") {
            out.push(p);
        }
    }
}

/// The library id of `file` under `root`: its relative path, `/`-separated,
/// without `.ffa`.
fn library_id(root: &Path, file: &Path) -> Option<String> {
    let rel = file.strip_prefix(root).ok()?.with_extension("");
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// The modification stamp of a file (ns since the epoch) and its length.
fn stamp(path: &Path) -> Option<(u128, u64)> {
    let m = std::fs::metadata(path).ok()?;
    let t = m
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_nanos();
    Some((t, m.len()))
}

/// One file of the user index cache.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedFile {
    id: String,
    modified: u128,
    len: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    family: Option<LibraryFamily>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    failure: Option<LibraryFailure>,
}

/// The user index cache file.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Cache {
    version: u32,
    files: Vec<CachedFile>,
}

fn read_cache(root: &Path) -> BTreeMap<String, CachedFile> {
    std::fs::read_to_string(root.join(LIBRARY_CACHE))
        .ok()
        .and_then(|t| serde_json::from_str::<Cache>(&t).ok())
        .filter(|c| c.version == CACHE_VERSION)
        .map(|c| c.files.into_iter().map(|f| (f.id.clone(), f)).collect())
        .unwrap_or_default()
}

/// Scan one root into cached file records, reusing `cache` for files whose
/// stamp did not change.
fn scan_root(root: &LibraryRoot, cache: &BTreeMap<String, CachedFile>) -> Vec<CachedFile> {
    let mut files = Vec::new();
    ffa_files(&root.path, MAX_DEPTH, &mut files);
    let mut out = Vec::new();
    for f in files {
        let (Some(id), Some((modified, len))) = (library_id(&root.path, &f), stamp(&f)) else {
            continue;
        };
        if let Some(c) = cache.get(&id) {
            if c.modified == modified && c.len == len {
                out.push(c.clone());
                continue;
            }
        }
        let read = std::fs::read_to_string(&f)
            .map_err(IoError::from)
            .and_then(|t| read_ffa(&t));
        let (family, failure) = match read {
            Ok(file) => (
                Some(entry(
                    &id,
                    &file.package(),
                    file.preview.clone(),
                    root.source,
                )),
                None,
            ),
            Err(e) => (
                None,
                Some(LibraryFailure {
                    path: f.display().to_string(),
                    code: e.code.into(),
                    message: e.message,
                }),
            ),
        };
        out.push(CachedFile {
            id,
            modified,
            len,
            family,
            failure,
        });
    }
    out
}

/// Scan the library: the compiled-in families, then each root in order.
/// For one `uid`, a user family overrides a bundled one; otherwise the
/// first found wins. The user roots' index is cached in [`LIBRARY_CACHE`]
/// and rebuilt for files that changed; a cache that cannot be written is
/// ignored. Broken files are reported in `failures`, never fatal.
pub fn scan_library(roots: &[LibraryRoot]) -> LibraryIndex {
    let mut index = LibraryIndex::default();
    let add = |e: LibraryFamily, index: &mut LibraryIndex| match index
        .families
        .iter_mut()
        .find(|f| f.uid == e.uid)
    {
        Some(f) if f.source == LibrarySource::Bundled && e.source == LibrarySource::User => *f = e,
        Some(_) => {}
        None => index.families.push(e),
    };
    for (id, pkg, preview) in compiled_in() {
        add(
            entry(&id, &pkg, preview, LibrarySource::Bundled),
            &mut index,
        );
    }
    for root in roots {
        let user = root.source == LibrarySource::User;
        let cache = if user {
            read_cache(&root.path)
        } else {
            BTreeMap::new()
        };
        let files = scan_root(root, &cache);
        if user && root.path.is_dir() {
            let c = Cache {
                version: CACHE_VERSION,
                files: files.clone(),
            };
            if let Ok(text) = serde_json::to_string(&c) {
                let _ = std::fs::write(root.path.join(LIBRARY_CACHE), text);
            }
        }
        for f in files {
            if let Some(e) = f.family {
                add(e, &mut index);
            }
            if let Some(x) = f.failure {
                index.failures.push(x);
            }
        }
    }
    index
}

/// Whether `f` passes the filters of `q`.
fn matches(f: &LibraryFamily, q: &LibraryQuery) -> bool {
    if q.category.is_some_and(|c| c != f.category) || q.host.is_some_and(|h| h != f.host) {
        return false;
    }
    let Some(text) = q.query.as_deref() else {
        return true;
    };
    let cat = serde_json::to_value(f.category)
        .ok()
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_default();
    let hay = format!("{} {} {}", f.name, f.id, cat).to_lowercase();
    text.split_whitespace()
        .all(|w| hay.contains(&w.to_lowercase()))
}

/// The `list_library_families` result: the index entries passing `q`,
/// sorted by category then name, each marked with the project's `version`
/// of the same `uid` and *Update available* when the library's is higher.
/// Read-only: nothing is loaded or reloaded.
pub fn list_library_families(
    index: &LibraryIndex,
    doc: &Document,
    q: &LibraryQuery,
) -> Vec<LibraryFamily> {
    let loaded: BTreeMap<Uid, u32> = doc
        .elements()
        .filter_map(|e| e.as_family())
        .map(|f| (f.family.uid, f.family.version))
        .collect();
    let mut out: Vec<LibraryFamily> = index
        .families
        .iter()
        .filter(|f| matches(f, q))
        .map(|f| {
            let mut f = f.clone();
            f.project_version = loaded.get(&f.uid).copied();
            f.update_available = f.project_version.is_some_and(|v| f.version > v);
            f
        })
        .collect();
    out.sort_by(|a, b| {
        format!("{:?}", a.category)
            .cmp(&format!("{:?}", b.category))
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.id.cmp(&b.id))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds};
    use ferro_core::Session;
    use serde_json::{json, Value};

    const DOOR_UID: &str = "f5c239c6-02ae-861f-ba90-564075bb4bd4";

    fn repo_library() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../library")
    }

    fn door_text() -> String {
        fam::BASIC_DOOR_FFA.to_string()
    }

    /// The Basic Door file with another `version` and name.
    fn door_variant(version: u32, name: &str) -> String {
        let mut v: Value = serde_json::from_str(&door_text()).unwrap();
        v["family"]["version"] = json!(version);
        v["family"]["name"] = json!(name);
        serde_json::to_string_pretty(&v).unwrap()
    }

    fn put(root: &Path, rel: &str, text: &str) {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    fn roots(bundled: &Path, user: &Path) -> Vec<LibraryRoot> {
        vec![
            LibraryRoot {
                path: bundled.into(),
                source: LibrarySource::Bundled,
            },
            LibraryRoot {
                path: user.into(),
                source: LibrarySource::User,
            },
        ]
    }

    fn door(list: &[LibraryFamily]) -> &LibraryFamily {
        list.iter()
            .find(|f| f.uid.to_string() == DOOR_UID)
            .expect("the Basic Door is listed")
    }

    /// A project with the Basic Door loaded at `version`.
    fn project_with_door(version: u32) -> Session {
        let mut s = Session::new(Document::new("P"), Box::new(SequentialIds::new(1)));
        let file = read_ffa(&door_variant(version, "Basic Door")).unwrap();
        let args = json!({ "family": serde_json::to_value(file.package()).unwrap() });
        let cmd = AnyCommand::from_tool("load_family", &args).unwrap();
        s.execute(cmd, &ExecContext::user()).unwrap();
        s
    }

    #[test]
    fn library_user_family_with_the_same_uid_overrides_the_bundled_one() {
        let bundled = tempfile::tempdir().unwrap();
        let user = tempfile::tempdir().unwrap();
        put(
            bundled.path(),
            "standard/doors/basic_door.ffa",
            &door_text(),
        );
        put(user.path(), "my_door.ffa", &door_variant(1, "My Door"));
        let index = scan_library(&roots(bundled.path(), user.path()));
        let doors: Vec<_> = index
            .families
            .iter()
            .filter(|f| f.uid.to_string() == DOOR_UID)
            .collect();
        assert_eq!(doors.len(), 1, "one entry per uid");
        let list = list_library_families(&index, &Document::new("P"), &LibraryQuery::default());
        let d = door(&list);
        assert_eq!(d.name, "My Door");
        assert_eq!(d.source, LibrarySource::User);
        assert_eq!(d.id, "my_door");
        assert_eq!(d.pack, None);
        // Root order does not matter: user still wins.
        let mut rev = roots(bundled.path(), user.path());
        rev.reverse();
        let list = list_library_families(
            &scan_library(&rev),
            &Document::new("P"),
            &LibraryQuery::default(),
        );
        assert_eq!(door(&list).source, LibrarySource::User);
    }

    #[test]
    fn library_higher_version_reports_update_available_and_never_reloads() {
        let bundled = tempfile::tempdir().unwrap();
        let user = tempfile::tempdir().unwrap();
        put(
            user.path(),
            "doors/door.ffa",
            &door_variant(3, "Basic Door"),
        );
        let index = scan_library(&roots(bundled.path(), user.path()));
        let s = project_with_door(1);
        let before = document_json(s.doc());
        let undo_before = s.can_undo();
        let d = door(&list_library_families(
            &index,
            s.doc(),
            &LibraryQuery::default(),
        ))
        .clone();
        assert_eq!(
            (d.version, d.project_version, d.update_available),
            (3, Some(1), true)
        );
        assert_eq!(document_json(s.doc()), before, "listing changes nothing");
        assert_eq!(s.can_undo(), undo_before);
        let fam_version = s
            .doc()
            .elements()
            .find_map(|e| e.as_family())
            .map(|f| f.family.version);
        assert_eq!(fam_version, Some(1), "the project keeps its version");
    }

    #[test]
    fn library_equal_or_lower_versions_and_unloaded_families_report_no_update() {
        let empty = tempfile::tempdir().unwrap();
        let index = scan_library(&roots(empty.path(), empty.path()));
        let bundled = fam::basic_door().expect("door").family.version;
        for (project, update) in [(bundled, false), (bundled + 1, false)] {
            let s = project_with_door(project);
            let d = door(&list_library_families(
                &index,
                s.doc(),
                &LibraryQuery::default(),
            ))
            .clone();
            assert_eq!(d.version, bundled);
            assert_eq!(d.project_version, Some(project));
            assert_eq!(d.update_available, update, "project version {project}");
        }
        let d = door(&list_library_families(
            &index,
            &Document::new("P"),
            &LibraryQuery::default(),
        ))
        .clone();
        assert_eq!((d.project_version, d.update_available), (None, false));
    }

    #[test]
    fn library_missing_or_empty_folders_still_list_the_compiled_in_families() {
        let empty = tempfile::tempdir().unwrap();
        let missing = empty.path().join("no/such/folder");
        let index = scan_library(&roots(&missing, &missing));
        assert!(index.failures.is_empty());
        assert!(!missing.exists(), "a missing user folder is not created");
        let list = list_library_families(&index, &Document::new("P"), &LibraryQuery::default());
        assert_eq!(door(&list).source, LibrarySource::Bundled);
        assert_eq!(door(&list).id, "standard/doors/basic_door");
        assert_eq!(door(&list).pack.as_deref(), Some("standard"));
        assert!(list.iter().any(|f| f.name == "Basic Window"));
        assert_eq!(
            scan_library(&roots(empty.path(), empty.path())).families,
            index.families
        );
    }

    #[test]
    fn library_broken_files_are_failures_not_panics() {
        let bundled = tempfile::tempdir().unwrap();
        let user = tempfile::tempdir().unwrap();
        put(user.path(), "a_broken.ffa", "{ not json");
        put(user.path(), "b_binary.ffa", "PK\u{3}\u{4}");
        put(
            user.path(),
            "c_newer.ffa",
            &door_text().replacen(
                &format!("\"format_version\": {}", crate::FFA_FORMAT_VERSION),
                "\"format_version\": 99",
                1,
            ),
        );
        put(user.path(), "d_ok.ffa", &door_variant(1, "Fine Door"));
        put(user.path(), "notes.txt", "ignored");
        let index = scan_library(&roots(bundled.path(), user.path()));
        let codes: Vec<&str> = index.failures.iter().map(|f| f.code.as_str()).collect();
        assert_eq!(
            codes,
            [
                "ferro.family.invalid_definition",
                "ferro.family.invalid_definition",
                "ferro.family.unsupported_version"
            ]
        );
        let list = list_library_families(&index, &Document::new("P"), &LibraryQuery::default());
        assert_eq!(door(&list).name, "Fine Door");
    }

    #[test]
    fn library_user_index_is_cached_and_rebuilt_when_files_change() {
        let bundled = tempfile::tempdir().unwrap();
        let user = tempfile::tempdir().unwrap();
        put(user.path(), "door.ffa", &door_variant(2, "Cached Door"));
        let r = roots(bundled.path(), user.path());
        let first = scan_library(&r);
        let cache = user.path().join(LIBRARY_CACHE);
        assert!(cache.is_file());
        assert!(
            !bundled.path().join(LIBRARY_CACHE).exists(),
            "bundled is read-only"
        );
        assert_eq!(scan_library(&r), first);
        // A changed file (other length) is read again.
        put(
            user.path(),
            "door.ffa",
            &door_variant(12, "Cached Door, edited"),
        );
        let list = list_library_families(
            &scan_library(&r),
            &Document::new("P"),
            &LibraryQuery::default(),
        );
        assert_eq!(
            (door(&list).version, door(&list).name.as_str()),
            (12, "Cached Door, edited")
        );
        // A removed file leaves the index; a broken cache is rebuilt.
        std::fs::remove_file(user.path().join("door.ffa")).unwrap();
        std::fs::write(&cache, "garbage").unwrap();
        let list = list_library_families(
            &scan_library(&r),
            &Document::new("P"),
            &LibraryQuery::default(),
        );
        assert_eq!(door(&list).source, LibrarySource::Bundled);
    }

    #[test]
    fn library_query_filters_by_words_category_and_host() {
        let index = scan_library(&[]);
        let doc = Document::new("P");
        let q = |query: Option<&str>, category, host| LibraryQuery {
            query: query.map(String::from),
            category,
            host,
        };
        let names = |q: LibraryQuery| -> Vec<String> {
            list_library_families(&index, &doc, &q)
                .into_iter()
                .map(|f| f.name)
                .collect()
        };
        assert_eq!(names(q(Some("BASIC door"), None, None)), ["Basic Door"]);
        let mut windows: Vec<String> = fam::BUILTIN_DOORS_WINDOWS
            .iter()
            .chain(&fam::BUILTIN_VN_PACK)
            .filter(|(folder, _, _)| *folder == "windows")
            .filter_map(|(_, _, t)| fam::builtin(t).map(|p| p.family.name))
            .collect();
        windows.sort();
        assert_eq!(names(q(None, Some(Category::Windows), None)), windows);
        assert!(names(q(None, None, Some(FamilyHost::Wall))).len() >= 2);
        assert!(names(q(Some("zzz"), None, None)).is_empty());
        assert_eq!(
            names(q(Some("windows"), None, Some(FamilyHost::Wall))),
            windows
        );
        let all = list_library_families(&index, &doc, &LibraryQuery::default());
        assert!(all.len() > 2, "door, window and the MEP fittings");
    }

    #[test]
    fn library_bundled_families_carry_their_png_preview() {
        let b64 = |c: u8| {
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
                .iter()
                .position(|&x| x == c)
                .expect("base64") as u32
        };
        let index = scan_library(&[]);
        let compiled = fam::BUILTIN_DOORS_WINDOWS.len()
            + fam::BUILTIN_FURNITURE.len()
            + fam::BUILTIN_CASEWORK.len()
            + fam::BUILTIN_DECOR.len()
            + ferro_core::model::mep::fitting::BUILTIN_FITTINGS.len()
            + fam::BUILTIN_ACCESSORIES.len()
            + fam::BUILTIN_MEP_TERMINALS.len()
            + fam::BUILTIN_MEP_EQUIPMENT.len()
            + fam::BUILTIN_VN_PACK.len();
        assert_eq!(index.families.len(), compiled);
        for f in &index.families {
            let url = f
                .preview
                .as_deref()
                .unwrap_or_else(|| panic!("{} has no preview", f.id));
            let data = url
                .strip_prefix("data:image/png;base64,")
                .expect("PNG data URL");
            assert!(url.len() <= 64 * 1024, "{}", f.id);
            let head: Vec<u8> = data.as_bytes()[..44]
                .chunks(4)
                .flat_map(|q| {
                    let n = q.iter().fold(0, |n, &c| n << 6 | b64(c));
                    [(n >> 16) as u8, (n >> 8) as u8, n as u8]
                })
                .collect();
            assert_eq!(&head[..8], b"\x89PNG\r\n\x1a\n", "{}", f.id);
            let w = u32::from_be_bytes([head[16], head[17], head[18], head[19]]);
            let h = u32::from_be_bytes([head[20], head[21], head[22], head[23]]);
            assert!(
                (1..=256).contains(&w) && (1..=256).contains(&h),
                "{}: {w} x {h}",
                f.id
            );
        }
    }

    #[test]
    fn library_entries_carry_types_key_sizes_and_the_repo_library_matches_compiled_in() {
        let repo = vec![LibraryRoot {
            path: repo_library(),
            source: LibrarySource::Bundled,
        }];
        let index = scan_library(&repo);
        assert!(index.failures.is_empty(), "{:?}", index.failures);
        assert_eq!(
            index.families,
            scan_library(&[]).families,
            "same ids and uids"
        );
        let list = list_library_families(&index, &Document::new("P"), &LibraryQuery::default());
        let d = door(&list);
        assert!(!d.types.is_empty());
        assert!(d.types.iter().all(|t| t.width.is_some_and(|w| w > 0.0)));
        let v = serde_json::to_value(d).unwrap();
        for key in [
            "id",
            "uid",
            "name",
            "category",
            "host",
            "version",
            "source",
            "types",
            "update_available",
        ] {
            assert!(v.get(key).is_some(), "result key {key}");
        }
        assert_eq!(v["source"], "bundled");
        assert_eq!(v["category"], "doors");
    }

    #[test]
    fn library_ids_resolve_user_first_then_compiled_in() {
        let user = tempfile::tempdir().unwrap();
        put(
            user.path(),
            "standard/doors/basic_door.ffa",
            &door_variant(5, "Override"),
        );
        let roots = vec![user.path().to_path_buf(), repo_library()];
        let a =
            crate::resolve_load_family(&json!({"library": "standard/doors/basic_door"}), &roots)
                .unwrap();
        assert_eq!(a["family"]["family"]["name"], "Override");
        let b =
            crate::resolve_load_family(&json!({"library": "standard/windows/basic_window"}), &[])
                .unwrap();
        assert_eq!(b["family"]["family"]["name"], "Basic Window");
        let e = crate::resolve_load_family(&json!({"library": "standard/none"}), &[]);
        assert_eq!(e.unwrap_err().code, "ferro.io.file");
    }

    #[test]
    fn library_version_1_fittings_report_an_update_and_keep_their_place_until_and_after_it() {
        use ferro_core::model::mep::fitting::BUILTIN_FITTINGS;
        let run = |s: &mut Session, tool: &str, args: Value| {
            let cmd = AnyCommand::from_tool(tool, &args).unwrap();
            s.execute(cmd, &ExecContext::user()).unwrap().output
        };
        let (_, _, text) = BUILTIN_FITTINGS
            .iter()
            .find(|(d, p, _)| *d == "pipe" && *p == "elbow")
            .unwrap();
        let mut old: Value = serde_json::from_str(text).unwrap();
        old["family"]["version"] = json!(1);
        old["family"]["host"] = json!("face");
        let mut s = Session::new(Document::new("P"), Box::new(SequentialIds::new(1)));
        run(&mut s, "load_family", json!({ "family": old }));
        let o = run(
            &mut s,
            "create_pipe",
            json!({"points": [[0, 0, 500], [2000, 0, 500], [2000, 0, 3000]], "size": {"diameter": 50}}),
        );
        let elbow: ferro_core::ElementId =
            serde_json::from_value(o["fittings"][0].clone()).unwrap();
        let placed = |s: &Session| {
            let e = s.doc().get(elbow).unwrap();
            let fi = e.as_family_instance().unwrap();
            (fi.point, fi.up, e.geometry().cloned())
        };
        let at_first = placed(&s);
        assert!(at_first.1.is_some(), "a riser elbow has an explicit up");
        let index = scan_library(&[]);
        let before = document_json(s.doc());
        let e = list_library_families(&index, s.doc(), &LibraryQuery::default())
            .into_iter()
            .find(|f| f.id == "standard/mep/pipe/elbow")
            .unwrap();
        assert_eq!(
            (e.version, e.project_version, e.update_available),
            (2, Some(1), true)
        );
        assert_eq!(document_json(s.doc()), before, "listing changes nothing");
        assert!(ferro_core::model::generate::regenerate(s.doc())
            .updates
            .is_empty());
        let args = crate::resolve_load_family(
            &json!({"library": "standard/mep/pipe/elbow"}),
            &crate::library_roots(),
        )
        .unwrap();
        run(&mut s, "load_family", args);
        let fam = s.doc().elements().find_map(|e| e.as_family()).unwrap();
        assert_eq!(
            (fam.family.version, fam.family.host),
            (2, FamilyHost::WorkPlane)
        );
        assert_eq!(placed(&s), at_first, "the update keeps point, up and body");
        assert!(ferro_core::model::generate::regenerate(s.doc())
            .updates
            .is_empty());
    }

    fn document_json(doc: &Document) -> String {
        crate::document_to_json(doc).unwrap()
    }
}
