//! What Server settings › Emoji does (`docs/design.md` §8, D11 administration decisions): Add
//! emoji takes the name, then opens the file chooser. An animated GIF goes to the SDK as it is
//! (it keeps it unchanged when the backend takes it); any other picture opens the editor,
//! cropped square, and Save sends it (the SDK saves it at 320 × 320). Delete asks inside its
//! row first. The SDK patches the catalog after each, so the list follows.
//!
//! Owns these transitions and which emoji images the page wants; the rows are
//! `settings::rows::server_emoji`', the call `server_settings_send`'s.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use papo_sdk::{AccountId, AttachmentEdit, ImageFormat, StagedAttachment, Uuid};
use rune::{FileDialogOptions, Tx};

use super::Shell;
use crate::emoji_images::{EmojiKey, EmojiLooks};
use crate::image_editor::state::Use;
use crate::settings::rows::server::EmojiFacts;
use crate::settings::rows::server_emoji::listed;
use crate::settings::scope::EmojiTarget;
use crate::settings::{PageId, ProfilePicture, RowId, ServerTarget, Target};
use crate::strings;

/// What an emoji may be picked as.
const PICKABLE: [&str; 5] = ["gif", "jpg", "jpeg", "png", "webp"];

impl Shell {
    /// Add emoji's name saved: the file chooser opens for its picture. The name goes with the
    /// pick, so a later name never pairs with this picture.
    pub(super) fn pick_emoji_picture(&mut self, name: String, tx: &mut Tx) {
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
                Ok(Some(path)) => shell.stage_emoji_picture(account, name, path),
                Ok(None) => {}
                Err(error) => log::warn!("the file chooser did not open: {error}"),
            },
        );
    }

    /// Try again after a picture that couldn't be used: the chooser opens again for the same
    /// name.
    pub(super) fn retry_emoji_pick(&mut self, tx: &mut Tx) {
        if let Some(name) = self
            .settings
            .as_mut()
            .and_then(|panel| panel.new_emoji.take())
        {
            self.pick_emoji_picture(name, tx);
        }
    }

    /// Stages the picture at `path` off the UI thread and asks the SDK what it is: an animated
    /// GIF is sent as it is, any other picture opens the editor.
    fn stage_emoji_picture(&mut self, account: AccountId, name: String, path: PathBuf) {
        let Some(sdk) = self.sdk.clone() else {
            return;
        };
        let updates = sdk.updates();
        sdk.run(move |client| async move {
            let picked = match client.session(account) {
                Ok(session) => match super::own_pictures::stage(&session, path).await {
                    Some(staged) => {
                        let info = session.outgoing().inspect_image(&staged).await;
                        let animated_gif =
                            info.is_ok_and(|info| info.format == ImageFormat::Gif && info.animated);
                        Some((staged, animated_gif))
                    }
                    None => None,
                },
                Err(error) => {
                    log::warn!("a picture for an emoji was not staged: {error}");
                    None
                }
            };
            updates.send(move |shell| {
                shell.server_emoji_picked(account, name, picked);
                true
            });
        });
    }

    /// The emoji's picture is staged (or couldn't be): sent, edited, or marked for Try again.
    fn server_emoji_picked(
        &mut self,
        account: AccountId,
        name: String,
        picked: Option<(StagedAttachment, bool)>,
    ) {
        if !self.emoji_pick_lands(account) {
            return;
        }
        match picked {
            Some((staged, true)) => {
                let picture = ProfilePicture {
                    account,
                    use_: Use::Emoji,
                    staged,
                    edit: AttachmentEdit::default(),
                };
                self.emoji_send(name, picture);
            }
            Some((staged, false)) => {
                // The editor that opens now is this name's: its Save takes it.
                if let Some(panel) = self.settings.as_mut() {
                    panel.new_emoji = Some(name);
                }
                self.picked(account, Use::Emoji, staged);
            }
            None => self.emoji_pick_failed(name),
        }
    }

    /// A pick for `name` that couldn't be staged, as the SDK's answer would come: the tests.
    #[cfg(test)]
    pub(crate) fn emoji_unusable_for_test(&mut self, account: AccountId, name: String) {
        self.server_emoji_picked(account, name, None);
    }

    /// The editor's Save on an emoji's picture: sent under the name its pick carried.
    pub(super) fn emoji_picture_ready(&mut self, picture: ProfilePicture) {
        if !self.emoji_pick_lands(picture.account) {
            return;
        }
        if let Some(name) = self
            .settings
            .as_mut()
            .and_then(|panel| panel.new_emoji.take())
        {
            self.emoji_send(name, picture);
        }
    }

    /// Sends the new emoji, unless another call runs: then Add emoji says it wasn't added and
    /// Try again picks again, rather than the picture being dropped unseen.
    fn emoji_send(&mut self, name: String, picture: ProfilePicture) {
        if self
            .settings
            .as_ref()
            .is_some_and(|panel| panel.waiting.is_some())
        {
            self.emoji_pick_failed(name);
            return;
        }
        self.server_send(
            RowId::CreateEmoji,
            ServerTarget::Emoji(EmojiTarget::Create { name, picture }),
        );
    }

    /// Add emoji shows its failure line; Try again opens the chooser for `name` again.
    fn emoji_pick_failed(&mut self, name: String) {
        if let Some(panel) = self.settings.as_mut() {
            panel.new_emoji = Some(name);
            panel.saved(RowId::CreateEmoji, Target::PickPicture(Use::Emoji), false);
        }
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
        let looks: EmojiLooks = self.emoji_images.looks();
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
