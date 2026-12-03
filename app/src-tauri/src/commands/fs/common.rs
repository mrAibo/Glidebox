use super::*;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct TelegramCooldownPayload {
    pub(super) operation: &'static str,
    pub(super) retry_at: u64,
    pub(super) seconds: u64,
    pub(super) active: bool,
}

pub(super) async fn wait_for_telegram_cooldown(
    app: &tauri::AppHandle,
    operation: &'static str,
    seconds: u64,
) {
    let retry_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
        + seconds.saturating_mul(1_000);
    let _ = app.emit(
        "telegram-cooldown",
        TelegramCooldownPayload {
            operation,
            retry_at,
            seconds,
            active: true,
        },
    );
    tokio::time::sleep(std::time::Duration::from_secs(seconds)).await;
    let _ = app.emit(
        "telegram-cooldown",
        TelegramCooldownPayload {
            operation,
            retry_at,
            seconds: 0,
            active: false,
        },
    );
}

#[derive(Serialize)]
pub(super) struct ProtectedFileMetadata<'a> {
    pub(super) schema_version: u16,
    pub(super) original_name: &'a str,
    pub(super) mime_type: &'a str,
    /// Where Folder Sync keeps this file, relative to its mapped folder. A
    /// protected file's caption and remote name say nothing about it, so the
    /// path travels inside the encrypted metadata. Earlier releases ignore
    /// the field.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) sync_path: Option<&'a str>,
}

#[derive(Deserialize)]
pub(super) struct DecodedProtectedFileMetadata {
    pub(super) schema_version: u16,
    pub(super) original_name: String,
    pub(super) mime_type: String,
    #[serde(default)]
    pub(super) sync_path: Option<String>,
}

/// What Folder Sync needs to place a protected file it has no record of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProtectedSyncMetadata {
    /// `None` when the file was not uploaded by Folder Sync.
    pub sync_path: Option<String>,
    pub plaintext_size: u64,
}

