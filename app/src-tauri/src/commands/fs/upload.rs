use super::*;

#[tauri::command]
pub async fn cmd_cancel_transfer(
    transfer_id: String,
    state: State<'_, TelegramState>,
) -> Result<bool, String> {
    validate_transfer_id(&transfer_id)?;
    log::info!("Cancelling transfer: {}", transfer_id);
    state
        .cancelled_transfers
        .write()
        .await
        .insert(transfer_id.clone());
    if let Some(tx) = get_upload_cancellations()
        .lock()
        .unwrap()
        .remove(&transfer_id)
    {
        let _ = tx.send(());
    }
    Ok(true)
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct DroppedPathRejection {
    pub(super) path: String,
    pub(super) reason: &'static str,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct DroppedPathValidation {
    pub(super) accepted: Vec<String>,
    pub(super) rejected: Vec<DroppedPathRejection>,
}

pub(super) async fn validate_dropped_paths(paths: Vec<String>) -> DroppedPathValidation {
    let mut accepted = Vec::new();
    let mut rejected = Vec::new();
    let mut seen = HashSet::new();

    for path in paths {
        if path.trim().is_empty() || !seen.insert(path.clone()) {
            continue;
        }

        let metadata = match tokio::fs::metadata(&path).await {
            Ok(metadata) => metadata,
            Err(error) => {
                let reason = if error.kind() == std::io::ErrorKind::NotFound {
                    "missing"
                } else {
                    "unreadable"
                };
                rejected.push(DroppedPathRejection { path, reason });
                continue;
            }
        };

        if metadata.is_dir() {
            rejected.push(DroppedPathRejection {
                path,
                reason: "directory",
            });
            continue;
        }
        if !metadata.is_file() {
            rejected.push(DroppedPathRejection {
                path,
                reason: "unsupported",
            });
            continue;
        }

        match tokio::fs::File::open(&path).await {
            Ok(_) => accepted.push(path),
            Err(_) => rejected.push(DroppedPathRejection {
                path,
                reason: "unreadable",
            }),
        }
    }

    DroppedPathValidation { accepted, rejected }
}

#[tauri::command]
pub async fn cmd_validate_dropped_paths(paths: Vec<String>) -> DroppedPathValidation {
    validate_dropped_paths(paths).await
}

/// Telegram's regular-account media caption limit is 1024 characters.
/// Keep Unicode scalars intact and count UTF-16 units conservatively, without
/// applying Markdown/HTML parsing to literal filenames. Encrypted uploads never
/// use this caption path: their metadata stays inside the encrypted envelope.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(super) fn video_filename_caption_text(filename: &str, enabled: Option<bool>) -> String {
    crate::desktop_video_upload::caption(filename, enabled)
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub(super) fn video_filename_caption_text(filename: &str, enabled: Option<bool>) -> String {
    if !enabled.unwrap_or(true) {
        return String::new();
    }
    let mut units = 0;
    filename
        .chars()
        .take_while(|character| {
            units += character.len_utf16();
            units <= 1024
        })
        .collect()
}

#[cfg_attr(not(target_os = "android"), allow(unused_mut))]
#[tauri::command]
#[allow(clippy::too_many_arguments)] // Tauri injects the command state parameters individually.
pub async fn cmd_upload_file(
    path: String,
    folder_id: Option<i64>,
    transfer_id: Option<String>,
    protection_mode: Option<String>,
    prompt_token: Option<u64>,
    protect_metadata: Option<bool>,
    video_upload_mode: Option<String>,
    video_filename_caption: Option<bool>,
    app_handle: tauri::AppHandle,
    state: State<'_, TelegramState>,
    bw_state: State<'_, Arc<BandwidthManager>>,
    net_config: State<'_, std::sync::Arc<NetworkConfig>>,
    crypto_state: State<'_, crate::crypto::state::CryptoState>,
    db_pool: State<'_, DbConnection>,
    owner_id: Option<String>,
) -> Result<String, String> {
    validate_optional_transfer_id(transfer_id.as_deref())?;
    upload_local_file(
        path,
        folder_id,
        transfer_id,
        protection_mode,
        prompt_token,
        protect_metadata,
        video_upload_mode,
        video_filename_caption,
        None,
        app_handle,
        state,
        bw_state,
        net_config,
        crypto_state,
        db_pool,
        owner_id,
    )
    .await
}

/// Which speed limits an upload is held to.
fn upload_direction(from_sync: bool) -> crate::traffic::Direction {
    if from_sync {
        crate::traffic::Direction::Backup
    } else {
        crate::traffic::Direction::Upload
    }
}

/// Upload a local file. `sync_path` is set by Folder Sync: the file's path
/// inside its mapped folder, kept in a protected file's encrypted metadata.
#[allow(clippy::too_many_arguments)] // The upload command's inputs plus the sync path.
pub(crate) async fn upload_local_file(
    path: String,
    folder_id: Option<i64>,
    transfer_id: Option<String>,
    protection_mode: Option<String>,
    prompt_token: Option<u64>,
    protect_metadata: Option<bool>,
    video_upload_mode: Option<String>,
    video_filename_caption: Option<bool>,
    sync_path: Option<String>,
    app_handle: tauri::AppHandle,
    state: State<'_, TelegramState>,
    bw_state: State<'_, Arc<BandwidthManager>>,
    net_config: State<'_, std::sync::Arc<NetworkConfig>>,
    crypto_state: State<'_, crate::crypto::state::CryptoState>,
    db_pool: State<'_, DbConnection>,
    owner_id: Option<String>,
) -> Result<String, String> {
    validate_optional_transfer_id(transfer_id.as_deref())?;
    let account = capture_transfer_account(
        &app_handle,
        transfer_id.as_deref().unwrap_or_default(),
        owner_id.as_deref(),
    )
    .await?;
    crate::workspace::with_operation_account(
        &account,
        cmd_upload_file_owned(
            path,
            folder_id,
            transfer_id,
            protection_mode,
            prompt_token,
            protect_metadata,
            video_upload_mode,
            video_filename_caption,
            sync_path,
            app_handle,
            state,
            bw_state,
            net_config,
            crypto_state,
            db_pool,
        ),
    )
    .await
}

#[cfg_attr(not(target_os = "android"), allow(unused_mut))]
#[allow(clippy::too_many_arguments)] // Mirrors the Tauri endpoint inside its captured account scope.
pub(super) async fn cmd_upload_file_owned(
    mut path: String,
    folder_id: Option<i64>,
    transfer_id: Option<String>,
    protection_mode: Option<String>,
    prompt_token: Option<u64>,
    protect_metadata: Option<bool>,
    video_upload_mode: Option<String>,
    video_filename_caption: Option<bool>,
    sync_path: Option<String>,
    app_handle: tauri::AppHandle,
    state: State<'_, TelegramState>,
    bw_state: State<'_, Arc<BandwidthManager>>,
    net_config: State<'_, std::sync::Arc<NetworkConfig>>,
    crypto_state: State<'_, crate::crypto::state::CryptoState>,
    db_pool: State<'_, DbConnection>,
) -> Result<String, String> {
    let mut temp_cache_path: Option<String> = None;

    // Strict JNI Interception Guard for Android URI Schemes
    #[cfg(target_os = "android")]
    {
        if path.contains("content://") || path.contains("msf:") || path.contains("msf%") {
            match copy_to_android_cache(&path) {
                Ok(cached_path) => {
                    log::info!(
                        "JNI STRICT GUARD: Intercepted raw URI. Overwriting path: {} -> {}",
                        path,
                        cached_path
                    );
                    temp_cache_path = Some(cached_path.clone());
                    path = cached_path;
                }
                Err(err) => {
                    return Err(format!(
                        "JNI STRICT GUARD FAILURE: Failed to copy raw URI {} to android cache: {}",
                        path, err
                    ));
                }
            }
        }
    }

    let result = cmd_upload_file_inner(
        path.clone(),
        folder_id,
        transfer_id,
        protection_mode,
        prompt_token,
        protect_metadata,
        video_upload_mode,
        video_filename_caption,
        sync_path,
        None,
        app_handle,
        state,
        bw_state,
        net_config,
        crypto_state,
        db_pool,
    )
    .await;

    if let Some(ref cache_path) = temp_cache_path {
        let _ = tokio::fs::remove_file(cache_path).await;
        log::info!("Removed temporary upload cache file: {}", cache_path);
    }

    result
}

#[allow(clippy::too_many_arguments)] // Mirrors the public Tauri command after URI normalization.
pub(super) async fn cmd_upload_file_inner(
    path: String,
    folder_id: Option<i64>,
    transfer_id: Option<String>,
    protection_mode: Option<String>,
    prompt_token: Option<u64>,
    protect_metadata: Option<bool>,
    video_upload_mode: Option<String>,
    video_filename_caption: Option<bool>,
    sync_path: Option<String>,
    admitted_upload: Option<BandwidthReservation>,
    app_handle: tauri::AppHandle,
    state: State<'_, TelegramState>,
    bw_state: State<'_, Arc<BandwidthManager>>,
    net_config: State<'_, std::sync::Arc<NetworkConfig>>,
    crypto_state: State<'_, crate::crypto::state::CryptoState>,
    db_pool: State<'_, DbConnection>,
) -> Result<String, String> {
    let transfer_account = capture_transfer_account(
        &app_handle,
        transfer_id.as_deref().unwrap_or_default(),
        None,
    )
    .await?;

    let plaintext_size = tokio::fs::metadata(&path)
        .await
        .map_err(|e| e.to_string())?
        .len();
    let protection_mode = UploadProtectionMode::parse(protection_mode.as_deref())?;
    let video_upload_mode = VideoUploadMode::parse(video_upload_mode.as_deref())?;
    let is_encrypted = protection_mode != UploadProtectionMode::Standard;
    if plaintext_size == 0 && !is_encrypted {
        return Err(policy::EMPTY_FILE_MESSAGE.to_string());
    }

    // Refuse before the file is read or encrypted, not after Telegram does.
    let size_limit = policy::telegram_max_file_size(transfer_account.is_premium());
    if plaintext_size > size_limit {
        return Err(policy::file_limit_message(size_limit));
    }

    // --- Encrypted upload path ---
    if is_encrypted {
        if !crypto_state.get_features().upload_enabled {
            return Err(
                "[ENCRYPTION_BLOCKED] Encrypted uploads are temporarily disabled while the corrected envelope and persistent vault are being completed. The file was not uploaded."
                    .to_string(),
            );
        }
        transfer_account.validate()?;
        return cmd_upload_file_encrypted(
            path,
            folder_id,
            transfer_id,
            app_handle,
            state,
            bw_state,
            net_config,
            crypto_state,
            db_pool,
            plaintext_size,
            protection_mode,
            prompt_token,
            protect_metadata.unwrap_or(true),
            sync_path,
            admitted_upload,
        )
        .await;
    }

    // --- Standard upload path (unchanged) ---
    let size = plaintext_size;
    let file_name = std::path::Path::new(&path)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "file".to_string());
    // Inspect metadata before reserving transfer quota so a malformed video
    // cannot strand a bandwidth reservation.
    let tid = transfer_id.unwrap_or_default();
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let (_cancellation, mut cancel_rx) = UploadCancellation::register(&tid);
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    if state.cancelled_transfers.read().await.contains(&tid) {
        state.cancelled_transfers.write().await.remove(&tid);
        return Err("Transfer cancelled".into());
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let video_metadata = prepare_video_upload_metadata(
        &path,
        &file_name,
        video_upload_mode,
        &transfer_account,
        &mut cancel_rx,
        app_handle.path().resource_dir().ok(),
        bw_state.inner().clone(),
    )
    .await?;
    #[cfg(any(target_os = "android", target_os = "ios"))]
    let video_metadata =
        prepare_video_upload_metadata(&path, &file_name, video_upload_mode).await?;
    let video_caption = video_filename_caption_text(&file_name, video_filename_caption);
    let mut upload_reservation = match admitted_upload {
        Some(mut hold) => {
            hold.resize(size)?;
            hold
        }
        None => BandwidthReservation::upload(bw_state.inner().clone(), size)?,
    };

    let client_opt = { state.client.lock().await.clone() };
    // The native E2E driver's Telegram keeps what the production reader sends.
    #[cfg(feature = "native-e2e")]
    if client_opt.is_none() && fixture_active() {
        let (reader, _) =
            ProgressReader::with_counter(&path, Arc::new(std::sync::atomic::AtomicU64::new(0)))
                .await?;
        let mut reader = reader.hashing();
        let mut bytes = Vec::new();
        tokio::io::AsyncReadExt::read_to_end(&mut reader, &mut bytes)
            .await
            .map_err(|error| error.to_string())?;
        let sent = fixture_telegram::store(folder_id, bytes)
            .ok_or_else(|| "The Telegram fixture is not enabled".to_string())?;
        upload_reservation.commit();
        if let Some(hash) = reader.content_hash(size) {
            remember_content_hash(
                &transfer_account,
                db_pool.inner().clone(),
                folder_id,
                sent,
                hash,
            )
            .await;
        }
        return Ok(sent.to_string());
    }
    #[cfg(debug_assertions)]
    if client_opt.is_none() && !upload_publication::queued() {
        log::info!("[MOCK] Uploaded file {} to {:?}", path, folder_id);
        return Ok("Mock upload successful".to_string());
    }
    let client = client_opt.ok_or_else(|| "Client not connected".to_string())?;
    transfer_account.validate_client(&client).await?;

    // Emit start progress
    if !tid.is_empty() {
        let _ = app_handle.emit(
            "upload-progress",
            ProgressPayload {
                id: tid.clone(),
                percent: 0,
                uploaded_bytes: 0,
                total_bytes: size,
                speed_bytes_per_sec: 0,
            },
        );
    }

    // A large upload continues an earlier attempt for the same unchanged file.
    let source_path = std::path::Path::new(&path);
    let resumable = if size > RESUMABLE_FROM_BYTES {
        Some(ResumableUpload::new(
            &transfer_account,
            session_key(folder_id, source_path, "plain"),
            SourceFingerprint::of(source_path).await?,
        ))
    } else {
        None
    };

    let bytes_counter = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let _progress = spawn_upload_progress(
        &app_handle,
        state.cancelled_transfers.clone(),
        &tid,
        size,
        bytes_counter.clone(),
    );

    // Check cancellation before starting
    if state.cancelled_transfers.read().await.contains(&tid) {
        state.cancelled_transfers.write().await.remove(&tid);
        return Err("Transfer cancelled".to_string());
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    let (_cancellation, mut cancel_rx) = UploadCancellation::register(&tid);

    let peer = resolve_peer(&client, folder_id, &state.peer_cache).await?;

    let max_retries = net_config.retry_attempts();
    let base_ms = net_config.retry_base_backoff_ms();
    let max_ms = net_config.retry_max_backoff_ms();
    let respect_flood = net_config.should_respect_flood_wait();
    let mut restarted = false;
    // One identity for every retry of this logical upload (Telegram deduplicates on it).
    let publication_id = upload_publication::new_upload_id();

    loop {
        bytes_counter.store(0, std::sync::atomic::Ordering::Relaxed);
        let (reader, file_size) =
            ProgressReader::with_counter(&path, bytes_counter.clone()).await?;
        let mut reader = reader.hashing();
        if file_size != size {
            return Err("Source file size changed before the upload started".to_string());
        }
        let (uploaded_file, resumed) = match send_upload_stream(
            &client,
            resumable.as_ref(),
            &mut reader,
            size,
            file_name.clone(),
            None,
            &mut cancel_rx,
            crate::traffic::Traffic {
                network: net_config.inner().clone(),
                account: transfer_account.clone(),
                direction: upload_direction(sync_path.is_some()),
            },
        )
        .await?
        {
            SentParts::Done { file, resumed } => (file, resumed),
            SentParts::Restart if !restarted => {
                restarted = true;
                continue;
            }
            SentParts::Restart => {
                return Err("The upload could not be restarted cleanly; try again".to_string())
            }
            SentParts::Cancelled => {
                log::info!("Aborting upload task for transfer ID: {}", tid);
                state.cancelled_transfers.write().await.remove(&tid);
                return Err("Transfer cancelled".to_string());
            }
        };

        let (media, caption) = (
            upload_publication::document(uploaded_file.clone(), None),
            // Folder sync finds a file by the relative path in its caption.
            sync_path.clone().unwrap_or_default(),
        );
        #[cfg(any(target_os = "android", target_os = "ios"))]
        let (media, caption) = match video_metadata.as_ref() {
            Some(video) => (
                upload_publication::document(
                    uploaded_file.clone(),
                    Some((
                        video.mime_type,
                        Attribute::Video {
                            round_message: false,
                            supports_streaming: true,
                            duration: video.duration,
                            w: video.width,
                            h: video.height,
                        },
                    )),
                ),
                video_caption.clone(),
            ),
            None => (media, caption),
        };

        let mut last_err = String::new();
        for attempt in 0..=max_retries {
            transfer_account.validate()?;
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            let publication = if let Some(video) = video_metadata.as_ref() {
                crate::desktop_video_upload::publish(
                    video,
                    uploaded_file.clone(),
                    video_caption.clone(),
                    &crate::desktop_video_upload::TelegramTransport {
                        client: &client,
                        peer: &peer,
                    },
                    &transfer_account,
                    bw_state.inner().clone(),
                    net_config.inner().clone(),
                    &mut cancel_rx,
                )
                .await
            } else {
                upload_publication::scoped(
                    publication_id,
                    upload_publication::send(&client, &peer, media.clone(), caption.clone()),
                )
                .await
            }
            .map(upload_publication::MessageId);
            #[cfg(any(target_os = "android", target_os = "ios"))]
            let publication = upload_publication::scoped(
                publication_id,
                upload_publication::send(&client, &peer, media.clone(), caption.clone()),
            )
            .await
            .map(upload_publication::MessageId);
            match publication {
                Ok(sent) => {
                    crate::file_inventory::changed(&transfer_account, folder_id, &[])?;
                    upload_reservation.commit();
                    let message_id = sent.id();
                    if let Some(hash) = reader.content_hash(size) {
                        remember_content_hash(
                            &transfer_account,
                            db_pool.inner().clone(),
                            folder_id,
                            message_id,
                            hash,
                        )
                        .await;
                    }
                    if let Some(resumable) = &resumable {
                        // Published: there is nothing left to continue.
                        if let Err(error) = resumable.discard().await {
                            log::warn!("Could not clear finished upload progress: {error}");
                        }
                    }
                    if !tid.is_empty() {
                        let _ = app_handle.emit(
                            "upload-progress",
                            ProgressPayload {
                                id: tid.clone(),
                                percent: 100,
                                uploaded_bytes: size,
                                total_bytes: size,
                                speed_bytes_per_sec: 0,
                            },
                        );
                    }
                    return Ok(message_id.to_string());
                }
                Err(err) => {
                    #[cfg(not(any(target_os = "android", target_os = "ios")))]
                    if err == "Transfer cancelled"
                        || err.starts_with("ACCOUNT_CHANGED")
                        || err.starts_with("[VIDEO_SOURCE_CHANGED]")
                    {
                        return Err(err);
                    }
                    log::warn!(
                        "send_message attempt {}/{}: {}",
                        attempt + 1,
                        max_retries + 1,
                        err
                    );
                    if parts_unusable(&err) {
                        // Repeating the request cannot bring the parts back.
                        last_err = err;
                        break;
                    }
                    if respect_flood && err.starts_with("FLOOD_WAIT_") {
                        if let Ok(secs) = err.trim_start_matches("FLOOD_WAIT_").parse::<u64>() {
                            let wait = secs.min(300);
                            log::info!("Respecting FLOOD_WAIT: sleeping {}s", wait);
                            wait_for_telegram_cooldown(&app_handle, "Upload", wait).await;
                            last_err = err;
                            continue;
                        }
                    }
                    last_err = err;
                    if attempt < max_retries {
                        let delay = backoff_ms(attempt, base_ms, max_ms);
                        log::info!("Retrying in {}ms...", delay);
                        tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
                    }
                }
            }
        }

        if parts_unusable(&last_err) {
            if let Some(resumable) = &resumable {
                resumable.discard().await?;
            }
            // Telegram no longer holds what an earlier attempt sent.
            let can_restart = resumed
                || (cfg!(not(any(target_os = "android", target_os = "ios")))
                    && video_metadata.is_some());
            if can_restart && !restarted {
                restarted = true;
                continue;
            }
        }
        return Err(format!(
            "Upload failed after {} attempts: {}",
            max_retries + 1,
            last_err
        ));
    }
}

/// Build the production vault slot for a TDENC2 upload.
pub(crate) fn vault_encryption_slot(
    wrapping_key: &SecretKey,
    file_uuid: &[u8; 16],
    dek: &SecretKey,
) -> Result<KeySlotEntry, String> {
    let ctx = KeySlotContext {
        file_uuid,
        format_version: policy::FORMAT_VERSION,
    };
    let salt = random::random_salt();
    let slot_kind = policy::SlotKind::Vault as u8;
    let slot_id = 0;
    let file_wrapping_key =
        kdf::derive_file_wrapping_key(wrapping_key, file_uuid, &salt, slot_kind, slot_id)
            .map_err(|e| format!("Failed to derive file wrapping key: {}", e))?;
    let (wrapped_dek, wrap_nonce) = wrap_dek(
        &ctx,
        dek,
        &file_wrapping_key,
        slot_kind,
        slot_id,
        policy::KdfAlgorithm::HkdfSha256 as u16,
        0,
        0,
        0,
        &salt,
    )
    .map_err(|e| format!("Failed to wrap DEK: {}", e))?;
    Ok(KeySlotEntry {
        kind: slot_kind,
        slot_id,
        kdf_algorithm: policy::KdfAlgorithm::HkdfSha256 as u16,
        argon2_memory_kib: 0,
        argon2_iterations: 0,
        argon2_parallelism: 0,
        salt,
        wrap_nonce,
        wrapped_dek,
    })
}

/// Encrypted upload path: wraps the file with EncryptingReader, uploads TDENC2 bytes.
#[allow(clippy::too_many_arguments)] // Carries the same state bundle as the upload command.
pub(super) async fn cmd_upload_file_encrypted(
    path: String,
    folder_id: Option<i64>,
    transfer_id: Option<String>,
    app_handle: tauri::AppHandle,
    state: State<'_, TelegramState>,
    bw_state: State<'_, Arc<BandwidthManager>>,
    net_config: State<'_, std::sync::Arc<NetworkConfig>>,
    crypto_state: State<'_, crate::crypto::state::CryptoState>,
    db_pool: State<'_, DbConnection>,
    plaintext_size: u64,
    protection_mode: UploadProtectionMode,
    prompt_token: Option<u64>,
    protect_metadata: bool,
    sync_path: Option<String>,
    mut admitted_upload: Option<BandwidthReservation>,
) -> Result<String, String> {
    let transfer_account = capture_transfer_account(
        &app_handle,
        transfer_id.as_deref().unwrap_or_default(),
        None,
    )
    .await?;

    let vault_credential = if protection_mode.needs_vault() {
        Some(crypto_state.current_credential().map_err(|_| {
            "[VAULT_LOCKED] Unlock the vault before starting this upload".to_string()
        })?)
    } else {
        None
    };
    let vault_session = vault_credential.as_ref().map(|(id, _)| *id);
    let vault_wrapping_key = vault_credential.map(|(_, key)| key);
    let prompt_secret = if protection_mode.needs_passphrase() {
        let token = prompt_token.ok_or_else(|| {
            "[KEY_REQUIRED] Enter a file passphrase before starting this upload".to_string()
        })?;
        Some(
            crypto_state
                .consume_prompt_secret(token)
                .map_err(|error| error.to_string())?,
        )
    } else {
        None
    };

    // The protected original name and MIME type, and for Folder Sync the
    // file's path inside its mapped folder.
    let metadata_plaintext =
        protected_metadata_bytes(&path, protect_metadata, sync_path.as_deref())?;

    // A large upload continues an earlier attempt for the same unchanged file.
    let source_path = std::path::Path::new(&path);
    let resumable = if plaintext_size > RESUMABLE_FROM_BYTES {
        Some(ResumableUpload::new(
            &transfer_account,
            session_key(
                folder_id,
                source_path,
                &format!(
                    "protected:{}:{protect_metadata}",
                    protection_mode.registry_name()
                ),
            ),
            SourceFingerprint::of(source_path).await?,
        ))
    } else {
        None
    };

    let tid = transfer_id.unwrap_or_default();

    let client_opt = { state.client.lock().await.clone() };
    #[cfg(debug_assertions)]
    if client_opt.is_none() && !upload_publication::queued() {
        log::info!("[MOCK] Uploaded encrypted file {} to {:?}", path, folder_id);
        return Ok("Mock encrypted upload successful".to_string());
    }
    let client = client_opt.ok_or_else(|| "Client not connected".to_string())?;
    transfer_account.validate_client(&client).await?;

    // Emit start progress (based on plaintext size for user familiarity)
    if !tid.is_empty() {
        let _ = app_handle.emit(
            "upload-progress",
            ProgressPayload {
                id: tid.clone(),
                percent: 0,
                uploaded_bytes: 0,
                total_bytes: plaintext_size,
                speed_bytes_per_sec: 0,
            },
        );
    }

    let bytes_counter = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let _progress = spawn_upload_progress(
        &app_handle,
        state.cancelled_transfers.clone(),
        &tid,
        plaintext_size,
        bytes_counter.clone(),
    );

    // Check cancellation before starting
    if state.cancelled_transfers.read().await.contains(&tid) {
        state.cancelled_transfers.write().await.remove(&tid);
        return Err("Transfer cancelled".to_string());
    }
    let (_cancellation, mut cancel_rx) = UploadCancellation::register(&tid);

    let peer = resolve_peer(&client, folder_id, &state.peer_cache).await?;

    let max_retries = net_config.retry_attempts();
    let base_ms = net_config.retry_base_backoff_ms();
    let max_ms = net_config.retry_max_backoff_ms();
    let respect_flood = net_config.should_respect_flood_wait();
    let mut restarted = false;

    loop {
        // The envelope an interrupted attempt began is continued only when it
        // is exactly the envelope this upload would create. Keys are never
        // reused for different content.
        let recorded_header = match &resumable {
            Some(resumable) => resumable
                .session()
                .await?
                .and_then(|session| session.envelope_header_bytes()),
            None => None,
        };
        bytes_counter.store(0, std::sync::atomic::Ordering::Relaxed);
        let (reader, observed_plaintext_size) =
            ProgressReader::with_counter(&path, bytes_counter.clone()).await?;
        if observed_plaintext_size != plaintext_size {
            return Err("Source file size changed before encryption started".to_string());
        }
        let ProtectedUploadStream {
            reader: mut encrypting_reader,
            header: header_bytes_for_registry,
            file_uuid,
            remote_name,
            ciphertext_size,
            continued,
        } = protected_upload_stream_off_worker(
            reader,
            plaintext_size,
            protection_mode.registry_name(),
            vault_wrapping_key.as_ref(),
            prompt_secret.as_ref(),
            metadata_plaintext.clone(),
            recorded_header.as_deref(),
        )
        .await?;
        transfer_account.validate()?;
        if let Some(session) = vault_session {
            crypto_state
                .with_current_session(session, || ())
                .map_err(|_| {
                    "[VAULT_LOCKED] Upload credential changed during preparation".to_string()
                })?;
        }
        if state.cancelled_transfers.read().await.contains(&tid) {
            return Err("Transfer cancelled".to_string());
        }
        if recorded_header.is_some() && !continued {
            if let Some(resumable) = &resumable {
                resumable.discard().await?;
            }
        }

        // RAII reservation prevents quota leaks on every error and cancellation path.
        let mut bandwidth_reservation = match admitted_upload.take() {
            Some(mut hold) => {
                hold.resize(ciphertext_size)?;
                hold
            }
            None => BandwidthReservation::upload(bw_state.inner().clone(), ciphertext_size)?,
        };

        let (uploaded_file, resumed) = match send_upload_stream(
            &client,
            resumable.as_ref(),
            &mut encrypting_reader,
            ciphertext_size,
            remote_name.clone(),
            Some(&header_bytes_for_registry),
            &mut cancel_rx,
            crate::traffic::Traffic {
                network: net_config.inner().clone(),
                account: transfer_account.clone(),
                direction: upload_direction(sync_path.is_some()),
            },
        )
        .await?
        {
            SentParts::Done { file, resumed } => (file, resumed),
            SentParts::Restart if !restarted => {
                restarted = true;
                continue;
            }
            SentParts::Restart => {
                return Err("The upload could not be restarted cleanly; try again".to_string())
            }
            SentParts::Cancelled => {
                log::info!("Aborting encrypted upload for transfer ID: {}", tid);
                state.cancelled_transfers.write().await.remove(&tid);
                return Err("Transfer cancelled".to_string());
            }
        };

        let media = upload_publication::document(uploaded_file, None);

        let mut last_err = String::new();
        for attempt in 0..=max_retries {
            transfer_account.validate()?;
            match upload_publication::send(&client, &peer, media.clone(), "TDENC2".to_owned()).await
            {
                Ok(sent_id) => {
                    crate::file_inventory::changed(&transfer_account, folder_id, &[])?;
                    bandwidth_reservation.commit();
                    if let Some(resumable) = &resumable {
                        // Published: there is nothing left to continue.
                        if let Err(error) = resumable.discard().await {
                            log::warn!("Could not clear finished upload progress: {error}");
                        }
                    }
                    if !tid.is_empty() {
                        let _ = app_handle.emit(
                            "upload-progress",
                            ProgressPayload {
                                id: tid.clone(),
                                percent: 100,
                                uploaded_bytes: plaintext_size,
                                total_bytes: plaintext_size,
                                speed_bytes_per_sec: 0,
                            },
                        );
                    }
                    let record = if upload_publication::replaying()
                        || (restarted && upload_publication::queued())
                    {
                        Box::pin(recovered_upload_envelope(
                            &transfer_account,
                            &client,
                            &peer,
                            folder_id,
                            sent_id,
                        ))
                        .await
                    } else {
                        let folder_key = folder_id
                            .map(|id| id.to_string())
                            .unwrap_or_else(|| "home".to_string());
                        let header_sha256 = Sha256::digest(&header_bytes_for_registry).to_vec();
                        Ok(EncryptedFileRecord {
                            folder_key,
                            message_id: sent_id,
                            file_uuid: file_uuid.to_vec(),
                            envelope_version: policy::FORMAT_VERSION,
                            cipher_suite: policy::CIPHER_SUITE_XCHACHA20_POLY1305,
                            ciphertext_size,
                            plaintext_size: Some(plaintext_size),
                            remote_name: remote_name.clone(),
                            key_profile_id: Some(protection_mode.registry_name().to_string()),
                            protection_mode: protection_mode.registry_name().to_string(),
                            metadata_protected: protect_metadata,
                            header_blob: Some(header_bytes_for_registry.clone()),
                            header_sha256: Some(header_sha256),
                            record_state: EncryptedFileState::Active,
                            reconciliation_state: "ok".to_string(),
                            created_at: crate::app_time::unix_seconds(),
                            last_verified_at: None,
                        })
                    };
                    let registry_result = match record {
                        Ok(record) => {
                            crate::db::with_connection(db_pool.inner().clone(), move |connection| {
                                upsert_encrypted_file(connection, &record)
                                    .map_err(|error| error.to_string())
                            })
                            .await
                        }
                        Err(error) => Err(error),
                    };
                    if let Err(error) = registry_result {
                        log::error!(
                            "Encrypted upload {} succeeded as message {}, but registry reconciliation is required: {}",
                            remote_name,
                            sent_id,
                            error
                        );
                    }
                    return Ok(sent_id.to_string());
                }
                Err(err) => {
                    log::warn!(
                        "send_message attempt {}/{}: {}",
                        attempt + 1,
                        max_retries + 1,
                        err
                    );
                    if parts_unusable(&err) {
                        // Repeating the request cannot bring the parts back.
                        last_err = err;
                        break;
                    }
                    if respect_flood && err.starts_with("FLOOD_WAIT_") {
                        if let Ok(secs) = err.trim_start_matches("FLOOD_WAIT_").parse::<u64>() {
                            let wait = secs.min(300);
                            wait_for_telegram_cooldown(&app_handle, "Protected upload", wait).await;
                            last_err = err;
                            continue;
                        }
                    }
                    last_err = err;
                    if attempt < max_retries {
                        let delay = backoff_ms(attempt, base_ms, max_ms);
                        tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
                    }
                }
            }
        }

        if parts_unusable(&last_err) {
            // Discarding the record also retires this envelope: the next
            // attempt encrypts under new keys.
            if let Some(resumable) = &resumable {
                resumable.discard().await?;
            }
            if resumed && !restarted {
                restarted = true;
                continue;
            }
        }
        return Err(format!(
            "Encrypted upload failed after {} attempts: {}",
            max_retries + 1,
            last_err
        ));
    }
}

#[tauri::command]
#[allow(clippy::too_many_arguments)] // Tauri command dependency injection is intentionally explicit.
pub async fn initiate_upload(
    path: String,
    folder_id: Option<i64>,
    transfer_id: Option<String>,
    protection_mode: Option<String>,
    prompt_token: Option<u64>,
    protect_metadata: Option<bool>,
    video_upload_mode: Option<String>,
    video_filename_caption: Option<bool>,
    app_handle: tauri::AppHandle,
    state: State<'_, TelegramState>,
    bw_state: State<'_, Arc<BandwidthManager>>,
    net_config: State<'_, std::sync::Arc<NetworkConfig>>,
    crypto_state: State<'_, crate::crypto::state::CryptoState>,
    db_pool: State<'_, DbConnection>,
    owner_id: Option<String>,
) -> Result<String, String> {
    validate_optional_transfer_id(transfer_id.as_deref())?;
    crate::upload_service::start_foreground_service();
    cmd_upload_file(
        path,
        folder_id,
        transfer_id,
        protection_mode,
        prompt_token,
        protect_metadata,
        video_upload_mode,
        video_filename_caption,
        app_handle,
        state,
        bw_state,
        net_config,
        crypto_state,
        db_pool,
        owner_id,
    )
    .await
}

pub(super) async fn capture_transfer_account(
    app: &tauri::AppHandle,
    transfer_id: &str,
    expected: Option<&str>,
) -> Result<crate::workspace::AccountGuard, String> {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let account = crate::transfer_engine::capture_job_account(app, transfer_id).await?;
    #[cfg(any(target_os = "android", target_os = "ios"))]
    let account = {
        let _ = transfer_id;
        file_mutation_account(app, expected)?
    };
    if expected.is_some_and(|owner| owner != account.owner.to_string()) {
        return Err("ACCOUNT_CHANGED: The transfer belongs to a different account".into());
    }
    account.validate()?;
    Ok(account)
}

pub(super) fn file_mutation_account(
    app: &tauri::AppHandle,
    expected: Option<&str>,
) -> Result<crate::workspace::AccountGuard, String> {
    if let Some(account) = crate::workspace::operation_account()? {
        if expected.is_some_and(|owner| owner != account.owner.to_string()) {
            return Err(
                "ACCOUNT_CHANGED: The file operation belongs to a different account".into(),
            );
        }
        return Ok(account);
    }
    let root = app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?;
    crate::workspace::AccountGuard::open(&root, expected)
}
