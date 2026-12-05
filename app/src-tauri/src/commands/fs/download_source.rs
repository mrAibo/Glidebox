//! Where the bytes of a download come from. Production reads them from
//! Telegram; the native E2E driver (feature `native-e2e`) substitutes a
//! controlled file store for the chunk requests only.
use super::*;
use crate::commands::utils::flood_wait_seconds;
use grammers_client::client::files::DownloadIter;

pub(super) struct TelegramChunks {
    client: grammers_client::Client,
    media: Media,
    iter: DownloadIter,
}

pub(super) enum ChunkSource {
    Telegram(Box<TelegramChunks>),
    #[cfg(feature = "native-e2e")]
    Fixture(super::fixture_telegram::Download),
}

impl ChunkSource {
    pub(super) fn telegram(client: grammers_client::Client, media: Media) -> Self {
        let iter = client.iter_download(&media);
        Self::Telegram(Box::new(TelegramChunks {
            client,
            media,
            iter,
        }))
    }

    /// The next chunk, `None` at the end. Errors are in their normalized form
    /// (`FLOOD_WAIT_n` for a rate limit).
    pub(super) async fn next(&mut self) -> Result<Option<Vec<u8>>, String> {
        match self {
            Self::Telegram(telegram) => telegram.iter.next().await.map_err(map_error),
            #[cfg(feature = "native-e2e")]
            Self::Fixture(download) => download.next().await.map_err(map_error),
        }
    }

    /// An iterator is spent after an error and would report the end of the
    /// stream: ask again, starting after the chunks already received.
    pub(super) fn restart(&mut self, received: i32) {
        match self {
            Self::Telegram(telegram) => {
                telegram.iter = telegram
                    .client
                    .iter_download(&telegram.media)
                    .skip_chunks(received)
            }
            #[cfg(feature = "native-e2e")]
            Self::Fixture(download) => download.restart(received),
        }
    }
}

/// What a message holds, as far as fetching it is concerned.
pub(super) enum RemoteFile {
    Plain {
        source: ChunkSource,
        size: u64,
    },
    Encrypted {
        client: grammers_client::Client,
        protection_mode: String,
    },
}

/// Whether the native E2E driver stands in for Telegram.
pub(super) fn fixture_active() -> bool {
    #[cfg(feature = "native-e2e")]
    return super::fixture_telegram::enabled();
    #[cfg(not(feature = "native-e2e"))]
    false
}

/// Look the message up and decide how its bytes are fetched.
pub(super) async fn open_remote_file(
    state: &TelegramState,
    account: &crate::workspace::AccountGuard,
    folder_id: Option<i64>,
    message_id: i32,
) -> Result<RemoteFile, String> {
    let client = { state.client.lock().await.clone() };
    #[cfg(feature = "native-e2e")]
    if client.is_none() && fixture_active() {
        let download = super::fixture_telegram::open(folder_id, message_id)?;
        return Ok(RemoteFile::Plain {
            size: download.size(),
            source: ChunkSource::Fixture(download),
        });
    }
    let client = client.ok_or_else(|| "Client not connected".to_string())?;
    account.validate_client(&client).await?;
    account.validate()?;
    let peer = resolve_peer(&client, folder_id, &state.peer_cache).await?;
    account.validate()?;
    let messages = client
        .get_messages_by_id(&peer, &[message_id])
        .await
        .map_err(|e| e.to_string())?;
    account.validate()?;
    let msg = messages
        .into_iter()
        .flatten()
        .next()
        .ok_or_else(|| "Message not found".to_string())?;
    let media = msg
        .media()
        .ok_or_else(|| "No media in message".to_string())?;
    if let Some(record) =
        resolve_remote_envelope(account, &client, folder_id, message_id, &media, msg.text()).await?
    {
        return Ok(RemoteFile::Encrypted {
            client,
            protection_mode: record.protection_mode,
        });
    }
    Ok(RemoteFile::Plain {
        size: media_size(&media),
        source: ChunkSource::telegram(client, media),
    })
}

/// A rate limit is waited out for as long as Telegram names, but never longer.
const FLOOD_WAIT_CEILING_SECS: u64 = 300;
/// Rate limits in a row, with no chunk arriving in between, before giving up.
const FLOOD_WAITS_IN_A_ROW: u32 = 5;

/// Reads a download chunk by chunk and carries on after a failed request: a
/// rate limit waits the seconds Telegram names, any other error waits longer
/// each time, and a cancelled transfer stops even in the middle of a wait.
pub(super) struct ChunkReader<'a> {
    source: ChunkSource,
    app: &'a tauri::AppHandle,
    state: &'a TelegramState,
    network: &'a NetworkConfig,
    transfer_id: &'a str,
    received: i32,
    errors_in_a_row: u32,
    floods_in_a_row: u32,
}

