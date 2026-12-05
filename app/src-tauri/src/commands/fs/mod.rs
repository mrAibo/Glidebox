use crate::bandwidth::{BandwidthManager, BandwidthReservation};
use crate::commands::download_destination::{
    publish_download_file, skip_existing_download, DownloadCollisionPolicy, DownloadOutcome,
};
use crate::commands::utils::{map_error, media_size, resolve_peer};
use crate::crypto::envelope::encrypt_reader::{EncryptingReader, EncryptionSession};
use crate::crypto::envelope::header::{EnvelopeHeader, KeySlotEntry};
use crate::crypto::envelope::key_slot::{wrap_dek, KeySlotContext};
use crate::crypto::kdf;
use crate::crypto::policy;
use crate::crypto::random;
use crate::crypto::registry::{upsert_encrypted_file, EncryptedFileRecord, EncryptedFileState};
use crate::crypto::secret::{SecretBytes, SecretKey};
use crate::db::DbConnection;
use crate::models::{FileMetadata, FolderMetadata};
use crate::resumable_upload::{
    parts_unusable, session_key, ResumableUpload, SourceFingerprint, TelegramSink, UploadError,
    RESUMABLE_FROM_BYTES,
};
use crate::upload_publication;
use crate::vpn_optimizer::{backoff_ms, NetworkConfig};
use crate::TelegramState;
use base64::Engine;
#[cfg(any(target_os = "android", target_os = "ios"))]
use grammers_client::types::Attribute;
use grammers_client::types::{Media, Peer};
#[cfg(not(desktop))]
use grammers_client::InputMessage;
use grammers_tl_types as tl;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlite;
use std::collections::HashMap;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use tauri::{Emitter, Manager, State};
use tokio::sync::oneshot;

mod common;
mod download;
mod download_source;
mod file_ops;
#[cfg(feature = "native-e2e")]
pub(crate) mod fixture_telegram;
mod folder_tools;
mod folders;
mod integrity;
mod listing;
mod remote_upload;
mod transfer_support;
mod upload;

pub(crate) use common::*;
pub use download::*;
use download_source::{
    fixture_active, integrity_failure, open_remote_file, recorded_content_hash, ChunkReader,
    ChunkSource, RemoteFile,
};
pub use file_ops::*;
pub use folder_tools::*;
pub use folders::*;
pub use integrity::*;
pub use listing::*;
pub use remote_upload::*;
pub(crate) use transfer_support::*;
pub use upload::*;

// Android staging helpers stay in this file, as they did in the former fs.rs.

fn url_decode(s: &str) -> String {
    let mut result = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(byte) = u8::from_str_radix(hex, 16) {
                    result.push(byte);
                    i += 3;
                    continue;
                }
            }
        }
        result.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&result).into_owned()
}

pub fn clean_android_path(raw_path: &str) -> String {
    let decoded = url_decode(raw_path);
    log::info!("URL Decoded path: {}", decoded);
    let mut cleaned = decoded;
    if cleaned.starts_with("raw%3/") {
        cleaned = cleaned.replace("raw%3/", "/");
    }
    if cleaned.starts_with("raw://") {
        cleaned = cleaned.replace("raw://", "/");
    } else if cleaned.starts_with("file://") {
        cleaned = cleaned.replace("file://", "");
    } else if cleaned.starts_with("raw:") {
        cleaned = cleaned.replace("raw:", "");
    }
    if !cleaned.starts_with("content://") {
        cleaned = cleaned.replace("//", "/");
    }
    log::info!("Cleaned absolute path: {}", cleaned);
    cleaned
}

