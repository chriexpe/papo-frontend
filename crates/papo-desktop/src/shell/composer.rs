//! The shell's side of the composer: carries out its effects against the
//! SDK (reading and saving drafts, queueing a send, reporting typing), and
//! the field's handlers.
//!
//! The SDK composer writer orders the bridge's jobs by editor sequence. Saves and
//! sends go through `Sdk::finish`, so the exit fence lets them land; what
//! fails comes back to the composer.

use std::time::Duration;

use papo_sdk::{
    AdmissionFailure, AdmissionOutcome, DraftBody, MessageTarget, OutgoingError, OutgoingMessage,
    Session, Uuid,
};
use papo_sdk_ui::display_name;
use papo_sdk_ui::message_content::{DecodedComposerMentions, decode_composer_mentions};
use rune::{Cx, Tx};

use super::Shell;
use super::draft_writes::{DraftWrites, now, save_effect};
use super::staged_files::{restored_files, staged_reads};
use crate::composer::recorder_view::RECORDER_BARS_KEY;
use crate::composer::tray::Tile;
use crate::composer::{Effect, Sent};
use crate::sdk_bridge::{Sdk, Updates};
use crate::timeline::TimelineKey;

impl Shell {
    /// The field's text changed.
    pub(crate) fn composer_edited(&mut self, tx: &mut Tx) {
        // Typing is work outside a header panel.
        self.worked_outside();
        let emojis = self
            .composer
            .shown()
            .map(|(key, _)| self.custom_emojis(key.account))
            .unwrap_or_default();
        let effects = self.composer.edited(tx.clock(), &emojis);
        self.run_composer(effects, Some(tx));
        self.refresh_picker();
        // A name just bound, and the suggestions' emoji, are asked for at once.
        self.want_emoji();
    }

    /// Send, or the Enter that sends: the text leaves the field and is
    /// queued.
    pub(crate) fn composer_send(&mut self, tx: &mut Tx) {
        // A press outside the picker closes it (§16.1); this one skips `worked_outside`.
        self.drop_emoji_picker();
        let local = (self.local_ids)();
        let emojis = self
            .composer
            .shown()
            .map(|(key, _)| self.custom_emojis(key.account))
            .unwrap_or_default();
        match self.composer.send(local, &emojis) {
            Sent::Queued(effect) => {
                if let Effect::Send { tiles, local, .. } = &effect {
                    // Drawn at their final size from now on (§14.3).
                    self.unsent_sent(*local, tiles);
                }
                self.run_composer(vec![effect], Some(tx));
            }
            Sent::Edited { edit, save } => {
                let effects = std::iter::once(edit).chain(save).collect();
                self.run_composer(effects, Some(tx));
            }
            Sent::DeleteInstead { key, id } => self.ask_delete(key, id),
            Sent::AwaitsEdit {
                name,
                size_bytes,
                failed,
            } => {
                let refusal = crate::notice::Refusal::AwaitsEdit {
                    name,
                    size_bytes,
                    failed,
                };
                self.refuse(refusal, tx);
            }
            Sent::Nothing | Sent::TooLong => {}
        }
    }

    /// The Enter that adds a line, when "Enter to send" is off.
    pub(crate) fn composer_new_line(&mut self, tx: &mut Tx) {
        self.composer.field_mut().insert("\n");
        self.composer_edited(tx);
    }

    /// Shows the composer of the channel the navigation shows, saving the
    /// one left.
    pub(super) fn sync_composer(&mut self) {
        let shown = self.wanted_timeline();
        // A confirmation is about the channel it was asked in.
        if self.deleting.is_some_and(|ask| Some(ask.key) != shown) {
            self.deleting = None;
        }
        let effects = self.composer.show(shown);
        self.run_composer(effects, None);
        // A recording stays with its own conversation.
        self.recording_follows_view();
        // What was drawn of another channel's tray means nothing here.
        let ids = self
            .composer
            .shown()
            .map(|(_, draft)| draft.tray.ids())
            .unwrap_or_default();
        self.tray_ui.retain(&ids);
    }

    /// The window's poll: saves the drafts whose pause is over. Returns
    /// whether the view changed (it never does).
    pub(super) fn poll_composer(&mut self, clock_s: f64, tx: &mut Tx) -> bool {
        let effects = self.composer.poll(clock_s);
        self.run_composer(effects, Some(tx));
        false
    }

    /// The window hides or closes: every unsaved draft is saved now.
    pub(super) fn flush_composer(&mut self) {
        let effects = self.composer.flush();
        self.run_composer(effects, None);
    }

