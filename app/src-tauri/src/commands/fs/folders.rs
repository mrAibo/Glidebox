use super::*;

pub async fn create_folder_inner(
    name: &str,
    client: &grammers_client::Client,
    peer_cache: &Arc<tokio::sync::RwLock<HashMap<i64, Peer>>>,
) -> Result<FolderMetadata, String> {
    log::info!("Creating Telegram Channel: {}", name);

    let result = client
        .invoke(&tl::functions::channels::CreateChannel {
            broadcast: true,
            megagroup: false,
            title: format!("{} [TD]", name),
            about: "Glidebox Storage Folder\n[glidebox-folder]".to_string(),
            geo_point: None,
            address: None,
            for_import: false,
            forum: false,
            ttl_period: None,
        })
        .await
        .map_err(map_error)?;

    let (chat_id, access_hash) = match &result {
        tl::enums::Updates::Updates(u) => {
            let chat = u.chats.first().ok_or("No chat in updates")?;
            match chat {
                tl::enums::Chat::Channel(c) => {
                    let channel_obj = grammers_client::types::Channel { raw: c.clone() };
                    peer_cache
                        .write()
                        .await
                        .insert(c.id, grammers_client::types::Peer::Channel(channel_obj));
                    (c.id, c.access_hash.unwrap_or(0))
                }
                _ => return Err("Created chat is not a channel".to_string()),
            }
        }
        _ => return Err("Unexpected response (not Updates::Updates)".to_string()),
    };

    let _ = client
        .invoke(&tl::functions::messages::SetHistoryTtl {
            peer: tl::enums::InputPeer::Channel(tl::types::InputPeerChannel {
                channel_id: chat_id,
                access_hash,
            }),
            period: 0,
        })
        .await;
    Ok(FolderMetadata {
        id: chat_id,
        name: name.to_string(),
        parent_id: None,
        username: None,
        is_public: false,
        group_id: None,
        display_order: 0,
    })
}

/// Development-only stand-in for folder operations while no Telegram client is
/// connected. Release builds and the native E2E driver must report the real
/// disconnected state instead of fabricating a successful Telegram change.
#[cfg(all(debug_assertions, not(feature = "native-e2e")))]
pub(super) fn disconnected_folder_stand_in(
    action: &str,
    folder: FolderMetadata,
) -> Result<FolderMetadata, String> {
    log::info!(
        "[MOCK] {} folder '{}' with ID {}",
        action,
        folder.name,
        folder.id
    );
    Ok(folder)
}

#[cfg(not(all(debug_assertions, not(feature = "native-e2e"))))]
pub(super) fn disconnected_folder_stand_in(
    _action: &str,
    _folder: FolderMetadata,
) -> Result<FolderMetadata, String> {
    Err("Client not connected".to_string())
}

// A scan and a remote mutation must publish their results in the same order.
// Otherwise a scan taken before a create/delete can overwrite its confirmed result.
pub(super) static FOLDER_OPERATIONS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub(super) async fn folder_client(
    state: &TelegramState,
    account: &crate::workspace::AccountGuard,
) -> Result<grammers_client::Client, String> {
    let client = state
        .client
        .lock()
        .await
        .clone()
        .ok_or_else(|| "[FOLDER_OFFLINE] Reconnect to Telegram and retry".to_string())?;
    account.validate_client(&client).await?;
    Ok(client)
}

#[tauri::command]
pub async fn cmd_create_folder(
    name: String,
    app: tauri::AppHandle,
    owner_id: Option<String>,
    state: State<'_, TelegramState>,
    db_pool: State<'_, DbConnection>,
) -> Result<FolderMetadata, String> {
    let account = file_mutation_account(&app, owner_id.as_deref())?;
    create_folder(name, state.inner(), db_pool.inner().clone(), account).await
}

pub(crate) async fn create_folder(
    name: String,
    state: &TelegramState,
    db_pool: DbConnection,
    account: crate::workspace::AccountGuard,
) -> Result<FolderMetadata, String> {
    let _lock = FOLDER_OPERATIONS.lock().await;
    let client = folder_client(state, &account).await?;
    let mut folder = create_folder_inner(&name, &client, &state.peer_cache).await?;

    // Save to SQLite
    let folder_for_db = folder.clone();
    let display_order = crate::db::with_connection(db_pool, move |conn| {
        account.validate()?;
        crate::commands::folder_groups::prepare_layout(conn, Some(&(account.root.clone(), Some(account.owner))))?;

    // Calculate new display order
    let mut max_stmt = conn.prepare("SELECT MAX(display_order) FROM folder_metadata").map_err(|e: sqlite::Error| e.to_string())?;
    let mut display_order = 0;
    if let sqlite::State::Row = max_stmt.next().map_err(|e: sqlite::Error| e.to_string())? {
        display_order = max_stmt.read::<Option<i64>, _>(0).ok().flatten().unwrap_or(0) + 1;
    }

    let mut insert_stmt = conn
        .prepare("INSERT INTO folder_metadata (channel_id, name, username, is_public, display_order, group_id) VALUES (?, ?, ?, ?, ?, NULL)")
        .map_err(|e: sqlite::Error| e.to_string())?;
    insert_stmt.bind((1, folder_for_db.id)).map_err(|e: sqlite::Error| e.to_string())?;
    insert_stmt.bind((2, folder_for_db.name.as_str())).map_err(|e: sqlite::Error| e.to_string())?;
    insert_stmt.bind((3, folder_for_db.username.as_deref())).map_err(|e: sqlite::Error| e.to_string())?;
    insert_stmt.bind((4, if folder_for_db.is_public { 1 } else { 0 })).map_err(|e: sqlite::Error| e.to_string())?;
    insert_stmt.bind((5, display_order)).map_err(|e: sqlite::Error| e.to_string())?;
    insert_stmt.next().map_err(|e: sqlite::Error| e.to_string())?;
    Ok(display_order)
    }).await?;

    folder.display_order = display_order as i32;
    Ok(folder)
}

