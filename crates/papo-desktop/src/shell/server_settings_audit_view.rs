//! What Server settings › Audit log draws (`docs/design.md` §8): the records read, matched
//! against the person search and the Type chip, phrased (`settings::audit_words`) and grouped
//! by local day. Built only when something it shows changed (the records, the filters, the
//! search, the people or channels, the day), not on every frame.
//!
//! Owns the view and its cache; reading is `server_settings_audit`'s.

use std::collections::HashMap;
use std::sync::Arc;

use papo_sdk::Uuid;
use papo_sdk_ui::AuditEvent;

use super::Shell;
use super::server_settings_audit::AuditReads;
use crate::settings::audit_filter::AuditFilter;
use crate::settings::audit_words::{Names, sentence};
use crate::settings::rows::server::{PersonFacts, ServerFacts};
use crate::settings::rows::server_audit::{AuditDay, AuditLine, AuditState, AuditView};
use crate::settings::search::fold;
use crate::timeline::local_time::{LocalTime, day_label};

/// What a built view showed: when all of it is the same, the view is too.
#[derive(Clone, PartialEq)]
pub(crate) struct ViewKey {
    /// The records' and the people's and the resources' identities (their `Arc`s).
    events: usize,
    people: usize,
    resources: usize,
    state: AuditState,
    more: bool,
    loading_more: bool,
    filter: AuditFilter,
    query: String,
    today: i64,
}

/// The view as last built, and what it showed.
pub(crate) type ViewCache = std::cell::RefCell<Option<(ViewKey, Arc<AuditView>)>>;

impl Shell {
    /// What the Audit log page draws, from `facts` (people, channels and roles now).
    pub(super) fn audit_view(&self, facts: &ServerFacts) -> Arc<AuditView> {
        let Some(watch) = self.server_admin.as_ref() else {
            return Arc::default();
        };
        let reads = &watch.audit;
        let filter = self
            .settings
            .as_ref()
            .map(|panel| panel.audit_filter)
            .unwrap_or_default();
        let key = ViewKey {
            events: Arc::as_ptr(reads.events()).cast::<()>() as usize,
            people: Arc::as_ptr(&facts.people).cast::<()>() as usize,
            resources: watch
                .resources
                .as_ref()
                .map_or(0, |resources| Arc::as_ptr(resources) as usize),
            state: reads.state(),
            more: reads.has_more(),
            loading_more: reads.loading_more(),
            filter,
            query: facts.search.clone(),
            today: self.local_time.today(),
        };
        if let Some((built, view)) = reads.view.borrow().as_ref()
            && *built == key
        {
            return Arc::clone(view);
        }
        let view = Arc::new(build(reads, facts, filter, &self.local_time));
        *reads.view.borrow_mut() = Some((key, Arc::clone(&view)));
        view
    }
}

/// The view of `reads` through `filter` and the person search.
fn build(
    reads: &AuditReads,
    facts: &ServerFacts,
    filter: AuditFilter,
    local_time: &LocalTime,
) -> AuditView {
    let people = People::of(&facts.people);
    let person = |id: Uuid| {
        people.by_id(id).map(|person| {
            (
                person.name.clone(),
                person.username.clone().unwrap_or_default(),
            )
        })
    };
    let by_username = |username: &str| {
        people
            .by_username(username)
            .map(|person| person.name.clone())
    };
    let channel = |id: Uuid| facts.channel(id).map(|channel| channel.name.clone());
    let role = |id: Uuid| facts.role(id).map(|role| role.name.clone());
    let names = Names {
        person: &person,
        by_username: &by_username,
        channel: &channel,
        role: &role,
    };
    let query = facts.search.as_str();
    let today = local_time.today();
    let mut days: Vec<(i64, AuditDay)> = Vec::new();
    for event in reads.events().iter() {
        // The SDK refuses records without an id, so none is skipped in practice.
        let Some(id) = event.id else {
            continue;
        };
        if !filter.keeps(event) || !people.involved(event, query) {
            continue;
        }
        let day = event.at_us.map_or(today, |at_us| local_time.day_of(at_us));
        let line = AuditLine {
            id,
            family: event.family,
            removes: event.removes,
            pieces: sentence(event, &names),
            time: event
                .at_us
                .map(|at_us| local_time.time_label(at_us))
                .unwrap_or_default(),
        };
        match days.last_mut() {
            Some((last, group)) if *last == day => group.lines.push(line),
            _ => days.push((
                day,
                AuditDay {
                    label: day_label(day, today),
                    lines: vec![line],
                },
            )),
        }
    }
    AuditView {
        state: reads.state(),
        days: days.into_iter().map(|(_, day)| day).collect(),
        more: reads.has_more(),
        loading_more: reads.loading_more(),
        filter,
        person: !query.is_empty(),
    }
}

/// The server's people, found by id and by username.
struct People<'a> {
    by_id: HashMap<Uuid, &'a PersonFacts>,
    by_username: HashMap<&'a str, &'a PersonFacts>,
}

impl<'a> People<'a> {
    fn of(people: &'a [PersonFacts]) -> People<'a> {
        People {
            by_id: people.iter().map(|person| (person.id, person)).collect(),
            by_username: people
                .iter()
                .map(|person| (person.folded_username.as_str(), person))
                .collect(),
        }
    }

    fn by_id(&self, id: Uuid) -> Option<&'a PersonFacts> {
        self.by_id.get(&id).copied()
    }

    fn by_username(&self, username: &str) -> Option<&'a PersonFacts> {
        self.by_username.get(fold(username).as_str()).copied()
    }

    /// Whether `event` involves the person searched for (`query`, folded): who acted, by
    /// @username or the name of the member with it, or whom it was done to, as the people
    /// search finds them (name, @username, the start of the id).
    fn involved(&self, event: &AuditEvent, query: &str) -> bool {
        if query.is_empty() {
            return true;
        }
        let handle = query.strip_prefix('@').unwrap_or(query);
        let actor = event.actor.as_deref().is_some_and(|username| {
            (!handle.is_empty() && fold(username).contains(handle))
                || self
                    .by_username(username)
                    .is_some_and(|person| person.folded_name.contains(query))
        });
        let target = event
            .target
            .and_then(|id| self.by_id(id))
            .is_some_and(|person| person.matches(query));
        actor || target
    }
}
