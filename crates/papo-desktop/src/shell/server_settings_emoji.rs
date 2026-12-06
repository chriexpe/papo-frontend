//! What Server settings › Emoji does (`docs/design.md` §8, Christian 2026-12-03): Add emoji's
//! picture slot opens the file chooser; an animated GIF fills the slot as it is (the SDK keeps
//! it unchanged when the backend takes it), any other picture opens the editor, cut square,
//! and Save fills the slot (the SDK saves it at 320 × 320). Add sends the picture with the
//! name. A tile's × asks inside it first. The SDK patches the catalog after each, so the grid
//! follows.
//!
//! Owns these transitions and which emoji images the page wants; the rows are
//! `settings::rows::server_emoji`', the call `server_settings_send`'s.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use crate::attaching::THUMBNAIL_SOURCE_MAX_BYTES;
use papo_sdk::{AccountId, AttachmentEdit, ImageFormat, StagedAttachment, Uuid};
use rune::{FileDialogOptions, Tx};

use super::Shell;
use crate::emoji_images::{EmojiKey, EmojiLooks};
use crate::image_editor::state::Use;
use crate::settings::rows::server::EmojiFacts;
use crate::settings::rows::server_emoji::listed;
use crate::settings::scope::{DraftPicture, EmojiTarget};
use crate::settings::{PageId, ProfilePicture, RowId, ServerTarget, Target};
use crate::strings;

/// An animated GIF's picture for the slot, and its size as displayed; none for a picture the
/// editor opens on.
type GifPreview = Option<(Option<rune::Image>, (u32, u32))>;

/// What an emoji may be picked as.
const PICKABLE: [&str; 5] = ["gif", "jpg", "jpeg", "png", "webp"];

impl Shell {
    /// Add emoji's picture slot pressed: the file chooser opens.
    pub(crate) fn pick_emoji_picture(&mut self, tx: &mut Tx) {
        let Some(account) = self
            .settings
            .as_ref()
            .and_then(|panel| panel.scope().server_account())
        else {
            return;
        };
        let options = FileDialogOptions {
            title: strings::editor_emoji().to_owned(),
            ..FileDialogOptions::default()
        }
        .filter(strings::settings_pictures(), &PICKABLE);
        tx.open_file(
            options,
            move |shell: &mut Shell, answer, _tx| match answer {
                Ok(Some(path)) => shell.stage_emoji_picture(account, path),
                Ok(None) => {}
                Err(error) => log::warn!("the file chooser did not open: {error}"),
            },
        );
    }

    /// Stages the picture at `path` off the UI thread and asks the SDK what it is. An animated
    /// GIF goes in the slot as it is (decoded for the slot); any other picture opens the editor.
    fn stage_emoji_picture(&mut self, account: AccountId, path: PathBuf) {
        let (Some(sdk), Some(images)) = (self.sdk.clone(), self.images.clone()) else {
            return;
        };
        let scale = self.scale;
        let updates = sdk.updates();
        sdk.run(move |client| async move {
            let picked = match client.session(account) {
                Ok(session) => match super::own_pictures::stage(&session, path).await {
                    Some(staged) => {
                        let info = session.outgoing().inspect_image(&staged).await.ok();
                        let animated_gif = info
                            .as_ref()
                            .filter(|info| info.format == ImageFormat::Gif && info.animated);
                        let gif = match animated_gif {
                            Some(info) => {
                                let preview = slot_preview(&session, &staged, &images, scale).await;
                                Some((preview, (info.width, info.height)))
                            }
                            None => None,
                        };
                        Some((staged, gif))
                    }
                    None => None,
                },
                Err(error) => {
                    log::warn!("a picture for an emoji was not staged: {error}");
                    None
                }
            };
            updates.send(move |shell| {
                shell.server_emoji_picked(account, picked);
                true
            });
        });
    }

