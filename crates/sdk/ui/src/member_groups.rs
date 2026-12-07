//! The members pane's groups (`docs/design.md` §10, Members pane): every member of an account's
//! server who is not banned, once, in Online (Available, Away and Busy) or Offline, each A–Z by
//! name. Built from the complete roster the SDK already holds and the account's live presence;
//! nothing is fetched.
//!
//! The groups and their lengths are exact only while presence is known (a live connection whose
//! presence sync arrived, over that connection's reconciled roster). Before that everyone is
//! listed A–Z without groups or marks: a disconnected person's saved Away or Busy never stands in
//! for presence. With no roster on the device yet, the listing is loading.
//!
//! The order is kept per roster change and the groups are re-split per presence change, reusing
//! every unchanged row's `Arc`, so a presence event neither sorts nor rebuilds rows.
//!
//! Owns the grouping, its order and its upkeep. Membership, names, roles and presence are the
//! SDK's (`ResourceSnapshot`, `ActivityService`); headers, folding, rows and wording are the
//! client's.

use std::collections::{HashMap, HashSet};
use std::pin::Pin;
use std::sync::Arc;

use futures_util::{Stream, StreamExt, stream};
use imbl::Vector;
use papo_sdk::{Generation, ResourceSnapshot, Session, Uuid};
use tokio::sync::watch;

use crate::activity::{AccountActivity, ActivityService, PresenceMark};
use crate::display_name;
use crate::people::{MemberItem, member};

/// One member as the pane lists them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedMember {
    /// The person: names, and roles in the backend's order (`MemberItem::name_colour`).
    pub member: Arc<MemberItem>,
    /// Their presence mark; none while presence is not known.
    pub presence: Option<PresenceMark>,
    /// The status line: the live phrase while connected, else the profile's saved one; none when
    /// blank.
    pub status_message: Option<String>,
}

/// What the pane lists.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum MemberListing {
    /// No roster on this device yet: the first reconcile has not landed.
    Loading,
    /// Presence is not known: everyone A–Z, without marks, groups or counts.
    Unsorted(Vector<Arc<ListedMember>>),
    /// Presence is known: Online then Offline, each A–Z. Their lengths are exact counts.
    Grouped {
        /// Available, Away and Busy.
        online: Vector<Arc<ListedMember>>,
        /// Everyone else on the roster.
        offline: Vector<Arc<ListedMember>>,
    },
}

/// The pane's listing for one account's connection.
#[derive(Clone, Debug)]
pub struct MemberGroups {
    /// The connection whose roster this lists.
    pub generation: Generation,
    /// The rows.
    pub listing: MemberListing,
}

/// An atomic baseline and the listings after it.
pub struct MemberGroupsSubscription {
    /// The listing at subscription.
    pub snapshot: Arc<MemberGroups>,
    /// Each later listing that differs; ends when the session closes.
    pub stream: Pin<Box<dyn Stream<Item = Arc<MemberGroups>> + Send>>,
}

/// Subscribes to `session`'s member groups (`PeopleService::member_groups`).
pub(crate) fn subscribe(session: &Session) -> MemberGroupsSubscription {
    let activity = ActivityService::new(session.clone()).subscribe();
    let mut resources = session.subscribe_resources();
    let image = Arc::clone(&resources.borrow_and_update());
    let mut grouper = Grouper::default();
    grouper.roster(&image);
    let people = activity.snapshot;
    let snapshot = Arc::new(grouper.groups(&image, &people));
    MemberGroupsSubscription {
        stream: Box::pin(changes(
            (activity.stream, resources),
            grouper,
            (image, people),
            Arc::clone(&snapshot),
        )),
        snapshot,
    }
}

