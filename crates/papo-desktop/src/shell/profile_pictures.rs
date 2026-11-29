//! People's profile photos and banners (`docs/design.md` §8, §10): read
//! through the SDK for the Profile page and the profile cards. The photo is
//! the person's avatar in the SDK's media store, the banner the media the
//! person's profile names.
//!
//! What the SDK holds shows at once; the first ask for a person in a run then
//! reads their profile, whose answer the SDK keeps (photo included), and
//! shows the pictures again. Your own change reads again whatever stands, and
//! a change the SDK announces to an account's pictures re-reads the held ones
//! of everyone read. A read that lands after a newer one is dropped. Changing
//! your own is `own_pictures`'; the rows are `settings::picture_row`'s, the
//! cards `profile_card`'s.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use papo_sdk::{AccountId, MediaSource, Session, Uuid};
use rune::{Image, ImageCache};

use super::Shell;
use super::staged_files::decoded;
use crate::sdk_bridge::Updates;

/// The side a photo is decoded to fit, in points: the card's avatar and
/// the row's, at twice.
const AVATAR_DECODE_PT: f32 = 160.0;
/// The width a banner is decoded to fit, in points: the card's width.
const BANNER_DECODE_PT: f32 = 600.0;

/// One person's pictures, as read.
#[derive(Clone, Default)]
pub(crate) struct Pictures {
    pub(crate) avatar: Option<Image>,
    pub(crate) banner: Option<Image>,
}

/// Whose pictures: a person, as one account sees them.
type Person = (AccountId, Uuid);

/// The pictures read this run, by account and person.
#[derive(Default)]
pub(crate) struct ProfilePictures {
    read: HashMap<Person, Pictures>,
    /// People whose profile was read, or is being read, this run.
    asked: HashSet<Person>,
    /// Accounts whose picture changes are watched.
    watched: HashSet<AccountId>,
    /// The last request handed out; requests count up.
    last_request: u64,
    /// The request each person's shown pictures came from.
    shown_from: HashMap<Person, u64>,
}

impl ProfilePictures {
    /// `user`'s pictures as seen from `account`, once read.
    pub(crate) fn get(&self, account: AccountId, user: Uuid) -> Option<&Pictures> {
        self.read.get(&(account, user))
    }

    /// `user`'s pictures as `account` sees them, read: what the headless
    /// tests draw without an SDK.
    #[cfg(test)]
    pub(crate) fn read_for_test(&mut self, account: AccountId, user: Uuid, pictures: Pictures) {
        let request = self.request();
        self.landed((account, user), request, pictures);
    }

    /// The request for the first read of `person` this run, unless one ran.
    fn ask(&mut self, person: Person) -> Option<u64> {
        self.asked.insert(person).then(|| self.request())
    }

    /// The next request.
    fn request(&mut self) -> u64 {
        self.last_request += 1;
        self.last_request
    }

    /// Read `request` of `person` landed with `pictures`. Returns whether
    /// what shows changed; a read older than the shown one changes nothing.
    fn landed(&mut self, person: Person, request: u64, pictures: Pictures) -> bool {
        let newer = self
            .shown_from
            .get(&person)
            .is_none_or(|shown| request > *shown);
        if !newer {
            return false;
        }
        self.shown_from.insert(person, request);
        self.read.insert(person, pictures);
        true
    }

    /// The profile read of `person` failed: the next ask reads again.
    fn failed(&mut self, person: Person) {
        self.asked.remove(&person);
    }

    /// The people `account` has read pictures of.
    fn read_by(&self, account: AccountId) -> Vec<Uuid> {
        self.read
            .keys()
            .filter(|(by, _)| *by == account)
            .map(|(_, user)| *user)
            .collect()
    }
}

/// A read of one person's pictures, ready to run off the UI thread.
pub(super) struct PictureRead {
    person: Person,
    request: u64,
    updates: Updates<Shell>,
    images: Arc<ImageCache>,
    scale: f32,
}

impl PictureRead {
    /// Shows the pictures the SDK holds, then reads the profile (the SDK keeps
    /// its answer) and shows them again.
    pub(super) async fn run(self, session: &Session) {
        let held = self.held(session).await;
        let (person, request) = (self.person, self.request);
        self.updates
            .send(move |shell| shell.profile_pictures.landed(person, request, held));
        let read = session.profiles(&[person.1]).await;
        if let Err(error) = &read {
            log::debug!("a profile was not read for its pictures: {error}");
            self.updates.send(move |shell| {
                shell.profile_pictures.failed(person);
                false
            });
            return;
        }
        let fresh = self.held(session).await;
        let request = self.request + 1;
        self.updates.send(move |shell| {
            let request = request.max(shell.profile_pictures.request());
            shell.profile_pictures.landed(person, request, fresh)
        });
    }

    /// Shows the pictures the SDK holds now, reading nothing else.
    async fn run_held(self, session: &Session) {
        let held = self.held(session).await;
        let (person, request) = (self.person, self.request);
        self.updates
            .send(move |shell| shell.profile_pictures.landed(person, request, held));
    }

