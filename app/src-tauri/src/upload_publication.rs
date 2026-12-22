//! Stable MTProto identities belong to logical queued uploads, not attempts.
use grammers_client::{
    types::{media::Uploaded, Attribute, Peer},
    Client, InputMessage,
};
use grammers_session::types::{PeerId, PeerRef};
use grammers_tl_types as tl;
use std::{cell::Cell, future::Future, num::NonZeroI64, path::Path};

/// The queued transport returns only the message identity from the receipt.
pub(crate) struct MessageId(pub(crate) i32);

impl MessageId {
    pub(crate) fn id(self) -> i32 {
        self.0
    }
}

struct Attempt {
    id: NonZeroI64,
    reclaimed: bool,
    #[cfg_attr(not(desktop), allow(dead_code))]
    submitted: Cell<bool>,
}

tokio::task_local! {
    static ATTEMPT: Attempt;
}

pub(crate) async fn with_upload_id<F: Future>(id: NonZeroI64, replay: bool, work: F) -> F::Output {
    ATTEMPT
        .scope(
            Attempt {
                id,
                reclaimed: replay,
                submitted: Cell::new(false),
            },
            work,
        )
        .await
}

/// One identity for every retry of a logical upload, drawn before the first attempt.
pub(crate) fn new_upload_id() -> NonZeroI64 {
    loop {
        if let Some(id) = NonZeroI64::new(rand::random::<i64>()) {
            return id;
        }
    }
}

/// The identity of the logical upload this attempt belongs to, if any.
#[cfg(feature = "native-e2e")]
pub(crate) fn current_upload_id() -> Option<i64> {
    ATTEMPT.try_with(|attempt| attempt.id.get()).ok()
}

/// Run one publication attempt under `id`; a queued upload keeps its own identity.
pub(crate) async fn scoped<F: Future>(id: NonZeroI64, work: F) -> F::Output {
    if queued() {
        work.await
    } else {
        with_upload_id(id, false, work).await
    }
}

/// Publish one logical upload, repeating a failed attempt under the same
/// identity: a reply lost after Telegram stored the message cannot post it twice.
/// `validate` runs before every attempt and ends the upload when it fails.
pub(crate) async fn publish_retrying<F, Fut>(
    network: &crate::vpn_optimizer::NetworkConfig,
    validate: impl Fn() -> Result<(), String>,
    attempt: F,
) -> Result<i32, String>
where
    F: Fn() -> Fut,
    Fut: Future<Output = Result<i32, String>>,
{
    let id = new_upload_id();
    let retries = network.retry_attempts();
    let mut tried = 0;
    loop {
        validate()?;
        let error = match scoped(id, attempt()).await {
            Ok(message_id) => return Ok(message_id),
            Err(error) => error,
        };
        log::warn!("Publication attempt {}/{}: {error}", tried + 1, retries + 1);
        if tried >= retries {
            return Err(error);
        }
        let flood_wait = error
            .strip_prefix("FLOOD_WAIT_")
            .and_then(|seconds| seconds.parse::<u64>().ok())
            .filter(|_| network.should_respect_flood_wait());
        tokio::time::sleep(match flood_wait {
            Some(seconds) => std::time::Duration::from_secs(seconds.min(300)),
            None => std::time::Duration::from_millis(crate::vpn_optimizer::backoff_ms(
                tried,
                network.retry_base_backoff_ms(),
                network.retry_max_backoff_ms(),
            )),
        })
        .await;
        tried += 1;
    }
}

pub(crate) fn replaying() -> bool {
    ATTEMPT
        .try_with(|attempt| attempt.reclaimed)
        .unwrap_or(false)
}

pub(crate) fn queued() -> bool {
    ATTEMPT.try_with(|_| ()).is_ok()
}

/// Match Grammers' file and media-document constructors, preserving the file
/// name, content type, caption and optional video attributes on every attempt.
pub(crate) fn document(
    file: Uploaded,
    video: Option<(&str, Attribute)>,
) -> tl::types::InputMediaUploadedDocument {
    let name = match &file.raw {
        tl::enums::InputFile::File(value) => value.name.clone(),
        tl::enums::InputFile::Big(value) => value.name.clone(),
        tl::enums::InputFile::StoryDocument(_) => String::new(),
    };
    let force_file = video.is_none();
    let mut attributes = vec![Attribute::FileName(name.clone()).into()];
    let mime_type = match video {
        Some((mime, attribute)) => {
            attributes.push(attribute.into());
            mime.to_owned()
        }
        None => {
            let ext = Path::new(&name)
                .extension()
                .and_then(|v| v.to_str())
                .unwrap_or("");
            actix_files::file_extension_to_mime(ext)
                .essence_str()
                .to_owned()
        }
    };
    tl::types::InputMediaUploadedDocument {
        nosound_video: false,
        force_file,
        spoiler: false,
        file: file.raw,
        thumb: None,
        mime_type,
        attributes,
        stickers: None,
        ttl_seconds: None,
        video_cover: None,
        video_timestamp: None,
    }
}

