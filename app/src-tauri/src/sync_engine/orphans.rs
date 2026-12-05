//! Uploads that were rolled back but whose Telegram message could not be
//! deleted. The message id is kept in `sync_orphans` and the deletion is
//! retried at the start of the mapping's next pass; until it succeeds the
//! message is left out of the remote tree, so it cannot collide with the
//! re-upload of the same path.
use super::{
    config::{log_sync, SyncPair},
    executor, SyncEngine,
};
use crate::db::DbConnection;
use sqlite::State;
use std::collections::HashSet;
use tauri::Manager;

/// Telegram no longer has the message: the production delete answers "not
/// found", the API `MESSAGE_ID_INVALID`.
fn message_is_gone(error: &str) -> bool {
    error.contains("The file was not found") || error.contains("MESSAGE_ID_INVALID")
}

struct Orphan {
    message_id: i32,
    relative_path: String,
}

async fn load(db: &DbConnection, pair_id: i64) -> Result<Vec<Orphan>, String> {
    crate::db::with_connection(db.clone(), move |connection| {
        let mut statement = connection
            .prepare(
                "SELECT message_id, relative_path FROM sync_orphans WHERE pair_id = ? ORDER BY message_id",
            )
            .map_err(|error| error.to_string())?;
        statement
            .bind((1, pair_id))
            .map_err(|error| error.to_string())?;
        let mut orphans = Vec::new();
        while statement.next().map_err(|error| error.to_string())? == State::Row {
            let message_id = statement
                .read::<i64, _>(0)
                .map_err(|error| error.to_string())?;
            orphans.push(Orphan {
                message_id: i32::try_from(message_id)
                    .map_err(|_| "Orphaned message id is out of range".to_string())?,
                relative_path: statement
                    .read::<String, _>(1)
                    .map_err(|error| error.to_string())?,
            });
        }
        Ok(orphans)
    })
    .await
}

/// Message ids of this pair that the remote tree must ignore.
pub(crate) async fn ids(db: &DbConnection, pair_id: i64) -> Result<HashSet<i32>, String> {
    Ok(load(db, pair_id)
        .await?
        .into_iter()
        .map(|orphan| orphan.message_id)
        .collect())
}

/// Remember a message, or the latest reason its deletion failed.
async fn record(
    db: &DbConnection,
    pair_id: i64,
    message_id: i32,
    relative_path: &str,
    error: &str,
) -> Result<(), String> {
    let (relative_path, error) = (relative_path.to_string(), error.to_string());
    crate::db::with_connection(db.clone(), move |connection| {
        let mut statement = connection
            .prepare(
                "INSERT INTO sync_orphans (pair_id, message_id, relative_path, created_at, last_error)
                 VALUES (?, ?, ?, ?, ?)
                 ON CONFLICT(pair_id, message_id) DO UPDATE SET last_error = excluded.last_error",
            )
            .map_err(|error| error.to_string())?;
        statement
            .bind((1, pair_id))
            .map_err(|error| error.to_string())?;
        statement
            .bind((2, i64::from(message_id)))
            .map_err(|error| error.to_string())?;
        statement
            .bind((3, relative_path.as_str()))
            .map_err(|error| error.to_string())?;
        statement
            .bind((4, crate::app_time::unix_seconds()))
            .map_err(|error| error.to_string())?;
        statement
            .bind((5, error.as_str()))
            .map_err(|error| error.to_string())?;
        statement.next().map_err(|error| error.to_string())?;
        Ok(())
    })
    .await
}

async fn forget(db: &DbConnection, pair_id: i64, message_id: i32) -> Result<(), String> {
    crate::db::with_connection(db.clone(), move |connection| {
        let mut statement = connection
            .prepare("DELETE FROM sync_orphans WHERE pair_id = ? AND message_id = ?")
            .map_err(|error| error.to_string())?;
        statement
            .bind((1, pair_id))
            .map_err(|error| error.to_string())?;
        statement
            .bind((2, i64::from(message_id)))
            .map_err(|error| error.to_string())?;
        statement.next().map_err(|error| error.to_string())?;
        Ok(())
    })
    .await
}

/// Delete the Telegram copy of an upload that is being rolled back. When that
/// fails the message is queued; the returned text says so, for the sync log.
pub(crate) async fn discard_upload(
    app: &tauri::AppHandle,
    db: &DbConnection,
    pair: &SyncPair,
    message_id: i32,
    relative_path: &str,
    account: &crate::workspace::AccountGuard,
) -> Option<String> {
    let error = match executor::delete_remote(app, pair.channel_id, message_id, account).await {
        Ok(()) => return None,
        Err(error) if message_is_gone(&error) => return None,
        Err(error) => error,
    };
    if let Err(queue_error) = record(db, pair.id, message_id, relative_path, &error).await {
        log::warn!("Folder sync could not queue discarded message {message_id}: {queue_error}");
    }
    Some(format!(
        "The discarded upload (message {message_id}) could not be deleted and will be retried before the next scan: {error}"
    ))
}

/// Delete the queued messages of this pair. Only ids recorded for the pair are
/// ever deleted. A failure keeps the message queued and does not stop the pass.
pub(crate) async fn retry(
    app: &tauri::AppHandle,
    db: &DbConnection,
    pair: &SyncPair,
    account: &crate::workspace::AccountGuard,
) -> Result<(), String> {
    for orphan in load(db, pair.id).await? {
        account.validate()?;
        if *app.state::<SyncEngine>().subscribe_shutdown()?.borrow() {
            return Err("Folder sync shutdown requested".into());
        }
        let Err(error) =
            executor::delete_remote(app, pair.channel_id, orphan.message_id, account).await
        else {
            forget(db, pair.id, orphan.message_id).await?;
            continue;
        };
        if message_is_gone(&error) {
            forget(db, pair.id, orphan.message_id).await?;
        } else if error == "Folder sync shutdown requested" {
            return Err(error);
        } else {
            record(
                db,
                pair.id,
                orphan.message_id,
                &orphan.relative_path,
                &error,
            )
            .await?;
            log_sync(
                db.clone(),
                Some(pair.id),
                "delete_remote".into(),
                Some(orphan.relative_path),
                Some(format!(
                    "Discarded upload (message {}) is still in Telegram; the deletion will be retried: {error}",
                    orphan.message_id
                )),
            )
            .await;
        }
    }
    Ok(())
}
