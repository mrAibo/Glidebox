use super::*;

#[tauri::command]
pub async fn cmd_rename_file(
    message_id: i32,
    folder_id: Option<i64>,
    new_name: String,
    state: State<'_, TelegramState>,
    _db_pool: State<'_, DbConnection>,
    app: tauri::AppHandle,
    owner_id: Option<String>,
) -> Result<bool, String> {
    let account = file_mutation_account(&app, owner_id.as_deref())?;
    let client = state
        .client
        .lock()
        .await
        .clone()
        .ok_or("Client not connected")?;
    account.validate_client(&client).await?;
    let peer = resolve_peer(&client, folder_id, &state.peer_cache).await?;
    account.validate()?;
    let messages = client
        .get_messages_by_id(&peer, &[message_id])
        .await
        .map_err(|error| error.to_string())?;
    let message = messages
        .first()
        .and_then(Option::as_ref)
        .ok_or("The file was not found; refresh the folder")?;
    if let Some(media) = message.media() {
        if resolve_remote_envelope(
            &account,
            &client,
            folder_id,
            message_id,
            &media,
            message.text(),
        )
        .await?
        .is_some()
        {
            return Err("[ENCRYPTED_RENAME_UNAVAILABLE] Renaming encrypted files requires authenticated metadata rewrapping and is not yet available".into());
        }
    }
    let input_peer = match &peer {
        Peer::User(u) => {
            let (id, access_hash) = match &u.raw {
                tl::enums::User::User(usr) => (usr.id, usr.access_hash.unwrap_or(0)),
                tl::enums::User::Empty(usr) => (usr.id, 0),
            };
            tl::enums::InputPeer::User(tl::types::InputPeerUser {
                user_id: id,
                access_hash,
            })
        }
        Peer::Channel(c) => tl::enums::InputPeer::Channel(tl::types::InputPeerChannel {
            channel_id: c.raw.id,
            access_hash: c.raw.access_hash.ok_or("No access hash for channel")?,
        }),
        _ => return Err("Unsupported peer type".to_string()),
    };

    account.validate()?;
    client
        .invoke(&tl::functions::messages::EditMessage {
            peer: input_peer,
            id: message_id,
            no_webpage: false,
            invert_media: false,
            message: Some(new_name.clone()),
            media: None,
            reply_markup: None,
            entities: None,
            schedule_date: None,
            quick_reply_shortcut_id: None,
            schedule_repeat_period: None,
        })
        .await
        .map_err(|e| format!("Failed to rename file: {}", e))?;

    if let Err(error) = crate::workspace::remote_changes::record(
        &account,
        vec![crate::workspace::remote_changes::Change::Rename {
            folder: folder_id,
            message: message_id,
            name: new_name,
        }],
    )
    .await
    {
        log::warn!("Remote rename succeeded but its account cache could not be updated: {error}");
    }
    account.validate()?;
    Ok(true)
}

#[tauri::command]
pub async fn cmd_delete_file(
    message_id: i32,
    folder_id: Option<i64>,
    state: State<'_, TelegramState>,
    _db_pool: State<'_, DbConnection>,
    app: tauri::AppHandle,
    owner_id: Option<String>,
) -> Result<bool, String> {
    let account = file_mutation_account(&app, owner_id.as_deref())?;
    let client = state
        .client
        .lock()
        .await
        .clone()
        .ok_or("Client not connected")?;
    account.validate_client(&client).await?;
    let peer = resolve_peer(&client, folder_id, &state.peer_cache).await?;
    account.validate()?;
    let messages = client
        .get_messages_by_id(&peer, &[message_id])
        .await
        .map_err(|error| error.to_string())?;
    if messages.iter().flatten().next().is_none() {
        return Err("The file was not found; refresh the folder".into());
    }
    account.validate()?;
    client
        .delete_messages(&peer, &[message_id])
        .await
        .map_err(|error| error.to_string())?;
    if let Err(error) = crate::workspace::remote_changes::record(
        &account,
        vec![crate::workspace::remote_changes::Change::Delete {
            folder: folder_id,
            message: message_id,
        }],
    )
    .await
    {
        log::warn!("Remote delete succeeded but its account cache could not be updated: {error}");
    }
    account.validate()?;
    Ok(true)
}

#[tauri::command]
pub async fn cmd_move_files(
    message_ids: Vec<i32>,
    source_folder_id: Option<i64>,
    target_folder_id: Option<i64>,
    state: State<'_, TelegramState>,
    _db_pool: State<'_, DbConnection>,
    app: tauri::AppHandle,
    owner_id: Option<String>,
) -> Result<bool, String> {
    let account = file_mutation_account(&app, owner_id.as_deref())?;
    if source_folder_id == target_folder_id {
        return Ok(true);
    }
    let client = state
        .client
        .lock()
        .await
        .clone()
        .ok_or("Client not connected")?;
    account.validate_client(&client).await?;
    let source_peer = resolve_peer(&client, source_folder_id, &state.peer_cache).await?;
    let target_peer = resolve_peer(&client, target_folder_id, &state.peer_cache).await?;
    let (moved, outcome) =
        move_messages(&account, &client, &source_peer, &target_peer, &message_ids).await;
    let done = moved.len();
    let changes = moved
        .into_iter()
        .map(
            |(message, new_message)| crate::workspace::remote_changes::Change::Move {
                source: source_folder_id,
                message,
                target: target_folder_id,
                new_message,
            },
        )
        .collect();
    if let Err(error) = crate::workspace::remote_changes::record(&account, changes).await {
        log::warn!("Remote move succeeded but its account cache could not be updated: {error}");
    }
    if let Err(error) = outcome {
        let error = error.into_message();
        return Err(if done == 0 {
            error
        } else {
            // The interface refreshes its lists on this code.
            format!(
                "[MOVE_PARTIAL] Moved {done} of {}: {error}",
                message_ids.len()
            )
        });
    }
    account.validate()?;
    Ok(true)
}

