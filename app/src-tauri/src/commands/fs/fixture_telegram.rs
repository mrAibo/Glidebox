//! A controlled stand-in for Telegram's file storage, for the native E2E driver
//! only (feature `native-e2e`). Uploaded bytes stay in memory and are served in
//! chunks as `upload.getFile` would serve them; chosen chunk requests can fail,
//! and stored bytes can be damaged. It is not a Telegram client: real network
//! behaviour, flood limits and message ordering stay a release acceptance check.
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Clone)]
struct Failure {
    chunk: i32,
    times: u32,
    /// What the Telegram client reports for the failed request.
    error: String,
}

struct Telegram {
    files: HashMap<(Option<i64>, i32), Arc<Vec<u8>>>,
    last_id: i32,
    chunk: usize,
    failures: Vec<Failure>,
    started: Instant,
    requests: Vec<Value>,
}

static TELEGRAM: Mutex<Option<Telegram>> = Mutex::new(None);

fn with<T>(operation: impl FnOnce(&mut Telegram) -> T) -> Option<T> {
    TELEGRAM
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .as_mut()
        .map(operation)
}

pub(crate) fn enabled() -> bool {
    with(|_| ()).is_some()
}

/// Switch the fixture on and apply the journey's changes: the chunk size, the
/// requests that fail (`fail`: chunk index, times, and a `flood` wait in
/// seconds or an `error` text) and one damaged byte (`corrupt`).
pub(crate) fn configure(request: &Value) -> Result<Value, String> {
    let mut guard = TELEGRAM.lock().unwrap_or_else(|error| error.into_inner());
    let telegram = guard.get_or_insert_with(|| Telegram {
        files: HashMap::new(),
        last_id: 0,
        chunk: 65_536,
        failures: Vec::new(),
        started: Instant::now(),
        requests: Vec::new(),
    });
    if let Some(chunk) = request["chunk"].as_u64() {
        telegram.chunk = usize::try_from(chunk).map_err(|error| error.to_string())?;
    }
    if let Some(failures) = request["fail"].as_array() {
        telegram.failures = failures
            .iter()
            .map(|failure| {
                let error = match failure["flood"].as_u64() {
                    // The text grammers gives for a 420 answer; production
                    // normalizes it to FLOOD_WAIT_n.
                    Some(seconds) => format!(
                        "request error: rpc error 420: FLOOD_WAIT caused by upload.getFile (value: {seconds})"
                    ),
                    None => failure["error"]
                        .as_str()
                        .unwrap_or("connection reset by peer")
                        .to_string(),
                };
                Failure {
                    chunk: failure["chunk"].as_i64().unwrap_or(0) as i32,
                    times: failure["times"].as_u64().unwrap_or(1) as u32,
                    error,
                }
            })
            .collect();
    }
    if let Some(corrupt) = request.get("corrupt").filter(|value| value.is_object()) {
        let key = (
            corrupt["folder"].as_i64(),
            corrupt["messageId"].as_i64().ok_or("Missing messageId")? as i32,
        );
        let offset = corrupt["offset"].as_u64().ok_or("Missing offset")? as usize;
        let file = telegram.files.get_mut(&key).ok_or("Message not found")?;
        let bytes = Arc::make_mut(file);
        *bytes.get_mut(offset).ok_or("Offset is past the end")? ^= 0xFF;
    }
    Ok(json!({"files": telegram.files.len()}))
}

/// Keep `bytes` as a new message of `folder` and return its id.
pub(crate) fn store(folder: Option<i64>, bytes: Vec<u8>) -> Option<i32> {
    with(|telegram| {
        telegram.last_id += 1;
        telegram
            .files
            .insert((folder, telegram.last_id), Arc::new(bytes));
        telegram.last_id
    })
}

/// Every chunk request so far: its chunk index, the time since the fixture
/// started in milliseconds, and the error it was answered with, if any.
pub(crate) fn requests() -> Value {
    json!(with(|telegram| telegram.requests.clone()).unwrap_or_default())
}

pub(crate) fn open(folder: Option<i64>, message_id: i32) -> Result<Download, String> {
    with(|telegram| {
        telegram
            .files
            .get(&(folder, message_id))
            .map(|bytes| Download {
                bytes: bytes.clone(),
                next: 0,
                spent: false,
            })
    })
    .flatten()
    .ok_or_else(|| "Message not found".to_string())
}

/// One download of a stored message, like grammers' `DownloadIter`.
pub(crate) struct Download {
    bytes: Arc<Vec<u8>>,
    next: i32,
    /// After a failed request the real iterator reports the end of the stream.
    spent: bool,
}

impl Download {
    pub(crate) fn size(&self) -> u64 {
        self.bytes.len() as u64
    }

    /// Continue with chunk `chunk`, as `skip_chunks` does after a failed request.
    pub(crate) fn restart(&mut self, chunk: i32) {
        self.next = chunk;
        self.spent = false;
    }

    pub(crate) async fn next(&mut self) -> Result<Option<Vec<u8>>, String> {
        if self.spent {
            return Ok(None);
        }
        // A request takes a moment, as a round trip does.
        tokio::time::sleep(Duration::from_millis(1)).await;
        let index = self.next;
        let answer = with(|telegram| {
            let failure = telegram
                .failures
                .iter_mut()
                .find(|failure| failure.chunk == index && failure.times > 0)
                .map(|failure| {
                    failure.times -= 1;
                    failure.error.clone()
                });
            let at = telegram.started.elapsed().as_millis() as u64;
            telegram
                .requests
                .push(json!({"chunk": index, "atMs": at, "error": failure}));
            (failure, telegram.chunk)
        })
        .ok_or("The Telegram fixture is not enabled")?;
        if let (Some(error), _) = answer {
            self.spent = true;
            return Err(error);
        }
        let start = index as usize * answer.1;
        if start >= self.bytes.len() {
            return Ok(None);
        }
        self.next += 1;
        Ok(Some(
            self.bytes[start..(start + answer.1).min(self.bytes.len())].to_vec(),
        ))
    }
}