impl<'a> ChunkReader<'a> {
    pub(super) fn new(
        source: ChunkSource,
        app: &'a tauri::AppHandle,
        state: &'a TelegramState,
        network: &'a NetworkConfig,
        transfer_id: &'a str,
    ) -> Self {
        Self {
            source,
            app,
            state,
            network,
            transfer_id,
            received: 0,
            errors_in_a_row: 0,
            floods_in_a_row: 0,
        }
    }

    /// The next chunk, `None` after the last one.
    pub(super) async fn next(&mut self) -> Result<Option<Vec<u8>>, String> {
        loop {
            self.ensure_not_cancelled().await?;
            let error = match self.source.next().await {
                Ok(Some(bytes)) => {
                    self.errors_in_a_row = 0;
                    self.floods_in_a_row = 0;
                    self.received += 1;
                    return Ok(Some(bytes));
                }
                Ok(None) => return Ok(None),
                Err(error) => error,
            };
            self.ensure_not_cancelled().await?;
            match flood_wait_seconds(&error).filter(|_| self.network.should_respect_flood_wait()) {
                // The limit is Telegram's, not a fault of the connection: it
                // does not use up the budget for ordinary errors.
                Some(seconds) if self.floods_in_a_row < FLOOD_WAITS_IN_A_ROW => {
                    self.floods_in_a_row += 1;
                    let seconds = seconds.min(FLOOD_WAIT_CEILING_SECS);
                    log::warn!("Download hit FLOOD_WAIT; retrying in {seconds}s");
                    self.pause(std::time::Duration::from_secs(seconds), true)
                        .await?;
                }
                None if self.errors_in_a_row < self.network.retry_attempts() => {
                    let delay = backoff_ms(
                        self.errors_in_a_row,
                        self.network.retry_base_backoff_ms(),
                        self.network.retry_max_backoff_ms(),
                    );
                    self.errors_in_a_row += 1;
                    log::warn!(
                        "Download chunk error (retry {}): {error}; retrying in {delay}ms",
                        self.errors_in_a_row
                    );
                    self.pause(std::time::Duration::from_millis(delay), false)
                        .await?;
                }
                _ => return Err(format!("Download chunk error: {error}")),
            }
            self.source.restart(self.received);
        }
    }

    async fn ensure_not_cancelled(&self) -> Result<(), String> {
        if self
            .state
            .cancelled_transfers
            .read()
            .await
            .contains(self.transfer_id)
        {
            self.state
                .cancelled_transfers
                .write()
                .await
                .remove(self.transfer_id);
            return Err("Transfer cancelled".to_string());
        }
        Ok(())
    }

    /// Wait `delay`, announcing a rate limit to the interface, and stop at once
    /// if the transfer is cancelled meanwhile.
    async fn pause(&self, delay: std::time::Duration, announce: bool) -> Result<(), String> {
        let retry_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64
            + delay.as_millis() as u64;
        let cooldown = |seconds| {
            let _ = self.app.emit(
                "telegram-cooldown",
                TelegramCooldownPayload {
                    operation: "Download",
                    retry_at,
                    seconds,
                    active: seconds > 0,
                },
            );
        };
        if announce {
            cooldown(delay.as_secs());
        }
        let end = tokio::time::Instant::now() + delay;
        let outcome = loop {
            if let Err(cancelled) = self.ensure_not_cancelled().await {
                break Err(cancelled);
            }
            let left = end.saturating_duration_since(tokio::time::Instant::now());
            if left.is_zero() {
                break Ok(());
            }
            tokio::time::sleep(left.min(std::time::Duration::from_millis(100))).await;
        };
        if announce {
            cooldown(0);
        }
        outcome
    }
}

/// The hash this installation recorded for a message it uploaded, if any. An
/// unreadable record only means the file is not checked.
pub(super) async fn recorded_content_hash(
    db: DbConnection,
    account: &crate::workspace::AccountGuard,
    folder_id: Option<i64>,
    message_id: i32,
) -> Option<crate::db::ContentHash> {
    crate::db::content_hash(
        db,
        account.owner,
        crate::commands::file_inventory::folder_key(folder_id),
        message_id,
    )
    .await
    .unwrap_or_else(|error| {
        log::warn!("Could not read the content hash of message {message_id}: {error}");
        None
    })
}

pub(super) fn integrity_failure(expected: &str, actual: &str) -> String {
    format!(
        "Integrity check failed: the file differs from what was uploaded (expected SHA-256 {expected}, received {actual})"
    )
}