/// Read a protected file's sync path from its envelope header with the vault
/// key. A file the vault cannot open was not uploaded by Folder Sync, which
/// only ever uses the vault.
pub(crate) fn protected_sync_metadata(
    header: &[u8],
    vault_key: &SecretKey,
) -> Result<ProtectedSyncMetadata, String> {
    let parsed = EnvelopeHeader::parse(header).map_err(|error| error.to_string())?;
    let plaintext_size = parsed.core.total_plaintext_length;
    let not_synced = ProtectedSyncMetadata {
        sync_path: None,
        plaintext_size,
    };
    let Ok(reader) = initialize_tdenc2_decryptor(header, Some(vault_key), None) else {
        return Ok(not_synced);
    };
    let Ok(metadata) =
        serde_json::from_slice::<DecodedProtectedFileMetadata>(reader.metadata_plaintext())
    else {
        return Ok(not_synced);
    };
    if metadata.schema_version != 1 {
        return Ok(not_synced);
    }
    Ok(ProtectedSyncMetadata {
        sync_path: metadata.sync_path,
        plaintext_size,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum UploadProtectionMode {
    Standard,
    Vault,
    Passphrase,
    VaultAndPassphrase,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum VideoUploadMode {
    File,
    Media,
}

impl VideoUploadMode {
    pub(super) fn parse(value: Option<&str>) -> Result<Self, String> {
        match value.unwrap_or("file") {
            "file" => Ok(Self::File),
            "media" => Ok(Self::Media),
            _ => Err("[POLICY_REJECTED] Unknown video upload mode".to_string()),
        }
    }
}

#[cfg(any(target_os = "android", target_os = "ios"))]
#[derive(Clone, Copy)]
pub(super) struct VideoUploadMetadata {
    pub(super) duration: std::time::Duration,
    pub(super) width: i32,
    pub(super) height: i32,
    pub(super) mime_type: &'static str,
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub(super) fn is_mp4_family_video(path: &str) -> bool {
    matches!(
        std::path::Path::new(path)
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str(),
        "mp4" | "m4v" | "mov"
    )
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub(super) async fn prepare_video_upload_metadata(
    source_path: &str,
    upload_name: &str,
    mode: VideoUploadMode,
) -> Result<Option<VideoUploadMetadata>, String> {
    if mode == VideoUploadMode::File || !is_mp4_family_video(upload_name) {
        return Ok(None);
    }

    let source_path = source_path.to_string();
    let parsed = tokio::task::spawn_blocking(move || {
        let mut source = std::fs::File::open(&source_path).map_err(|error| {
            format!("Could not open the video for metadata inspection: {error}")
        })?;
        let context = mp4parse::read_mp4(&mut source)
            .map_err(|error| format!("Could not read MP4 video metadata: {error}"))?;
        let track = context
            .tracks
            .iter()
            .find(|track| track.track_type == mp4parse::TrackType::Video)
            .ok_or_else(|| "The selected file does not contain a video track".to_string())?;

        let duration_secs = match (track.duration.as_ref(), track.timescale.as_ref()) {
            (Some(duration), Some(timescale)) if timescale.0 > 0 => {
                duration.0 as f64 / timescale.0 as f64
            }
            _ => 0.0,
        };
        let track_header = track
            .tkhd
            .as_ref()
            .ok_or_else(|| "The video does not contain display dimensions".to_string())?;
        let mut width = track_header.width >> 16;
        let mut height = track_header.height >> 16;
        if track_header.matrix.b != 0 || track_header.matrix.c != 0 {
            std::mem::swap(&mut width, &mut height);
        }
        if width == 0 || height == 0 {
            return Err("The video has invalid display dimensions".to_string());
        }
        Ok::<_, String>((duration_secs, width, height))
    })
    .await
    .map_err(|error| format!("Video metadata inspection failed: {error}"))?
    .map_err(|error| {
        format!(
            "[VIDEO_METADATA_UNAVAILABLE] {error}. Choose File mode to upload this video without an inline preview"
        )
    })?;

    Ok(Some(VideoUploadMetadata {
        duration: if parsed.0.is_finite() && parsed.0 >= 0.0 {
            std::time::Duration::from_secs_f64(parsed.0)
        } else {
            std::time::Duration::ZERO
        },
        width: i32::try_from(parsed.1).unwrap_or(i32::MAX),
        height: i32::try_from(parsed.2).unwrap_or(i32::MAX),
        mime_type: inferred_mime_type(upload_name),
    }))
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(super) async fn prepare_video_upload_metadata(
    source: &str,
    name: &str,
    mode: VideoUploadMode,
    account: &crate::workspace::AccountGuard,
    cancel: &mut oneshot::Receiver<()>,
    resource: Option<std::path::PathBuf>,
    bandwidth: Arc<BandwidthManager>,
) -> Result<Option<crate::desktop_video_upload::VideoUploadMetadata>, String> {
    crate::desktop_video_upload::prepare_for_account(
        source,
        name,
        mode == VideoUploadMode::Media,
        inferred_mime_type(name),
        resource,
        bandwidth,
        account,
        cancel,
    )
    .await
}

impl UploadProtectionMode {
    pub(super) fn parse(value: Option<&str>) -> Result<Self, String> {
        match value.unwrap_or("standard") {
            "standard" => Ok(Self::Standard),
            "vault" => Ok(Self::Vault),
            "passphrase" | "file_key" => Ok(Self::Passphrase),
            "vault_and_passphrase" => Ok(Self::VaultAndPassphrase),
            _ => Err("[POLICY_REJECTED] Unknown upload protection mode".to_string()),
        }
    }

    pub(super) fn needs_vault(self) -> bool {
        matches!(self, Self::Vault | Self::VaultAndPassphrase)
    }

    pub(super) fn needs_passphrase(self) -> bool {
        matches!(self, Self::Passphrase | Self::VaultAndPassphrase)
    }

    pub(super) fn registry_name(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Vault => "vault",
            Self::Passphrase => "passphrase",
            Self::VaultAndPassphrase => "vault_and_passphrase",
        }
    }
}

pub(super) fn protection_mode_from_header(header: &EnvelopeHeader) -> Result<&'static str, String> {
    let has_vault = header
        .key_slots
        .iter()
        .any(|slot| slot.kind == policy::SlotKind::Vault as u8);
    let has_passphrase = header
        .key_slots
        .iter()
        .any(|slot| slot.kind == policy::SlotKind::Passphrase as u8);
    match (has_vault, has_passphrase) {
        (true, true) => Ok("vault_and_passphrase"),
        (true, false) => Ok("vault"),
        (false, true) => Ok("passphrase"),
        (false, false) => Err("Encrypted file has no supported unlock slot".to_string()),
    }
}

pub(super) fn registry_record_from_header(
    folder_id: Option<i64>,
    message_id: i32,
    remote_name: String,
    ciphertext_size: u64,
    header_bytes: Vec<u8>,
    reconciliation_state: &str,
) -> Result<EncryptedFileRecord, String> {
    let header = EnvelopeHeader::parse(&header_bytes).map_err(|error| error.to_string())?;
    let expected_size = crate::crypto::envelope::length::calculate_ciphertext_length(
        header.core.total_plaintext_length,
        header.core.chunk_size,
        header.core.header_length,
    )
    .map_err(|error| error.to_string())?;
    if expected_size != ciphertext_size {
        return Err("Encrypted envelope length does not match Telegram media size".to_string());
    }
    let protection_mode = protection_mode_from_header(&header)?.to_string();
    let header_sha256 = Sha256::digest(&header_bytes).to_vec();
    Ok(EncryptedFileRecord {
        folder_key: folder_id
            .map(|id| id.to_string())
            .unwrap_or_else(|| "home".to_string()),
        message_id,
        file_uuid: header.core.file_uuid.to_vec(),
        envelope_version: header.core.format_version,
        cipher_suite: header.core.cipher_suite,
        ciphertext_size,
        plaintext_size: Some(header.core.total_plaintext_length),
        remote_name,
        key_profile_id: Some(protection_mode.clone()),
        protection_mode,
        metadata_protected: header.core.encrypted_metadata_length > 0,
        header_blob: Some(header_bytes),
        header_sha256: Some(header_sha256),
        record_state: EncryptedFileState::Active,
        reconciliation_state: reconciliation_state.to_string(),
        created_at: crate::app_time::unix_seconds(),
        last_verified_at: None,
    })
}

pub(crate) async fn probe_tdenc2_header(
    account: &crate::workspace::AccountGuard,
    client: &grammers_client::Client,
    media: &Media,
) -> Result<Vec<u8>, String> {
    let mut download = client
        .iter_download(media)
        .chunk_size(policy::MAX_HEADER_LENGTH as i32);
    let mut probe = crate::workspace::envelope_cache::HeaderProbe::default();
    loop {
        account.validate()?;
        let chunk = download
            .next()
            .await
            .map_err(|e| map_error(&e))?
            .ok_or_else(|| "Encrypted envelope ended before its header was complete".to_string())?;
        account.validate()?;
        if let Some(header) = probe.push(&chunk)? {
            return Ok(header);
        }
    }
}

/// Resolve only the current account's current Telegram document. Legacy registry
/// rows have no owner/document identity and must never select cached metadata.
pub(crate) async fn resolve_remote_envelope(
    account: &crate::workspace::AccountGuard,
    client: &grammers_client::Client,
    folder_id: Option<i64>,
    message_id: i32,
    media: &Media,
    caption: &str,
) -> Result<Option<EncryptedFileRecord>, String> {
    resolve_remote_envelope_with_probe(
        account,
        folder_id,
        message_id,
        media,
        caption,
        probe_tdenc2_header(account, client, media),
    )
    .await
}

/// A retry can have produced a fresh encryption session even when Telegram
/// acknowledges the original post. Populate its registry entry from the
/// accepted message's bounded header, never from the replacement ciphertext.
pub(super) async fn recovered_upload_envelope(
    account: &crate::workspace::AccountGuard,
    client: &grammers_client::Client,
    peer: &Peer,
    folder_id: Option<i64>,
    message_id: i32,
) -> Result<EncryptedFileRecord, String> {
    account.validate()?;
    let messages = client
        .get_messages_by_id(peer, &[message_id])
        .await
        .map_err(map_error)?;
    account.validate()?;
    let message = messages
        .into_iter()
        .flatten()
        .find(|m| m.id() == message_id && m.peer_ref().id == peer.id())
        .ok_or("The previously accepted encrypted message is unavailable")?;
    let media = message
        .media()
        .ok_or("The previously accepted upload has no media")?;
    resolve_remote_envelope(
        account,
        client,
        folder_id,
        message_id,
        &media,
        message.text(),
    )
    .await?
    .ok_or("The previously accepted upload has no encrypted envelope".into())
}

pub(super) async fn resolve_remote_envelope_with_probe(
    account: &crate::workspace::AccountGuard,
    folder_id: Option<i64>,
    message_id: i32,
    media: &Media,
    caption: &str,
    probe: impl std::future::Future<Output = Result<Vec<u8>, String>>,
) -> Result<Option<EncryptedFileRecord>, String> {
    use crate::workspace::envelope_cache;
    account.validate()?;
    let Media::Document(document) = media else {
        return Ok(None);
    };
    if !envelope_cache::suspected_envelope(document.name(), caption) {
        return Ok(None);
    }
    let identity = envelope_cache::RemoteEnvelopeIdentity {
        owner: account.owner,
        folder: folder_id,
        message: message_id,
        document: document.id(),
        ciphertext_size: media_size(media),
    };
    let header = envelope_cache::resolve(account, &identity, probe).await?;
    registry_record_from_header(
        folder_id,
        message_id,
        document.name().to_string(),
        identity.ciphertext_size,
        header,
        "owner_document_bound",
    )
    .map(Some)
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(super) const LISTING_HEADER_DEFERRED: &str =
    "Encrypted metadata is temporarily unavailable; open the file or refresh to retry";

/// A first scan after upgrading must not wait forever for an encrypted file's
/// media datacenter. Limit both one probe and the total network wait per scan.
/// The owned cache is checked before this future is polled, so cached headers
/// remain usable even after the network budget has been spent.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(super) struct ListingHeaderBudget {
    pub(super) remaining: std::time::Duration,
    pub(super) per_file: std::time::Duration,
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
impl Default for ListingHeaderBudget {
    fn default() -> Self {
        Self {
            remaining: std::time::Duration::from_secs(15),
            per_file: std::time::Duration::from_secs(5),
        }
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
impl ListingHeaderBudget {
    pub(super) async fn probe(
        &mut self,
        fetch: impl std::future::Future<Output = Result<Vec<u8>, String>>,
    ) -> Result<Vec<u8>, String> {
        if self.remaining.is_zero() {
            return Err(LISTING_HEADER_DEFERRED.into());
        }
        let started = tokio::time::Instant::now();
        let result = tokio::time::timeout(self.per_file.min(self.remaining), fetch).await;
        self.remaining = self.remaining.saturating_sub(started.elapsed());
        result.map_err(|_| LISTING_HEADER_DEFERRED.to_string())?
    }
}

pub(super) fn inferred_mime_type(path: &str) -> &'static str {
    match std::path::Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "pdf" => "application/pdf",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "txt" => "text/plain",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
}

pub(super) static UPLOAD_CANCELLATIONS: OnceLock<Mutex<HashMap<String, oneshot::Sender<()>>>> =
    OnceLock::new();

pub(super) fn get_upload_cancellations() -> &'static Mutex<HashMap<String, oneshot::Sender<()>>> {
    UPLOAD_CANCELLATIONS.get_or_init(|| Mutex::new(HashMap::new()))
}