/// The listings after `last` (of roster `image` with presence `people`, the roster already in
/// `grouper`), as presence (`activity`) and the roster (`resources`) change; each one that
/// differs from the one before.
fn changes(
    (activity, resources): (
        impl Stream<Item = AccountActivity> + Send + Unpin + 'static,
        watch::Receiver<Arc<ResourceSnapshot>>,
    ),
    grouper: Grouper,
    (image, people): (Arc<ResourceSnapshot>, AccountActivity),
    last: Arc<MemberGroups>,
) -> impl Stream<Item = Arc<MemberGroups>> + Send {
    let state = (activity, resources, grouper, image, people, last);
    stream::unfold(
        state,
        |(mut activity, mut resources, mut grouper, mut image, mut people, mut last)| async move {
            loop {
                // `changed()` marks the image it waited for as seen, so `has_changed()` after it
                // says no: the branch itself says the roster moved.
                let (previous, published) = tokio::select! {
                    next = activity.next() => {
                        let next = next?;
                        (Some(std::mem::replace(&mut people, next)), false)
                    }
                    changed = resources.changed() => {
                        changed.ok()?;
                        (None, true)
                    }
                };
                // Always the newest roster: a connection's live view can be read before the
                // image published ahead of it, and grouping must never pair the two.
                let roster_moved = if published || resources.has_changed().ok()? {
                    image = Arc::clone(&resources.borrow_and_update());
                    grouper.roster(&image)
                } else {
                    false
                };
                let groups = if roster_moved {
                    grouper.rebuild(&image, &people, &last)
                } else if let Some(previous) = previous {
                    grouper.changed_presence(&image, &previous, &people, &last)
                } else {
                    None
                };
                if let Some(groups) = groups {
                    last = Arc::new(groups);
                    let state = (
                        activity,
                        resources,
                        grouper,
                        image,
                        people,
                        Arc::clone(&last),
                    );
                    return Some((last, state));
                }
            }
        },
    )
    .fuse()
}

/// One roster member in the kept order, with what the order and the status line need.
#[derive(Clone)]
struct Entry {
    member: Arc<MemberItem>,
    /// The profile's saved status line, shown while the person is not connected.
    saved_status: Option<String>,
    order: OrderKey,
}

/// A–Z by name with accents and case ignored, then by username, then by identity, so the order
/// never depends on the roster's; someone with no name at all goes last.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct OrderKey {
    unnamed: bool,
    name: String,
    username: String,
    id: Uuid,
}

/// Keeps the roster's order between roster changes and each listed row between listings.
#[derive(Default)]
struct Grouper {
    /// The roster image the order was taken from.
    image: Option<Arc<ResourceSnapshot>>,
    /// Members not banned, in order.
    entries: Vec<Entry>,
    /// The last listing's rows, for reuse when a row is unchanged.
    listed: HashMap<Uuid, (usize, Arc<ListedMember>)>,
}

impl Grouper {
    /// Takes roster image `image`, sorting again only when its members, their names, roles or
    /// statuses changed; returns whether the order or any entry changed.
    fn roster(&mut self, image: &Arc<ResourceSnapshot>) -> bool {
        let previous = self.image.replace(Arc::clone(image));
        let mut reuse: HashMap<Uuid, Entry> = match previous.as_deref() {
            Some(old) if old.generation == image.generation => {
                let changed = roster_changes(old, image);
                if changed.is_empty() && old.members.same_order(&image.members) {
                    return false;
                }
                self.entries
                    .drain(..)
                    .filter(|entry| !changed.contains(&entry.member.id))
                    .map(|entry| (entry.member.id, entry))
                    .collect()
            }
            _ => HashMap::new(),
        };
        self.entries = image
            .members
            .iter()
            .filter_map(|id| reuse.remove(&id).or_else(|| entry(image, id)))
            .collect();
        self.entries.sort_by(|a, b| a.order.cmp(&b.order));
        true
    }

    /// The listing of roster `image` with presence `people`.
    fn groups(&mut self, image: &ResourceSnapshot, people: &AccountActivity) -> MemberGroups {
        let generation = image.generation;
        if image.members.is_empty() {
            self.listed.clear();
            return MemberGroups {
                generation,
                listing: MemberListing::Loading,
            };
        }
        let known = people.presence_known && people.generation == generation;
        let mut listed = HashMap::with_capacity(self.entries.len());
        let mut online = Vector::new();
        let mut offline = Vector::new();
        for (rank, entry) in self.entries.iter().enumerate() {
            let id = entry.member.id;
            let row = self.project_row(entry, people, known);
            listed.insert(id, (rank, Arc::clone(&row)));
            match row.presence {
                Some(PresenceMark::Offline) | None => offline.push_back(row),
                Some(_) => online.push_back(row),
            }
        }
        self.listed = listed;
        let listing = if known {
            MemberListing::Grouped { online, offline }
        } else {
            MemberListing::Unsorted(offline)
        };
        MemberGroups {
            generation,
            listing,
        }
    }