    /// What the composer pill shows besides the composer: its prompt, the original of a
    /// reply, and the settings and surfaces it follows.
    pub(super) fn pill_context<'a>(
        &'a self,
        placeholder: &'a str,
        original: Option<&'a crate::timeline::replies::OriginalText>,
        cx: &Cx<Shell>,
    ) -> crate::composer::PillContext<'a> {
        let recorder_bars_pt = cx.layout_size(RECORDER_BARS_KEY).map(|[width, _]| width);
        crate::composer::PillContext {
            placeholder,
            enter_sends: self.conversations.settings().enter_sends,
            original,
            me: self
                .composer
                .shown()
                .map_or(Uuid::nil(), |(key, _)| key.account.user()),
            tray_ui: &self.tray_ui,
            emoji: self.emoji_looks(),
            emoji_open: self.emoji_open_for_field(),
            gif_open: self.gif_open(),
            recorder: self.recorder_look(recorder_bars_pt),
        }
    }

    /// Carries out the composer's effects. A wake needs `tx`; only edits
    /// and the poll ask for one, and both have it. Without an SDK (before
    /// it opens; headless tests) nothing reaches the bridge: no channel
    /// shows before the SDK lists one.
    pub(super) fn run_composer(&mut self, effects: Vec<Effect>, mut tx: Option<&mut Tx>) {
        for effect in effects {
            match effect {
                Effect::WakeAfter(after_s) => {
                    if let Some(tx) = tx.as_deref_mut() {
                        tx.wake_after(Duration::from_secs_f64(after_s.max(0.0)));
                    }
                }
                effect => {
                    if let Some(sdk) = &self.sdk {
                        let mention = self.conversations.settings().mention_when_replying;
                        run_effect(sdk, &self.draft_writes, effect, mention);
                    }
                }
            }
        }
    }
}

/// Sends one SDK effect to the bridge. `mention`: where a reply's @ switch
/// starts, for a reply that comes back.
fn run_effect(sdk: &Sdk<Shell>, writes: &DraftWrites, effect: Effect, mention: bool) {
    match effect {
        Effect::Load(key) => load_draft(sdk, writes.clone(), key, mention),
        Effect::Save {
            key,
            text,
            mentions,
            reply_to,
            tiles,
            seq,
        } => {
            let draft = DraftBody {
                message: OutgoingMessage {
                    content: text,
                    reply_to: reply_to.map(MessageTarget::Remote),
                    attachments: tiles.iter().filter_map(Tile::stored).collect(),
                    ..OutgoingMessage::default()
                },
                mentions,
            };
            save_effect(sdk, writes, key, draft, seq);
        }
        Effect::Send {
            key,
            text,
            reply_to,
            tiles,
            local,
            seq,
            emoji,
        } => {
            let writes = writes.clone();
            let updates = sdk.updates();
            sdk.finish(move |client| async move {
                let session = match client.session(key.account) {
                    Ok(session) => session,
                    Err(error) => {
                        let failed = Failed {
                            decoded: decode(None, &text),
                            reply_to,
                            mention,
                            tiles,
                        };
                        return send_failed(&updates, key, failed, &error.into());
                    }
                };
                let attachments = tiles.iter().map(Tile::outgoing).collect();
                let message = OutgoingMessage {
                    content: text.clone(),
                    reply_to: reply_to.map(MessageTarget::Remote),
                    attachments,
                    emoji,
                    ..OutgoingMessage::default()
                };
                let queued = writes
                    .writer(key, &session)
                    .send(seq, local, message, now())
                    .await;
                if let Err(error) = queued
                    && !admitted_anyway(&session, local, &error).await
                {
                    let failed = Failed {
                        decoded: decode(Some(&session), &text),
                        reply_to,
                        mention,
                        tiles,
                    };
                    send_failed(&updates, key, failed, &error);
                }
            });
        }
        Effect::ReportTyping(key) => sdk.run(move |client| async move {
            let reported = client
                .session(key.account)
                .and_then(|session| session.report_typing(key.channel));
            // Best effort: offline, nobody hears it anyway.
            if let Err(error) = reported {
                log::debug!("typing was not reported: {error}");
            }
        }),
        Effect::Edit {
            key,
            id,
            text,
            local,
        } => super::replies::queue_edit(sdk, key, id, text, local),
        Effect::WakeAfter(_) => {}
    }
}

