use super::*;

/// Ids from the webview become part of temporary file names, so only the
/// characters a UUID or the app's own prefixes use are allowed: 1-128 of
/// `[A-Za-z0-9_-]`. Call this first in every command that takes a transfer id.
pub(crate) fn validate_transfer_id(id: &str) -> Result<(), String> {
    if (1..=128).contains(&id.len())
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
    {
        Ok(())
    } else {
        Err("Invalid transfer id".to_string())
    }
}

/// [`validate_transfer_id`] for commands where the id may be left out.
pub(crate) fn validate_optional_transfer_id(id: Option<&str>) -> Result<(), String> {
    id.map_or(Ok(()), validate_transfer_id)
}

#[derive(Clone, serde::Serialize)]
pub(super) struct ProgressPayload {
    pub(super) id: String,
    pub(super) percent: u8,
    pub(super) uploaded_bytes: u64,
    pub(super) total_bytes: u64,
    pub(super) speed_bytes_per_sec: u64,
}

/// Async reader wrapper that tracks bytes read for progress reporting.
/// Wraps a tokio File and counts how many bytes have been consumed.
pub(super) struct ProgressReader {
    pub(super) inner: tokio::io::BufReader<tokio::fs::File>,
    pub(super) bytes_read: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// SHA-256 of what has been read, kept only for plain uploads whose
    /// content hash is recorded.
    hash: Option<Sha256>,
}

impl ProgressReader {
    pub(super) async fn new(
        path: &str,
    ) -> Result<(Self, u64, std::sync::Arc<std::sync::atomic::AtomicU64>), String> {
        let file = tokio::fs::File::open(path)
            .await
            .map_err(|e| e.to_string())?;
        let metadata = file.metadata().await.map_err(|e| e.to_string())?;
        let size = metadata.len();
        let counter = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let reader = Self {
            inner: tokio::io::BufReader::new(file),
            bytes_read: counter.clone(),
            hash: None,
        };
        Ok((reader, size, counter))
    }

    /// Hash the bytes as they are read, so the upload is read only once.
    pub(super) fn hashing(mut self) -> Self {
        self.hash = Some(Sha256::new());
        self
    }

    /// The hash of the whole source, once exactly `size` bytes have been read.
    pub(super) fn content_hash(&self, size: u64) -> Option<crate::db::ContentHash> {
        let hash = self.hash.as_ref()?;
        (self.bytes_read.load(std::sync::atomic::Ordering::Relaxed) == size).then(|| {
            crate::db::ContentHash {
                sha256: format!("{:x}", hash.clone().finalize()),
                size,
            }
        })
    }
}