    /// The picture is staged (or couldn't be): an animated GIF fills the slot, any other
    /// picture opens the editor, and one that can't be used marks the form for Try again.
    fn server_emoji_picked(
        &mut self,
        account: AccountId,
        picked: Option<(StagedAttachment, GifPreview)>,
    ) {
        if !self.emoji_pick_lands(account) {
            return;
        }
        match picked {
            Some((staged, Some((preview, size_px)))) => {
                let picture = ProfilePicture {
                    account,
                    use_: Use::Emoji,
                    staged,
                    edit: AttachmentEdit::default(),
                };
                self.emoji_slot_filled(DraftPicture {
                    picture,
                    preview,
                    size_px,
                });
            }
            Some((staged, None)) => self.picked(account, Use::Emoji, staged),
            None => {
                if let Some(panel) = self.settings.as_mut() {
                    panel.saved(RowId::CreateEmoji, Target::PickPicture(Use::Emoji), false);
                }
            }
        }
    }

    /// A pick that couldn't be staged, as the SDK's answer would come: the tests.
    #[cfg(test)]
    pub(crate) fn emoji_unusable_for_test(&mut self, account: AccountId) {
        self.server_emoji_picked(account, None);
    }

    /// The editor's Save on an emoji's picture, with what the editor drew it from: the slot
    /// shows it cut, ready for Add.
    pub(super) fn emoji_picture_edited(
        &mut self,
        picture: ProfilePicture,
        preview: Option<rune::Image>,
        size_px: (u32, u32),
    ) {
        if !self.emoji_pick_lands(picture.account) {
            return;
        }
        self.emoji_slot_filled(DraftPicture {
            picture,
            preview,
            size_px,
        });
    }

    /// The slot holds `picture`; a failure line from an earlier pick goes.
    fn emoji_slot_filled(&mut self, picture: DraftPicture) {
        if let Some(panel) = self.settings.as_mut() {
            panel.emoji_draft.picture = Some(picture);
            panel.saved(RowId::CreateEmoji, Target::PickPicture(Use::Emoji), true);
        }
    }

    /// Add (or Enter in the name): the new emoji is sent when the form can be, else nothing.
    pub(crate) fn add_emoji(&mut self, _tx: &mut Tx) {
        let Some(facts) = self.server_facts() else {
            return;
        };
        let can_add = crate::settings::rows::server_emoji::add_form(&facts).can_add;
        let Some(panel) = self.settings.as_ref() else {
            return;
        };
        let (Some(draft), true) = (panel.emoji_draft.picture.clone(), can_add) else {
            return;
        };
        let name = panel.emoji_draft.name.text.trim().to_owned();
        self.server_send(
            RowId::CreateEmoji,
            ServerTarget::Emoji(EmojiTarget::Create {
                name,
                picture: Box::new(draft.picture),
            }),
        );
    }

    /// Add emoji's name field, for its edits.
    pub(crate) fn server_emoji_name_mut(&mut self) -> &mut rune::TextEdit {
        let Shell {
            settings,
            search_spare,
            ..
        } = self;
        settings.as_mut().map_or_else(
            || {
                *search_spare = rune::TextEdit::new("");
                search_spare
            },
            |panel| &mut panel.emoji_draft.name,
        )
    }

    /// Whether a pick for `account` still belongs to the open panel: server settings of that
    /// account, on Emoji.
    fn emoji_pick_lands(&self, account: AccountId) -> bool {
        self.settings.as_ref().is_some_and(|panel| {
            panel.scope().server_account() == Some(account) && panel.page() == PageId::ServerEmoji
        })
    }

    /// An emoji's Delete, confirmed; returns whether `row` was one.
    pub(super) fn emoji_action(&mut self, row: RowId) -> bool {
        let RowId::ServerEmojiItem(emoji) = row else {
            return false;
        };
        self.server_send(row, ServerTarget::Emoji(EmojiTarget::Delete(emoji)));
        true
    }

    /// The account whose server settings show Emoji, if they do.
    pub(super) fn server_emoji_account(&self) -> Option<AccountId> {
        self.settings
            .as_ref()
            .filter(|panel| panel.page() == PageId::ServerEmoji)
            .and_then(|panel| panel.scope().server_account())
    }

