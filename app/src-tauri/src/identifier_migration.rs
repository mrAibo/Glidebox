//! One-time move of desktop data from the legacy application identifier's
//! directories to the current identifier's. Runs first in setup, before any
//! code touches app data, config, cache or log directories.
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub const LEGACY_IDENTIFIER: &str = "com.cameronamer.telegramdrive";
pub const IDENTIFIER: &str = "com.mraibo.telegramdrive";

fn is_empty_dir(path: &Path) -> bool {
    fs::read_dir(path).is_ok_and(|mut entries| entries.next().is_none())
}

fn copy_recursive(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let (source, target) = (entry.path(), to.join(entry.file_name()));
        if entry.file_type()?.is_dir() {
            copy_recursive(&source, &target)?;
        } else {
            fs::copy(&source, &target)?;
        }
    }
    Ok(())
}

/// Migrates one directory. `Ok(true)` means data was moved or copied.
fn migrate_one(new_dir: &Path) -> Result<bool, String> {
    if new_dir.file_name().and_then(|name| name.to_str()) != Some(IDENTIFIER) {
        return Ok(false); // e.g. a packaged-smoke profile directory
    }
    let legacy = new_dir.with_file_name(LEGACY_IDENTIFIER);
    if !legacy.is_dir() || (new_dir.exists() && !is_empty_dir(new_dir)) {
        return Ok(false);
    }
    // rename onto an empty directory works on Unix but not Windows.
    if new_dir.is_dir() {
        let _ = fs::remove_dir(new_dir);
    }
    if fs::rename(&legacy, new_dir).is_ok() {
        return Ok(true);
    }
    // Cross-device or locked: copy and keep the legacy directory untouched.
    copy_recursive(&legacy, new_dir).map_err(|error| {
        // new_dir was absent or empty before, so this removes only our partial copy
        // and lets the next launch retry instead of starting with half the data.
        let _ = fs::remove_dir_all(new_dir);
        format!(
            "copy from {} to {} failed (legacy data kept): {error}",
            legacy.display(),
            new_dir.display()
        )
    })?;
    Ok(true)
}

/// Migrates each distinct directory once and logs every outcome.
pub fn migrate_directories(dirs: &[PathBuf]) {
    let mut seen = Vec::new();
    for dir in dirs {
        if seen.contains(dir) {
            continue;
        }
        seen.push(dir.clone());
        match migrate_one(dir) {
            Ok(true) => log::info!("Migrated legacy application data to {}", dir.display()),
            Ok(false) => {}
            Err(error) => log::warn!("Legacy application data migration: {error}"),
        }
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn migrate(app: &tauri::AppHandle) {
    use tauri::Manager;
    let path = app.path();
    let dirs: Vec<PathBuf> = [
        path.app_data_dir(),
        path.app_config_dir(),
        path.app_local_data_dir(),
        path.app_cache_dir(),
        path.app_log_dir(),
    ]
    .into_iter()
    .filter_map(Result::ok)
    .collect();
    migrate_directories(&dirs);
}