    fn rebuild(
        &mut self,
        image: &ResourceSnapshot,
        people: &AccountActivity,
        last: &MemberGroups,
    ) -> Option<MemberGroups> {
        let groups = self.groups(image, people);
        (!same(&groups, last)).then_some(groups)
    }

    fn project_row(
        &self,
        entry: &Entry,
        people: &AccountActivity,
        known: bool,
    ) -> Arc<ListedMember> {
        let id = entry.member.id;
        let presence = if known {
            people.presence_mark(id)
        } else {
            None
        };
        let status_message = match presence {
            Some(mark) if mark != PresenceMark::Offline => people.status_phrase(id),
            _ => entry.saved_status.as_deref(),
        }
        .filter(|status| !status.trim().is_empty());
        if let Some((_, old)) = self.listed.get(&entry.member.id)
            && Arc::ptr_eq(&old.member, &entry.member)
            && old.presence == presence
            && old.status_message.as_deref() == status_message
        {
            return Arc::clone(old);
        }
        Arc::new(ListedMember {
            member: Arc::clone(&entry.member),
            presence,
            status_message: status_message.map(str::to_owned),
        })
    }
}

/// Person `id`'s entry, or none when banned.
fn entry(image: &ResourceSnapshot, id: Uuid) -> Option<Entry> {
    let user = image.users.get(id);
    if user.and_then(|user| user.banned) == Some(true) {
        return None;
    }
    let member = member(image, id);
    let name = display_name(member.nickname.as_deref(), member.username.as_deref());
    let order = OrderKey {
        unnamed: name.is_none(),
        name: name.map_or_else(String::new, fold),
        username: member.username.as_deref().map_or_else(String::new, fold),
        id,
    };
    Some(Entry {
        saved_status: user.and_then(|user| user.status_message.clone()),
        member: Arc::new(member),
        order,
    })
}

/// The members whose entry may differ between two images of one connection: changed people,
/// and the holders of a role whose name or colour changed.
fn roster_changes(old: &ResourceSnapshot, new: &ResourceSnapshot) -> HashSet<Uuid> {
    let mut changed: HashSet<Uuid> = new.users.diff_keys(&old.users).collect();
    let relabelled: HashSet<Uuid> = new
        .roles
        .diff_keys(&old.roles)
        .filter(|&role| {
            let label = |image: &ResourceSnapshot| {
                image
                    .roles
                    .get(role)
                    .map(|record| (record.name.clone(), record.color.clone()))
            };
            label(old) != label(new)
        })
        .collect();
    if !relabelled.is_empty() {
        changed.extend(new.members.iter().filter(|&id| {
            new.users
                .get(id)
                .and_then(|user| user.roles.as_ref())
                .is_some_and(|roles| roles.iter().any(|role| relabelled.contains(role)))
        }));
    }
    changed
}

/// `text` lower-cased with the accents of Latin letters taken off, so "Ágata" sorts beside "Ana".
fn fold(text: &str) -> String {
    text.trim()
        .chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'ç' => 'c',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ñ' => 'n',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ý' | 'ÿ' => 'y',
            other => other,
        })
        .collect()
}

/// Whether two activity views place everyone the same: typing alone changes nothing listed.
fn same_presence(a: &AccountActivity, b: &AccountActivity) -> bool {
    a.generation == b.generation
        && a.live == b.live
        && a.presence_known == b.presence_known
        && a.presence == b.presence
}

/// Whether two listings show the same rows: rows are reused while unchanged, so identity says it.
fn same(a: &MemberGroups, b: &MemberGroups) -> bool {
    fn rows(a: &Vector<Arc<ListedMember>>, b: &Vector<Arc<ListedMember>>) -> bool {
        a.ptr_eq(b) || (a.len() == b.len() && a.iter().zip(b).all(|(a, b)| Arc::ptr_eq(a, b)))
    }
    if a.generation != b.generation {
        return false;
    }
    match (&a.listing, &b.listing) {
        (MemberListing::Loading, MemberListing::Loading) => true,
        (MemberListing::Unsorted(a), MemberListing::Unsorted(b)) => rows(a, b),
        (
            MemberListing::Grouped {
                online: a_on,
                offline: a_off,
            },
            MemberListing::Grouped {
                online: b_on,
                offline: b_off,
            },
        ) => rows(a_on, b_on) && rows(a_off, b_off),
        _ => false,
    }
}

#[cfg(test)]
mod tests;

mod presence_updates;