pub(crate) async fn send(
    client: &Client,
    peer: &Peer,
    media: tl::types::InputMediaUploadedDocument,
    caption: String,
) -> Result<i32, String> {
    let Ok(id) = ATTEMPT.try_with(|attempt| attempt.id.get()) else {
        return client
            .send_message(peer, InputMessage::new().text(caption).media(media))
            .await
            .map(|sent| sent.id())
            .map_err(crate::commands::utils::map_error);
    };
    #[cfg(desktop)]
    if let Some(final_id) = crate::scheduled_publication::reconcile_known(client, peer.id()).await?
    {
        return Ok(final_id);
    }
    publish_with(
        id,
        PeerRef::from(peer).into(),
        media.into(),
        caption,
        |request| async move {
            client
                .invoke(&request)
                .await
                .map_err(crate::commands::utils::map_error)
        },
    )
    .await
}

pub(crate) async fn publish_with<F, Fut>(
    random_id: i64,
    peer: tl::enums::InputPeer,
    media: tl::enums::InputMedia,
    caption: String,
    invoke: F,
) -> Result<i32, String>
where
    F: FnOnce(tl::functions::messages::SendMedia) -> Fut,
    Fut: Future<Output = Result<tl::enums::Updates, String>>,
{
    if random_id == 0 || matches!(peer, tl::enums::InputPeer::Empty) {
        return Err("Upload publication requires a message token and destination.".into());
    }
    let destination = PeerRef::from(&peer).id;
    // If the initial reply was lost before recording the server's scheduled
    // video ID, a mapping alone cannot tell the scheduled and channel sequences apart.
    let playable_video = match &media {
        tl::enums::InputMedia::UploadedDocument(document) if !document.force_file => document
            .attributes
            .iter()
            .any(|attribute| matches!(attribute, tl::enums::DocumentAttribute::Video(_))),
        _ => false,
    };
    #[cfg(desktop)]
    let repeated_video = playable_video
        && crate::scheduled_publication::strict()
        && ATTEMPT
            .try_with(|attempt| attempt.submitted.replace(true) || attempt.reclaimed)
            .unwrap_or(false);
    let request = tl::functions::messages::SendMedia {
        silent: false,
        background: false,
        clear_draft: false,
        noforwards: false,
        update_stickersets_order: false,
        invert_media: false,
        allow_paid_floodskip: false,
        peer,
        reply_to: None,
        media,
        message: caption,
        random_id,
        reply_markup: None,
        entities: None,
        schedule_date: None,
        schedule_repeat_period: None,
        send_as: None,
        quick_reply_shortcut: None,
        effect: None,
        allow_paid_stars: None,
        suggested_post: None,
    };
    let response = invoke(request).await.map_err(|error| {
        if error.contains("RANDOM_ID_DUPLICATE") {
            "Telegram is still confirming this upload. Retry the same transfer.".to_owned()
        } else {
            error
        }
    })?;
    // A short sent-message is the direct RPC acknowledgement. For bundles use
    // the exact random-ID mapping: unrelated updates can arrive in the same result.
    let updates = match response {
        tl::enums::Updates::UpdateShortSentMessage(reply) if reply.id > 0 => return Ok(reply.id),
        tl::enums::Updates::Updates(reply) => reply.updates,
        tl::enums::Updates::Combined(reply) => reply.updates,
        tl::enums::Updates::UpdateShort(reply) => vec![reply.update],
        _ => Vec::new(),
    };
    let mut receipt = None;
    for update in &updates {
        if let tl::enums::Update::MessageId(mapping) = update {
            if mapping.random_id == random_id {
                if mapping.id <= 0 || receipt.is_some_and(|previous| previous != mapping.id) {
                    return Err("Telegram returned an inconsistent upload receipt. Retry the same transfer.".into());
                }
                receipt = Some(mapping.id);
            }
        }
    }
    let id = receipt
        .ok_or("Telegram did not confirm this upload's message ID. Retry the same transfer.")?;
    let scheduled = updates.iter().any(|u| match u {
        tl::enums::Update::NewScheduledMessage(update) => match &update.message {
            tl::enums::Message::Message(message) => {
                message.id == id && PeerId::from(&message.peer_id) == destination
            }
            _ => false,
        },
        _ => false,
    });
    if scheduled {
        for update in &updates {
            if let tl::enums::Update::DeleteScheduledMessages(delivery) = update {
                if let Some(final_id) =
                    crate::scheduled_publication::delivery_id(delivery, destination, id)
                {
                    return Ok(final_id);
                }
            }
        }
        // Only playable video has a deferred-publication protocol. In
        // particular, an encrypted file must never index a scheduled ID.
        if !playable_video {
            return Err(
                "Telegram returned a scheduled receipt for a file upload. Retry the same transfer."
                    .into(),
            );
        }
        #[cfg(desktop)]
        if crate::scheduled_publication::strict() {
            // Keep the rare delivery lookup out of every ordinary send future.
            return Box::pin(crate::scheduled_publication::wait_for_delivery(
                destination,
                id,
            ))
            .await;
        }
    }
    #[cfg(desktop)]
    if repeated_video && !updates.iter().any(|update| {
        let message = match update {
            tl::enums::Update::NewMessage(update) => &update.message,
            tl::enums::Update::NewChannelMessage(update) => &update.message,
            _ => return false,
        };
        matches!(message, tl::enums::Message::Message(message) if message.id == id && PeerId::from(&message.peer_id) == destination)
    }) {
        return Err("Telegram has not confirmed the final channel post for this video. Retry the same transfer.".into());
    }
    Ok(id)
}
