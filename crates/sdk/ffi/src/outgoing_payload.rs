//! Foreign draft and outbox payload translation; attachment ownership stays in SDK capabilities.

use crate::{attachments::{FfiStagedAttachment, FfiPendingAttachment, FfiPreparedAttachment},
    attachment_edit::FfiAttachmentEdit, error::FfiError, identity::parse_uuid,
    expressions::FfiGif, outgoing_embed::FfiEmbedInput};
use papo_sdk_ui::sdk as sdk;
use std::sync::Arc;

#[derive(Clone, uniffi::Enum)]
pub enum FfiMessageTarget { Remote { id: String }, Local { id: String } }

impl TryFrom<FfiMessageTarget> for sdk::MessageTarget {
    type Error = FfiError;
    fn try_from(v:FfiMessageTarget)->Result<Self,Self::Error> {
        Ok(match v { FfiMessageTarget::Remote{id}=>Self::Remote(parse_uuid(&id)?), FfiMessageTarget::Local{id}=>Self::Local(parse_uuid(&id)?) })
    }
}
impl From<sdk::MessageTarget> for FfiMessageTarget {
    fn from(v:sdk::MessageTarget)->Self { match v {sdk::MessageTarget::Remote(id)=>Self::Remote{id:id.to_string()},sdk::MessageTarget::Local(id)=>Self::Local{id:id.to_string()}} }
}

/// Bounded source handles, never a file-sized byte array or a borrowed Android URI.
#[derive(Clone, uniffi::Enum)]
pub enum FfiAttachmentPayload {
    Staged { file: Arc<FfiStagedAttachment> },
    Pending { file: Arc<FfiPendingAttachment> },
    Prepared { file: Arc<FfiPreparedAttachment> },
    /// An SDK-owned attachment returned in a draft or operation. Retains preparation provenance.
    Snapshot { file: Arc<crate::attachment_snapshot::FfiAttachmentSnapshot> },
    Released,
    /// A future SDK representation that this binding cannot safely admit again.
    Unsupported,
}

#[derive(Clone, uniffi::Record)]
pub struct FfiOutgoingAttachment {
    pub filename:String,
    pub payload:FfiAttachmentPayload,
    pub edit:FfiAttachmentEdit,
    pub spoiler:bool,
}

impl TryFrom<FfiOutgoingAttachment> for sdk::OutgoingAttachment {
    type Error = FfiError;
    fn try_from(value:FfiOutgoingAttachment)->Result<Self,Self::Error> {
        let edit:sdk::AttachmentEdit=value.edit.try_into()?;
        let attachment=match value.payload {
            FfiAttachmentPayload::Staged{file}=>Self::from_staged(value.filename,file.capture()?).with_edit(edit),
            FfiAttachmentPayload::Pending{file}=>Self::from_pending(value.filename,file.capture()?).with_edit(edit),
            FfiAttachmentPayload::Prepared{file}=>Self::from_prepared(value.filename,&file.capture()?,edit).ok_or(FfiError::InvalidInput)?,
            FfiAttachmentPayload::Snapshot{file}=> {
                let mut original = file.capture()?.with_edit(edit);
                original.filename = value.filename;
                original
            },
            FfiAttachmentPayload::Released|FfiAttachmentPayload::Unsupported=>return Err(FfiError::InvalidInput),
        };
        Ok(attachment.with_spoiler(value.spoiler))
    }
}

impl From<&sdk::OutgoingAttachment> for FfiOutgoingAttachment {
    fn from(value:&sdk::OutgoingAttachment)->Self {
        let payload=match value.content() {
            sdk::OutgoingAttachmentContent::Staged(_)|sdk::OutgoingAttachmentContent::Pending(_)=>FfiAttachmentPayload::Snapshot{file:crate::attachment_snapshot::FfiAttachmentSnapshot::from_sdk(value.clone())},
            sdk::OutgoingAttachmentContent::Released=>FfiAttachmentPayload::Released,
            _=>FfiAttachmentPayload::Unsupported,
        };
        Self {filename:value.filename.clone(),payload,edit:(*value.edit()).into(),spoiler:value.spoiler()}
    }
}

