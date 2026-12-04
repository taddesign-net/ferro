use crate::files::{create_exclusive, temp_path};
use crate::{failure, UNSUPPORTED_SHARE};
use ferro_core::ops::Failure;
use std::fs;
use std::path::Path;

/// Folder names that mark a cloud-synced drive (Dropbox, OneDrive, Google Drive, iCloud, Box).
const CLOUD_FOLDERS: &[&str] = &[
    "dropbox",
    "onedrive",
    "google drive",
    "googledrive",
    "my drive",
    "icloud drive",
    "mobile documents",
    "cloudstorage",
    "box sync",
];

/// Entries a sync client keeps at the root of the folder it syncs (`~/.dropbox`, a folder, is not one).
const CLOUD_MARKERS: &[(&str, bool)] = &[
    (".dropbox", false),
    (".dropbox.cache", true),
    (".tmp.drivedownload", true),
];

/// The cloud drive a path lies in, if a folder name or marker file shows one.
pub fn cloud_drive_marker(path: &Path) -> Option<String> {
    // Split on both separators: a Windows path read on another OS is one component.
    let text = path.to_string_lossy();
    for name in text.split(['/', '\\']) {
        let lower = name.to_lowercase();
        let hit = CLOUD_FOLDERS.iter().find(|f| {
            lower == **f
                || lower.starts_with(&format!("{f} "))
                || lower.starts_with(&format!("{f}-"))
        });
        if let Some(hit) = hit {
            return Some(format!("folder {name:?} ({hit})"));
        }
    }
    for dir in path.ancestors() {
        for (name, is_dir) in CLOUD_MARKERS {
            let p = dir.join(name);
            let found = if *is_dir { p.is_dir() } else { p.is_file() };
            if found {
                return Some(p.display().to_string());
            }
        }
    }
    None
}

/// Refuse a folder that cannot hold a central: a cloud drive, or no exclusive create.
pub fn check_share(dir: &Path) -> Result<(), Failure> {
    if let Some(marker) = cloud_drive_marker(dir) {
        return Err(failure(
            UNSUPPORTED_SHARE,
            format!(
                "{} is in a cloud-synced folder ({marker}), which cannot give exclusive \
                 create across machines; use an SMB or NFS share or a Ferro sync server",
                dir.display()
            ),
        ));
    }
    let probe = temp_path(dir, "probe");
    let first = create_exclusive(&probe, b"probe")?;
    let second = create_exclusive(&probe, b"probe");
    let _ = fs::remove_file(&probe);
    match (first, second?) {
        (true, false) => Ok(()),
        _ => Err(failure(
            UNSUPPORTED_SHARE,
            format!(
                "{} does not refuse a second exclusive create",
                dir.display()
            ),
        )),
    }
}