/// Reads `key`'s stored draft and its reply, and puts them in the field.
/// `mention`: where a restored reply's @ switch starts.
fn load_draft(sdk: &Sdk<Shell>, writes: DraftWrites, key: TimelineKey, mention: bool) {
    let updates = sdk.updates();
    sdk.run(move |client| async move {
        let read = match client.session(key.account) {
            Ok(session) => match writes.writer(key, &session).load().await {
                Ok(draft) => {
                    let (wire, reply_to, attachments) =
                        draft.map_or((String::new(), None, Vec::new()), |draft| {
                            let message = draft.body.message;
                            (message.content, message.reply_to, message.attachments)
                        });
                    // A reply is to a message the server knows; a local
                    // one never reaches a draft.
                    let reply_to = reply_to.and_then(|target| match target {
                        MessageTarget::Remote(id) => Some(id),
                        MessageTarget::Local(_) => None,
                    });
                    let files = restored_files(&session, attachments).await;
                    Ok((decode(Some(&session), &wire), reply_to, files))
                }
                Err(error) => Err(error),
            },
            Err(error) => Err(error.into()),
        };
        match read {
            Ok((decoded, reply_to, files)) => {
                updates.send(move |shell| {
                    let tiles: Vec<Tile> = files
                        .into_iter()
                        .map(|file| shell.restored_tile(file))
                        .collect();
                    let reads = staged_reads(&tiles);
                    let loaded = shell
                        .composer
                        .loaded(key, decoded, reply_to, mention, tiles);
                    let emojis = shell.custom_emojis(key.account);
                    // Only into a draft this load filled, never one already being typed in.
                    if loaded {
                        shell.composer.bind_emojis(key, &emojis, true);
                    }
                    let unknown = shell.want_emoji();
                    // Files attached while it loaded are saved with it now.
                    let effects = shell.composer.save_unsaved(key);
                    shell.run_composer(effects, None);
                    shell.read_staged_tiles(key, reads);
                    shell.resolve_replies();
                    loaded || unknown
                });
            }
            Err(error) => {
                log::warn!("a draft was not read: {error}");
                updates.send(move |shell| shell.composer.load_failed(key));
            }
        }
    });
}

/// A message the SDK did not queue, to put back in the field and tray.
struct Failed {
    decoded: DecodedComposerMentions,
    reply_to: Option<Uuid>,
    /// Where the @ switch starts if its reply comes back.
    mention: bool,
    tiles: Vec<Tile>,
}

/// Whether a send that returned `error` may still be in the outbox, so its text must not come
/// back to the field: a second Send would then send it twice. A definite refusal comes back at
/// once; any other failure is settled by its identity `local` first.
///
/// When settling itself fails, the cause decides. A storage failure leaves a writer that admits
/// nothing more in this process, so a second Send cannot duplicate: the text comes back rather
/// than being lost (the stored draft holds it only up to the last autosave). A closed session has
/// no field to come back to, so it stays out.
pub(super) async fn admitted_anyway(session: &Session, local: Uuid, error: &OutgoingError) -> bool {
    if error.admission_failure() == AdmissionFailure::NotAdmitted {
        return false;
    }
    match session.outgoing().reconcile_admission(local).await {
        Ok(AdmissionOutcome::NotAdmitted) => false,
        Ok(_) => {
            log::info!("a send that failed ({error}) is in the outbox; it stays there");
            true
        }
        Err(OutgoingError::Session(closed)) => {
            log::warn!("a failed send ({error}) could not be settled ({closed}); not restored");
            true
        }
        Err(settling) => {
            log::warn!("a failed send ({error}) could not be settled ({settling}); restored");
            false
        }
    }
}

/// The SDK did not queue `text`: it goes back in the field. A send refused
/// as the window closes cannot come back; its text survives only as far as
/// the stored draft held it (saved up to a second before).
fn send_failed(updates: &Updates<Shell>, key: TimelineKey, failed: Failed, error: &OutgoingError) {
    log::warn!("a message was not queued: {error}");
    let Failed {
        decoded,
        reply_to,
        mention,
        tiles,
    } = failed;
    updates.send(move |shell| {
        // Their watch ended when Send took them: a copy still running is
        // followed again (one already over answers at once).
        shell.watch_returned(key, &tiles);
        let effects = shell
            .composer
            .send_failed(key, decoded, reply_to, mention, tiles);
        shell.run_composer(effects, None);
        true
    });
}

/// `wire` (a draft or message as stored) as the field shows it: each
/// mention token the person's name, from `session`'s roster. A person the
/// account does not know keeps the token.
fn decode(session: Option<&Session>, wire: &str) -> DecodedComposerMentions {
    let snapshot = session.map(|session| session.subscribe_resources().borrow().clone());
    decode_composer_mentions(wire, |id| {
        let user = snapshot.as_deref()?.users.get(id)?;
        display_name(user.nickname.as_deref(), user.username.as_deref())
    })
}
