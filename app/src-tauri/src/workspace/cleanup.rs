//! Recoverable cleanup uses an explicit deletion grace period. The original
//! stays in Telegram until the deadline and is never represented as a backup.
use super::{
    assets::stored_file,
    store::{file_key, Store, WorkspaceFile},
    AccountGuard,
};
use crate::commands::{
    utils::{media_size, resolve_peer},
    TelegramState,
};
use grammers_client::{
    types::{Media, Message, Peer},
    Client,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap},
    sync::OnceLock,
};
use tauri::{Emitter, Manager};
use tokio::sync::Mutex;

/// How long a deleted file can be brought back.
pub const TRASH_DAYS: u32 = 30;

static OPERATIONS: OnceLock<Mutex<()>> = OnceLock::new();

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Removal {
    pub id: String,
    pub key: String,
    pub file: WorkspaceFile,
    pub requested_at: i64,
    pub delete_after: i64,
    pub status: String,
    pub fingerprint: String,
    pub error: Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleResult {
    pub key: String,
    pub scheduled: bool,
    pub error: Option<String>,
}

fn fingerprint(message: &Message) -> Result<String, String> {
    let media = message.media().ok_or("FILE_NOT_FOUND")?;
    let identity = match &media {
        Media::Document(document) => format!("document:{}", document.id()),
        Media::Photo(photo) => format!("photo:{}", photo.id()),
        _ => return Err("UNSUPPORTED_FILE".into()),
    };
    Ok(format!(
        "{:x}",
        Sha256::digest(
            format!(
                "{identity}:{}:{}:{}",
                media_size(&media),
                message
                    .edit_date()
                    .map(|date| date.timestamp())
                    .unwrap_or(0),
                message.text()
            )
            .as_bytes()
        )
    ))
}

async fn messages(
    app: &tauri::AppHandle,
    account: &AccountGuard,
    folder: Option<i64>,
    ids: &[i32],
) -> Result<(Client, Peer, Vec<Message>), String> {
    account.validate()?;
    let state = app.state::<TelegramState>();
    let client = state
        .client
        .lock()
        .await
        .clone()
        .ok_or("NETWORK_UNAVAILABLE")?;
    let peer = resolve_peer(&client, folder, &state.peer_cache)
        .await
        .map_err(|_| "NETWORK_UNAVAILABLE")?;
    let values = client
        .get_messages_by_id(&peer, ids)
        .await
        .map_err(|_| "NETWORK_UNAVAILABLE")?
        .into_iter()
        .flatten()
        .collect();
    account.validate()?;
    Ok((client, peer, values))
}

pub fn may_restore(removal: &Removal) -> bool {
    matches!(removal.status.as_str(), "pending" | "failed")
}
pub fn is_due(removal: &Removal, now: i64) -> bool {
    matches!(removal.status.as_str(), "pending" | "deleting") && removal.delete_after <= now
}
pub fn list(store: &Store) -> Result<Vec<Removal>, String> {
    store.records("removal")
}

pub fn schedule(
    store: &Store,
    file: WorkspaceFile,
    fingerprint: String,
    days: u32,
    now: i64,
) -> Result<Removal, String> {
    if !(1..=30).contains(&days) {
        return Err("INVALID_RETENTION: Choose 1–30 days".into());
    }
    if let Some(existing) = store.record::<Removal>("removal", &file.key)? {
        if matches!(existing.status.as_str(), "pending" | "deleting") {
            return Ok(existing);
        }
    }
    let value = Removal {
        id: uuid::Uuid::new_v4().to_string(),
        key: file.key.clone(),
        file,
        requested_at: now,
        delete_after: now + days as i64 * 86_400_000,
        status: "pending".into(),
        fingerprint,
        error: None,
    };
    store.put_record("removal", &value.key, &value)?;
    Ok(value)
}

pub fn restore(store: &Store, key: &str) -> Result<Removal, String> {
    let mut value = store
        .record::<Removal>("removal", key)?
        .ok_or("REMOVAL_NOT_FOUND")?;
    if !may_restore(&value) {
        return Err("RESTORATION_UNAVAILABLE: This removal has already been processed".into());
    }
    value.status = "restored".into();
    value.error = None;
    store.put_record("removal", key, &value)?;
    Ok(value)
}

#[tauri::command]
pub async fn cmd_cleanup_list(
    app: tauri::AppHandle,
    owner_id: String,
) -> Result<Vec<Removal>, String> {
    let root = app.path().app_data_dir().map_err(|e| e.to_string())?;
    tokio::task::spawn_blocking(move || {
        let account = AccountGuard::open(&root, Some(&owner_id))?;
        let result = list(&Store::open(&root, account.owner)?)?;
        account.validate()?;
        Ok(result)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn cmd_cleanup_schedule(
    app: tauri::AppHandle,
    owner_id: String,
    keys: Vec<String>,
    retention_days: u32,
) -> Result<Vec<ScheduleResult>, String> {
    if keys.is_empty() || keys.len() > 500 {
        return Err("Select between 1 and 500 files".into());
    }
    if !(1..=30).contains(&retention_days) {
        return Err("Choose a removal grace period from 1 to 30 days".into());
    }
    let _lock = OPERATIONS.get_or_init(|| Mutex::new(())).lock().await;
    let root = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let account = AccountGuard::open(&root, Some(&owner_id))?;
    let mut outcomes = Vec::new();
    for key in keys {
        let result = async {
            let file = stored_file(&account, &key)?;
            let ids = message_ids(std::iter::once(file.file.id))?;
            let (_, _, remote) = messages(&app, &account, file.file.folder_id, &ids).await?;
            let fingerprint = fingerprint(remote.first().ok_or("FILE_NOT_FOUND")?)?;
            discard(
                &account,
                vec![(file, fingerprint)],
                retention_days,
                crate::app_time::unix_millis(),
            )
            .await
        }
        .await;
        outcomes.push(ScheduleResult {
            key,
            scheduled: result.is_ok(),
            error: result.err(),
        });
    }
    let _ = app.emit("workspace-changed", &owner_id);
    Ok(outcomes)
}

#[tauri::command]
pub async fn cmd_cleanup_restore(
    app: tauri::AppHandle,
    owner_id: String,
    key: String,
) -> Result<Removal, String> {
    // Serialize with the last-minute delete claim, so Restore never claims to
    // succeed while an irreversible Telegram operation is already in flight.
    let _lock = OPERATIONS.get_or_init(|| Mutex::new(())).lock().await;
    let root = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let account = AccountGuard::open(&root, Some(&owner_id))?;
    let restored = bring_back(&account, &key)?;
    let _ = app.emit("workspace-changed", &owner_id);
    Ok(restored)
}

/// Files of one folder whose deadline has passed. The delete callback runs only
/// after durable intent has been committed. An ambiguous RPC error stays
/// `deleting`: claiming restoration at that point could promise a file which
/// the server has already removed.
pub(crate) async fn process_batch<F, Fut>(
    root: &std::path::Path,
    owner: i64,
    due: Vec<Removal>,
    remote: &HashMap<String, String>,
    validate: impl Fn() -> Result<(), String>,
    delete: F,
) -> Result<(), String>
where
    F: FnOnce(Vec<i64>) -> Fut,
    Fut: std::future::Future<Output = Result<(), String>>,
{
    let save = |removals: &[Removal]| {
        validate()?;
        let store = Store::open(root, owner)?;
        store.transaction(|| {
            removals
                .iter()
                .try_for_each(|removal| store.put_record("removal", &removal.key, removal))
        })
    };
    let (mut gone, mut changed, mut claimed) = (Vec::new(), Vec::new(), Vec::new());
    for mut removal in due {
        removal.error = None;
        match remote.get(&removal.key) {
            // Safe to repeat after a crash: an absent message needs no RPC.
            None => gone.push(removal),
            Some(current) if *current != removal.fingerprint => {
                removal.status = "failed".into();
                removal.error = Some("FILE_CHANGED".into());
                changed.push(removal);
            }
            Some(_) => {
                removal.status = "deleting".into();
                claimed.push(removal);
            }
        }
    }
    save(&changed)?;
    if !claimed.is_empty() {
        save(&claimed)?;
        let ids = claimed.iter().map(|removal| removal.file.file.id).collect();
        if delete(ids).await.is_ok() {
            gone.append(&mut claimed);
        } else {
            for removal in &mut claimed {
                removal.error = Some("NETWORK_UNAVAILABLE".into());
            }
            save(&claimed)?;
        }
    }
    for removal in &mut gone {
        removal.status = "deleted".into();
    }
    save(&gone)?;
    let store = Store::open(root, owner)?;
    store.transaction(|| {
        gone.iter().try_for_each(|removal| {
            store.execute(
                "DELETE FROM workspace_files WHERE key=?",
                &[removal.key.clone().into()],
            )
        })
    })
}

#[tauri::command]
pub async fn cmd_cleanup_process(
    app: tauri::AppHandle,
    owner_id: String,
) -> Result<Vec<Removal>, String> {
    let _lock = OPERATIONS.get_or_init(|| Mutex::new(())).lock().await;
    let root = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let account = AccountGuard::open(&root, Some(&owner_id))?;
    let now = crate::app_time::unix_millis();
    let mut folders: BTreeMap<Option<i64>, Vec<Removal>> = BTreeMap::new();
    for removal in list(&Store::open(&root, account.owner)?)? {
        if is_due(&removal, now) {
            let folder = removal.file.file.folder_id;
            folders.entry(folder).or_default().push(removal);
        }
    }
    for (folder, due) in folders {
        for batch in due.chunks(100) {
            let ids = message_ids(batch.iter().map(|removal| removal.file.file.id))?;
            let (client, peer, messages) = match messages(&app, &account, folder, &ids).await {
                Ok(value) => value,
                Err(error) if error == "NETWORK_UNAVAILABLE" => break,
                Err(error) => return Err(error),
            };
            let remote = messages
                .iter()
                .map(|message| {
                    let key = file_key(folder, i64::from(message.id()));
                    Ok((key, fingerprint(message)?))
                })
                .collect::<Result<HashMap<_, _>, String>>()?;
            process_batch(
                &root,
                account.owner,
                batch.to_vec(),
                &remote,
                || account.validate(),
                |ids| async {
                    let ids = message_ids(ids.into_iter())?;
                    client
                        .delete_messages(&peer, &ids)
                        .await
                        .map(|_| ())
                        .map_err(|_| "NETWORK_UNAVAILABLE".into())
                },
            )
            .await?;
            // A file that changed meanwhile is no longer hidden.
            crate::file_inventory::changed(&account, folder, &ids)?;
            let _ = app.emit("workspace-changed", &owner_id);
        }
    }
    cmd_cleanup_list(app, owner_id).await
}

fn message_ids(ids: impl Iterator<Item = i64>) -> Result<Vec<i32>, String> {
    ids.map(|id| i32::try_from(id).map_err(|_| "INVALID_FILE".to_string()))
        .collect()
}

/// The outcome of moving files to the trash; files missing from `trashed`
/// stay where they were.
#[derive(Debug, Serialize)]
pub struct TrashedFiles {
    pub trashed: Vec<i32>,
    pub error: Option<String>,
}

/// Move files of one folder to the trash: they disappear from every listing
/// and are deleted from Telegram after [`TRASH_DAYS`].
#[tauri::command]
pub async fn cmd_trash_files(
    app: tauri::AppHandle,
    owner_id: String,
    message_ids: Vec<i32>,
    folder_id: Option<i64>,
) -> Result<TrashedFiles, String> {
    let _lock = OPERATIONS.get_or_init(|| Mutex::new(())).lock().await;
    let root = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let account = AccountGuard::open(&root, Some(&owner_id))?;
    let mut trashed = Vec::new();
    let mut error = None;
    for batch in message_ids.chunks(100) {
        let result = async {
            let (_, _, messages) = messages(&app, &account, folder_id, batch).await?;
            let items = messages
                .iter()
                .map(|message| {
                    Ok((
                        trash_entry(&account, folder_id, message)?,
                        fingerprint(message)?,
                    ))
                })
                .collect::<Result<Vec<_>, String>>()?;
            discard(&account, items, TRASH_DAYS, crate::app_time::unix_millis()).await?;
            Ok::<_, String>(messages.iter().map(Message::id).collect::<Vec<_>>())
        }
        .await;
        match result {
            Ok(ids) => {
                if ids.len() < batch.len() {
                    error = Some("The file was not found; refresh the folder".into());
                }
                trashed.extend(ids);
            }
            Err(failure) => {
                error = Some(failure);
                break;
            }
        }
    }
    let _ = app.emit("workspace-changed", &owner_id);
    Ok(TrashedFiles { trashed, error })
}

/// Delete trashed files now instead of at their deadline. Offline, they stay
/// due and are deleted once this account is connected again.
#[tauri::command]
pub async fn cmd_trash_purge(
    app: tauri::AppHandle,
    owner_id: String,
    keys: Vec<String>,
) -> Result<Vec<Removal>, String> {
    {
        let _lock = OPERATIONS.get_or_init(|| Mutex::new(())).lock().await;
        let root = app.path().app_data_dir().map_err(|e| e.to_string())?;
        let account = AccountGuard::open(&root, Some(&owner_id))?;
        let store = Store::open(&root, account.owner)?;
        account.validate()?;
        expire(&store, &keys, crate::app_time::unix_millis())?;
    }
    cmd_cleanup_process(app, owner_id).await
}

pub(crate) fn expire(store: &Store, keys: &[String], now: i64) -> Result<(), String> {
    store.transaction(|| {
        for key in keys {
            if let Some(mut removal) = store.record::<Removal>("removal", key)? {
                if removal.status == "pending" {
                    removal.delete_after = removal.delete_after.min(now);
                    store.put_record("removal", key, &removal)?;
                }
            }
        }
        Ok(())
    })
}

/// What the trash shows for a file; a file never listed here falls back to
/// what Telegram itself says about it.
fn trash_entry(
    account: &AccountGuard,
    folder: Option<i64>,
    message: &Message,
) -> Result<WorkspaceFile, String> {
    let id = i64::from(message.id());
    let key = file_key(folder, id);
    if let Some(file) = Store::open(&account.root, account.owner)?.file(&key)? {
        return Ok(file);
    }
    let media = message.media().ok_or("FILE_NOT_FOUND")?;
    let name = match &media {
        Media::Document(document) if !document.name().is_empty() => document.name().to_string(),
        _ => "Photo.jpg".into(),
    };
    Ok(WorkspaceFile {
        file: crate::models::FileMetadata {
            id,
            folder_id: folder,
            name,
            size: media_size(&media),
            mime_type: None,
            file_ext: None,
            created_at: message.date().to_rfc3339(),
            icon_type: "file".into(),
            encryption_state: "plain".into(),
            is_favorite: false,
            is_pinned: false,
        },
        key,
        folder_name: folder.map_or("Saved Messages".into(), |id| id.to_string()),
        tags: Vec::new(),
        collection_ids: Vec::new(),
    })
}

/// Record the removals first, then drop the files from the local library the
/// way a real deletion does.
pub(crate) async fn discard(
    account: &AccountGuard,
    items: Vec<(WorkspaceFile, String)>,
    days: u32,
    now: i64,
) -> Result<(), String> {
    use super::remote_changes::{record, Change};
    let mut changes = Vec::new();
    {
        let store = Store::open(&account.root, account.owner)?;
        account.validate()?;
        store.transaction(|| {
            for (file, fingerprint) in items {
                changes.push(Change::Delete {
                    folder: file.file.folder_id,
                    message: i32::try_from(file.file.id).map_err(|_| "INVALID_FILE")?,
                });
                schedule(&store, file, fingerprint, days, now)?;
            }
            Ok(())
        })?;
    }
    if let Err(error) = record(account, changes).await {
        log::warn!("Files are in the trash but the local library is not updated yet: {error}");
    }
    Ok(())
}

/// Take a file out of the trash and show it in its folder again.
pub(crate) fn bring_back(account: &AccountGuard, key: &str) -> Result<Removal, String> {
    let store = Store::open(&account.root, account.owner)?;
    account.validate()?;
    let restored = restore(&store, key)?;
    store.remember_local_file(&restored.file.file)?;
    let id = message_ids(std::iter::once(restored.file.file.id))?;
    crate::file_inventory::changed(account, restored.file.file.folder_id, &id)?;
    Ok(restored)
}

/// A deleted folder takes its trashed files with it.
pub(crate) fn forget_folder(account: &AccountGuard, folder: i64) -> Result<(), String> {
    Store::open(&account.root, account.owner)?.execute(
        "DELETE FROM workspace_records WHERE kind='removal' AND id>=? AND id<?",
        &[format!("{folder}:").into(), format!("{folder};").into()],
    )
}
