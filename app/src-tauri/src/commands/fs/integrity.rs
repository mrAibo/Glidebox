//! "Check integrity" for one file: stream it from Telegram without saving it
//! and compare it with what was uploaded. A plain file is compared with the
//! SHA-256 recorded when this installation uploaded it; a protected file is
//! checked by its own envelope, which authenticates every record.
use super::*;

#[derive(Debug, Clone, serde::Deserialize)]
pub struct VerifyIntegrityRequest {
    #[serde(default)]
    pub owner_id: Option<String>,
    pub message_id: i32,
    pub folder_id: Option<i64>,
    pub transfer_id: Option<String>,
    pub prompt_token: Option<u64>,
}

/// `status` is `match`, `mismatch`, or `unknown` (no hash was recorded for a
/// plain file, for instance because another device uploaded it).
#[derive(Debug, Serialize)]
pub struct IntegrityReport {
    pub status: &'static str,
}

/// What the envelope reports when the file is not what was uploaded, as
/// opposed to a failed connection or a locked vault.
fn envelope_rejected(error: &str) -> bool {
    [
        "Encrypted record authentication failed",
        "Encrypted final record is missing or invalid",
        "Verified plaintext length mismatch",
    ]
    .iter()
    .any(|reason| error.starts_with(reason))
}

#[tauri::command]
pub async fn cmd_verify_file_integrity(
    req: VerifyIntegrityRequest,
    app_handle: tauri::AppHandle,
    state: State<'_, TelegramState>,
    bw_state: State<'_, Arc<BandwidthManager>>,
    net_config: State<'_, std::sync::Arc<NetworkConfig>>,
    crypto_state: State<'_, crate::crypto::state::CryptoState>,
    db_pool: State<'_, DbConnection>,
) -> Result<IntegrityReport, String> {
    validate_optional_transfer_id(req.transfer_id.as_deref())?;
    let tid = req.transfer_id.clone().unwrap_or_default();
    let account = capture_transfer_account(&app_handle, &tid, req.owner_id.as_deref()).await?;
    let (message_id, folder_id) = (req.message_id, req.folder_id);
    crate::workspace::with_operation_account(&account, async {
        match open_remote_file(&state, &account, folder_id, message_id).await? {
            RemoteFile::Encrypted {
                client,
                protection_mode,
            } => {
                if !crypto_state.get_features().read_enabled {
                    return Err(
                        "[ENCRYPTION_EXPERIMENTAL_UNSUPPORTED] This file uses the quarantined experimental encryption format. Its ciphertext has been preserved, but this build will not attempt unsafe decryption."
                            .to_string(),
                    );
                }
                if protection_mode == "vault" && crypto_state.is_locked() {
                    return Err(
                        "[VAULT_LOCKED] Unlock the vault before checking this file".to_string()
                    );
                }
                // Nothing is saved: the destination is never created or touched.
                let unused = std::env::temp_dir().join("integrity-check");
                let checked = cmd_download_encrypted_file(
                    message_id,
                    folder_id,
                    unused.to_string_lossy().into_owned(),
                    tid,
                    app_handle,
                    state,
                    bw_state,
                    net_config,
                    crypto_state,
                    db_pool,
                    client,
                    req.prompt_token,
                    None,
                    DownloadCollisionPolicy::default(),
                    true,
                )
                .await;
                match checked {
                    Ok(_) => Ok(IntegrityReport { status: "match" }),
                    Err(error) if envelope_rejected(&error) => {
                        Ok(IntegrityReport { status: "mismatch" })
                    }
                    Err(error) => Err(error),
                }
            }
            RemoteFile::Plain { source, size } => {
                let Some(recorded) =
                    recorded_content_hash(db_pool.inner().clone(), &account, folder_id, message_id)
                        .await
                else {
                    return Ok(IntegrityReport { status: "unknown" });
                };
                let mut reservation = BandwidthReservation::download(bw_state.inner().clone(), size)?;
                let mut chunks = ChunkReader::new(source, &app_handle, &state, &net_config, &tid);
                let mut hash = Sha256::new();
                while let Some(bytes) = chunks.next().await? {
                    pace_download(&net_config, &account, &state, &tid, bytes.len()).await?;
                    hash.update(&bytes);
                }
                reservation.commit();
                account.validate()?;
                Ok(IntegrityReport {
                    status: if format!("{:x}", hash.finalize()) == recorded.sha256 {
                        "match"
                    } else {
                        "mismatch"
                    },
                })
            }
        }
    })
    .await
}