pub async fn delete_folder_inner(
    folder_id: i64,
    client: &grammers_client::Client,
    peer_cache: &Arc<tokio::sync::RwLock<HashMap<i64, Peer>>>,
) -> Result<bool, String> {
    log::info!("Deleting folder/channel: {}", folder_id);

    let peer = resolve_peer(client, Some(folder_id), peer_cache).await?;

    let input_channel = match peer {
        Peer::Channel(c) => {
            let chan = &c.raw;
            tl::enums::InputChannel::Channel(tl::types::InputChannel {
                channel_id: chan.id,
                access_hash: chan.access_hash.ok_or("No access hash for channel")?,
            })
        }
        _ => return Err("Only channels (folders) can be deleted.".to_string()),
    };

    client
        .invoke(&tl::functions::channels::DeleteChannel {
            channel: input_channel,
        })
        .await
        .map_err(|e| format!("Failed to delete channel: {}", e))?;

    Ok(true)
}

#[tauri::command]
pub async fn cmd_delete_folder(
    folder_id: i64,
    app: tauri::AppHandle,
    owner_id: Option<String>,
    state: State<'_, TelegramState>,
    db_pool: State<'_, DbConnection>,
) -> Result<bool, String> {
    let account = file_mutation_account(&app, owner_id.as_deref())?;
    delete_folder(folder_id, state.inner(), db_pool.inner().clone(), account).await
}

pub(crate) async fn delete_folder(
    folder_id: i64,
    state: &TelegramState,
    db_pool: DbConnection,
    account: crate::workspace::AccountGuard,
) -> Result<bool, String> {
    let _lock = FOLDER_OPERATIONS.lock().await;
    let client = folder_client(state, &account).await?;
    delete_folder_inner(folder_id, &client, &state.peer_cache).await?;
    if let Err(error) = crate::workspace::cleanup::forget_folder(&account, folder_id) {
        log::warn!("The deleted folder's trash could not be cleared: {error}");
    }

    // Delete from SQLite
    crate::db::with_connection(db_pool, move |conn| {
        account.validate()?;
        crate::commands::folder_groups::prepare_layout(
            conn,
            Some(&(account.root.clone(), Some(account.owner))),
        )?;

        let mut stmt = conn
            .prepare("DELETE FROM folder_metadata WHERE channel_id = ?")
            .map_err(|e: sqlite::Error| e.to_string())?;
        stmt.bind((1, folder_id))
            .map_err(|e: sqlite::Error| e.to_string())?;
        stmt.next().map_err(|e: sqlite::Error| e.to_string())?;
        Ok(())
    })
    .await?;

    Ok(true)
}

pub async fn rename_folder_inner(
    folder_id: i64,
    new_name: &str,
    client: &grammers_client::Client,
    peer_cache: &Arc<tokio::sync::RwLock<HashMap<i64, Peer>>>,
) -> Result<bool, String> {
    log::info!("Renaming folder/channel: {} to {}", folder_id, new_name);

    let peer = resolve_peer(client, Some(folder_id), peer_cache).await?;

    let input_channel = match peer {
        Peer::Channel(c) => {
            let chan = &c.raw;
            tl::enums::InputChannel::Channel(tl::types::InputChannel {
                channel_id: chan.id,
                access_hash: chan.access_hash.ok_or("No access hash for channel")?,
            })
        }
        _ => return Err("Only channels (folders) can be renamed.".to_string()),
    };

    client
        .invoke(&tl::functions::channels::EditTitle {
            channel: input_channel,
            title: format!("{} [TD]", new_name),
        })
        .await
        .map_err(|e| format!("Failed to rename channel: {}", e))?;

    Ok(true)
}

#[tauri::command]
pub async fn cmd_rename_folder(
    folder_id: i64,
    new_name: String,
    app: tauri::AppHandle,
    owner_id: Option<String>,
    state: State<'_, TelegramState>,
    db_pool: State<'_, DbConnection>,
) -> Result<bool, String> {
    let account = file_mutation_account(&app, owner_id.as_deref())?;
    rename_folder(
        folder_id,
        new_name,
        state.inner(),
        db_pool.inner().clone(),
        account,
    )
    .await
}

pub(crate) async fn rename_folder(
    folder_id: i64,
    new_name: String,
    state: &TelegramState,
    db_pool: DbConnection,
    account: crate::workspace::AccountGuard,
) -> Result<bool, String> {
    let _lock = FOLDER_OPERATIONS.lock().await;
    let client = folder_client(state, &account).await?;
    rename_folder_inner(folder_id, &new_name, &client, &state.peer_cache).await?;

    // Update SQLite
    let new_name_for_db = new_name.clone();
    crate::db::with_connection(db_pool, move |conn| {
        account.validate()?;
        crate::commands::folder_groups::prepare_layout(
            conn,
            Some(&(account.root.clone(), Some(account.owner))),
        )?;

        let mut stmt = conn
            .prepare("UPDATE folder_metadata SET name = ? WHERE channel_id = ?")
            .map_err(|e: sqlite::Error| e.to_string())?;
        stmt.bind((1, new_name_for_db.as_str()))
            .map_err(|e: sqlite::Error| e.to_string())?;
        stmt.bind((2, folder_id))
            .map_err(|e: sqlite::Error| e.to_string())?;
        stmt.next().map_err(|e: sqlite::Error| e.to_string())?;
        Ok(())
    })
    .await?;

    Ok(true)
}
