//! The shell's bounded decoded picture cache. Each owner has one avatar at the largest size
//! requested of it. Profile cards can also retain a banner. Row snapshots share the pixels.

use std::collections::HashMap;

use papo_sdk::{AccountId, MediaSource, Session, Uuid};
use rune::Image;

use crate::avatar_photos::{AvatarOwner, AvatarPhoto, AvatarPhotos};

// Includes negative reads and in-flight requests. A large roster should not grow the cache
// beyond a few screens of near-visible rows.
const MAX_ENTRIES: usize = 512;
const MAX_RGBA_BYTES: u64 = 16 * 1024 * 1024;

pub(super) type Whose = (AccountId, AvatarOwner);

#[derive(Clone, Default)]
pub(crate) struct Pictures {
    pub(crate) avatar: Option<Image>,
    pub(crate) banner: Option<Image>,
}

impl Pictures {
    fn rgba_bytes(&self) -> u64 {
        [&self.avatar, &self.banner]
            .into_iter()
            .flatten()
            .filter_map(Image::size)
            .map(|[w, h]| u64::from(w) * u64::from(h) * 4)
            .sum()
    }
}

#[derive(Default)]
struct Entry {
    pictures: Pictures,
    used: u64,
    avatar: u64,
    card: Option<u64>,
    retry_avatar: bool,
    retry_card: bool,
}

#[derive(Default)]
pub(crate) struct PictureCache {
    sessions: HashMap<AccountId, Session>,
    entries: HashMap<Whose, Entry>,
    rows: AvatarPhotos,
    next: u64,
    rgba_bytes: u64,
}

impl PictureCache {
    pub(super) fn session(&self, account: AccountId) -> Option<Session> {
        self.sessions
            .get(&account)
            .filter(|session| !session.is_closed())
            .cloned()
    }

    /// The change subscription is installed before reads start. Asks made during startup
    /// are retained until the account has its verified session.
    pub(super) fn opened(&mut self, session: Session) -> Vec<(Whose, u64, bool)> {
        let account = session.account();
        if session.is_closed() || self.session(account).is_some() {
            return Vec::new();
        }
        self.retire_closed(account);
        self.sessions.insert(account, session);
        self.entries
            .iter()
            .filter(|(whose, _)| whose.0 == account)
            .map(|(whose, entry)| (whose.clone(), entry.avatar, entry.card.is_some()))
            .collect()
    }

    pub(super) fn retire_closed(&mut self, account: AccountId) -> bool {
        if self.sessions.get(&account).is_some_and(Session::is_closed) {
            return self.closed(account);
        }
        false
    }

    /// The session worker queues retirement before it queues its replacement's opening.
    pub(super) fn closed(&mut self, account: AccountId) -> bool {
        self.sessions.remove(&account).is_some() && self.remove_account(account)
    }

    pub(super) fn photos(&self) -> AvatarPhotos {
        self.rows.clone()
    }

    pub(crate) fn get(&self, account: AccountId, user: Uuid) -> Option<&Pictures> {
        self.entries
            .get(&(account, AvatarOwner::User(user)))
            .map(|entry| &entry.pictures)
    }