/// Telegram takes at most this many messages in one forward or delete request.
const MESSAGE_BATCH: usize = 100;

/// Why a batched move or delete stopped.
#[derive(Debug)]
pub(crate) enum BatchError {
    Account(String),
    Forward(String),
    Incomplete(String),
    DeleteOriginal(String),
    Delete(String),
}

impl BatchError {
    fn into_message(self) -> String {
        match self {
            Self::Forward(error) => format!("Forward failed: {error}"),
            Self::DeleteOriginal(error) => format!("Delete original failed: {error}"),
            Self::Account(error) | Self::Incomplete(error) | Self::Delete(error) => error,
        }
    }
}

/// Split a selection into requests Telegram accepts, each message once.
fn message_batches(ids: &[i32]) -> Vec<Vec<i32>> {
    let mut seen = HashSet::new();
    let ids: Vec<i32> = ids.iter().copied().filter(|id| seen.insert(*id)).collect();
    ids.chunks(MESSAGE_BATCH).map(<[i32]>::to_vec).collect()
}

/// Move batch by batch: copy, check every copy, then delete those originals.
/// Returns the (old, new) ids that are done even when a later batch fails.
pub(crate) async fn move_in_batches<F, D>(
    ids: &[i32],
    validate: impl Fn() -> Result<(), String>,
    forward: impl Fn(Vec<i32>) -> F,
    delete: impl Fn(Vec<i32>) -> D,
) -> (Vec<(i32, i32)>, Result<(), BatchError>)
where
    F: std::future::Future<Output = Result<Vec<Option<i32>>, String>>,
    D: std::future::Future<Output = Result<(), String>>,
{
    let mut moved = Vec::with_capacity(ids.len());
    for batch in message_batches(ids) {
        let step = async {
            validate().map_err(BatchError::Account)?;
            let copies = forward(batch.clone()).await.map_err(BatchError::Forward)?;
            verify_forwarded_messages(&batch, &copies).map_err(BatchError::Incomplete)?;
            // An account change after forwarding leaves the verified copies and
            // the originals intact. It never authorizes deletion through
            // another session.
            validate().map_err(BatchError::Account)?;
            delete(batch.clone())
                .await
                .map_err(BatchError::DeleteOriginal)?;
            Ok(copies)
        };
        match step.await {
            Ok(copies) => moved.extend(batch.into_iter().zip(copies.into_iter().flatten())),
            Err(error) => return (moved, Err(error)),
        }
    }
    (moved, Ok(()))
}

/// Delete batch by batch. Returns the ids that are gone even when a later
/// batch fails.
pub(crate) async fn delete_in_batches<D>(
    ids: &[i32],
    validate: impl Fn() -> Result<(), String>,
    delete: impl Fn(Vec<i32>) -> D,
) -> (Vec<i32>, Result<(), BatchError>)
where
    D: std::future::Future<Output = Result<(), String>>,
{
    let mut deleted = Vec::with_capacity(ids.len());
    for batch in message_batches(ids) {
        if let Err(error) = validate() {
            return (deleted, Err(BatchError::Account(error)));
        }
        if let Err(error) = delete(batch.clone()).await {
            return (deleted, Err(BatchError::Delete(error)));
        }
        deleted.extend(batch);
    }
    (deleted, Ok(()))
}

async fn delete_batch(
    client: &grammers_client::Client,
    peer: &Peer,
    batch: Vec<i32>,
) -> Result<(), String> {
    client
        .delete_messages(peer, &batch)
        .await
        .map(|_| ())
        .map_err(|error| error.to_string())
}

pub(crate) async fn move_messages(
    account: &crate::workspace::AccountGuard,
    client: &grammers_client::Client,
    source: &Peer,
    target: &Peer,
    ids: &[i32],
) -> (Vec<(i32, i32)>, Result<(), BatchError>) {
    move_in_batches(
        ids,
        || account.validate(),
        |batch| async move {
            client
                .forward_messages(target, &batch, source)
                .await
                .map(|copies| {
                    copies
                        .iter()
                        .map(|copy| copy.as_ref().map(|message| message.id()))
                        .collect()
                })
                .map_err(|error| error.to_string())
        },
        |batch| delete_batch(client, source, batch),
    )
    .await
}

pub(crate) async fn delete_messages(
    account: &crate::workspace::AccountGuard,
    client: &grammers_client::Client,
    peer: &Peer,
    ids: &[i32],
) -> (Vec<i32>, Result<(), BatchError>) {
    delete_in_batches(
        ids,
        || account.validate(),
        |batch| delete_batch(client, peer, batch),
    )
    .await
}
