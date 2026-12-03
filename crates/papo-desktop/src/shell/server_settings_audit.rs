//! What Server settings › Audit log does (`docs/design.md` §8): reads the log (the first page
//! when the page opens or a read filter changes, the next with the SDK's cursor on Load
//! earlier activity), the chips and their menus, and pressing a person or a channel in a
//! sentence. A cursor belongs to the request and the connection it was read on: a Load earlier
//! that the SDK refuses reads from the top again rather than leaving a dead button.
//!
//! Owns these reads; the view is `server_settings_audit_view`'s, the rows
//! `settings::rows::server_audit`'.

use std::sync::Arc;

use papo_sdk::operations::OperationError;
use papo_sdk::operations::audit::{AuditCursor, AuditRequest};
use papo_sdk::{AccountId, Uuid};
use papo_sdk_ui::{AuditEvent, AuditFamily};

use super::SettingChoice;
use super::Shell;
use super::server_settings_choices::ServerChoice;
use crate::menu::{MenuAction, MenuItem};
use crate::settings::RowId;
use crate::settings::audit_filter::{AuditChip, AuditFilter, AuditPeriod};
use crate::settings::rows::server::ServerFacts;
use crate::settings::rows::server_audit::AuditState;
use crate::strings;

/// Which read an answer belongs to: the account, its watch, and the read among the watch's.
#[derive(Clone, Copy)]
struct AuditTicket {
    account: AccountId,
    watch: u64,
    read: u64,
}

/// A read's answer: the records and the cursor past them, or whether the cursor was refused.
type AuditAnswer = Result<(Vec<AuditEvent>, Option<AuditCursor>), bool>;

/// The log as read for the open panel.
#[derive(Default)]
pub(crate) struct AuditReads {
    /// The request as sent: Load earlier sends it again with the cursor.
    request: Option<AuditRequest>,
    events: Arc<[AuditEvent]>,
    next: Option<AuditCursor>,
    state: AuditState,
    loading_more: bool,
    /// The newest read: an older one's answer is dropped.
    ticket: u64,
    /// The view as last built (`server_settings_audit_view`).
    pub(super) view: super::server_settings_audit_view::ViewCache,
    /// The tests' stand-in for a cursor (the SDK's can't be made outside it).
    #[cfg(test)]
    more_for_test: bool,
}

impl AuditReads {
    pub(super) fn events(&self) -> &Arc<[AuditEvent]> {
        &self.events
    }

    pub(super) fn state(&self) -> AuditState {
        self.state
    }

    pub(super) fn loading_more(&self) -> bool {
        self.loading_more
    }

    /// Whether the backend has records past those read.
    pub(super) fn has_more(&self) -> bool {
        #[cfg(test)]
        if self.more_for_test {
            return true;
        }
        self.next.is_some()
    }
}

impl Shell {
    /// The Audit log page opened: the log is read from the top (anything may have happened
    /// since, and Today may be another day).
    pub(super) fn audit_page_opened(&mut self) {
        self.read_audit(false);
    }

    /// The panel's filters.
    fn audit_filter(&self) -> AuditFilter {
        self.settings
            .as_ref()
            .map(|panel| panel.audit_filter)
            .unwrap_or_default()
    }

    /// Changes the filters with `change`; a change the backend or the SDK reads reads the log
    /// from the top.
    fn audit_refilter(&mut self, change: impl FnOnce(&mut AuditFilter)) {
        let Some(panel) = self.settings.as_mut() else {
            return;
        };
        let before = panel.audit_filter.read_part();
        change(&mut panel.audit_filter);
        if panel.audit_filter.read_part() != before {
            self.read_audit(false);
        }
    }

    /// Deleted messages pressed.
    pub(crate) fn audit_toggle_deleted(&mut self) {
        self.audit_refilter(|filter| filter.deleted = !filter.deleted);
    }

    /// Clear filters: the chips and the person search.
    pub(crate) fn audit_clear(&mut self) {
        if let Some(panel) = self.settings.as_mut() {
            panel.list_search = rune::TextEdit::new("");
        }
        self.audit_refilter(|filter| *filter = AuditFilter::default());
    }

    /// A person or a channel pressed in a sentence: the page filters by them.
    pub(crate) fn audit_link(&mut self, id: &str) {
        if let Some(filter) = id.strip_prefix("person:") {
            if let Some(panel) = self.settings.as_mut() {
                panel.list_search = rune::TextEdit::new(filter);
            }
        } else if let Some(channel) = id
            .strip_prefix("channel:")
            .and_then(|channel| Uuid::parse_str(channel).ok())
        {
            self.audit_refilter(|filter| filter.channel = Some(channel));
        }
    }

    /// Try again after a failed read, or Load earlier activity; returns whether `row` was one.
    pub(super) fn audit_action(&mut self, row: RowId) -> bool {
        match row {
            RowId::AuditState => self.read_audit(false),
            RowId::AuditMore => self.read_audit(true),
            _ => return false,
        }
        true
    }