    /// The emoji the Emoji page lists now for `account`, for their images.
    pub(super) fn server_emoji_shown(&self, account: AccountId) -> BTreeSet<Uuid> {
        let Some(panel) = self
            .settings
            .as_ref()
            .filter(|_| self.server_emoji_account() == Some(account))
        else {
            return BTreeSet::new();
        };
        let query = crate::settings::search::fold(panel.list_search.text.trim());
        listed(self.server_emoji(account).iter(), &query)
            .into_iter()
            .map(|emoji| emoji.id)
            .collect()
    }

    /// The Emoji page's search changed: its images are asked for. Returns whether a view
    /// draws something else now.
    pub(super) fn server_emoji_follow(&mut self) -> bool {
        let Some(query) = self
            .settings
            .as_ref()
            .filter(|_| self.server_emoji_account().is_some())
            .map(|panel| panel.list_search.text.clone())
        else {
            return false;
        };
        let Some(watch) = self.server_admin.as_mut() else {
            return false;
        };
        if watch.emoji_query.as_ref() == Some(&query) {
            return false;
        }
        watch.emoji_query = Some(query);
        self.want_emoji()
    }

    /// The server's custom emoji by name, as content draws them, built once per catalog and
    /// set of landed images; empty while the catalog hasn't come.
    pub(super) fn server_emoji(&self, account: AccountId) -> Arc<[EmojiFacts]> {
        let Some(catalog) = self.catalog(account) else {
            return Arc::from([]);
        };
        let looks: EmojiLooks = self.emoji_looks();
        let watch = self
            .server_admin
            .as_ref()
            .filter(|watch| watch.account == account);
        if let Some(cached) = watch.and_then(|watch| watch.emoji.borrow().clone())
            && cached.revision == catalog.revision
            && cached.looks.same(&looks)
        {
            return cached.list;
        }
        let fold = crate::settings::search::fold;
        let mut emoji: Vec<(String, EmojiFacts)> = catalog
            .emojis
            .iter()
            .map(|entry| {
                let facts = EmojiFacts {
                    id: entry.id,
                    name: entry.name.clone(),
                    look: looks.look(EmojiKey {
                        account,
                        id: entry.id,
                    }),
                };
                (fold(&entry.name), facts)
            })
            .collect();
        emoji.sort_by(|(a, first), (b, second)| a.cmp(b).then_with(|| first.id.cmp(&second.id)));
        let list: Arc<[EmojiFacts]> = emoji.into_iter().map(|(_, facts)| facts).collect();
        if let Some(watch) = watch {
            *watch.emoji.borrow_mut() = Some(EmojiCache {
                revision: catalog.revision,
                looks,
                list: Arc::clone(&list),
            });
        }
        list
    }
}

/// An animated GIF decoded for Add emoji's slot; none when it can't be read.
async fn slot_preview(
    session: &papo_sdk::Session,
    staged: &StagedAttachment,
    images: &rune::ImageCache,
    scale: f32,
) -> Option<rune::Image> {
    let bytes =
        super::staged_files::read_staged(session, staged, THUMBNAIL_SOURCE_MAX_BYTES).await?;
    Some(super::staged_files::decoded(images.load_scaled(bytes, SLOT_DECODE_PT, scale)).await)
}

/// The size Add emoji's slot decodes a picture at, in points (the slot's, with room to cut).
const SLOT_DECODE_PT: f32 = 128.0;

/// The Emoji page's list as last built: for this catalog revision and these looks.
#[derive(Clone)]
pub(crate) struct EmojiCache {
    revision: u64,
    looks: EmojiLooks,
    list: Arc<[EmojiFacts]>,
}

/// The SDK's call for `target`, as `account`.
pub(super) async fn send_emoji(
    session: &papo_sdk::Session,
    target: EmojiTarget,
) -> Result<(), super::settings_account::AccountCallError> {
    let operations = session.operations();
    match target {
        EmojiTarget::Create { name, picture } => {
            let (turns, crop) = (picture.edit.quarter_turns, picture.edit.crop);
            operations
                .create_emoji_from_image(name, &picture.staged, turns, crop)
                .await?;
        }
        EmojiTarget::Delete(emoji) => {
            operations.delete_emoji(emoji).await?;
        }
    }
    Ok(())
}
