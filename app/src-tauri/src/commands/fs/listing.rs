use super::*;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderLoadResult {
    pub owner_id: String,
    pub folder_id: Option<i64>,
    pub request_id: String,
    pub complete: bool,
    pub files: Vec<FileMetadata>,
}

impl FolderLoadResult {
    pub(super) fn incomplete(
        account: &crate::workspace::AccountGuard,
        folder_id: Option<i64>,
        request_id: &str,
    ) -> Self {
        Self {
            owner_id: account.owner.to_string(),
            folder_id,
            request_id: request_id.into(),
            complete: false,
            files: Vec::new(),
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct FolderLoadPayload {
    pub(super) owner_id: String,
    pub(super) folder_id: Option<i64>,
    pub(super) request_id: String,
    pub(super) files: Vec<FileMetadata>,
}

pub(super) async fn finalize_folder_scan(
    publication: &crate::file_inventory::Publication,
    crypto: &crate::crypto::state::CryptoState,
    folder_id: Option<i64>,
    request_id: &str,
    files: Vec<FileMetadata>,
    complete: bool,
    database: DbConnection,
) -> Result<FolderLoadResult, String> {
    let account = &publication.account;
    publication.ticket.validate(account)?;
    if !complete {
        return Ok(FolderLoadResult::incomplete(account, folder_id, request_id));
    }
    crate::commands::file_inventory::complete_inventory_scan(
        database,
        crate::commands::file_inventory::folder_key(folder_id),
        request_id.into(),
        Some(publication.clone()),
    )
    .await?;
    crate::workspace::complete_scan(publication, folder_id, request_id).await?;
    publication.output(crypto, &files, || {
        Ok(FolderLoadResult {
            owner_id: account.owner.to_string(),
            folder_id,
            request_id: request_id.into(),
            complete: true,
            files: files.clone(),
        })
    })
}
#[allow(clippy::too_many_arguments)] // Scope/credential accompany the existing streaming publication contract.
pub(super) async fn publish_folder_chunk(
    app: &tauri::AppHandle,
    publication: &crate::file_inventory::Publication,
    crypto: &crate::crypto::state::CryptoState,
    peer: &Peer,
    folder_id: Option<i64>,
    request_id: &str,
    files: Vec<FileMetadata>,
    database: DbConnection,
) -> Result<Vec<FileMetadata>, String> {
    crate::workspace::record_chunk(publication, &files, peer, request_id).await?;
    crate::commands::file_inventory::upsert_inventory_chunk(
        database,
        crate::commands::file_inventory::folder_key(folder_id),
        request_id.into(),
        files.clone(),
        Some(publication.clone()),
    )
    .await?;
    publication.output(crypto, &files, || {
        let _ = app.emit(
            "folder-load-chunk",
            FolderLoadPayload {
                owner_id: publication.account.owner.to_string(),
                folder_id,
                request_id: request_id.into(),
                files: files.clone(),
            },
        );
        Ok(files.clone())
    })
}

pub(crate) struct InventoryMetadataReader<'a> {
    pub account: &'a crate::workspace::AccountGuard,
    pub client: &'a grammers_client::Client,
    pub folder: Option<i64>,
    pub vault_key: Option<&'a SecretKey>,
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub(super) header_budget: ListingHeaderBudget,
}
impl<'a> InventoryMetadataReader<'a> {
    pub(crate) fn new(
        account: &'a crate::workspace::AccountGuard,
        client: &'a grammers_client::Client,
        folder: Option<i64>,
        vault_key: Option<&'a SecretKey>,
    ) -> Self {
        Self {
            account,
            client,
            folder,
            vault_key,
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            header_budget: ListingHeaderBudget::default(),
        }
    }
    pub(crate) async fn read(
        &mut self,
        msg: &grammers_client::types::Message,
        flags: (bool, bool),
    ) -> Result<Option<FileMetadata>, String> {
        let workspace_account = self.account;
        let client = self.client;
        let folder_id = self.folder;
        let vault_key = self.vault_key;
        let (is_favorite, is_pinned) = flags;
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        let header_budget = &mut self.header_budget;
        workspace_account.validate()?;
        if let Some(doc) = msg.media() {
            let declared_size = media_size(&doc);
            let (mut name, mut size, mut mime, mut ext, remote_document_name) = match &doc {
                Media::Document(d) => {
                    let doc_name = d.name().to_string();
                    // Prefer the message caption (set by rename via EditMessage) over the
                    // document's built-in filename attribute, so renames persist across refreshes.
                    let caption = msg.text();
                    let display_name = if caption.is_empty() {
                        doc_name.clone()
                    } else {
                        caption.to_string()
                    };
                    let m = d.mime_type().map(|s| s.to_string());
                    // Extension always from the original document name for correct file-type icon
                    let e = std::path::Path::new(&doc_name)
                        .extension()
                        .map(|os| os.to_str().unwrap_or("").to_string());
                    (display_name, declared_size, m, e, doc_name)
                }
                Media::Photo(_) => (
                    "Photo.jpg".to_string(),
                    declared_size,
                    Some("image/jpeg".into()),
                    Some("jpg".into()),
                    "Photo.jpg".to_string(),
                ),
                _ => ("Unknown".to_string(), 0, None, None, "Unknown".to_string()),
            };
            let file_id_i64 = msg.id() as i64;
            let msg_id_i32 = msg.id();
            let suspected_tdenc2 = name == "TDENC2"
                || remote_document_name
                    .to_ascii_lowercase()
                    .ends_with(".tdenc");
            let mut probe_failed = false;
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            let mut probe_deferred = false;
            #[cfg(any(target_os = "android", target_os = "ios"))]
            let probe_deferred = false;
            #[cfg(any(target_os = "android", target_os = "ios"))]
            let envelope_result = resolve_remote_envelope(
                workspace_account,
                client,
                folder_id,
                msg_id_i32,
                &doc,
                msg.text(),
            )
            .await;
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            let envelope_result = resolve_remote_envelope_with_probe(
                workspace_account,
                folder_id,
                msg_id_i32,
                &doc,
                msg.text(),
                header_budget.probe(probe_tdenc2_header(workspace_account, client, &doc)),
            )
            .await;
            let encrypted_record = match envelope_result {
                Ok(record) => record,
                Err(error) => {
                    workspace_account.validate()?;
                    log::warn!("TDENC2 probe failed for message {}: {}", msg_id_i32, error);
                    #[cfg(not(any(target_os = "android", target_os = "ios")))]
                    {
                        probe_deferred = error == LISTING_HEADER_DEFERRED;
                    }
                    probe_failed = true;
                    None
                }
            };
            let encrypted_info = encrypted_record.as_ref();
            let enc_state = if let Some(info) = encrypted_info {
                if info.envelope_version != policy::FORMAT_VERSION {
                    "encrypted_unsupported_version"
                } else if vault_key.is_some()
                    && matches!(
                        info.protection_mode.as_str(),
                        "vault" | "vault_and_passphrase"
                    )
                {
                    "encrypted_unlocked"
                } else {
                    "encrypted_locked"
                }
            } else if probe_deferred {
                // Lack of a network response is not an integrity failure.
                // Keep it protected; opening it can retry independently.
                "encrypted_locked"
            } else if probe_failed && name == "TDENC2" {
                "encrypted_corrupt"
            } else if suspected_tdenc2 {
                "encrypted_key_missing"
            } else {
                "plain"
            };
            if let Some(info) = encrypted_info {
                if let Some(plaintext_size) = info.plaintext_size {
                    size = plaintext_size;
                }
                if info.metadata_protected {
                    name = "Encrypted file".to_string();
                    mime = Some("application/octet-stream".to_string());
                    ext = None;
                    if let Some(header) = info.header_blob.as_deref() {
                        if let Ok(reader) = initialize_tdenc2_decryptor(header, vault_key, None) {
                            if let Ok(metadata) =
                                serde_json::from_slice::<DecodedProtectedFileMetadata>(
                                    reader.metadata_plaintext(),
                                )
                            {
                                if metadata.schema_version == 1
                                    && !metadata.original_name.is_empty()
                                {
                                    name = metadata.original_name;
                                    mime = Some(metadata.mime_type);
                                    ext = std::path::Path::new(&name)
                                        .extension()
                                        .and_then(|value| value.to_str())
                                        .map(str::to_string);
                                }
                            }
                        }
                    }
                } else if !info.remote_name.is_empty() && name == "TDENC2" {
                    name = info.remote_name.clone();
                }
            } else if suspected_tdenc2 {
                name = "Encrypted file".to_string();
                mime = Some("application/octet-stream".to_string());
                ext = None;
            }
            Ok(Some(FileMetadata {
                id: file_id_i64,
                folder_id,
                name,
                size,
                mime_type: mime,
                file_ext: ext,
                created_at: msg.date().to_string(),
                icon_type: "file".into(),
                encryption_state: enc_state.to_string(),
                is_favorite,
                is_pinned,
            }))
        } else {
            Ok(None)
        }
    }
}

#[tauri::command]
pub async fn cmd_get_files(
    folder_id: Option<i64>,
    request_id: Option<String>,
    force_poll: Option<bool>,
    owner_id: Option<String>,
    app_handle: tauri::AppHandle,
    state: State<'_, TelegramState>,
    crypto_state: State<'_, crate::crypto::state::CryptoState>,
) -> Result<FolderLoadResult, String> {
    let db_pool = app_handle.state::<DbConnection>();
    let root = app_handle
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?;
    let workspace_account = crate::workspace::AccountGuard::open(&root, owner_id.as_deref())?;
    let scan_started_at = std::time::Instant::now();
    let request_id = match request_id {
        Some(request_id) if !request_id.trim().is_empty() && request_id.len() <= 128 => request_id,
        Some(_) => return Err("A valid file-load request identifier is required".to_string()),
        None => format!("legacy-{}", crate::app_time::unix_nanos()),
    };
    let inventory_key = crate::commands::file_inventory::folder_key(folder_id);
    let registration_key = format!("{}:{inventory_key}", workspace_account.owner);
    let active_file_loads = state.active_file_loads.clone();
    active_file_loads
        .write()
        .await
        .insert(registration_key.clone(), request_id.clone());

    let result = async {
        let client_opt = { state.client.lock().await.clone() };
        workspace_account.validate()?;
        let client = match client_opt {
            Some(client) => client,
            None => {
                let mut active = active_file_loads.write().await;
                if active
                    .get(&registration_key)
                    .is_some_and(|current| current == &request_id)
                {
                    active.remove(&registration_key);
                }
                return Err("Client not connected".to_string());
            }
        };

        workspace_account.validate_client(&client).await?;
        let activity_flags =
            crate::commands::file_activity::folder_flags(&workspace_account, folder_id).await?;

        let peer = match resolve_peer(&client, folder_id, &state.peer_cache).await {
            Ok(peer) => peer,
            Err(error) => {
                let mut active = active_file_loads.write().await;
                if active
                    .get(&registration_key)
                    .is_some_and(|current| current == &request_id)
                {
                    active.remove(&registration_key);
                }
                return Err(error);
            }
        };
        let credential = crypto_state.current_credential().ok();
        let (vault_session, vault_key) = match credential {
            Some((session, key)) => (Some(session), Some(key)),
            None => (None, None),
        };
        workspace_account.validate()?;

        let listing = crate::file_inventory::messages_refresh(
            &workspace_account,
            state.inner(),
            folder_id,
            force_poll.unwrap_or(false),
        )
        .await?;
        let publication = crate::file_inventory::Publication {
            account: workspace_account.clone(),
            ticket: listing.ticket,
            credential: vault_session,
        };
        let mut msgs = listing.rows.iter();
        let mut last_msg_id: Option<i32> = None;
        let mut file_count = 0usize;
        let mut scan_complete = listing.complete;
        const FILE_CHUNK_SIZE: usize = 50;
        const FILE_CHUNK_MAX_LATENCY: std::time::Duration = std::time::Duration::from_millis(400);

        let mut chunk = Vec::new();
        let mut all_files = Vec::new();
        let mut last_chunk_emitted = std::time::Instant::now();
        let mut metadata_reader = InventoryMetadataReader::new(
            &workspace_account,
            &client,
            folder_id,
            vault_key.as_ref(),
        );

        loop {
            let next_message = msgs.next();
            let Some(msg) = next_message else {
                break;
            };
            workspace_account.validate()?;

            if active_file_loads
                .read()
                .await
                .get(&registration_key)
                .is_none_or(|current| current != &request_id)
            {
                log::info!(
                    "Cancelled stale file scan request {} for folder {} after {:?}",
                    request_id,
                    inventory_key,
                    scan_started_at.elapsed()
                );
                return Ok(FolderLoadResult::incomplete(
                    &workspace_account,
                    folder_id,
                    &request_id,
                ));
            }

            // Prevent infinite loop if API returns same message ID
            let current_msg_id = msg.id();
            if let Some(last_id) = last_msg_id {
                if current_msg_id == last_id {
                    scan_complete = false;
                    break;
                }
            }
            last_msg_id = Some(current_msg_id);

            if let Some(file) = metadata_reader
                .read(
                    msg,
                    activity_flags
                        .get(&msg.id())
                        .copied()
                        .unwrap_or((false, false)),
                )
                .await?
            {
                chunk.push(file);
                file_count += 1;

                if chunk.len() >= FILE_CHUNK_SIZE
                    || last_chunk_emitted.elapsed() >= FILE_CHUNK_MAX_LATENCY
                {
                    let active = active_file_loads.read().await;
                    if active
                        .get(&registration_key)
                        .is_none_or(|current| current != &request_id)
                    {
                        return Ok(FolderLoadResult::incomplete(
                            &workspace_account,
                            folder_id,
                            &request_id,
                        ));
                    }
                    all_files.extend(
                        publish_folder_chunk(
                            &app_handle,
                            &publication,
                            crypto_state.inner(),
                            &peer,
                            folder_id,
                            &request_id,
                            std::mem::take(&mut chunk),
                            db_pool.inner().clone(),
                        )
                        .await?,
                    );
                    drop(active);
                    last_chunk_emitted = std::time::Instant::now();
                }
            }
        }

        if !chunk.is_empty() {
            let active = active_file_loads.read().await;
            if active
                .get(&registration_key)
                .is_none_or(|current| current != &request_id)
            {
                return Ok(FolderLoadResult::incomplete(
                    &workspace_account,
                    folder_id,
                    &request_id,
                ));
            }
            all_files.extend(
                publish_folder_chunk(
                    &app_handle,
                    &publication,
                    crypto_state.inner(),
                    &peer,
                    folder_id,
                    &request_id,
                    std::mem::take(&mut chunk),
                    db_pool.inner().clone(),
                )
                .await?,
            );
            drop(active);
        }

        // Hold the generation write lock across finalization. A newer request can
        // neither register nor persist its first chunk while this scan prunes rows.
        let active = active_file_loads.write().await;
        let request_is_current = active
            .get(&registration_key)
            .is_some_and(|current| current == &request_id);
        let response = finalize_folder_scan(
            &publication,
            crypto_state.inner(),
            folder_id,
            &request_id,
            all_files,
            request_is_current && scan_complete,
            db_pool.inner().clone(),
        )
        .await?;
        drop(active);
        log::info!(
            "File scan request {} for folder {} completed with {} files in {:?} (complete={})",
            request_id,
            inventory_key,
            file_count,
            scan_started_at.elapsed(),
            scan_complete
        );

        Ok(response)
    }
    .await;
    // Every exit (including a persistence error) retires only this request.
    let mut active = active_file_loads.write().await;
    if active
        .get(&registration_key)
        .is_some_and(|current| current == &request_id)
    {
        active.remove(&registration_key);
    }
    result
}

#[tauri::command]
pub async fn cmd_search_global(
    query: String,
    owner_id: Option<String>,
    app_handle: tauri::AppHandle,
    _state: State<'_, TelegramState>,
) -> Result<Vec<FileMetadata>, String> {
    let reply = crate::commands::search::with_app(
        app_handle,
        owner_id.as_deref(),
        crate::local_search::Query {
            query,
            limit: Some(512),
            ..Default::default()
        },
    )
    .await?;
    Ok(reply.files.into_iter().map(|row| row.file).collect())
}

#[tauri::command]
pub async fn cmd_scan_folders(
    app: tauri::AppHandle,
    owner_id: Option<String>,
    state: State<'_, TelegramState>,
    db_pool: State<'_, DbConnection>,
) -> Result<Vec<FolderMetadata>, String> {
    let scan_started_at = std::time::Instant::now();
    let account = file_mutation_account(&app, owner_id.as_deref())?;
    let _lock = FOLDER_OPERATIONS.lock().await;
    let client = folder_client(&state, &account).await?;
    let layout_scope = Some((account.root.clone(), Some(account.owner)));
    let scope_for_known = layout_scope.clone();
    let known_account = account.clone();
    let known_folder_ids = crate::db::with_connection(db_pool.inner().clone(), move |connection| {
        known_account.validate()?;
        crate::commands::folder_groups::prepare_layout(connection, scope_for_known.as_ref())?;
        let mut statement = connection
            .prepare("SELECT channel_id FROM folder_metadata")
            .map_err(|error| error.to_string())?;
        let mut ids = HashSet::new();
        while statement.next().map_err(|error| error.to_string())? == sqlite::State::Row {
            ids.insert(
                statement
                    .read::<i64, _>(0)
                    .map_err(|error| error.to_string())?,
            );
        }
        Ok(ids)
    })
    .await?;

    let mut folders = Vec::new();
    let mut dialogs = client.iter_dialogs();
    let mut legacy_candidates = Vec::new();
    let dialog_stream = async_stream::try_stream! {
        while let Some(dialog) = dialogs.next().await.map_err(|error| error.to_string())? {
            yield dialog;
        }
    };

    log::info!("Starting Folder Scan...");

    let cache_len = crate::commands::utils::scan_peer_snapshot(
        &state.peer_cache,
        dialog_stream,
        |dialog| {
            let cached_peer = match &dialog.peer {
                Peer::Channel(channel) => Some((channel.raw.id, dialog.peer.clone())),
                Peer::User(user) => Some((user.raw.id(), dialog.peer.clone())),
                _ => None,
            };
            match &dialog.peer {
                Peer::Channel(c) => {
                    let id = c.raw.id;

                    let name = c.raw.title.clone();
                    let access_hash = c.raw.access_hash.unwrap_or(0);

                    log::debug!("[SCAN] Processing Channel: '{}' (ID: {})", name, id);

                    // Strategy 1: Title
                    if name.to_lowercase().contains("[td]") {
                        log::info!(" -> MATCH via Title: {}", name);
                        let display_name = name
                            .replace(" [TD]", "")
                            .replace(" [td]", "")
                            .replace("[TD]", "")
                            .replace("[td]", "")
                            .trim()
                            .to_string();
                        let username = c.raw.username.clone();
                        let is_public = username.is_some();
                        folders.push(FolderMetadata {
                            id,
                            name: display_name,
                            parent_id: None,
                            username,
                            is_public,
                            group_id: None,
                            display_order: 0,
                        });
                        return cached_peer;
                    }

                    // A channel already verified and persisted by a previous scan
                    // does not need another GetFullChannel network round trip just
                    // because it uses the legacy About marker.
                    if known_folder_ids.contains(&id) {
                        let username = c.raw.username.clone();
                        folders.push(FolderMetadata {
                            id,
                            name,
                            parent_id: None,
                            is_public: username.is_some(),
                            username,
                            group_id: None,
                            display_order: 0,
                        });
                        return cached_peer;
                    }

                    // Strategy 2: About. Unknown legacy candidates are checked in
                    // a small bounded batch after dialog enumeration.
                    if c.raw.creator {
                        legacy_candidates.push((id, access_hash, name, c.raw.username.clone()));
                    }
                }
                Peer::User(u) => {
                    log::debug!("[SCAN] Cached User Peer: {}", u.raw.id());
                }
                peer => {
                    log::debug!("[SCAN] Skipped Peer: {:?}", peer);
                }
            }
            cached_peer
        },
        &account,
    )
    .await?;

    use futures::stream::{self, StreamExt};
    let legacy_results = stream::iter(legacy_candidates.into_iter().map(
        |(id, access_hash, name, username)| {
            let client = client.clone();
            async move {
                let channel = tl::enums::InputChannel::Channel(tl::types::InputChannel {
                    channel_id: id,
                    access_hash,
                });
                match client
                    .invoke(&tl::functions::channels::GetFullChannel { channel })
                    .await
                {
                    Ok(tl::enums::messages::ChatFull::Full(full)) => {
                        let is_drive_folder = matches!(
                            full.full_chat,
                            tl::enums::ChatFull::Full(ref details)
                                if details.about.contains("[telegram-drive-folder]")
                        );
                        if is_drive_folder {
                            log::info!(" -> MATCH via About: {}", name);
                            Some(FolderMetadata {
                                id,
                                name,
                                parent_id: None,
                                is_public: username.is_some(),
                                username,
                                group_id: None,
                                display_order: 0,
                            })
                        } else {
                            None
                        }
                    }
                    Err(error) => {
                        log::warn!(" -> Failed to get full info: {}", error);
                        None
                    }
                }
            }
        },
    ))
    .buffer_unordered(2)
    .collect::<Vec<_>>()
    .await;
    folders.extend(legacy_results.into_iter().flatten());

    log::info!(
        "Scan complete. Found {} folders. Peer cache size: {}. Elapsed: {:?}.",
        folders.len(),
        cache_len,
        scan_started_at.elapsed()
    );

    let catalog_account = account.clone();
    // Enrich folders via the local DB
    let enriched = crate::db::with_connection(db_pool.inner().clone(), move |conn| {
        account.validate()?;
        crate::commands::folder_groups::prepare_layout(conn, layout_scope.as_ref())?;
        crate::commands::folder_groups::get_enriched_folders_internal(conn, folders)
    })
    .await?;
    crate::commands::search::verified_catalog(&catalog_account, &enriched)?;
    Ok(enriched)
}
