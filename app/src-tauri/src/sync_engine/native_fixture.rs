//! Controlled Telegram boundary for the opt-in native process journeys.
//! The production engine, watchers, local scanner, planner and SQLite remain real.
use super::{planner::FileTree, RemoteFile, SyncPair};
use crate::workspace::AccountGuard;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tauri::{Listener, Manager};
use tokio::sync::Notify;

/// A fixture Telegram channel holding the file messages of one mapping. It
/// stands in for Telegram only: uploads, renames, deletes and scans of the
/// production engine run against it instead of a client.
#[derive(Default)]
struct Channel {
    files: Vec<RemoteFile>,
    contents: HashMap<i32, Vec<u8>>,
    last_id: i32,
    /// Every delete fails while set, like a dead network.
    deletes_fail: bool,
    /// Written over the next uploaded file once it was read, like an editor
    /// saving the file while it uploads.
    edit_next_upload: Option<Vec<u8>>,
    /// The next uploaded file disappears once it was read.
    remove_next_upload: bool,
}

pub(crate) struct NativeSyncFixture {
    pub root: PathBuf,
    started: std::time::Instant,
    owner: Mutex<Option<i64>>,
    remote: Mutex<HashMap<i64, FileTree>>,
    channel: Mutex<Option<Channel>>,
    /// How long every upload takes, and how many ran at the same time.
    upload_delay_ms: AtomicUsize,
    uploads_running: AtomicUsize,
    uploads_peak: AtomicUsize,
    pub scans: AtomicUsize,
    pub probes: AtomicUsize,
    history: Mutex<Vec<Value>>,
    changed: Notify,
}