    fn ticket(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// Advances recency on demand. Only the first ask starts a row read.
    pub(super) fn ask_avatar(&mut self, whose: &Whose) -> Option<u64> {
        self.retire_closed(whose.0);
        let ticket = self.ticket();
        if let Some(entry) = self.entries.get_mut(whose) {
            entry.used = ticket;
            return None;
        }
        self.entries.insert(
            whose.clone(),
            Entry {
                avatar: ticket,
                used: ticket,
                ..Entry::default()
            },
        );
        self.trim();
        Some(ticket)
    }

    /// Promotes a row avatar to a card. A mutation or failed profile lookup can refresh a card.
    pub(super) fn ask_card(&mut self, whose: &Whose, refresh: bool) -> Option<u64> {
        self.retire_closed(whose.0);
        let ticket = self.ticket();
        let entry = self.entries.entry(whose.clone()).or_default();
        entry.used = ticket;
        if !refresh && entry.card.is_some() && !entry.retry_card {
            return None;
        }
        entry.card = Some(ticket);
        entry.avatar = ticket;
        entry.retry_card = false;
        self.trim();
        Some(ticket)
    }

    pub(super) fn card_failed(&mut self, whose: &Whose, ticket: u64) {
        if let Some(entry) = self.entries.get_mut(whose)
            && entry.card == Some(ticket)
        {
            entry.retry_card = true;
        }
    }

    /// Reserves a reread at the resolution this owner needs. Old callbacks lose authority as
    /// soon as the new request starts, including after eviction and re-add.
    pub(super) fn refresh(&mut self, whose: &Whose) -> Option<(u64, bool)> {
        let ticket = self.ticket();
        let entry = self.entries.get_mut(whose)?;
        entry.avatar = ticket;
        Some((ticket, entry.card.is_some()))
    }

    pub(super) fn changed(
        &self,
        account: AccountId,
        source: Option<&MediaSource>,
    ) -> Vec<AvatarOwner> {
        if let Some(source) = source {
            return AvatarOwner::of_source(source)
                .filter(|owner| self.entries.contains_key(&(account, owner.clone())))
                .into_iter()
                .collect();
        }
        self.entries
            .keys()
            .filter(|(by, _)| *by == account)
            .map(|(_, owner)| owner.clone())
            .collect()
    }

    pub(super) fn retry(&self, account: AccountId) -> Vec<AvatarOwner> {
        self.entries
            .iter()
            .filter(|((by, _), entry)| *by == account && entry.retry_avatar)
            .map(|((_, owner), _)| owner.clone())
            .collect()
    }

    pub(super) fn landed_avatar(
        &mut self,
        whose: &Whose,
        ticket: u64,
        image: Option<Image>,
        failed: bool,
    ) -> bool {
        let Some(entry) = self.entries.get_mut(whose) else {
            return false;
        };
        if entry.avatar != ticket {
            return false;
        }
        entry.retry_avatar = failed;
        let old = entry.pictures.rgba_bytes();
        let photo = image
            .as_ref()
            .filter(|image| image.error().is_none())
            .map(|image| AvatarPhoto::new(image.pixels().clone()));
        entry.pictures.avatar = image;
        self.rgba_bytes = self.rgba_bytes - old + entry.pictures.rgba_bytes();
        let changed = self.rows.set(whose.0, whose.1.clone(), photo);
        self.trim();
        changed
    }

    pub(super) fn landed_banner(
        &mut self,
        whose: &Whose,
        ticket: u64,
        image: Option<Image>,
    ) -> bool {
        let Some(entry) = self.entries.get_mut(whose) else {
            return false;
        };
        if entry.card != Some(ticket) {
            return false;
        }
        let old = entry.pictures.rgba_bytes();
        let changed =
            entry.pictures.banner.as_ref().map(Image::id) != image.as_ref().map(Image::id);
        entry.pictures.banner = image;
        self.rgba_bytes = self.rgba_bytes - old + entry.pictures.rgba_bytes();
        self.trim();
        changed
    }

    fn trim(&mut self) {
        while self.entries.len() > MAX_ENTRIES || self.rgba_bytes > MAX_RGBA_BYTES {
            let Some((key, _)) = self.entries.iter().min_by_key(|(_, entry)| entry.used) else {
                break;
            };
            self.remove(&key.clone());
        }
    }

    fn remove(&mut self, whose: &Whose) {
        if let Some(entry) = self.entries.remove(whose) {
            self.rgba_bytes -= entry.pictures.rgba_bytes();
            self.rows.set(whose.0, whose.1.clone(), None);
        }
    }

    pub(super) fn remove_account(&mut self, account: AccountId) -> bool {
        let owners = self.changed(account, None);
        for owner in &owners {
            self.remove(&(account, owner.clone()));
        }
        !owners.is_empty()
    }

    pub(super) fn retain_accounts(&mut self, keep: impl Fn(AccountId) -> bool) {
        // A registry view can lag the session watcher. Only close the session slot when its
        // actual owner is closed. Pending reads and cached pixels follow the saved accounts.
        let gone: Vec<_> = self
            .entries
            .keys()
            .filter(|(by, _)| !keep(*by))
            .cloned()
            .collect();
        for whose in gone {
            self.remove(&whose);
        }
    }

    #[cfg(test)]
    pub(crate) fn read_for_test(&mut self, account: AccountId, user: Uuid, pictures: Pictures) {
        let whose = (account, AvatarOwner::User(user));
        let ticket = self.ask_card(&whose, true).unwrap();
        self.landed_avatar(&whose, ticket, pictures.avatar, false);
        self.landed_banner(&whose, ticket, pictures.banner);
    }
}

#[cfg(test)]
#[path = "picture_workload.rs"]
mod workload;

#[cfg(test)]
mod tests {
    use super::*;
    use rune::ImageCache;
    use std::sync::Arc;

