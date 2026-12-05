use super::*;

pub(super) const MAX_ZIP_FILE_COUNT: usize = 100_000;

pub(super) fn zip_artifact_root(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    use tauri::Manager;
    let root = app
        .path()
        .app_cache_dir()
        .map_err(|error| format!("Unable to locate the application cache: {error}"))?
        .join("transfer-zips");
    std::fs::create_dir_all(&root)
        .map_err(|error| format!("Unable to create the ZIP staging directory: {error}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700))
            .map_err(|error| format!("Unable to protect the ZIP staging directory: {error}"))?;
    }
    root.canonicalize()
        .map_err(|error| format!("Unable to resolve the ZIP staging directory: {error}"))
}

pub(super) fn is_owned_zip_artifact(root: &std::path::Path, path: &std::path::Path) -> bool {
    let Ok(relative) = path.strip_prefix(root) else {
        return false;
    };
    let components = relative.components().collect::<Vec<_>>();
    if components.len() != 2 {
        return false;
    }
    let Some(directory) = components[0].as_os_str().to_str() else {
        return false;
    };
    let Some(filename) = components[1].as_os_str().to_str() else {
        return false;
    };
    uuid::Uuid::parse_str(directory).is_ok()
        && std::path::Path::new(filename)
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"))
}

/// Zip a folder's contents into an application-owned temporary file and return the path.
/// The resulting zip preserves the relative directory structure.
#[tauri::command]
pub async fn cmd_zip_folder(folder_path: String, app: tauri::AppHandle) -> Result<String, String> {
    let folder_path = if cfg!(target_os = "android") {
        clean_android_path(&folder_path)
    } else {
        folder_path
    };
    // Without a known Premium flag the ordinary limit applies.
    let premium = app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())
        .and_then(|root| crate::workspace::AccountGuard::open(&root, None))
        .is_ok_and(|account| account.is_premium());
    zip_folder_at(
        zip_artifact_root(&app)?,
        folder_path,
        policy::telegram_max_file_size(premium),
    )
    .await
}

/// Archive `folder_path` below `zip_root`, refusing sources or archives above `limit` bytes.
pub(crate) async fn zip_folder_at(
    zip_root: std::path::PathBuf,
    folder_path: String,
    limit: u64,
) -> Result<String, String> {
    let src = std::path::Path::new(&folder_path)
        .canonicalize()
        .map_err(|e| format!("Invalid folder path: {}", e))?;
    if !src.is_dir() {
        return Err(format!("'{}' is not a directory", folder_path));
    }

    let folder_name = src
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "folder".to_string());

    let artifact_directory = zip_root.join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir(&artifact_directory)
        .map_err(|error| format!("Unable to create private ZIP staging: {error}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&artifact_directory, std::fs::Permissions::from_mode(0o700))
            .map_err(|error| format!("Unable to protect private ZIP staging: {error}"))?;
    }
    let zip_path = artifact_directory.join(format!("{}.zip", folder_name));
    let src_owned = src.clone();
    let out_path = zip_path.clone();

    // Run blocking I/O on a dedicated thread so we don't stall the async runtime
    let zip_result = tokio::task::spawn_blocking(move || {
        let mut entries = Vec::new();
        let mut file_count = 0usize;
        let mut source_bytes = 0u64;
        for entry in walkdir::WalkDir::new(&src_owned).follow_links(false) {
            let entry = entry.map_err(|error| format!("Unable to read folder entry: {error}"))?;
            if entry.file_type().is_symlink() {
                return Err(format!(
                    "Symbolic links are not included in folder uploads: {}",
                    entry.path().display()
                ));
            }
            if entry.file_type().is_file() {
                file_count = file_count.saturating_add(1);
                if file_count > MAX_ZIP_FILE_COUNT {
                    return Err(format!(
                        "Folder upload exceeds the {MAX_ZIP_FILE_COUNT} file safety limit"
                    ));
                }
                let size = entry
                    .metadata()
                    .map_err(|error| format!("Unable to read {}: {error}", entry.path().display()))?
                    .len();
                source_bytes = source_bytes.saturating_add(size);
                if source_bytes > limit {
                    return Err(format!(
                        "Folder is too large to archive. {}",
                        policy::file_limit_message(limit)
                    ));
                }
            }
            entries.push(entry);
        }

        let mut options = std::fs::OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options
            .open(&out_path)
            .map_err(|e| format!("Failed to create zip file: {}", e))?;
        let mut zip_writer = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);

        for entry in entries {
            let path = entry.path();
            let relative = path.strip_prefix(&src_owned).unwrap_or(path);

            if entry.file_type().is_file() {
                let name = relative.to_string_lossy().replace('\\', "/");
                zip_writer
                    .start_file(&name, options)
                    .map_err(|e| format!("Failed to add '{}': {}", name, e))?;
                let mut f = std::fs::File::open(path)
                    .map_err(|e| format!("Failed to open '{}': {}", name, e))?;
                let copied = std::io::copy(&mut f, &mut zip_writer)
                    .map_err(|e| format!("Failed to write '{}': {}", name, e))?;
                let expected = f
                    .metadata()
                    .map_err(|error| format!("Unable to verify '{}': {error}", name))?
                    .len();
                if copied != expected {
                    return Err(format!("Source file changed while archiving: {name}"));
                }
            } else if entry.file_type().is_dir() && path != src_owned {
                let dir_name = format!("{}/", relative.to_string_lossy().replace('\\', "/"));
                zip_writer
                    .add_directory(&dir_name, options)
                    .map_err(|e| format!("Failed to add dir '{}': {}", dir_name, e))?;
            }
        }

        zip_writer
            .finish()
            .map_err(|e| format!("Failed to finalize zip: {}", e))?;
        let size = std::fs::metadata(&out_path).map(|m| m.len()).unwrap_or(0);
        if size > limit {
            return Err(format!(
                "Created ZIP is too large to upload. {}",
                policy::file_limit_message(limit)
            ));
        }
        Ok::<(String, u64), String>((out_path.to_string_lossy().to_string(), size))
    })
    .await
    .map_err(|e| format!("Zip task panicked: {}", e))?
    .map_err(|e: String| e);

    let (zip_path_str, zip_size) = match zip_result {
        Ok(result) => result,
        Err(error) => {
            let _ = std::fs::remove_file(&zip_path);
            let _ = std::fs::remove_dir(&artifact_directory);
            return Err(error);
        }
    };
    if let Err(error) = crate::temp_artifacts::register(&zip_path) {
        let _ = std::fs::remove_file(&zip_path);
        let _ = std::fs::remove_dir(&artifact_directory);
        return Err(error);
    }

    log::info!(
        "Zipped '{}' -> '{}' ({} bytes)",
        folder_name,
        zip_path_str,
        zip_size
    );

    Ok(zip_path_str)
}