impl NativeSyncFixture {
    pub fn new(root: PathBuf) -> Self {
        let remote = std::fs::read(root.join("sync-fixture-remote.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self {
            root,
            started: std::time::Instant::now(),
            owner: Mutex::new(None),
            remote: Mutex::new(remote),
            channel: Mutex::new(None),
            upload_delay_ms: AtomicUsize::new(0),
            uploads_running: AtomicUsize::new(0),
            uploads_peak: AtomicUsize::new(0),
            scans: AtomicUsize::new(0),
            probes: AtomicUsize::new(0),
            history: Mutex::new(Vec::new()),
            changed: Notify::new(),
        }
    }

    pub fn set_owner(&self, owner: Option<i64>) {
        *self.owner.lock().unwrap() = owner;
    }

    pub fn probe(&self) -> Option<i64> {
        self.probes.fetch_add(1, Ordering::SeqCst);
        *self.owner.lock().unwrap()
    }

    pub fn owner(&self) -> Option<i64> {
        *self.owner.lock().unwrap()
    }

    /// Counts one scan and refuses it while offline or for another account.
    pub fn admit_scan(&self, account: &AccountGuard) -> Result<(), String> {
        account.validate()?;
        self.scans.fetch_add(1, Ordering::SeqCst);
        match self.owner() {
            Some(owner) if owner == account.owner => Ok(()),
            Some(_) => Err("ACCOUNT_CHANGED: Fixture Telegram account changed".into()),
            None => Err(
                "Telegram is offline; remote tree unavailable, so no reconciliation was attempted"
                    .into(),
            ),
        }
    }

    pub async fn scan(&self, pair: &SyncPair, account: &AccountGuard) -> Result<FileTree, String> {
        self.admit_scan(account)?;
        Ok(self
            .remote
            .lock()
            .unwrap()
            .get(&pair.id)
            .cloned()
            .unwrap_or_default())
    }

    /// The file messages of the fixture channel; `None` when the journey did
    /// not create one.
    pub fn channel_files(&self) -> Option<Vec<RemoteFile>> {
        self.channel
            .lock()
            .unwrap()
            .as_ref()
            .map(|channel| channel.files.clone())
    }

    /// Create the channel if needed and apply the journey's changes to it.
    pub fn configure_channel(&self, request: &Value) -> Result<Value, String> {
        let mut guard = self.channel.lock().unwrap();
        let channel = guard.get_or_insert_with(Channel::default);
        if let Some(fail) = request["failDeletes"].as_bool() {
            channel.deletes_fail = fail;
        }
        if let Some(text) = request["editNextUpload"].as_str() {
            channel.edit_next_upload = Some(text.as_bytes().to_vec());
        }
        if let Some(remove) = request["removeNextUpload"].as_bool() {
            channel.remove_next_upload = remove;
        }
        if let Some(delay) = request["uploadDelayMs"].as_u64() {
            self.upload_delay_ms.store(delay as usize, Ordering::SeqCst);
        }
        if request["peakUploads"] == true {
            return Ok(json!(self.uploads_peak.load(Ordering::SeqCst)));
        }
        // A protected file of another computer, whose path only the vault knows.
        if request["addProtected"] == true {
            channel.last_id += 1;
            channel.files.push(RemoteFile {
                message_id: channel.last_id,
                caption: String::new(),
                document_name: Some("fixture.tdenc".into()),
                media_id: 9_000 + i64::from(channel.last_id),
                file_size: 100,
                created_at: 1_700_000_000,
                edited_at: None,
                sync_path: None,
                plaintext_size: None,
            });
        }
        // A message removed behind the application's back.
        if let Some(id) = request["removeMessage"].as_i64() {
            channel
                .files
                .retain(|file| i64::from(file.message_id) != id);
        }
        Ok(json!(channel
            .files
            .iter()
            .map(|file| json!({
                "messageId": file.message_id,
                "caption": file.caption,
                "name": file.document_name,
                "size": file.file_size,
            }))
            .collect::<Vec<_>>()))
    }

    pub fn has_channel(&self) -> bool {
        self.channel.lock().unwrap().is_some()
    }

    /// Store the file as a new message. Its relative path is the caption, sent
    /// together with the file.
    pub async fn upload(&self, path: &Path, relative_path: &str) -> Result<i32, String> {
        let running = self.uploads_running.fetch_add(1, Ordering::SeqCst) + 1;
        self.uploads_peak.fetch_max(running, Ordering::SeqCst);
        let delay = self.upload_delay_ms.load(Ordering::SeqCst) as u64;
        tokio::time::sleep(Duration::from_millis(delay)).await;
        self.uploads_running.fetch_sub(1, Ordering::SeqCst);
        self.store(path, relative_path)
    }

    fn store(&self, path: &Path, relative_path: &str) -> Result<i32, String> {
        let mut guard = self.channel.lock().unwrap();
        let channel = guard.as_mut().ok_or("No fixture channel")?;
        let file_size = std::fs::metadata(path)
            .map_err(|error| error.to_string())?
            .len();
        let content = std::fs::read(path).map_err(|error| error.to_string())?;
        if let Some(bytes) = channel.edit_next_upload.take() {
            std::fs::write(path, bytes).map_err(|error| error.to_string())?;
        }
        if std::mem::take(&mut channel.remove_next_upload) {
            std::fs::remove_file(path).map_err(|error| error.to_string())?;
        }
        channel.last_id += 1;
        let message_id = channel.last_id;
        channel.contents.insert(message_id, content);
        channel.files.push(RemoteFile {
            message_id,
            caption: relative_path.to_string(),
            document_name: relative_path.rsplit('/').next().map(str::to_owned),
            media_id: 9_000 + i64::from(message_id),
            file_size,
            created_at: 1_700_000_000 + i64::from(message_id),
            edited_at: None,
            sync_path: None,
            plaintext_size: None,
        });
        Ok(message_id)
    }

    pub fn download(&self, message_id: i32, destination: &Path) -> Result<(), String> {
        let guard = self.channel.lock().unwrap();
        let content = guard
            .as_ref()
            .and_then(|channel| channel.contents.get(&message_id))
            .ok_or("The file was not found; refresh the folder")?;
        std::fs::write(destination, content).map_err(|error| error.to_string())
    }

    /// Same answers as the production delete: a missing message is reported as
    /// "not found", not as success.
    pub fn delete(&self, message_id: i32) -> Result<(), String> {
        let mut guard = self.channel.lock().unwrap();
        let channel = guard.as_mut().ok_or("No fixture channel")?;
        if channel.deletes_fail {
            return Err("Fixture Telegram is unreachable; the delete request failed".into());
        }
        let before = channel.files.len();
        channel.files.retain(|file| file.message_id != message_id);
        if channel.files.len() == before {
            return Err("The file was not found; refresh the folder".into());
        }
        Ok(())
    }

    pub fn install_listener(app: &tauri::AppHandle) {
        let handle = app.clone();
        app.listen("sync-status-changed", move |event| {
            // SyncStatus is serialize-only in production; decode just the wire
            // fields needed to capture observable native status transitions.
            let Ok(value) = serde_json::from_str::<Value>(event.payload()) else {
                return;
            };
            let Some(fixture) = handle.try_state::<Arc<NativeSyncFixture>>() else {
                return;
            };
            // Timestamp the observed transitions in the test driver only. This
            // lets the idle benchmark time real timer passes without polling.
            let mut status = value;
            status["fixtureElapsedUs"] = json!(fixture.started.elapsed().as_micros() as u64);
            fixture.history.lock().unwrap().push(status.clone());
            // Wake readers only after the engine has published the new snapshot.
            if status["running"] == false {
                fixture.changed.notify_one();
            }
        });
    }

    pub async fn snapshot(
        &self,
        app: &tauri::AppHandle,
        expected: Option<&str>,
    ) -> Result<Value, String> {
        let wait = async {
            loop {
                let notified = self.changed.notified();
                let status = app.state::<super::SyncEngine>().status.read().await.clone();
                let value = serde_json::to_value(&status).map_err(|error| error.to_string())?;
                let pairs = value["pairs"].as_array().cloned().unwrap_or_default();
                let matches = match expected {
                    Some("waiting") => {
                        !pairs.is_empty()
                            && pairs.iter().all(|pair| {
                                pair["phase"] == "paused" && pair["lastError"] == "Paused by you"
                                    || pair["waitReason"] == "telegram"
                                    || !pair["lastError"].is_null()
                            })
                    }
                    Some("schedule") => pairs.iter().any(|pair| pair["waitReason"] == "schedule"),
                    Some("ready") => {
                        !pairs.is_empty()
                            && pairs.iter().all(|pair| {
                                pair["phase"] == "ready"
                                    || pair["phase"] == "paused"
                                        && pair["lastError"] == "Paused by you"
                            })
                    }
                    Some("error") => pairs.iter().any(|pair| {
                        !pair["lastError"].is_null() && pair["lastError"] != "Paused by you"
                    }),
                    _ => true,
                };
                if matches && !status.running {
                    return Ok(json!({
                        "status":value,
                        "scans":self.scans.load(Ordering::SeqCst),
                        "probes":self.probes.load(Ordering::SeqCst),
                        "history":self.history.lock().unwrap().clone(),
                    }));
                }
                notified.await;
            }
        };
        tokio::time::timeout(Duration::from_secs(8), wait)
            .await
            .map_err(|_| format!("Sync did not publish the expected {expected:?} state"))?
    }
}