    /// Reads the log: from the top, or (`more`) the records after those read.
    fn read_audit(&mut self, more: bool) {
        let filter = self.audit_filter();
        let (now_us, today_start_us) = (self.local_time.now_us(), self.local_time.today_start_us());
        let Some(sdk) = self.sdk.clone() else {
            return;
        };
        let Some(watch) = self.server_admin.as_mut() else {
            return;
        };
        let reads = &mut watch.audit;
        let cursor = if more { reads.next.clone() } else { None };
        if more && (cursor.is_none() || reads.loading_more) {
            return;
        }
        reads.ticket += 1;
        let request = match (&reads.request, more) {
            (Some(request), true) => request.clone(),
            _ => filter.request(now_us, today_start_us),
        };
        if more {
            reads.loading_more = true;
        } else {
            *reads = AuditReads {
                request: Some(request.clone()),
                ticket: reads.ticket,
                ..AuditReads::default()
            };
        }
        // The watch's own ticket too: a panel opened again starts its reads' count again.
        let read = AuditTicket {
            account: watch.account,
            watch: watch.ticket,
            read: watch.audit.ticket,
        };
        let updates = sdk.updates();
        sdk.run(move |client| async move {
            let page = match client.session(read.account) {
                Ok(session) => session
                    .operations()
                    .audit_logs(request, cursor)
                    .await
                    .map(|page| {
                        let events: Vec<AuditEvent> =
                            page.value.entries.iter().map(AuditEvent::of).collect();
                        (events, page.value.next)
                    })
                    .map_err(|error| matches!(error, OperationError::InvalidInput)),
                Err(_) => Err(false),
            };
            updates.send(move |shell| shell.audit_read(read, more, page));
        });
    }

    /// A read of the log answered: its records and the cursor past them, or whether the SDK
    /// refused the cursor (it belongs to another request or connection).
    fn audit_read(&mut self, read: AuditTicket, more: bool, page: AuditAnswer) -> bool {
        let Some(watch) = self.server_admin.as_mut().filter(|watch| {
            watch.account == read.account
                && watch.ticket == read.watch
                && watch.audit.ticket == read.read
        }) else {
            return false;
        };
        let reads = &mut watch.audit;
        reads.loading_more = false;
        match page {
            Ok((events, next)) => {
                reads.events = if more {
                    reads.events.iter().cloned().chain(events).collect()
                } else {
                    events.into()
                };
                reads.next = next;
                reads.state = AuditState::Ready;
            }
            // A cursor the SDK refuses: from the top again.
            Err(true) if more => self.read_audit(false),
            // Load earlier failed otherwise: what was read stays, and the row offers it again.
            Err(_) if more => {}
            Err(_) => reads.state = AuditState::Failed,
        }
        true
    }

    /// The records of a read as the SDK would answer it, `more` when the backend has more:
    /// the tests.
    #[cfg(test)]
    pub(crate) fn audit_for_test(&mut self, events: Vec<AuditEvent>, more: bool) {
        if let Some(watch) = self.server_admin.as_mut() {
            watch.audit = AuditReads {
                request: Some(AuditRequest::default()),
                events: events.into(),
                state: AuditState::Ready,
                more_for_test: more,
                ..AuditReads::default()
            };
        }
    }

    /// The Type, Channel, Date or Order chip's menu; none for another row.
    pub(super) fn audit_choice_items(
        &self,
        row: RowId,
        facts: &ServerFacts,
    ) -> Option<Vec<MenuItem>> {
        let RowId::AuditChip(chip) = row else {
            return None;
        };
        let filter = self.audit_filter();
        let item = |key: String, label: String, choice: ServerChoice, ticked: bool| {
            MenuItem::plain(
                &key,
                label,
                MenuAction::Setting(SettingChoice::Server(choice)),
                false,
            )
            .with_radio(ticked)
        };
        let items = match chip {
            AuditChip::Type => std::iter::once(None)
                .chain(AuditFamily::ALL.into_iter().map(Some))
                .map(|family| {
                    let label = family.map_or(strings::server_audit_type_all(), |family| {
                        crate::settings::audit_filter::family_name(family)
                    });
                    item(
                        format!("server-audit-type-{family:?}"),
                        label.to_owned(),
                        ServerChoice::AuditType(family),
                        filter.family == family,
                    )
                })
                .collect(),
            AuditChip::Channel => std::iter::once(None)
                .chain(
                    facts
                        .channels
                        .iter()
                        .filter(|channel| channel.kind == papo_sdk::ChannelKind::Text)
                        .map(|channel| Some(channel.id)),
                )
                .map(|channel| {
                    let label = channel.map_or_else(
                        || strings::server_audit_channel_all().to_owned(),
                        |id| facts.channel_label(Some(id)),
                    );
                    item(
                        format!("server-audit-channel-{channel:?}"),
                        label,
                        ServerChoice::AuditChannel(channel),
                        filter.channel == channel,
                    )
                })
                .collect(),
            AuditChip::Date => AuditPeriod::ALL
                .into_iter()
                .map(|period| {
                    item(
                        format!("server-audit-date-{period:?}"),
                        crate::settings::audit_filter::period_name(period).to_owned(),
                        ServerChoice::AuditDate(period),
                        filter.period == period,
                    )
                })
                .collect(),
            AuditChip::Order => [false, true]
                .into_iter()
                .map(|oldest| {
                    let label = if oldest {
                        strings::server_audit_order_oldest()
                    } else {
                        strings::server_audit_order_newest()
                    };
                    item(
                        format!("server-audit-order-{oldest}"),
                        label.to_owned(),
                        ServerChoice::AuditOrder(oldest),
                        filter.oldest_first == oldest,
                    )
                })
                .collect(),
            AuditChip::Deleted | AuditChip::Clear => return None,
        };
        Some(items)
    }

    /// A chip menu's pick.
    pub(super) fn audit_chosen(&mut self, choice: ServerChoice) {
        match choice {
            ServerChoice::AuditType(family) => self.audit_refilter(|filter| filter.family = family),
            ServerChoice::AuditChannel(channel) => {
                self.audit_refilter(|filter| filter.channel = channel);
            }
            ServerChoice::AuditDate(period) => self.audit_refilter(|filter| filter.period = period),
            ServerChoice::AuditOrder(oldest) => {
                self.audit_refilter(|filter| filter.oldest_first = oldest);
            }
            _ => {}
        }
    }
}