/// SHA-256 and length of a local file, read once in blocks off the async runtime.
pub(super) async fn hash_local_file(
    path: &std::path::Path,
) -> Result<crate::db::ContentHash, String> {
    let path = path.to_path_buf();
    tokio::task::spawn_blocking(move || {
        use std::io::Read;
        let mut file = std::fs::File::open(path).map_err(|error| error.to_string())?;
        let (mut hash, mut size) = (Sha256::new(), 0u64);
        let mut block = vec![0u8; 1 << 20];
        loop {
            let read = file.read(&mut block).map_err(|error| error.to_string())?;
            if read == 0 {
                return Ok(crate::db::ContentHash {
                    sha256: format!("{:x}", hash.finalize()),
                    size,
                });
            }
            hash.update(&block[..read]);
            size += read as u64;
        }
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Remember what a published plain file held. Failing to write it only costs
/// the later check, never the upload that already succeeded.
pub(super) async fn remember_content_hash(
    account: &crate::workspace::AccountGuard,
    db: DbConnection,
    folder_id: Option<i64>,
    message_id: i32,
    hash: crate::db::ContentHash,
) {
    if let Err(error) = crate::db::record_content_hash(
        db,
        account.owner,
        crate::commands::file_inventory::folder_key(folder_id),
        message_id,
        hash,
    )
    .await
    {
        log::warn!("Could not record the content hash of message {message_id}: {error}");
    }
}

impl ProgressReader {
    /// Open `path` counting into `counter`, which survives a restart of the
    /// same upload so progress is reported continuously.
    pub(super) async fn with_counter(
        path: &str,
        counter: std::sync::Arc<std::sync::atomic::AtomicU64>,
    ) -> Result<(Self, u64), String> {
        let file = tokio::fs::File::open(path)
            .await
            .map_err(|e| e.to_string())?;
        let size = file.metadata().await.map_err(|e| e.to_string())?.len();
        Ok((
            Self {
                inner: tokio::io::BufReader::new(file),
                bytes_read: counter,
                hash: None,
            },
            size,
        ))
    }
}

/// Stops a background task when the operation that started it ends.
pub(super) struct AbortOnDrop(pub(super) tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Report an upload's progress from the bytes its reader has consumed.
pub(super) fn spawn_upload_progress(
    app: &tauri::AppHandle,
    cancelled: Arc<tokio::sync::RwLock<HashSet<String>>>,
    transfer_id: &str,
    total_bytes: u64,
    counter: std::sync::Arc<std::sync::atomic::AtomicU64>,
) -> Option<AbortOnDrop> {
    if transfer_id.is_empty() {
        return None;
    }
    let app = app.clone();
    let transfer_id = transfer_id.to_string();
    Some(AbortOnDrop(tokio::spawn(async move {
        let mut last_bytes = 0u64;
        let mut last_time = std::time::Instant::now();
        let mut idle_reported = false;
        loop {
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            let current = counter.load(std::sync::atomic::Ordering::Relaxed);
            let now = std::time::Instant::now();
            // While nothing moves (waiting on Telegram, or finished reading)
            // one report of zero speed is enough.
            if current != last_bytes || !idle_reported {
                let elapsed = now.duration_since(last_time).as_secs_f64();
                let speed = if elapsed > 0.0 {
                    (current.saturating_sub(last_bytes) as f64 / elapsed) as u64
                } else {
                    0
                };
                let percent = if total_bytes == 0 {
                    0
                } else {
                    ((current as f64 / total_bytes as f64) * 100.0).min(99.0) as u8
                };
                let _ = app.emit(
                    "upload-progress",
                    ProgressPayload {
                        id: transfer_id.clone(),
                        percent,
                        uploaded_bytes: current.min(total_bytes),
                        total_bytes,
                        speed_bytes_per_sec: speed,
                    },
                );
                idle_reported = current == last_bytes;
            }
            last_bytes = current;
            last_time = now;
            if cancelled.read().await.contains(&transfer_id) {
                break;
            }
        }
    })))
}

/// Lets `cmd_cancel_transfer` stop an upload for as long as it is running.
pub(super) struct UploadCancellation {
    pub(super) transfer_id: String,
    /// Keeps the channel open for an upload nobody can address.
    pub(super) _unaddressed: Option<oneshot::Sender<()>>,
}

impl UploadCancellation {
    pub(super) fn register(transfer_id: &str) -> (Self, oneshot::Receiver<()>) {
        let (sender, receiver) = oneshot::channel();
        let unaddressed = if transfer_id.is_empty() {
            Some(sender)
        } else {
            get_upload_cancellations()
                .lock()
                .unwrap()
                .insert(transfer_id.to_string(), sender);
            None
        };
        (
            Self {
                transfer_id: transfer_id.to_string(),
                _unaddressed: unaddressed,
            },
            receiver,
        )
    }
}

impl Drop for UploadCancellation {
    fn drop(&mut self) {
        if !self.transfer_id.is_empty() {
            get_upload_cancellations()
                .lock()
                .unwrap()
                .remove(&self.transfer_id);
        }
    }
}

/// How one attempt to send a file's bytes ended.
pub(super) enum SentParts {
    Done {
        file: grammers_client::types::media::Uploaded,
        /// Some of the parts were sent by an earlier attempt.
        resumed: bool,
    },
    /// Recorded progress was unusable and has been discarded; start over.
    Restart,
    Cancelled,
}

pub(super) async fn pace_download(
    network: &NetworkConfig,
    account: &crate::workspace::AccountGuard,
    state: &TelegramState,
    transfer_id: &str,
    bytes: usize,
) -> Result<(), String> {
    let paced = async {
        // Folder Sync names its transfers `sync-<uuid>`.
        if transfer_id.starts_with("sync-") {
            network
                .pacer
                .wait(network, crate::traffic::Direction::Backup, bytes, || {
                    account.validate()
                })
                .await?;
        }
        network
            .pacer
            .wait(network, crate::traffic::Direction::Download, bytes, || {
                account.validate()
            })
            .await
    };
    tokio::select! {
        result=paced=>result,
        _=async {loop {if state.cancelled_transfers.read().await.contains(transfer_id){break;}tokio::time::sleep(std::time::Duration::from_millis(100)).await;}}=>Err("Transfer cancelled".into()),
    }
}

/// Send `reader`, positioned at the first byte, to Telegram. A resumable
/// upload skips the parts an earlier attempt delivered.
#[allow(clippy::too_many_arguments)] // Carries the upload source, cancellation and account-bound traffic policy.
pub(super) async fn send_upload_stream<R: tokio::io::AsyncRead + Unpin + Send>(
    client: &grammers_client::Client,
    resumable: Option<&ResumableUpload>,
    reader: &mut R,
    total_bytes: u64,
    remote_name: String,
    envelope_header: Option<&[u8]>,
    cancel: &mut oneshot::Receiver<()>,
    traffic: crate::traffic::Traffic,
) -> Result<SentParts, String> {
    let upload = async {
        match resumable {
            Some(resumable) => {
                let sink = crate::resumable_upload::PacedSink {
                    sink: TelegramSink(client.clone()),
                    traffic: traffic.clone(),
                };
                match resumable
                    .upload(&sink, reader, total_bytes, &remote_name, envelope_header)
                    .await
                {
                    Ok(parts) => {
                        let resumed = parts.resumed_parts > 0;
                        if resumed {
                            log::info!(
                                "Upload continued after {} of {} parts",
                                parts.resumed_parts,
                                parts.total_parts
                            );
                        }
                        Ok(SentParts::Done {
                            file: parts.into_uploaded(),
                            resumed,
                        })
                    }
                    Err(UploadError::Stale(reason)) => {
                        log::info!("Upload starts over: {reason}");
                        Ok(SentParts::Restart)
                    }
                    Err(UploadError::Failed(error)) => Err(error),
                }
            }
            None => {
                let mut reader = crate::traffic::Reader::new(reader, traffic.clone());
                client
                    .upload_stream(&mut reader, total_bytes as usize, remote_name)
                    .await
                    .map(|file| SentParts::Done {
                        file,
                        resumed: false,
                    })
                    .map_err(map_error)
            }
        }
    };
    tokio::select! {
        result = upload => result,
        _ = cancel => Ok(SentParts::Cancelled),
    }
}

impl tokio::io::AsyncRead for ProgressReader {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let result = std::pin::Pin::new(&mut self.inner).poll_read(cx, buf);
        if let std::task::Poll::Ready(Ok(())) = &result {
            let after = buf.filled().len();
            let delta = (after - before) as u64;
            self.bytes_read
                .fetch_add(delta, std::sync::atomic::Ordering::Relaxed);
            if let Some(hash) = self.hash.as_mut() {
                hash.update(&buf.filled()[before..after]);
            }
        }
        result
    }
}

pub(super) struct PartialFileGuard {
    pub(super) path: std::path::PathBuf,
    pub(super) armed: bool,
}

impl PartialFileGuard {
    pub(super) fn new(path: std::path::PathBuf) -> Self {
        Self { path, armed: true }
    }

    pub(super) fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for PartialFileGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

pub(super) fn create_private_partial_file(path: &std::path::Path) -> Result<std::fs::File, String> {
    let mut options = std::fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path).map_err(|error| error.to_string())
}

pub(super) fn download_partial_path(
    destination: &std::path::Path,
) -> Result<std::path::PathBuf, String> {
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    let destination_name = destination
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("download");
    Ok(parent.join(format!(
        ".{}.{}.tdpart",
        destination_name,
        uuid::Uuid::new_v4()
    )))
}

#[cfg(target_os = "android")]
pub(super) fn publish_verified_android_download(
    cache_path: &str,
    file_name: &str,
    mime_type: &str,
) -> Result<(), String> {
    let ctx = ndk_context::android_context();
    let vm = unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) }
        .map_err(|error| format!("Failed to access Android VM: {}", error))?;
    let mut env = vm
        .attach_current_thread()
        .map_err(|error| format!("Failed to attach Android thread: {}", error))?;
    let main_class = crate::jni_cache::get_main_activity_jclass()
        .ok_or_else(|| "Android activity is unavailable".to_string())?;
    let j_cache_path = env
        .new_string(cache_path)
        .map_err(|error| error.to_string())?;
    let j_file_name = env
        .new_string(file_name)
        .map_err(|error| error.to_string())?;
    let j_mime_type = env
        .new_string(mime_type)
        .map_err(|error| error.to_string())?;
    let result = env.call_static_method(
        &main_class,
        "saveFileToPublicDownloads",
        "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Z",
        &[
            jni::objects::JValue::from(&j_cache_path),
            jni::objects::JValue::from(&j_file_name),
            jni::objects::JValue::from(&j_mime_type),
        ],
    );
    match result {
        Ok(value) => {
            if value.z().unwrap_or(false) {
                Ok(())
            } else {
                Err("Android MediaStore rejected the verified file".to_string())
            }
        }
        Err(error) => {
            if env.exception_check().unwrap_or(false) {
                let _ = env.exception_describe();
                let _ = env.exception_clear();
            }
            Err(format!("Failed to publish verified file: {}", error))
        }
    }
}

/// Open one key slot with the credential of its kind, if that was supplied.
pub(super) fn unwrap_slot_dek(
    header: &EnvelopeHeader,
    slot: &KeySlotEntry,
    vault_key: Option<&SecretKey>,
    prompt_passphrase: Option<&SecretBytes>,
) -> Option<SecretKey> {
    use crate::crypto::envelope::key_slot::unwrap_dek;
    let wrapping_key = if slot.kind == policy::SlotKind::Vault as u8 {
        kdf::derive_file_wrapping_key(
            vault_key?,
            &header.core.file_uuid,
            &slot.salt,
            slot.kind,
            slot.slot_id,
        )
    } else if slot.kind == policy::SlotKind::Passphrase as u8 {
        kdf::derive_passphrase_key(
            prompt_passphrase?.expose(),
            &slot.salt,
            slot.argon2_memory_kib,
            slot.argon2_iterations,
            slot.argon2_parallelism,
        )
    } else {
        return None;
    }
    .ok()?;
    unwrap_dek(
        &KeySlotContext {
            file_uuid: &header.core.file_uuid,
            format_version: header.core.format_version,
        },
        &slot.wrapped_dek,
        &slot.wrap_nonce,
        &wrapping_key,
        slot.kind,
        slot.slot_id,
        slot.kdf_algorithm,
        slot.argon2_memory_kib,
        slot.argon2_iterations,
        slot.argon2_parallelism,
        &slot.salt,
    )
    .ok()
}

/// Continue the envelope an interrupted upload began, but only if it is the
/// envelope this upload would create: the same size, protection and protected
/// metadata, with every key slot opened by the credentials supplied now.
/// Otherwise the upload gets a new envelope with new keys.
pub(super) fn resumed_envelope_session(
    header_bytes: &[u8],
    plaintext_size: u64,
    protection_mode: UploadProtectionMode,
    vault_key: Option<&SecretKey>,
    prompt_passphrase: Option<&SecretBytes>,
    metadata_plaintext: &[u8],
) -> Option<EncryptionSession> {
    let header = EnvelopeHeader::parse(header_bytes).ok()?;
    if header.core.total_plaintext_length != plaintext_size
        || header.core.chunk_size != policy::DEFAULT_CHUNK_SIZE
        || protection_mode_from_header(&header).ok()? != protection_mode.registry_name()
    {
        return None;
    }
    let mut dek: Option<SecretKey> = None;
    for slot in &header.key_slots {
        let unwrapped = unwrap_slot_dek(&header, slot, vault_key, prompt_passphrase)?;
        if dek
            .as_ref()
            .is_some_and(|dek| dek.expose() != unwrapped.expose())
        {
            return None;
        }
        dek = Some(unwrapped);
    }
    let dek = dek?;
    if header.verify_and_decrypt_metadata(&dek).ok()? != metadata_plaintext {
        return None;
    }
    EncryptionSession::from_header(header_bytes.to_vec(), dek).ok()
}

/// A new envelope: fresh keys, wrapped for the vault and/or a file passphrase.
pub(super) fn new_envelope_session(
    plaintext_size: u64,
    protection_mode: UploadProtectionMode,
    vault_key: Option<&SecretKey>,
    prompt_passphrase: Option<&SecretBytes>,
    metadata_plaintext: Vec<u8>,
) -> Result<EncryptionSession, String> {
    let dek = SecretKey::new(random::random_key());
    let file_uuid = random::random_uuid();
    let nonce_prefix = random::random_nonce_prefix();
    let ctx = KeySlotContext {
        file_uuid: &file_uuid,
        format_version: policy::FORMAT_VERSION,
    };
    let mut key_slots = Vec::with_capacity(
        if protection_mode == UploadProtectionMode::VaultAndPassphrase {
            2
        } else {
            1
        },
    );

    if let Some(wrapping_key) = vault_key {
        key_slots.push(vault_encryption_slot(wrapping_key, &file_uuid, &dek)?);
    }

    if let Some(passphrase) = prompt_passphrase {
        let salt = random::random_salt();
        let slot_kind = policy::SlotKind::Passphrase as u8;
        let slot_id = if key_slots.is_empty() { 0 } else { 1 };
        let memory_kib = policy::ARGON2_MEMORY_FLOOR_KIB;
        let iterations = policy::ARGON2_ITERATIONS_FLOOR;
        let parallelism = policy::ARGON2_PARALLELISM_FLOOR;
        let file_wrapping_key = kdf::derive_passphrase_key(
            passphrase.expose(),
            &salt,
            memory_kib,
            iterations,
            parallelism,
        )
        .map_err(|e| format!("Failed to derive passphrase key: {}", e))?;
        let (wrapped_dek, wrap_nonce) = wrap_dek(
            &ctx,
            &dek,
            &file_wrapping_key,
            slot_kind,
            slot_id,
            policy::KdfAlgorithm::Argon2id as u16,
            memory_kib,
            iterations,
            parallelism,
            &salt,
        )
        .map_err(|e| format!("Failed to wrap DEK: {}", e))?;
        key_slots.push(KeySlotEntry {
            kind: slot_kind,
            slot_id,
            kdf_algorithm: policy::KdfAlgorithm::Argon2id as u16,
            argon2_memory_kib: memory_kib,
            argon2_iterations: iterations,
            argon2_parallelism: parallelism,
            salt,
            wrap_nonce,
            wrapped_dek,
        });
    }

    EncryptionSession::new_with_keys(
        plaintext_size,
        key_slots,
        metadata_plaintext,
        dek,
        file_uuid,
        nonce_prefix,
    )
    .map_err(|e| format!("Failed to create encryption session: {}", e))
}

/// The readable stream of one protected upload, with what identifies it.
pub(crate) struct ProtectedUploadStream<R: tokio::io::AsyncRead + Unpin> {
    pub reader: EncryptingReader<R>,
    pub header: Vec<u8>,
    pub file_uuid: [u8; 16],
    pub remote_name: String,
    pub ciphertext_size: u64,
    /// The envelope continues one that an interrupted upload began.
    pub continued: bool,
}

/// Encode what a protected file keeps inside its envelope about itself.
pub(crate) fn protected_metadata_bytes(
    path: &str,
    protect_metadata: bool,
    sync_path: Option<&str>,
) -> Result<Vec<u8>, String> {
    if !protect_metadata {
        return Ok(Vec::new());
    }
    let original_name = std::path::Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("Encrypted file");
    serde_json::to_vec(&ProtectedFileMetadata {
        schema_version: 1,
        original_name,
        mime_type: inferred_mime_type(path),
        sync_path,
    })
    .map_err(|e| format!("Failed to encode protected metadata: {}", e))
}

pub(super) fn prepare_protected_envelope(
    plaintext_size: u64,
    protection_mode_name: &str,
    vault_key: Option<&SecretKey>,
    prompt_passphrase: Option<&SecretBytes>,
    metadata_plaintext: Vec<u8>,
    recorded_header: Option<&[u8]>,
) -> Result<(EncryptionSession, bool), String> {
    let protection_mode = UploadProtectionMode::parse(Some(protection_mode_name))?;
    let continued_session = recorded_header.and_then(|header| {
        resumed_envelope_session(
            header,
            plaintext_size,
            protection_mode,
            vault_key,
            prompt_passphrase,
            &metadata_plaintext,
        )
    });
    let continued = continued_session.is_some();
    let session = match continued_session {
        Some(session) => session,
        None => new_envelope_session(
            plaintext_size,
            protection_mode,
            vault_key,
            prompt_passphrase,
            metadata_plaintext,
        )?,
    };
    Ok((session, continued))
}

pub(super) fn attach_protected_envelope<R: tokio::io::AsyncRead + Unpin>(
    plaintext: R,
    session: EncryptionSession,
    continued: bool,
) -> ProtectedUploadStream<R> {
    let file_uuid = session.file_uuid;
    let header = session.header_bytes.clone();
    let ciphertext_size = session.total_ciphertext_length;
    let b32_name = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(file_uuid);
    let remote_name = format!("tdrive_{}.tdenc", &b32_name[..b32_name.len().min(32)]);
    ProtectedUploadStream {
        reader: EncryptingReader::new(plaintext, session),
        header,
        file_uuid,
        remote_name,
        ciphertext_size,
        continued,
    }
}

/// Prepare fresh/resumed passphrase slots on the bounded blocking pool, then
/// attach the application's async reader without moving file I/O to that pool.
#[allow(clippy::too_many_arguments)] // Same independent inputs as the synchronous compatibility wrapper.
pub(crate) async fn protected_upload_stream_off_worker<R: tokio::io::AsyncRead + Unpin>(
    plaintext: R,
    plaintext_size: u64,
    protection_mode_name: &str,
    vault_key: Option<&SecretKey>,
    prompt_passphrase: Option<&SecretBytes>,
    metadata_plaintext: Vec<u8>,
    recorded_header: Option<&[u8]>,
) -> Result<ProtectedUploadStream<R>, String> {
    let mode = protection_mode_name.to_string();
    let vault_key = vault_key.cloned();
    let passphrase = prompt_passphrase.cloned();
    let header = recorded_header.map(<[u8]>::to_vec);
    let (session, continued) = kdf::blocking(move || {
        prepare_protected_envelope(
            plaintext_size,
            &mode,
            vault_key.as_ref(),
            passphrase.as_ref(),
            metadata_plaintext,
            header.as_deref(),
        )
    })
    .await??;
    Ok(attach_protected_envelope(plaintext, session, continued))
}

pub(crate) fn initialize_tdenc2_decryptor(
    header_bytes: &[u8],
    vault_key: Option<&SecretKey>,
    prompt_passphrase: Option<&SecretBytes>,
) -> Result<crate::crypto::envelope::decrypt_reader::DecryptReader, String> {
    initialize_tdenc2_decryptor_with_kind(header_bytes, vault_key, prompt_passphrase)
        .map(|(reader, _)| reader)
}

pub(crate) async fn initialize_tdenc2_decryptor_off_worker(
    header_bytes: &[u8],
    vault_key: Option<&SecretKey>,
    prompt_passphrase: Option<&SecretBytes>,
) -> Result<(crate::crypto::envelope::decrypt_reader::DecryptReader, bool), String> {
    if prompt_passphrase.is_none() {
        return initialize_tdenc2_decryptor_with_kind(header_bytes, vault_key, None);
    }
    let header = header_bytes.to_vec();
    let vault_key = vault_key.cloned();
    let passphrase = prompt_passphrase.cloned();
    kdf::blocking(move || {
        initialize_tdenc2_decryptor_with_kind(&header, vault_key.as_ref(), passphrase.as_ref())
    })
    .await?
}

pub(super) fn initialize_tdenc2_decryptor_with_kind(
    header_bytes: &[u8],
    vault_key: Option<&SecretKey>,
    prompt_passphrase: Option<&SecretBytes>,
) -> Result<(crate::crypto::envelope::decrypt_reader::DecryptReader, bool), String> {
    use crate::crypto::envelope::decrypt_reader::DecryptReader;
    use crate::crypto::envelope::header::EnvelopeHeader;
    use crate::crypto::envelope::key_slot::unwrap_dek;

    let header = EnvelopeHeader::parse(header_bytes)
        .map_err(|error| format!("Failed to parse encrypted header: {}", error))?;
    let context = KeySlotContext {
        file_uuid: &header.core.file_uuid,
        format_version: header.core.format_version,
    };

    for slot in &header.key_slots {
        let wrapping_key = if slot.kind == policy::SlotKind::Vault as u8 {
            let Some(master_key) = vault_key else {
                continue;
            };
            kdf::derive_file_wrapping_key(
                master_key,
                &header.core.file_uuid,
                &slot.salt,
                slot.kind,
                slot.slot_id,
            )
        } else if slot.kind == policy::SlotKind::Passphrase as u8 {
            let Some(passphrase) = prompt_passphrase else {
                continue;
            };
            kdf::derive_passphrase_key(
                passphrase.expose(),
                &slot.salt,
                slot.argon2_memory_kib,
                slot.argon2_iterations,
                slot.argon2_parallelism,
            )
        } else {
            continue;
        };
        let Ok(wrapping_key) = wrapping_key else {
            continue;
        };
        let Ok(dek) = unwrap_dek(
            &context,
            &slot.wrapped_dek,
            &slot.wrap_nonce,
            &wrapping_key,
            slot.kind,
            slot.slot_id,
            slot.kdf_algorithm,
            slot.argon2_memory_kib,
            slot.argon2_iterations,
            slot.argon2_parallelism,
            &slot.salt,
        ) else {
            continue;
        };
        return DecryptReader::new(header_bytes, dek)
            .map(|reader| (reader, slot.kind == policy::SlotKind::Vault as u8))
            .map_err(|error| {
                format!(
                    "[WRONG_KEY_OR_CORRUPT] Failed to authenticate encrypted header: {}",
                    error
                )
            });
    }

    if header
        .key_slots
        .iter()
        .any(|slot| slot.kind == policy::SlotKind::Passphrase as u8)
        && prompt_passphrase.is_none()
        && !header
            .key_slots
            .iter()
            .any(|slot| slot.kind == policy::SlotKind::Vault as u8 && vault_key.is_some())
    {
        return Err("[KEY_REQUIRED] This file requires its file passphrase".to_string());
    }
    if header
        .key_slots
        .iter()
        .any(|slot| slot.kind == policy::SlotKind::Vault as u8)
        && vault_key.is_none()
        && !header.key_slots.iter().any(|slot| {
            slot.kind == policy::SlotKind::Passphrase as u8 && prompt_passphrase.is_some()
        })
    {
        return Err("[VAULT_LOCKED] Unlock the vault to decrypt this file".to_string());
    }
    Err("[WRONG_KEY_OR_CORRUPT] The supplied credential could not unlock this file".to_string())
}