    fn account(n: u128) -> AccountId {
        let server = papo_sdk::ServerAddress::parse("https://lumen.example.invalid")
            .unwrap()
            .id();
        AccountId::new(server, Uuid::from_u128(n))
    }

    #[test]
    fn promotion_shares_card_pixels_and_avatar_replacement_preserves_the_banner() {
        let mut cache = PictureCache::default();
        let whose = (account(1), AvatarOwner::User(Uuid::nil()));
        let images = ImageCache::new(Arc::new(|| {}));
        let image = images.rgba(2, 2, vec![255; 16]);
        image.wait().unwrap();
        let row = cache.ask_avatar(&whose).unwrap();
        assert_eq!(cache.ask_avatar(&whose), None);
        let card = cache.ask_card(&whose, false).unwrap();
        assert!(!cache.landed_avatar(&whose, row, Some(image.clone()), false));
        assert!(cache.landed_avatar(&whose, card, Some(image.clone()), false));
        assert_eq!(
            cache
                .photos()
                .get(whose.0, &whose.1)
                .unwrap()
                .pixels()
                .signature(),
            image.pixels().signature()
        );
        let (revoked, is_card) = cache.refresh(&whose).unwrap();
        assert!(is_card);
        assert!(cache.landed_avatar(&whose, revoked, None, false));
        assert!(!cache.landed_avatar(&whose, card, Some(image.clone()), false));
        assert!(cache.landed_banner(&whose, card, Some(image)));
        assert!(cache.photos().get(whose.0, &whose.1).is_none());
        assert!(cache.get(whose.0, Uuid::nil()).unwrap().banner.is_some());
    }

    #[test]
    fn scope_lag_retirement_and_readd_only_affect_this_account() {
        let mut cache = PictureCache::default();
        let owner = AvatarOwner::Webhook(Uuid::nil());
        let whose = (account(1), owner.clone());
        let other = (account(2), owner.clone());
        let old = cache.ask_avatar(&whose).unwrap();
        cache.ask_avatar(&other);
        cache.ask_card(&(whose.0, AvatarOwner::User(Uuid::nil())), false);
        assert_eq!(
            cache.changed(whose.0, Some(&owner.source())),
            std::slice::from_ref(&owner)
        );
        assert_eq!(
            cache.changed(whose.0, Some(&MediaSource::ServerIcon)).len(),
            0
        );
        assert_eq!(cache.changed(whose.0, None).len(), 2);
        assert!(cache.remove_account(whose.0));
        assert_eq!(cache.changed(whose.0, None).len(), 0);
        assert_eq!(cache.changed(other.0, None), std::slice::from_ref(&owner));
        let current = cache.ask_avatar(&whose).unwrap();
        cache.landed_avatar(&whose, old, None, true);
        assert_eq!(cache.retry(whose.0).len(), 0);
        cache.landed_avatar(&whose, current, None, true);
        assert_eq!(cache.retry(whose.0), [owner]);
    }

    #[test]
    fn eviction_fences_in_flight_results_and_keeps_recent_negative_entries() {
        let mut cache = PictureCache::default();
        let account = account(1);
        let whose = |n| (account, AvatarOwner::User(Uuid::from_u128(n)));
        let first = cache.ask_avatar(&whose(0)).unwrap();
        for n in 1..=MAX_ENTRIES {
            cache.ask_avatar(&whose(n as u128));
        }
        assert_eq!(cache.entries.len(), MAX_ENTRIES);
        assert!(!cache.entries.contains_key(&whose(0)));
        cache.ask_avatar(&whose(0));
        cache.landed_avatar(&whose(0), first, None, true);
        assert_eq!(cache.retry(account).len(), 0);
        let card = cache.ask_card(&whose(0), false).unwrap();
        cache.card_failed(&whose(0), first);
        assert!(cache.ask_card(&whose(0), false).is_none());
        cache.card_failed(&whose(0), card);
        assert!(cache.ask_card(&whose(0), false).is_some());
    }
}