    /// The photo and banner the SDK holds for the person, decoded.
    async fn held(&self, session: &Session) -> Pictures {
        let user = self.person.1;
        let media = session.media();
        let avatar = match media.cached(MediaSource::UserAvatar { user }).await {
            Ok(avatar) => Some(self.decode(avatar.value.bytes, AVATAR_DECODE_PT).await),
            Err(_) => None,
        };
        let banner_media = session
            .subscribe_resources()
            .borrow()
            .profiles
            .get(user)
            .and_then(|profile| profile.banner_media.clone())
            .filter(|media| !media.is_empty());
        let banner = match banner_media {
            Some(banner) => match media.fetch(MediaSource::Blob(banner)).await {
                Ok(banner) => Some(self.decode(banner.value.bytes, BANNER_DECODE_PT).await),
                Err(error) => {
                    log::debug!("a profile's banner was not fetched: {error}");
                    None
                }
            },
            None => None,
        };
        Pictures { avatar, banner }
    }

    async fn decode(&self, bytes: Arc<[u8]>, size_pt: f32) -> Image {
        decoded(self.images.load_scaled(bytes, size_pt, self.scale)).await
    }
}

impl Shell {
    /// `user`'s pictures are drawn from `account`: what the SDK holds shows, and
    /// the first ask this run reads the profile.
    pub(crate) fn want_pictures(&mut self, account: AccountId, user: Uuid) {
        self.watch_pictures(account);
        let Some(request) = self.profile_pictures.ask((account, user)) else {
            return;
        };
        let (Some(sdk), Some(read)) = (
            self.sdk.clone(),
            self.picture_read((account, user), request),
        ) else {
            return;
        };
        sdk.run(move |client| async move {
            if let Ok(session) = client.session(account) {
                read.run(&session).await;
            }
        });
    }

    /// A read of your own pictures that goes whatever stands, for after a
    /// change of yours lands.
    pub(super) fn own_picture_read(&mut self, account: AccountId) -> Option<PictureRead> {
        let person = (account, account.user());
        self.profile_pictures.asked.insert(person);
        let request = self.profile_pictures.request();
        self.picture_read(person, request)
    }

    /// Watches `account`'s picture changes, once: each re-reads the held
    /// pictures of everyone read.
    fn watch_pictures(&mut self, account: AccountId) {
        if !self.profile_pictures.watched.insert(account) {
            return;
        }
        let Some(sdk) = self.sdk.clone() else {
            return;
        };
        let updates = sdk.updates();
        sdk.run(move |client| async move {
            let Ok(session) = client.session(account) else {
                return;
            };
            let mut changes = session.media().changes();
            changes.borrow_and_update();
            while changes.changed().await.is_ok() {
                updates.send(move |shell| {
                    shell.pictures_changed(account);
                    false
                });
            }
        });
    }

    /// `account`'s pictures changed: the held ones of everyone read are read again.
    fn pictures_changed(&mut self, account: AccountId) {
        let Some(sdk) = self.sdk.clone() else {
            return;
        };
        let reads: Vec<PictureRead> = self
            .profile_pictures
            .read_by(account)
            .into_iter()
            .filter_map(|user| {
                let request = self.profile_pictures.request();
                self.picture_read((account, user), request)
            })
            .collect();
        sdk.run(move |client| async move {
            if let Ok(session) = client.session(account) {
                for read in reads {
                    read.run_held(&session).await;
                }
            }
        });
    }

    fn picture_read(&self, person: Person, request: u64) -> Option<PictureRead> {
        Some(PictureRead {
            person,
            request,
            updates: self.sdk.as_ref()?.updates(),
            images: Arc::clone(self.images.as_ref()?),
            scale: self.scale,
        })
    }
}

#[cfg(test)]
mod tests {
    //! When a person is read again, and which read shows.
    use super::*;
    use papo_sdk::ServerAddress;

    fn person() -> Person {
        let server = ServerAddress::parse("https://lumen.example.invalid")
            .expect("an address")
            .id();
        (
            AccountId::new(server, Uuid::from_u128(1)),
            Uuid::from_u128(7),
        )
    }

    #[test]
    fn a_person_is_read_once_a_run() {
        let mut store = ProfilePictures::default();
        let first = store.ask(person()).expect("a first read");
        assert_eq!(store.ask(person()), None, "once a run");
        assert!(store.landed(person(), first, Pictures::default()));
        assert_eq!(store.ask(person()), None);
    }

    #[test]
    fn a_failed_profile_read_is_tried_again_at_the_next_ask() {
        let mut store = ProfilePictures::default();
        store.ask(person()).expect("a first read");
        store.failed(person());
        assert!(store.ask(person()).is_some());
    }

    #[test]
    fn a_read_landing_after_a_newer_one_is_dropped() {
        let mut store = ProfilePictures::default();
        let old = store.ask(person()).expect("a first read");
        let after_change = store.request();
        assert!(store.landed(person(), after_change, Pictures::default()));
        assert!(!store.landed(person(), old, Pictures::default()));
    }

    #[test]
    fn the_people_an_account_read_are_known() {
        let mut store = ProfilePictures::default();
        let request = store.ask(person()).expect("a first read");
        store.landed(person(), request, Pictures::default());
        assert_eq!(store.read_by(person().0), [person().1]);
    }
}
