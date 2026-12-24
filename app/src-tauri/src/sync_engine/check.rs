//! Read-only comparison of a mapped folder with its Telegram copy.
//!
//! Every local file is read again. A file counts as matching when its content
//! is what the last verified transfer recorded and its Telegram message has
//! not changed since. Files are not downloaded for this.
use super::{config, planner, LocalScanMode, RemoteScan, SyncEngine};
use crate::{db::DbConnection, workspace::AccountGuard};
use serde::Serialize;
use tauri::Manager;

/// Paths sent to the interface per list; `count` is always the full number.
const LISTED_PATHS: usize = 100;

#[derive(Debug, Default, Serialize)]
pub struct PathList {
    pub count: usize,
    pub paths: Vec<String>,
}

impl PathList {
    fn add(&mut self, path: &str) {
        self.count += 1;
        if self.paths.len() < LISTED_PATHS {
            self.paths.push(path.to_string());
        }
    }
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairCheck {
    pub matching: usize,
    /// On this computer, but not in Telegram.
    pub only_local: PathList,
    /// In Telegram, but not on this computer.
    pub only_remote: PathList,
    /// In both places, but not confirmed to be the same file.
    pub different: PathList,
    /// Protected files that could not be identified with the vault locked.
    pub locked: usize,
}

pub async fn check_pair(
    app: &tauri::AppHandle,
    db: &DbConnection,
    pair_id: i64,
    account: &AccountGuard,
) -> Result<PairCheck, String> {
    let engine = app.state::<SyncEngine>();
    let _operation = engine.operation_lock.lock().await;
    let pair = config::load_pairs(db.clone(), false)
        .await?
        .into_iter()
        .find(|pair| {
            pair.id == pair_id
                && pair.account_owner.as_deref() == Some(account.owner.to_string().as_str())
        })
        .ok_or("Sync mapping was not found")?;
    let mut local = super::scan_local(
        &pair.local_path,
        &pair.preferences,
        LocalScanMode::HashEveryFile,
        None,
    )
    .await?
    .tree;
    let mut synced = super::load_synced_tree(db, pair.id).await?;
    // Independent of automatic sync, like a preview.
    let (_check_shutdown, shutdown) = tokio::sync::watch::channel(false);
    let RemoteScan {
        tree: mut remote,
        locked,
    } = super::scan_remote(app, &pair, &synced, shutdown, account).await?;
    account.validate()?;
    super::retain_tree_paths(&mut local, &mut remote, &mut synced, &pair.preferences);
    planner::resume_interrupted_uploads(&local, &remote, &mut synced);

    let mut result = PairCheck {
        locked,
        ..PairCheck::default()
    };
    for (path, file) in &local {
        let Some(copy) = remote.get(path) else {
            result.only_local.add(path);
            continue;
        };
        let confirmed = synced.get(path).is_some_and(|entry| {
            entry.local_hash.as_deref() == Some(file.hash.as_str())
                && entry.remote_hash.as_deref() == Some(copy.hash.as_str())
        });
        if confirmed {
            result.matching += 1;
        } else {
            result.different.add(path);
        }
    }
    for path in remote.keys().filter(|path| !local.contains_key(*path)) {
        result.only_remote.add(path);
    }
    Ok(result)
}