#[derive(Clone, uniffi::Record)]
pub struct FfiOutgoingMessage {
    pub content:String,
    pub reply_to:Option<FfiMessageTarget>,
    pub embeds:Vec<FfiEmbedInput>,
    pub attachments:Vec<FfiOutgoingAttachment>,
    pub gif:Option<FfiGif>,
    pub emoji:Vec<String>,
}

impl TryFrom<FfiOutgoingMessage> for sdk::OutgoingMessage {
    type Error=FfiError;
    fn try_from(v:FfiOutgoingMessage)->Result<Self,Self::Error> {
        Ok(Self {content:v.content,reply_to:v.reply_to.map(TryInto::try_into).transpose()?,
            embeds:v.embeds.into_iter().map(Into::into).collect(),
            attachments:v.attachments.into_iter().map(TryInto::try_into).collect::<Result<_,_>>()?,
            gif:v.gif.map(Into::into),emoji:v.emoji})
    }
}
impl From<&sdk::OutgoingMessage> for FfiOutgoingMessage {
    fn from(v:&sdk::OutgoingMessage)->Self {Self {content:v.content.clone(),reply_to:v.reply_to.map(Into::into),
        embeds:v.embeds.iter().map(Into::into).collect(),attachments:v.attachments.iter().map(Into::into).collect(),
        gif:v.gif.as_ref().map(Into::into),emoji:v.emoji.clone()}}
}

#[derive(Clone, uniffi::Record)]
pub struct FfiDraftBody {pub message:FfiOutgoingMessage,pub mentions:Vec<String>}
impl TryFrom<FfiDraftBody> for sdk::DraftBody {
    type Error=FfiError;
    fn try_from(v:FfiDraftBody)->Result<Self,Self::Error> {Ok(Self {message:v.message.try_into()?,mentions:v.mentions.iter().map(|id|parse_uuid(id)).collect::<Result<_,_>>()?})}
}
impl From<&sdk::DraftBody> for FfiDraftBody {
    fn from(v:&sdk::DraftBody)->Self {Self {message:(&v.message).into(),mentions:v.mentions.iter().map(ToString::to_string).collect()}}
}

#[derive(Clone, uniffi::Record)]
pub struct FfiDraft {pub revision:u64,pub body:FfiDraftBody,pub updated_at_us:i64}
impl From<sdk::Draft> for FfiDraft {
    fn from(v:sdk::Draft)->Self {Self {revision:v.revision,body:(&v.body).into(),updated_at_us:v.updated_at_us}}
}

#[derive(Clone, uniffi::Enum)]
pub enum FfiOperationKind {
    Message {message:FfiOutgoingMessage},
    Edit {target:FfiMessageTarget,content:String,embeds:Option<Vec<FfiEmbedInput>>},
    Delete {target:FfiMessageTarget},
    Reaction {target:FfiMessageTarget,emoji_id:Option<String>,unicode:Option<String>,add:bool},
}
impl TryFrom<FfiOperationKind> for sdk::OperationKind {
    type Error=FfiError;
    fn try_from(v:FfiOperationKind)->Result<Self,Self::Error> {Ok(match v {
        FfiOperationKind::Message{message}=>Self::Message(message.try_into()?),
        FfiOperationKind::Edit{target,content,embeds}=>Self::Edit{target:target.try_into()?,content,embeds:embeds.map(|items|items.into_iter().map(Into::into).collect())},
        FfiOperationKind::Delete{target}=>Self::Delete{target:target.try_into()?},
        FfiOperationKind::Reaction{target,emoji_id,unicode,add}=>Self::Reaction{target:target.try_into()?,emoji_id:emoji_id.as_deref().map(parse_uuid).transpose()?,unicode,add},
    })}
}
impl From<&sdk::OperationKind> for FfiOperationKind {
    fn from(v:&sdk::OperationKind)->Self {match v {
        sdk::OperationKind::Message(message)=>Self::Message{message:message.into()},
        sdk::OperationKind::Edit{target,content,embeds}=>Self::Edit{target:(*target).into(),content:content.clone(),embeds:embeds.as_ref().map(|items|items.iter().map(Into::into).collect())},
        sdk::OperationKind::Delete{target}=>Self::Delete{target:(*target).into()},
        sdk::OperationKind::Reaction{target,emoji_id,unicode,add}=>Self::Reaction{target:(*target).into(),emoji_id:emoji_id.map(|id|id.to_string()),unicode:unicode.clone(),add:*add},
    }}
}