#[cfg(target_os = "android")]
pub fn copy_to_android_cache(raw_path: &str) -> Result<String, String> {
    log::info!("JNI copy_to_android_cache started for path: {}", raw_path);
    let ctx_obj = ndk_context::android_context();
    let vm = unsafe { jni::JavaVM::from_raw(ctx_obj.vm().cast()) }
        .map_err(|e| format!("Failed to get JavaVM: {}", e))?;
    let mut env = vm
        .attach_current_thread()
        .map_err(|e| format!("Failed to attach thread: {}", e))?;

    let ctx = unsafe { jni::objects::JObject::from_raw(ctx_obj.context().cast()) };

    // 1. URL Decode & Clean Path in Rust
    let cleaned = clean_android_path(raw_path);
    log::info!("JNI Cleaned path: {}", cleaned);

    // 2. Check if the main thread already pre-cached this URI.
    //    This is the primary path for content:// URIs — the background thread
    //    MUST NOT call ContentResolver.openInputStream() directly.
    if cleaned.starts_with("content://")
        || cleaned.starts_with("msf:")
        || cleaned.starts_with("/msf:")
        || cleaned.contains("msf%")
    {
        // Retrieve globally cached MainActivity class reference
        let main_class = crate::jni_cache::get_main_activity_jclass().ok_or_else(|| {
            "JNI: MainActivity class reference was NOT cached globally!".to_string()
        })?;

        // Step A: Check if onActivityResult pre-cached this URI.
        // Validate the cached file is non-empty before accepting it.
        {
            let j_uri_str = env
                .new_string(raw_path)
                .map_err(|e| format!("Failed to create URI string: {}", e))?;
            let cached_result = env.call_static_method(
                &main_class,
                "getCachedPath",
                "(Ljava/lang/String;)Ljava/lang/String;",
                &[jni::objects::JValue::from(&j_uri_str)],
            );
            if let Ok(cached_val) = cached_result {
                if let Ok(cached_jobj) = cached_val.l() {
                    if !cached_jobj.is_null() {
                        let cached_jstr: jni::objects::JString = cached_jobj.into();
                        if let Ok(cached_path) = env.get_string(&cached_jstr).map(String::from) {
                            if !cached_path.is_empty() {
                                // Validate the cached file actually exists and has content
                                match std::fs::metadata(&cached_path) {
                                    Ok(meta) if meta.len() > 0 => {
                                        log::info!("JNI: Found valid pre-cached path for URI: {} ({} bytes)", cached_path, meta.len());
                                        return Ok(cached_path);
                                    }
                                    Ok(meta) => {
                                        log::warn!("JNI: Pre-cache wrote invalid file: {} ({} bytes). Falling back to InputStream.", cached_path, meta.len());
                                    }
                                    Err(e) => {
                                        log::warn!("JNI: Pre-cached file missing: {} ({}). Falling back to InputStream.", cached_path, e);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            let _ = env.exception_clear();
        }

        // Step B: HARD BOUNDARY fallback — call getLocalFileFromUri() which posts the
        // ContentResolver.openInputStream work to the MAIN thread and blocks until done.
        // Background thread NEVER touches ContentResolver directly.
        // Validate the returned file is non-empty before accepting it.
        {
            log::info!(
                "JNI: Pre-cache miss or invalid. Calling getLocalFileFromUri on main thread: {}",
                raw_path
            );
            let j_uri_fallback = env
                .new_string(raw_path)
                .map_err(|e| format!("Failed to create URI string for fallback: {}", e))?;
            let fallback_result = env.call_static_method(
                &main_class,
                "getLocalFileFromUri",
                "(Ljava/lang/String;)Ljava/lang/String;",
                &[jni::objects::JValue::from(&j_uri_fallback)],
            );
            if let Ok(fallback_val) = fallback_result {
                if let Ok(fallback_jobj) = fallback_val.l() {
                    if !fallback_jobj.is_null() {
                        let fallback_jstr: jni::objects::JString = fallback_jobj.into();
                        if let Ok(fallback_path) = env.get_string(&fallback_jstr).map(String::from)
                        {
                            if !fallback_path.is_empty() {
                                // Validate the fallback file actually exists and has content
                                match std::fs::metadata(&fallback_path) {
                                    Ok(meta) if meta.len() > 0 => {
                                        log::info!("JNI: getLocalFileFromUri succeeded with valid file: {} ({} bytes)", fallback_path, meta.len());
                                        return Ok(fallback_path);
                                    }
                                    Ok(meta) => {
                                        log::warn!("JNI: getLocalFileFromUri wrote invalid file: {} ({} bytes). Falling back to InputStream.", fallback_path, meta.len());
                                    }
                                    Err(e) => {
                                        log::warn!("JNI: getLocalFileFromUri file missing: {} ({}). Falling back to InputStream.", fallback_path, e);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            let _ = env.exception_clear();
        }

        // Step C: All pre-cache paths failed or returned empty files.
        // Fall through to the raw InputStream approach below (step 3+).
        log::info!("JNI: Pre-cache and getLocalFileFromUri both failed or returned empty. Falling through to raw InputStream copy.");
    }

    // 3. Parse URI (fallback for non-content:// paths or pre-cache misses)
    let uri_class = env
        .find_class("android/net/Uri")
        .map_err(|e| format!("Failed to find android/net/Uri: {}", e))?;
    let j_cleaned = env
        .new_string(&cleaned)
        .map_err(|e| format!("Failed to create Java string: {}", e))?;
    let uri_val = env
        .call_static_method(
            &uri_class,
            "parse",
            "(Ljava/lang/String;)Landroid/net/Uri;",
            &[jni::objects::JValue::from(&j_cleaned)],
        )
        .map_err(|e| format!("Failed to parse URI: {}", e))?;

    let uri = uri_val
        .l()
        .map_err(|e| format!("URI result is not an object: {}", e))?;

    if uri.is_null() {
        return Err("Parsed URI is null".to_string());
    }

    // 4. Get ContentResolver
    let content_resolver = env
        .call_method(
            &ctx,
            "getContentResolver",
            "()Landroid/content/ContentResolver;",
            &[],
        )
        .map_err(|e| format!("Failed to get ContentResolver: {}", e))?
        .l()
        .map_err(|e| format!("ContentResolver is not an object: {}", e))?;

    // 5. Take Persistable URI Permission (best-effort, won't throw if it fails)
    if cleaned.starts_with("content://") {
        let intent_class = env
            .find_class("android/content/Intent")
            .map_err(|e| format!("Failed to find android/content/Intent: {}", e))?;
        if let Ok(flag_val) =
            env.get_static_field(&intent_class, "FLAG_GRANT_READ_URI_PERMISSION", "I")
        {
            if let Ok(flag_grant_read) = flag_val.i() {
                let res = env.call_method(
                    &content_resolver,
                    "takePersistableUriPermission",
                    "(Landroid/net/Uri;I)V",
                    &[
                        jni::objects::JValue::from(&uri),
                        jni::objects::JValue::from(flag_grant_read),
                    ],
                );
                if res.is_err() {
                    log::warn!("JNI: takePersistableUriPermission failed; clearing exception.");
                    let _ = env.exception_clear();
                }
            }
        }
    }

    // 6. Open Input Stream
    let input_stream = env
        .call_method(
            &content_resolver,
            "openInputStream",
            "(Landroid/net/Uri;)Ljava/io/InputStream;",
            &[jni::objects::JValue::from(&uri)],
        )
        .map_err(|e| format!("Failed to openInputStream: {}", e))?
        .l()
        .map_err(|e| format!("InputStream is not an object: {}", e))?;

    if input_stream.is_null() {
        return Err("InputStream is null".to_string());
    }

    // 7. Get Cache Dir
    let cache_dir_file = env
        .call_method(&ctx, "getCacheDir", "()Ljava/io/File;", &[])
        .map_err(|e| format!("Failed to getCacheDir: {}", e))?
        .l()
        .map_err(|e| format!("Cache dir is not an object: {}", e))?;

    let cache_path_jstr = env
        .call_method(
            &cache_dir_file,
            "getAbsolutePath",
            "()Ljava/lang/String;",
            &[],
        )
        .map_err(|e| format!("Failed to get absolute path of cache: {}", e))?
        .l()
        .map_err(|e| format!("Cache path is not String: {}", e))?;

    let cache_path_jstring: jni::objects::JString = cache_path_jstr.into();
    let cache_path: String = env
        .get_string(&cache_path_jstring)
        .map_err(|e| format!("Failed to convert cache path to Rust: {}", e))?
        .into();

    // 8. Get display name or file name
    let mut file_name = "temp_upload".to_string();
    if cleaned.starts_with("content://") {
        let cursor_val = env.call_method(
            &content_resolver,
            "query",
            "(Landroid/net/Uri;[Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;Ljava/lang/String;)Landroid/database/Cursor;",
            &[
                jni::objects::JValue::from(&uri),
                jni::objects::JValue::from(&jni::objects::JObject::null()),
                jni::objects::JValue::from(&jni::objects::JObject::null()),
                jni::objects::JValue::from(&jni::objects::JObject::null()),
                jni::objects::JValue::from(&jni::objects::JObject::null()),
            ],
        );

        if let Ok(c_res) = cursor_val {
            if let Ok(cursor_obj) = c_res.l() {
                if !cursor_obj.is_null() {
                    let j_display_name = env
                        .new_string("_display_name")
                        .map_err(|e| format!("Failed to create display name string: {}", e))?;

                    let col_index = env
                        .call_method(
                            &cursor_obj,
                            "getColumnIndex",
                            "(Ljava/lang/String;)I",
                            &[jni::objects::JValue::from(&j_display_name)],
                        )
                        .ok()
                        .and_then(|r| r.i().ok())
                        .unwrap_or(-1);

                    let has_first = env
                        .call_method(&cursor_obj, "moveToFirst", "()Z", &[])
                        .ok()
                        .and_then(|r| r.z().ok())
                        .unwrap_or(false);

                    if col_index != -1 && has_first {
                        if let Ok(name_val) = env.call_method(
                            &cursor_obj,
                            "getString",
                            "(I)Ljava/lang/String;",
                            &[jni::objects::JValue::from(col_index)],
                        ) {
                            if let Ok(name_jstr_obj) = name_val.l() {
                                if !name_jstr_obj.is_null() {
                                    let name_jstring: jni::objects::JString = name_jstr_obj.into();
                                    if let Ok(name_rust) =
                                        env.get_string(&name_jstring).map(String::from)
                                    {
                                        file_name = name_rust;
                                    }
                                }
                            }
                        }
                    }
                    let _ = env.call_method(&cursor_obj, "close", "()V", &[]);
                }
            }
        }
    } else {
        if let Some(name) = std::path::Path::new(&cleaned).file_name() {
            file_name = name.to_string_lossy().to_string();
        }
    }

    // 9. Create cache file destination
    let cache_file_name = format!(
        "upload_{}_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis(),
        file_name
    );
    let dest_path = std::path::Path::new(&cache_path).join(cache_file_name);
    let dest_path_str = dest_path.to_string_lossy().to_string();

    // 10. Read InputStream bytes and write to local file in Rust (with retry).
    //    Uses a helper to avoid duplicating the read loop between first attempt and retry.

    // Helper: read all bytes from an InputStream JObject and write them to dest_path.
    // Returns Ok(total_bytes_read) on success, or Err(message) on failure.
    // Closes the stream when done (both on success and on read failure).
    let read_stream_to_file = |env: &mut jni::JNIEnv,
                               stream: &jni::objects::JObject,
                               dest_path: &str|
     -> Result<u64, String> {
        let mut out_file = std::fs::File::create(dest_path)
            .map_err(|e| format!("Failed to create destination cache file: {}", e))?;

        const BUFFER_SIZE: i32 = 65536;
        let byte_array = env
            .new_byte_array(BUFFER_SIZE)
            .map_err(|e| format!("Failed to create Java byte array: {}", e))?;

        let mut total_read: u64 = 0;
        loop {
            let bytes_read = match env.call_method(
                stream,
                "read",
                "([B)I",
                &[jni::objects::JValue::from(&byte_array)],
            ) {
                Ok(val) => match val.i() {
                    Ok(n) => n,
                    Err(e) => return Err(format!("read result error: {}", e)),
                },
                Err(e) => {
                    let _ = env.exception_clear();
                    return Err(format!("Failed to read from InputStream: {}", e));
                }
            };

            if bytes_read <= 0 {
                break;
            }

            let java_bytes = env
                .convert_byte_array(&byte_array)
                .map_err(|e| format!("Failed to convert Java byte array: {}", e))?;

            use std::io::Write;
            out_file
                .write_all(&java_bytes[..bytes_read as usize])
                .map_err(|e| format!("Failed to write bytes to cache file: {}", e))?;
            total_read += bytes_read as u64;
        }

        let _ = env.call_method(stream, "close", "()V", &[]);

        // Validate the written file is non-empty
        match std::fs::metadata(dest_path) {
            Ok(meta) if meta.len() > 0 => Ok(total_read),
            Ok(meta) => Err(format!(
                "File written is {} bytes (read {} bytes from stream)",
                meta.len(),
                total_read
            )),
            Err(e) => Err(format!("Result file missing: {}", e)),
        }
    };

    // First attempt: use the already-opened input_stream
    match read_stream_to_file(&mut env, &input_stream, &dest_path_str) {
        Ok(total_read) => {
            log::info!(
                "JNI InputStream first attempt succeeded: {} ({} bytes)",
                dest_path_str,
                total_read
            );
            return Ok(dest_path_str);
        }
        Err(err) => {
            log::warn!("JNI InputStream first attempt failed: {}. Retrying...", err);
        }
    }

    // Retry: re-open the InputStream and try again
    log::info!("JNI InputStream retry attempt for: {}", dest_path_str);
    let retry_result = env.call_method(
        &content_resolver,
        "openInputStream",
        "(Landroid/net/Uri;)Ljava/io/InputStream;",
        &[jni::objects::JValue::from(&uri)],
    );
    let retry_stream = match retry_result {
        Ok(val) => match val.l() {
            Ok(obj) if !obj.is_null() => obj,
            _ => return Err("Retry: Failed to open InputStream".to_string()),
        },
        Err(e) => {
            let _ = env.exception_clear();
            return Err(format!("Retry: Failed to open InputStream: {}", e));
        }
    };

    match read_stream_to_file(&mut env, &retry_stream, &dest_path_str) {
        Ok(total_read) => {
            log::info!(
                "JNI InputStream retry succeeded: {} ({} bytes)",
                dest_path_str,
                total_read
            );
            Ok(dest_path_str)
        }
        Err(err) => Err(format!("InputStream copy failed after retry: {}", err)),
    }
}
#[cfg(not(target_os = "android"))]
pub fn copy_to_android_cache(_raw_path: &str) -> Result<String, String> {
    Err("Not supported on this platform".to_string())
}

#[tauri::command]
pub async fn cmd_stage_android_upload(
    path: String,
    app_handle: tauri::AppHandle,
) -> Result<String, String> {
    #[cfg(target_os = "android")]
    {
        use tauri::Manager;

        let remove_intermediate =
            path.contains("content://") || path.contains("msf:") || path.contains("msf%");
        let copied_path = tokio::task::spawn_blocking(move || {
            if path.contains("content://") || path.contains("msf:") || path.contains("msf%") {
                copy_to_android_cache(&path)
            } else {
                let metadata = std::fs::metadata(&path)
                    .map_err(|error| format!("Unable to inspect Android upload source: {error}"))?;
                if !metadata.is_file() || metadata.len() == 0 {
                    return Err("Android upload source is missing or empty".to_string());
                }
                Ok(path)
            }
        })
        .await
        .map_err(|error| format!("Android upload staging task failed: {error}"))??;
        let copied_path = std::path::PathBuf::from(copied_path);
        let file_name = copied_path
            .file_name()
            .filter(|name| !name.is_empty())
            .ok_or("Android upload staging produced an invalid filename")?
            .to_os_string();
        let staging_root = app_handle
            .path()
            .app_data_dir()
            .map_err(|error| format!("Unable to locate Android app storage: {error}"))?
            .join("android-transfer-staging");
        let unique_directory = format!(
            "{}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis(),
            rand::random::<u64>()
        );
        let destination_directory = staging_root.join(unique_directory);
        tokio::fs::create_dir_all(&destination_directory)
            .await
            .map_err(|error| {
                format!("Unable to create Android upload staging directory: {error}")
            })?;
        let destination = destination_directory.join(file_name);
        // Content URIs are first materialized in the app cache. Cache and app
        // data normally share a filesystem, so an atomic rename avoids reading
        // and writing the entire upload twice. Preserve the copy fallback for
        // OEMs that place these directories on different filesystems.
        let preserve_result = if remove_intermediate {
            match tokio::fs::rename(&copied_path, &destination).await {
                Ok(()) => Ok(()),
                Err(_) => match tokio::fs::copy(&copied_path, &destination).await {
                    Ok(_) => {
                        let _ = tokio::fs::remove_file(&copied_path).await;
                        Ok(())
                    }
                    Err(error) => Err(error),
                },
            }
        } else {
            tokio::fs::copy(&copied_path, &destination)
                .await
                .map(|_| ())
        };
        if let Err(error) = preserve_result {
            if remove_intermediate {
                let _ = tokio::fs::remove_file(&copied_path).await;
            }
            let _ = tokio::fs::remove_dir_all(&destination_directory).await;
            return Err(format!(
                "Unable to preserve the Android upload for recovery: {error}"
            ));
        }
        let staged_size = tokio::fs::metadata(&destination)
            .await
            .map(|metadata| metadata.len())
            .unwrap_or(0);
        if staged_size == 0 {
            let _ = tokio::fs::remove_dir_all(&destination_directory).await;
            return Err("Android upload staging produced an empty file".to_string());
        }
        Ok(destination.to_string_lossy().into_owned())
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (path, app_handle);
        Err("Android upload staging is unavailable on this platform".to_string())
    }
}

#[tauri::command]
pub async fn cmd_delete_android_staged_upload(
    path: String,
    app_handle: tauri::AppHandle,
) -> Result<(), String> {
    #[cfg(target_os = "android")]
    {
        use tauri::Manager;

        let staging_root = app_handle
            .path()
            .app_data_dir()
            .map_err(|error| format!("Unable to locate Android app storage: {error}"))?
            .join("android-transfer-staging");
        let target = std::path::PathBuf::from(path);
        if tokio::fs::metadata(&target).await.is_err() {
            return Ok(());
        }
        let canonical_root = tokio::fs::canonicalize(&staging_root)
            .await
            .map_err(|error| format!("Unable to validate Android upload storage: {error}"))?;
        let canonical_target = tokio::fs::canonicalize(&target)
            .await
            .map_err(|error| format!("Unable to validate staged Android upload: {error}"))?;
        if !canonical_target.starts_with(&canonical_root) {
            return Err("Refusing to remove a file outside Android upload staging".to_string());
        }
        tokio::fs::remove_file(&canonical_target)
            .await
            .map_err(|error| format!("Unable to remove staged Android upload: {error}"))?;
        if let Some(parent) = canonical_target.parent() {
            if parent.parent() == Some(canonical_root.as_path()) {
                let _ = tokio::fs::remove_dir(parent).await;
            }
        }
        Ok(())
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (path, app_handle);
        Err("Android upload staging is unavailable on this platform".to_string())
    }
}