/// Delete a temporary artifact created and registered by this app.
#[tauri::command]
pub async fn cmd_delete_temp_zip(path: String, app: tauri::AppHandle) -> Result<(), String> {
    let path_clone = path.clone();
    let zip_root = zip_artifact_root(&app)?;
    tokio::task::spawn_blocking(move || {
        let p = std::path::Path::new(&path_clone);
        if !p.exists() {
            return Ok(());
        }
        let canonical_p = p
            .canonicalize()
            .map_err(|e| format!("Invalid path: {}", e))?;
        if !crate::temp_artifacts::is_registered(&canonical_p)? {
            if !is_owned_zip_artifact(&zip_root, &canonical_p) {
                return Err("Refusing to delete an unregistered temporary artifact".to_string());
            }
            // ZIP queue recovery can legitimately outlive the process-local
            // registry. Only the strict app-owned UUID/file layout is restored.
            crate::temp_artifacts::register(&canonical_p)?;
        }
        let deleted = crate::temp_artifacts::delete_registered(&canonical_p)?;
        if deleted.starts_with(&zip_root) {
            if let Some(parent) = deleted.parent() {
                let _ = std::fs::remove_dir(parent);
            }
        }
        log::info!("Cleaned up temp zip: {}", path_clone);
        Ok(())
    })
    .await
    .map_err(|e| format!("Task panicked: {}", e))?
}

