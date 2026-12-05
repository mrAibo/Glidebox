use super::*;

#[derive(Debug, Clone, serde::Deserialize)]
pub struct DownloadFileRequest {
    #[serde(default)]
    pub owner_id: Option<String>,
    #[serde(default)]
    pub collision_policy: DownloadCollisionPolicy,
    pub message_id: i32,
    pub save_path: String,
    pub folder_id: Option<i64>,
    pub transfer_id: Option<String>,
    pub prompt_token: Option<u64>,
}

#[tauri::command]
pub async fn cmd_download_file(
    req: DownloadFileRequest,
    app_handle: tauri::AppHandle,
    state: State<'_, TelegramState>,
    bw_state: State<'_, Arc<BandwidthManager>>,
    net_config: State<'_, std::sync::Arc<NetworkConfig>>,
    crypto_state: State<'_, crate::crypto::state::CryptoState>,
    db_pool: State<'_, DbConnection>,
) -> Result<String, String> {
    validate_optional_transfer_id(req.transfer_id.as_deref())?;
    let account = capture_transfer_account(
        &app_handle,
        req.transfer_id.as_deref().unwrap_or_default(),
        req.owner_id.as_deref(),
    )
    .await?;
    crate::workspace::with_operation_account(
        &account,
        cmd_download_file_owned(
            req,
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

pub(super) async fn cmd_download_file_owned(
    req: DownloadFileRequest,
    app_handle: tauri::AppHandle,
    state: State<'_, TelegramState>,
    bw_state: State<'_, Arc<BandwidthManager>>,
    net_config: State<'_, std::sync::Arc<NetworkConfig>>,
    crypto_state: State<'_, crate::crypto::state::CryptoState>,
    db_pool: State<'_, DbConnection>,
) -> Result<String, String> {
    let transfer_account = capture_transfer_account(
        &app_handle,
        req.transfer_id.as_deref().unwrap_or_default(),
        req.owner_id.as_deref(),
    )
    .await?;
    let envelope_account = transfer_account.clone();
    let publish_account = Some(transfer_account.clone());

    let tid = req.transfer_id.unwrap_or_default();
    let save_path = req.save_path;
    let folder_id = req.folder_id;
    let message_id = req.message_id;
    let prompt_token = req.prompt_token;
    let collision_policy = req.collision_policy;

    #[cfg(target_os = "android")]
    let (actual_save_path, android_file_name) = {
        use tauri::Manager;
        let cache_dir = app_handle
            .path()
            .app_cache_dir()
            .map_err(|e| format!("Failed to get cache dir: {}", e))?;
        if !cache_dir.exists() {
            let _ = std::fs::create_dir_all(&cache_dir);
        }
        // Android: save_path may be a content:// URI. Try to extract a clean filename.
        let raw = std::path::Path::new(&save_path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("download.bin");
        // URL-decode in case the path came from a content:// URI (e.g. primary%2Fmyfile.pdf)
        let decoded = url_decode(raw).trim_end_matches('/').to_string();
        // If the decoded value still looks like a URI path, take only the last segment
        let clean_name = std::path::Path::new(&decoded)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&decoded)
            .to_string();
        let file_name = if clean_name.is_empty() {
            "download.bin".to_string()
        } else {
            clean_name
        };
        let cache_path = cache_dir
            .join(format!("{}.download", uuid::Uuid::new_v4()))
            .to_string_lossy()
            .to_string();
        log::info!(
            "Android download: save_path='{}', extracted filename='{}', cache='{}'",
            save_path,
            file_name,
            cache_path
        );
        (cache_path, file_name)
    };

    #[cfg(not(target_os = "android"))]
    let actual_save_path = save_path.clone();
    #[cfg(target_os = "android")]
    let encrypted_android_file_name = Some(android_file_name.clone());
    #[cfg(not(target_os = "android"))]
    let encrypted_android_file_name: Option<String> = None;

    if let Some(skipped) = skip_existing_download(
        std::path::PathBuf::from(&actual_save_path),
        collision_policy,
        publish_account.clone(),
    )
    .await?
    {
        return skipped.response();
    }

    let client_opt = { state.client.lock().await.clone() };
    #[cfg(debug_assertions)]
    if client_opt.is_none() {
        log::info!(
            "[MOCK] Downloaded message {} from {:?} to {}",
            message_id,
            folder_id,
            actual_save_path
        );
        let destination = std::path::PathBuf::from(&actual_save_path);
        let partial = download_partial_path(&destination)?;
        let mut file = create_private_partial_file(&partial)?;
        let mut guard = PartialFileGuard::new(partial.clone());
        std::io::Write::write_all(&mut file, b"Mock Content").map_err(|error| error.to_string())?;
        file.sync_all().map_err(|error| error.to_string())?;
        drop(file);
        transfer_account.validate()?;
        let publication =
            publish_download_file(partial, destination, collision_policy, publish_account).await?;
        if publication.outcome == DownloadOutcome::Saved {
            guard.disarm();
        }
        return publication.response();
    }
    let client = client_opt.ok_or_else(|| "Client not connected".to_string())?;
    transfer_account.validate_client(&client).await?;

    envelope_account.validate()?;
    let peer = resolve_peer(&client, folder_id, &state.peer_cache).await?;
    envelope_account.validate()?;
    let messages = client
        .get_messages_by_id(&peer, &[message_id])
        .await
        .map_err(|e| e.to_string())?;
    envelope_account.validate()?;
    let msg = messages
        .into_iter()
        .flatten()
        .next()
        .ok_or_else(|| "Message not found".to_string())?;
    let media = msg
        .media()
        .ok_or_else(|| "No media in message".to_string())?;
    let encrypted_mode = resolve_remote_envelope(
        &envelope_account,
        &client,
        folder_id,
        message_id,
        &media,
        msg.text(),
    )
    .await?
    .map(|record| record.protection_mode);

    if let Some(protection_mode) = encrypted_mode.as_deref() {
        if !crypto_state.get_features().read_enabled {
            return Err(
                "[ENCRYPTION_EXPERIMENTAL_UNSUPPORTED] This file uses the quarantined experimental encryption format. Its ciphertext has been preserved, but this build will not attempt unsafe decryption."
                    .to_string(),
            );
        }
        if protection_mode == "vault" && crypto_state.is_locked() {
            return Err("[VAULT_LOCKED] Unlock the vault before downloading this file".to_string());
        }
        transfer_account.validate()?;
        return cmd_download_encrypted_file(
            message_id,
            folder_id,
            actual_save_path,
            tid,
            app_handle,
            state,
            bw_state,
            net_config,
            crypto_state,
            db_pool,
            client,
            prompt_token,
            encrypted_android_file_name,
            collision_policy,
        )
        .await;
    }
    let declared_size = media_size(&media);
    let expected_file_size = (declared_size > 0).then_some(declared_size);
    let total_size = declared_size;

    let mut bandwidth_reservation =
        BandwidthReservation::download(bw_state.inner().clone(), total_size)?;

    // Emit start
    if !tid.is_empty() {
        let _ = app_handle.emit(
            "download-progress",
            ProgressPayload {
                id: tid.clone(),
                percent: 0,
                uploaded_bytes: 0,
                total_bytes: total_size,
                speed_bytes_per_sec: 0,
            },
        );
    }

    // Stream into a private sibling file. The destination remains untouched
    // until the complete payload has been flushed, synced, and verified.
    let mut download_iter = client.iter_download(&media);
    let destination = std::path::PathBuf::from(&actual_save_path);
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    tokio::fs::create_dir_all(parent)
        .await
        .map_err(|error| format!("Failed to create download directory: {error}"))?;
    let partial_path = download_partial_path(&destination)?;
    let private_file = create_private_partial_file(&partial_path)
        .map_err(|error| format!("Failed to create secure download staging file: {error}"))?;
    let mut partial_guard = PartialFileGuard::new(partial_path.clone());
    let mut file = tokio::fs::File::from_std(private_file);
    let mut downloaded: u64 = 0;
    let mut last_emit_time = std::time::Instant::now();
    let mut last_emit_bytes: u64 = 0;
    let mut chunk_retry_budget = net_config.retry_attempts();
    let mut chunks_received: i32 = 0;

    while let Some(chunk) = download_iter.next().await.transpose() {
        // Check cancellation
        if state.cancelled_transfers.read().await.contains(&tid) {
            state.cancelled_transfers.write().await.remove(&tid);
            return Err("Transfer cancelled".to_string());
        }

        let bytes = match chunk {
            Ok(b) => {
                chunk_retry_budget = net_config.retry_attempts(); // reset on success
                chunks_received += 1;
                b
            }
            Err(e) => {
                let err = map_error(&e);
                if chunk_retry_budget > 0 {
                    chunk_retry_budget -= 1;
                    log::warn!(
                        "Download chunk error (retries left: {}): {}",
                        chunk_retry_budget,
                        err
                    );
                    let delay = backoff_ms(
                        0,
                        net_config.retry_base_backoff_ms(),
                        net_config.retry_max_backoff_ms(),
                    );
                    tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
                    // The iterator is spent after an error and would report
                    // end of stream. Resume after the chunks already written.
                    download_iter = client.iter_download(&media).skip_chunks(chunks_received);
                    continue;
                }
                return Err(format!("Download chunk error: {}", err));
            }
        };
        pace_download(&net_config, &transfer_account, &state, &tid, bytes.len()).await?;
        tokio::io::AsyncWriteExt::write_all(&mut file, &bytes)
            .await
            .map_err(|error| format!("Failed to write download staging file: {error}"))?;
        downloaded += bytes.len() as u64;

        // Time-based progress emission (every 250ms)
        if !tid.is_empty() {
            let now = std::time::Instant::now();
            let dt = now.duration_since(last_emit_time).as_secs_f64();
            if dt >= 0.25 || downloaded >= total_size {
                let speed = if dt > 0.0 {
                    ((downloaded - last_emit_bytes) as f64 / dt) as u64
                } else {
                    0
                };
                let percent = if total_size > 0 {
                    ((downloaded as f64 / total_size as f64) * 100.0).min(100.0) as u8
                } else {
                    0
                };
                let _ = app_handle.emit(
                    "download-progress",
                    ProgressPayload {
                        id: tid.clone(),
                        percent,
                        uploaded_bytes: downloaded,
                        total_bytes: total_size,
                        speed_bytes_per_sec: speed,
                    },
                );
                last_emit_time = now;
                last_emit_bytes = downloaded;
            }
        }
    }

    // Explicitly flush, sync, and close the file before JNI/MediaStore copies it.
    if let Err(e) = tokio::io::AsyncWriteExt::flush(&mut file).await {
        return Err(format!("Failed to flush downloaded file: {}", e));
    }
    if let Err(e) = file.sync_all().await {
        return Err(format!("Failed to sync downloaded file: {}", e));
    }
    drop(file);

    let actual_written = tokio::fs::metadata(&partial_path)
        .await
        .map_err(|e| format!("Downloaded file missing before save: {}", e))?
        .len();
    if actual_written == 0 {
        return Err("Downloaded file was empty before saving".to_string());
    }
    if actual_written != downloaded {
        return Err(format!(
            "Downloaded file size mismatch before saving: streamed {} bytes, file has {} bytes",
            downloaded, actual_written
        ));
    }
    if let Some(expected) = expected_file_size {
        if expected > 0 && downloaded != expected {
            return Err(format!(
                "Incomplete download before saving: expected {} bytes, received {} bytes",
                expected, downloaded
            ));
        }
    }
    transfer_account.validate()?;
    let publication = publish_download_file(
        partial_path.clone(),
        destination.clone(),
        collision_policy,
        publish_account,
    )
    .await?;
    if publication.outcome == DownloadOutcome::Saved {
        partial_guard.disarm();
    }
    log::info!(
        "Download verified and published to {} ({} bytes)",
        actual_save_path,
        actual_written
    );

    // Emit completion
    if !tid.is_empty() {
        let _ = app_handle.emit(
            "download-progress",
            ProgressPayload {
                id: tid,
                percent: 100,
                uploaded_bytes: downloaded,
                total_bytes: total_size,
                speed_bytes_per_sec: 0,
            },
        );
    }

    #[cfg(target_os = "android")]
    {
        transfer_account.validate()?;
        // Copy from actual_save_path to public downloads via MediaStore JNI!
        // Use the already-decoded filename from the cache path computation above
        let file_name = &android_file_name;

        let lower_ext = std::path::Path::new(file_name)
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
            .to_lowercase();

        let mime_type = match lower_ext.as_str() {
            "jpg" | "jpeg" => "image/jpeg",
            "png" => "image/png",
            "pdf" => "application/pdf",
            "mp4" => "video/mp4",
            "mp3" => "audio/mpeg",
            "txt" => "text/plain",
            "zip" => "application/zip",
            "bin" => "application/octet-stream",
            _ => "application/octet-stream",
        };

        log::info!(
            "JNI: Copying {} from cache {} to public downloads",
            file_name,
            actual_save_path
        );

        let jni_success = {
            let mut success = false;
            let ctx = ndk_context::android_context();
            if let Ok(vm) = unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) } {
                if let Ok(mut env) = vm.attach_current_thread() {
                    if let Some(main_class) = crate::jni_cache::get_main_activity_jclass() {
                        if let Ok(j_cache_path) = env.new_string(&actual_save_path) {
                            if let Ok(j_file_name) = env.new_string(file_name) {
                                if let Ok(j_mime_type) = env.new_string(mime_type) {
                                    let call_res = env.call_static_method(
                                        &main_class,
                                        "saveFileToPublicDownloads",
                                        "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Z",
                                        &[
                                            jni::objects::JValue::from(&j_cache_path),
                                            jni::objects::JValue::from(&j_file_name),
                                            jni::objects::JValue::from(&j_mime_type),
                                        ],
                                    );

                                    match call_res {
                                        Ok(val) => {
                                            if let Ok(b) = val.z() {
                                                success = b;
                                            }
                                        }
                                        Err(e) => {
                                            log::error!(
                                                "JNI: saveFileToPublicDownloads call failed: {}",
                                                e
                                            );
                                            if env.exception_check().unwrap_or(false) {
                                                let _ = env.exception_describe();
                                                let _ = env.exception_clear();
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    } else {
                        log::error!("JNI: MainActivity class reference was NOT cached globally!");
                    }
                }
            }
            success
        };

        if !jni_success {
            // Keep the cache file as a fallback so the user's data is not lost
            log::error!(
                "JNI: Failed to copy to public downloads. Cache file preserved at: {}",
                actual_save_path
            );
            return Err("Failed to save downloaded file to public downloads folder".to_string());
        }

        // Only clean up the cache copy AFTER confirming JNI succeeded
        let _ = tokio::fs::remove_file(&actual_save_path).await;
        log::info!(
            "JNI: Successfully copied to public downloads and cleaned up cache: {}",
            actual_save_path
        );
    }

    bandwidth_reservation.commit();

    publication.response()
}

/// Download a TDENC2 file with bounded memory. Each record is authenticated
/// before its plaintext is written to an owner-only partial file.
#[allow(clippy::too_many_arguments)] // Internal transfer orchestration keeps injected state explicit.
pub(super) async fn cmd_download_encrypted_file(
    message_id: i32,
    folder_id: Option<i64>,
    save_path: String,
    tid: String,
    app_handle: tauri::AppHandle,
    state: State<'_, TelegramState>,
    bw_state: State<'_, Arc<BandwidthManager>>,
    net_config: State<'_, std::sync::Arc<NetworkConfig>>,
    crypto_state: State<'_, crate::crypto::state::CryptoState>,
    db_pool: State<'_, DbConnection>,
    client: grammers_client::Client,
    prompt_token: Option<u64>,
    _android_file_name: Option<String>,
    collision_policy: DownloadCollisionPolicy,
) -> Result<String, String> {
    let transfer_account = capture_transfer_account(&app_handle, &tid, None).await?;
    transfer_account.validate_client(&client).await?;
    let publish_account = Some(transfer_account.clone());

    let peer = resolve_peer(&client, folder_id, &state.peer_cache).await?;
    let messages = client
        .get_messages_by_id(&peer, &[message_id])
        .await
        .map_err(|e| e.to_string())?;
    let msg = messages
        .into_iter()
        .flatten()
        .next()
        .ok_or_else(|| "Message not found".to_string())?;
    let media = msg
        .media()
        .ok_or_else(|| "No media in message".to_string())?;

    let ciphertext_size = match &media {
        Media::Document(d) => d.size() as u64,
        _ => {
            return Err("Encrypted file must be a document".to_string());
        }
    };
    let remote_name = match &media {
        Media::Document(document) => document.name().to_string(),
        _ => "encrypted.tdenc".to_string(),
    };

    let mut bandwidth_reservation =
        BandwidthReservation::download(bw_state.inner().clone(), ciphertext_size)?;

    // Emit decrypting phase
    if !tid.is_empty() {
        let _ = app_handle.emit(
            "download-progress",
            ProgressPayload {
                id: tid.clone(),
                percent: 0,
                uploaded_bytes: 0,
                total_bytes: ciphertext_size,
                speed_bytes_per_sec: 0,
            },
        );
    }

    let mut download_iter = client.iter_download(&media);
    let mut downloaded_ciphertext = 0u64;
    let mut header_bytes = Vec::with_capacity(policy::MAX_HEADER_LENGTH);
    let mut expected_header_length: Option<usize> = None;
    let credential = crypto_state.current_credential().ok();
    let vault_session = credential.as_ref().map(|(id, _)| *id);
    let vault_key = credential.map(|(_, key)| key);
    let prompt_passphrase = match prompt_token {
        Some(token) => Some(
            crypto_state
                .consume_prompt_secret(token)
                .map_err(|error| error.to_string())?,
        ),
        None => None,
    };
    let mut decryptor: Option<crate::crypto::envelope::decrypt_reader::DecryptReader> = None;
    let destination = std::path::PathBuf::from(&save_path);
    let parent = destination
        .parent()
        .ok_or_else(|| "Download destination has no parent directory".to_string())?;
    tokio::fs::create_dir_all(parent)
        .await
        .map_err(|error| format!("Failed to create download directory: {}", error))?;
    let destination_name = destination
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("download");
    let part_path = parent.join(format!(
        ".{}.{}.tdpart",
        destination_name,
        random::random_u64()
    ));
    let mut partial_guard: Option<PartialFileGuard> = None;
    let mut output_file: Option<tokio::fs::File> = None;
    let mut plaintext_written = 0u64;
    let mut decoded_metadata: Option<DecodedProtectedFileMetadata> = None;
    let mut chunk_retry_budget = net_config.retry_attempts();
    let mut chunks_received: i32 = 0;

    while let Some(chunk) = download_iter.next().await.transpose() {
        if state.cancelled_transfers.read().await.contains(&tid) {
            state.cancelled_transfers.write().await.remove(&tid);
            return Err("Transfer cancelled".to_string());
        }
        // A dropped connection retries the same chunk, as plain downloads do.
        // Nothing has been fed to the decryptor for a failed chunk, so the
        // authenticated stream continues from exactly where it stopped.
        let bytes = match chunk {
            Ok(bytes) => {
                chunk_retry_budget = net_config.retry_attempts();
                chunks_received += 1;
                bytes
            }
            Err(error) => {
                let error = map_error(&error);
                if chunk_retry_budget > 0 {
                    chunk_retry_budget -= 1;
                    log::warn!(
                        "Encrypted download chunk error (retries left: {}): {}",
                        chunk_retry_budget,
                        error
                    );
                    let delay = backoff_ms(
                        0,
                        net_config.retry_base_backoff_ms(),
                        net_config.retry_max_backoff_ms(),
                    );
                    tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
                    // The iterator is spent after an error and would report
                    // end of stream. Resume after the chunks already decrypted.
                    download_iter = client.iter_download(&media).skip_chunks(chunks_received);
                    continue;
                }
                return Err(format!("Download chunk error: {}", error));
            }
        };
        pace_download(&net_config, &transfer_account, &state, &tid, bytes.len()).await?;
        downloaded_ciphertext = downloaded_ciphertext.saturating_add(bytes.len() as u64);
        if downloaded_ciphertext > ciphertext_size {
            return Err("Encrypted download exceeded its declared size".to_string());
        }
        let mut remaining = bytes.as_slice();

        if decryptor.is_none() {
            while !remaining.is_empty() && decryptor.is_none() {
                let target = expected_header_length.unwrap_or(policy::CORE_HEADER_SIZE);
                let needed = target.saturating_sub(header_bytes.len());
                let take = needed.min(remaining.len());
                header_bytes.extend_from_slice(&remaining[..take]);
                remaining = &remaining[take..];

                if expected_header_length.is_none()
                    && header_bytes.len() == policy::CORE_HEADER_SIZE
                {
                    let core = crate::crypto::envelope::header::CoreHeader::parse(&header_bytes)
                        .map_err(|error| {
                            format!("Failed to parse encrypted preamble: {}", error)
                        })?;
                    expected_header_length = Some(core.header_length as usize);
                }

                if let Some(expected) = expected_header_length {
                    if header_bytes.len() == expected {
                        let parsed =
                            crate::crypto::envelope::header::EnvelopeHeader::parse(&header_bytes)
                                .map_err(|error| {
                                format!("Failed to parse encrypted header: {}", error)
                            })?;
                        let expected_total =
                            crate::crypto::envelope::length::calculate_ciphertext_length(
                                parsed.core.total_plaintext_length,
                                parsed.core.chunk_size,
                                parsed.core.header_length,
                            )
                            .map_err(|error| format!("Invalid encrypted length: {}", error))?;
                        if expected_total != ciphertext_size {
                            return Err(format!(
                                "Encrypted file length mismatch: expected {}, Telegram reported {}",
                                expected_total, ciphertext_size
                            ));
                        }
                        let probed_record = registry_record_from_header(
                            folder_id,
                            message_id,
                            remote_name.clone(),
                            ciphertext_size,
                            header_bytes.clone(),
                            "probed_unverified",
                        )?;
                        let probed_record_for_db = probed_record.clone();
                        crate::db::with_connection(db_pool.inner().clone(), move |connection| {
                            upsert_encrypted_file(connection, &probed_record_for_db).map_err(
                                |error| format!("[ENCRYPTION_REGISTRY_UNAVAILABLE] {}", error),
                            )
                        })
                        .await?;
                        let (reader, uses_vault) = initialize_tdenc2_decryptor_off_worker(
                            &header_bytes,
                            vault_key.as_ref(),
                            prompt_passphrase.as_ref(),
                        )
                        .await?;
                        transfer_account.validate()?;
                        if uses_vault {
                            let session = vault_session
                                .ok_or("[VAULT_LOCKED] Download credential changed")?;
                            crypto_state
                                .with_current_session(session, || ())
                                .map_err(|_| {
                                    "[VAULT_LOCKED] Download credential changed during preparation"
                                        .to_string()
                                })?;
                        }
                        if state.cancelled_transfers.read().await.contains(&tid) {
                            return Err("Transfer cancelled".to_string());
                        }
                        let mut authenticated_record = probed_record;
                        authenticated_record.reconciliation_state =
                            "header_authenticated".to_string();
                        let registry_update = crate::db::with_connection(
                            db_pool.inner().clone(),
                            move |connection| {
                                upsert_encrypted_file(connection, &authenticated_record)
                                    .map_err(|error| error.to_string())
                            },
                        )
                        .await;
                        if let Err(error) = registry_update {
                            log::error!("Authenticated encrypted header could not update registry state: {}", error);
                        }
                        if !reader.metadata_plaintext().is_empty() {
                            let metadata: DecodedProtectedFileMetadata =
                                serde_json::from_slice(reader.metadata_plaintext())
                                    .map_err(|_| "Encrypted metadata is invalid".to_string())?;
                            if metadata.schema_version != 1
                                || metadata.original_name.is_empty()
                                || metadata.mime_type.is_empty()
                            {
                                return Err(
                                    "Encrypted metadata version or fields are invalid".to_string()
                                );
                            }
                            decoded_metadata = Some(metadata);
                        }
                        let std_file =
                            create_private_partial_file(&part_path).map_err(|error| {
                                format!("Failed to create secure partial file: {}", error)
                            })?;
                        partial_guard = Some(PartialFileGuard::new(part_path.clone()));
                        output_file = Some(tokio::fs::File::from_std(std_file));
                        decryptor = Some(reader);
                    }
                }
            }
        }

        if !remaining.is_empty() {
            let reader = decryptor
                .as_mut()
                .ok_or_else(|| "Encrypted header was not initialized".to_string())?;
            let mut plaintext = reader
                .feed(remaining)
                .map_err(|error| format!("Encrypted record authentication failed: {}", error))?;
            if !plaintext.is_empty() {
                use tokio::io::AsyncWriteExt;
                output_file
                    .as_mut()
                    .ok_or_else(|| "Secure partial file is unavailable".to_string())?
                    .write_all(&plaintext)
                    .await
                    .map_err(|error| format!("Failed to write verified plaintext: {}", error))?;
                plaintext_written = plaintext_written.saturating_add(plaintext.len() as u64);
                zeroize::Zeroize::zeroize(&mut plaintext);
            }
        }

        if !tid.is_empty() {
            let total_plaintext = decryptor
                .as_ref()
                .map(|reader| reader.plaintext_length())
                .unwrap_or(0);
            let percent = if total_plaintext == 0 {
                0
            } else {
                ((plaintext_written as f64 / total_plaintext as f64) * 100.0).min(99.0) as u8
            };
            let _ = app_handle.emit(
                "download-progress",
                ProgressPayload {
                    id: tid.clone(),
                    percent,
                    uploaded_bytes: plaintext_written,
                    total_bytes: total_plaintext,
                    speed_bytes_per_sec: 0,
                },
            );
        }
    }

    if downloaded_ciphertext != ciphertext_size {
        return Err("Encrypted download ended before its declared size".to_string());
    }
    let reader = decryptor
        .as_ref()
        .ok_or_else(|| "Encrypted file ended before a complete header was received".to_string())?;
    reader
        .finish()
        .map_err(|error| format!("Encrypted final record is missing or invalid: {}", error))?;
    if plaintext_written != reader.plaintext_length() {
        return Err("Verified plaintext length mismatch".to_string());
    }

    use tokio::io::AsyncWriteExt;
    let mut file = output_file
        .take()
        .ok_or_else(|| "Secure partial file is unavailable".to_string())?;
    file.flush()
        .await
        .map_err(|error| format!("Failed to flush verified file: {}", error))?;
    file.sync_all()
        .await
        .map_err(|error| format!("Failed to sync verified file: {}", error))?;
    drop(file);
    transfer_account.validate()?;
    let publication = publish_download_file(
        part_path.clone(),
        destination,
        collision_policy,
        publish_account,
    )
    .await?;
    if publication.outcome == DownloadOutcome::Saved {
        if let Some(guard) = partial_guard.as_mut() {
            guard.disarm();
        }
    }
    bandwidth_reservation.commit();
    if crypto_state.record_activity() {
        let _ = app_handle.emit("vault-locked", "auto_lock");
    }

    if !tid.is_empty() {
        let _ = app_handle.emit(
            "download-progress",
            ProgressPayload {
                id: tid,
                percent: 100,
                uploaded_bytes: plaintext_written,
                total_bytes: plaintext_written,
                speed_bytes_per_sec: 0,
            },
        );
    }

    let protected_mime = decoded_metadata
        .as_ref()
        .map(|metadata| metadata.mime_type.as_str())
        .unwrap_or("application/octet-stream");
    #[cfg(target_os = "android")]
    if let Some(file_name) = _android_file_name.as_deref() {
        transfer_account.validate()?;
        let publish_name = decoded_metadata
            .as_ref()
            .map(|metadata| metadata.original_name.as_str())
            .unwrap_or(file_name);
        publish_verified_android_download(&save_path, publish_name, protected_mime).map_err(
            |error| {
                format!(
                    "{}; verified cache copy was preserved at {}",
                    error, save_path
                )
            },
        )?;
        tokio::fs::remove_file(&save_path).await.map_err(|error| {
            format!(
                "Published file but failed to clear verified cache copy: {}",
                error
            )
        })?;
    }
    log::info!(
        "Encrypted download complete: message {} -> {} ({} verified plaintext bytes, MIME {})",
        message_id,
        save_path,
        plaintext_written,
        protected_mime
    );
    publication.response()
}

/// A successful forward RPC can still contain failed individual messages.
/// Source deletion is safe only after every requested copy has an identifier.
pub(crate) fn verify_forwarded_messages<T>(
    message_ids: &[i32],
    forwarded: &[Option<T>],
) -> Result<(), String> {
    if forwarded.len() != message_ids.len() || forwarded.iter().any(Option::is_none) {
        return Err("Some files were not copied; the originals were kept".to_string());
    }
    Ok(())
}