/// Toggle a folder (channel) between private and public.
/// When making public, a username is generated from the channel title.
/// When making private, the username is removed.
#[tauri::command]
pub async fn cmd_toggle_folder_visibility(
    folder_id: i64,
    make_public: bool,
    desired_username: Option<String>,
    state: State<'_, TelegramState>,
    db_pool: State<'_, DbConnection>,
) -> Result<FolderMetadata, String> {
    let client_opt = { state.client.lock().await.clone() };

    let mut folder = if client_opt.is_none() {
        disconnected_folder_stand_in(
            "Changed visibility of",
            FolderMetadata {
                id: folder_id,
                name: "Mock Folder".to_string(),
                parent_id: None,
                username: if make_public { desired_username } else { None },
                is_public: make_public,
                group_id: None,
                display_order: 0,
            },
        )?
    } else {
        let client = client_opt.ok_or_else(|| "Client not connected".to_string())?;

        let peer = resolve_peer(&client, Some(folder_id), &state.peer_cache).await?;
        let (channel_id, access_hash) = match &peer {
            Peer::Channel(c) => (
                c.raw.id,
                c.raw.access_hash.ok_or("No access hash for channel")?,
            ),
            _ => return Err("Only channels (folders) can be toggled.".to_string()),
        };

        let input_channel = tl::enums::InputChannel::Channel(tl::types::InputChannel {
            channel_id,
            access_hash,
        });

        // Extract channel name from the resolved peer for the return value
        let channel_name = match &peer {
            Peer::Channel(c) => c
                .raw
                .title
                .replace(" [TD]", "")
                .replace(" [td]", "")
                .trim()
                .to_string(),
            _ => "Folder".to_string(),
        };

        if make_public {
            // Generate a username from the desired_username or channel title.
            // If desired_username is provided AND non-empty, use it directly;
            // otherwise auto-generate from the channel title.
            let username = if let Some(ref u) = desired_username {
                if !u.is_empty() {
                    Some(u.clone())
                } else {
                    None // empty string → fall through to auto-generation below
                }
            } else {
                None
            };

            let username = match username {
                Some(given) => {
                    // User-provided username: check availability first
                    let available = client
                        .invoke(&tl::functions::channels::CheckUsername {
                            channel: tl::enums::InputChannel::Channel(tl::types::InputChannel {
                                channel_id,
                                access_hash,
                            }),
                            username: given.clone(),
                        })
                        .await
                        .map_err(|e| {
                            format!("Failed to check username availability: {}", map_error(e))
                        })?;
                    if !available {
                        return Err(format!(
                            "Username '{}' is not available. Try a different one.",
                            given
                        ));
                    }
                    given
                }
                None => {
                    // Auto-generate username from channel title
                    // channel_name already has [TD] stripped above
                    let mut base = channel_name
                        .clone()
                        .to_lowercase()
                        .chars()
                        .filter(|c| c.is_alphanumeric() || *c == '_')
                        .take(30)
                        .collect::<String>();
                    if base.len() < 5 {
                        let suffix: String = (0..6)
                            .map(|_| char::from(b'a' + (rand::random::<u8>() % 26)))
                            .collect();
                        base = format!("{}_{}", base, suffix);
                    }
                    // Try to find an available username
                    let mut candidate = base.clone();
                    for attempt in 1..=10 {
                        match client
                            .invoke(&tl::functions::channels::CheckUsername {
                                channel: tl::enums::InputChannel::Channel(
                                    tl::types::InputChannel {
                                        channel_id,
                                        access_hash,
                                    },
                                ),
                                username: candidate.clone(),
                            })
                            .await
                        {
                            Ok(true) => break,
                            _ => {
                                candidate = format!("{}{}", base, attempt);
                                if attempt == 10 {
                                    return Err(
                                        "Could not find an available username after 10 attempts"
                                            .to_string(),
                                    );
                                }
                            }
                        }
                    }
                    candidate
                }
            };

            log::info!("Setting channel {} username to '{}'", channel_id, username);
            client
                .invoke(&tl::functions::channels::UpdateUsername {
                    channel: input_channel,
                    username: username.clone(),
                })
                .await
                .map_err(|e| format!("Failed to set username: {}", map_error(e)))?;

            FolderMetadata {
                id: channel_id,
                name: channel_name,
                parent_id: None,
                username: Some(username),
                is_public: true,
                group_id: None,
                display_order: 0,
            }
        } else {
            // Make private: remove username
            log::info!("Removing username from channel {}", channel_id);
            client
                .invoke(&tl::functions::channels::UpdateUsername {
                    channel: input_channel,
                    username: String::new(),
                })
                .await
                .map_err(|e| format!("Failed to remove username: {}", map_error(e)))?;

            FolderMetadata {
                id: channel_id,
                name: channel_name,
                parent_id: None,
                username: None,
                is_public: false,
                group_id: None,
                display_order: 0,
            }
        }
    };

    // Update SQLite cache
    let folder_id_for_db = folder.id;
    let folder_username_for_db = folder.username.clone();
    let folder_is_public_for_db = folder.is_public;
    let (group_id, display_order) =
        crate::db::with_connection(db_pool.inner().clone(), move |conn| {
            let mut stmt = conn
                .prepare(
                    "UPDATE folder_metadata SET username = ?, is_public = ? WHERE channel_id = ?",
                )
                .map_err(|e: sqlite::Error| e.to_string())?;
            stmt.bind((1, folder_username_for_db.as_deref()))
                .map_err(|e: sqlite::Error| e.to_string())?;
            stmt.bind((2, if folder_is_public_for_db { 1 } else { 0 }))
                .map_err(|e: sqlite::Error| e.to_string())?;
            stmt.bind((3, folder_id_for_db))
                .map_err(|e: sqlite::Error| e.to_string())?;
            stmt.next().map_err(|e: sqlite::Error| e.to_string())?;

            // Retrieve group_id and display_order from DB to ensure they are returned correctly
            let mut fm_stmt = conn
                .prepare("SELECT group_id, display_order FROM folder_metadata WHERE channel_id = ?")
                .map_err(|e: sqlite::Error| e.to_string())?;
            fm_stmt
                .bind((1, folder_id_for_db))
                .map_err(|e: sqlite::Error| e.to_string())?;
            if let sqlite::State::Row = fm_stmt.next().map_err(|e: sqlite::Error| e.to_string())? {
                let group_id = fm_stmt
                    .read::<Option<i64>, _>("group_id")
                    .ok()
                    .flatten()
                    .map(|id| id as i32);
                let display_order = fm_stmt
                    .read::<i64, _>("display_order")
                    .map_err(|e: sqlite::Error| e.to_string())?
                    as i32;
                return Ok((group_id, display_order));
            }
            Ok((None, 0))
        })
        .await?;
    folder.group_id = group_id;
    folder.display_order = display_order;

    Ok(folder)
}

/// Export a Telegram invite link for a folder (channel).
/// For public channels, returns the t.me/username link directly.
/// For private channels, exports a hash-based invite link via the API.
#[derive(Debug, Serialize)]
pub struct FolderInviteInfo {
    pub link: String,
    pub is_public: bool,
    pub username: Option<String>,
}

#[tauri::command]
pub async fn cmd_export_folder_invite(
    folder_id: i64,
    state: State<'_, TelegramState>,
) -> Result<FolderInviteInfo, String> {
    let client_opt = { state.client.lock().await.clone() };

    #[cfg(debug_assertions)]
    if client_opt.is_none() {
        log::info!("[MOCK] Export invite for folder {}", folder_id);
        return Ok(FolderInviteInfo {
            link: "https://t.me/joinchat/mock-invite-hash".to_string(),
            is_public: false,
            username: None,
        });
    }
    let client = client_opt.ok_or_else(|| "Client not connected".to_string())?;

    let peer = resolve_peer(&client, Some(folder_id), &state.peer_cache).await?;
    let (channel_id, access_hash) = match &peer {
        Peer::Channel(c) => (
            c.raw.id,
            c.raw.access_hash.ok_or("No access hash for channel")?,
        ),
        _ => return Err("Only channels (folders) can have invite links.".to_string()),
    };

    // Check if channel already has a public username (use the resolved peer directly)
    let username: Option<String> = match &peer {
        Peer::Channel(c) => c.raw.username.clone(),
        _ => None,
    };

    if let Some(ref uname) = username {
        // Public channel: return the t.me/username link
        Ok(FolderInviteInfo {
            link: format!("https://t.me/{}", uname),
            is_public: true,
            username: Some(uname.clone()),
        })
    } else {
        // Private channel: export an invite link
        let result = client
            .invoke(&tl::functions::messages::ExportChatInvite {
                peer: tl::enums::InputPeer::Channel(tl::types::InputPeerChannel {
                    channel_id,
                    access_hash,
                }),
                legacy_revoke_permanent: false,
                request_needed: false,
                expire_date: None,
                usage_limit: None,
                title: None,
                subscription_pricing: None,
            })
            .await
            .map_err(|e| format!("Failed to export invite: {}", map_error(e)))?;

        let link = match result {
            tl::enums::ExportedChatInvite::ChatInviteExported(c) => c.link,
            tl::enums::ExportedChatInvite::ChatInvitePublicJoinRequests => {
                return Err("Public join request channels do not have a custom private invite link. Share the public username directly instead.".to_string());
            }
        };

        Ok(FolderInviteInfo {
            link,
            is_public: false,
            username: None,
        })
    }
}
