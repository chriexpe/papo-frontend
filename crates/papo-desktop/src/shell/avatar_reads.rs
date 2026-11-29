//! Reading the photos avatars show outside the profile cards (`docs/design.md` §10): people's,
//! webhooks' and bridged authors'. Each one the shown views name is read once a run through the
//! SDK's media store (from the disk when it holds the photo, else downloaded) and decoded off
//! the UI thread. When the SDK says one avatar changed, only that one is read again: from the
//! disk when the change stored it, else downloaded. A read that started before a newer one is
//! dropped when it lands.
//!
//! What views draw is `avatar_photos`'; the profile cards' own reads, banner included, are
//! `profile_pictures`'.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use papo_sdk::{AccountId, MediaData, MediaError, Session, Uuid};
use rune::ImageCache;
use tokio::sync::broadcast::error::RecvError;

use super::Shell;
use super::staged_files::decoded;
use crate::avatar_photos::{AVATAR_PHOTO_DECODE_PT, AvatarOwner, AvatarPhoto, AvatarPhotos};
use crate::sdk_bridge::Updates;

/// Whose photo: a person, a webhook or a bridged author, as one account sees them.
type Whose = (AccountId, AvatarOwner);

/// The photos read this run.
#[derive(Default)]
pub(crate) struct AvatarReads {
    photos: AvatarPhotos,
    /// People whose photo was read, or is being read, this run.
    asked: HashSet<Whose>,
    /// People whose last read failed: read again when their account comes back online. The
    /// backend saying a person has no photo fails it too, so that is once a connection.
    failed: HashSet<Whose>,
    /// The request each person's shown photo, or its absence, came from.
    shown_from: HashMap<Whose, u64>,
    /// The last request handed out; requests count up as reads start, on the UI thread.
    last_request: u64,
    /// Accounts whose avatar changes are watched.
    watched: HashSet<AccountId>,
}

impl AvatarReads {
    /// What views draw from.
    pub(crate) fn photos(&self) -> AvatarPhotos {
        self.photos.clone()
    }

    /// `user`'s photo as `account` sees it, read: what the headless tests draw without an SDK.
    #[cfg(test)]
    pub(crate) fn read_for_test(&mut self, account: AccountId, user: Uuid, photo: AvatarPhoto) {
        let request = self.request();
        self.landed((account, user.into()), request, Some(photo));
    }

    fn request(&mut self) -> u64 {
        self.last_request += 1;
        self.last_request
    }

    /// The request for the first read of `person` this run, unless one ran.
    fn ask(&mut self, person: Whose) -> Option<u64> {
        self.asked.insert(person).then(|| self.request())
    }

    /// Read `request` of `person` landed with `photo`. Returns whether what shows changed; a
    /// read older than the shown one changes nothing.
    fn landed(&mut self, person: Whose, request: u64, photo: Option<AvatarPhoto>) -> bool {
        let newer = self
            .shown_from
            .get(&person)
            .is_none_or(|shown| request > *shown);
        if !newer {
            return false;
        }
        self.shown_from.insert(person.clone(), request);
        self.photos.set(person.0, person.1, photo)
    }

    /// Whose avatars `account` has read, or is reading.
    fn asked_by(&self, account: AccountId) -> Vec<AvatarOwner> {
        self.asked
            .iter()
            .filter(|(by, _)| *by == account)
            .map(|(_, owner)| owner.clone())
            .collect()
    }
}

/// How a read gets the photo.
#[derive(Clone, Copy)]
enum Read {
    /// From the disk when it holds it, else downloaded: the first read this run.
    First,
    /// After the SDK said this picture changed: from the disk when the change stored it,
    /// else downloaded (the change let the held one go, or none was ever held).
    Changed,
}

/// A read of one person's photo, ready to run off the UI thread.
struct AvatarRead {
    person: Whose,
    request: u64,
    how: Read,
    updates: Updates<Shell>,
    images: Arc<ImageCache>,
    scale: f32,
}

impl AvatarRead {
    async fn run(self, session: &Session) {
        let media = session.media();
        let source = self.person.1.source();
        let read = match self.how {
            Read::First => media.fetch(source).await,
            Read::Changed => match media.cached(source.clone()).await {
                Err(MediaError::Unavailable) => media.fetch(source).await,
                read => read,
            },
        };
        let (person, request) = (self.person.clone(), self.request);
        let photo = match read {
            Ok(read) => self.decode(read.value).await,
            Err(error) => {
                log::debug!("an avatar was not read: {error}");
                self.updates.send(move |shell| {
                    shell.avatar_reads.failed.insert(person.clone());
                    shell.avatar_reads.landed(person, request, None)
                });
                return;
            }
        };
        self.updates
            .send(move |shell| shell.avatar_reads.landed(person, request, photo));
    }

    /// The read could not start: `person` is read at the next ask.
    fn forget(self) {
        let person = self.person;
        self.updates.send(move |shell| {
            shell.avatar_reads.asked.remove(&person);
            false
        });
    }

    async fn decode(&self, data: MediaData) -> Option<AvatarPhoto> {
        let image = decoded(self.images.load_scaled(
            data.bytes,
            AVATAR_PHOTO_DECODE_PT,
            self.scale,
        ))
        .await;
        image
            .error()
            .is_none()
            .then(|| AvatarPhoto::new(image.pixels().clone()))
    }
}

impl Shell {
    /// What avatars draw from.
    pub(crate) fn avatar_photos(&self) -> AvatarPhotos {
        self.avatar_reads.photos()
    }

    /// The avatars of `owners` (people, webhooks or bridged authors), as `account` sees
    /// them, are drawn: each not read this run is read.
    pub(super) fn want_avatars(
        &mut self,
        account: AccountId,
        owners: impl IntoIterator<Item = impl Into<AvatarOwner>>,
    ) {
        // Without them nothing can read: no one is marked asked.
        if self.sdk.is_none() || self.images.is_none() {
            return;
        }
        let reads: Vec<AvatarRead> = owners
            .into_iter()
            .filter_map(|owner| {
                let owner = owner.into();
                let request = self.avatar_reads.ask((account, owner.clone()))?;
                self.avatar_read((account, owner), request, Read::First)
            })
            .collect();
        if reads.is_empty() {
            return;
        }
        self.watch_avatars(account);
        self.run_avatar_reads(account, reads);
    }

    /// The avatars of `people`, each as its account sees them, are drawn.
    pub(super) fn want_avatars_of(&mut self, people: impl IntoIterator<Item = (AccountId, Uuid)>) {
        let mut by_account: HashMap<AccountId, Vec<Uuid>> = HashMap::new();
        for (account, user) in people {
            by_account.entry(account).or_default().push(user);
        }
        for (account, users) in by_account {
            self.want_avatars(account, users);
        }
    }

    /// `account` came back online: the people whose first read failed are read again.
    pub(super) fn avatars_reconnected(&mut self, account: AccountId) {
        let mut again = Vec::new();
        self.avatar_reads.failed.retain(|(by, owner)| {
            let theirs = *by == account;
            if theirs {
                again.push(owner.clone());
            }
            !theirs
        });
        for owner in &again {
            self.avatar_reads.asked.remove(&(account, owner.clone()));
        }
        self.want_avatars(account, again);
    }

    /// Watches `account`'s avatar changes, once: each reads again only the avatar that
    /// changed; fallen behind, every one read.
    fn watch_avatars(&mut self, account: AccountId) {
        if !self.avatar_reads.watched.insert(account) {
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
            let mut changed = session.media().changed_sources();
            loop {
                match changed.recv().await {
                    Ok(source) => {
                        let Some(owner) = AvatarOwner::of_source(&source) else {
                            continue;
                        };
                        updates.send(move |shell| {
                            shell.avatar_changed(account, owner);
                            false
                        });
                    }
                    Err(RecvError::Lagged(_)) => updates.send(move |shell| {
                        shell.avatars_changed(account);
                        false
                    }),
                    Err(RecvError::Closed) => return,
                }
            }
        });
    }

    /// `owner`'s avatar changed: read again, if it was read.
    fn avatar_changed(&mut self, account: AccountId, owner: AvatarOwner) {
        let whose = (account, owner);
        if !self.avatar_reads.asked.contains(&whose) {
            return;
        }
        let request = self.avatar_reads.request();
        let read = self.avatar_read(whose, request, Read::Changed);
        self.run_avatar_reads(account, read.into_iter().collect());
    }

    /// Changes were missed: every avatar `account` read is read again.
    fn avatars_changed(&mut self, account: AccountId) {
        let reads: Vec<AvatarRead> = self
            .avatar_reads
            .asked_by(account)
            .into_iter()
            .filter_map(|owner| {
                let request = self.avatar_reads.request();
                self.avatar_read((account, owner), request, Read::Changed)
            })
            .collect();
        self.run_avatar_reads(account, reads);
    }

    /// Runs `reads` each on its own, so a slow download holds up no one else's photo.
    fn run_avatar_reads(&self, account: AccountId, reads: Vec<AvatarRead>) {
        let Some(sdk) = self.sdk.clone() else {
            return;
        };
        for read in reads {
            sdk.run(move |client| async move {
                match client.session(account) {
                    Ok(session) => read.run(&session).await,
                    // Not signed in yet: the next ask reads.
                    Err(_) => read.forget(),
                }
            });
        }
    }

    fn avatar_read(&self, person: Whose, request: u64, how: Read) -> Option<AvatarRead> {
        Some(AvatarRead {
            person,
            request,
            how,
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
    use rune::Pixels;

    fn person() -> Whose {
        let server = ServerAddress::parse("https://lumen.example.invalid")
            .expect("an address")
            .id();
        (
            AccountId::new(server, Uuid::from_u128(1)),
            AvatarOwner::User(Uuid::from_u128(7)),
        )
    }

    fn photo() -> AvatarPhoto {
        let pixels = Pixels::new();
        pixels.set(1, 1, vec![0; 4]);
        AvatarPhoto::new(pixels)
    }

    #[test]
    fn a_person_is_read_once_a_run() {
        let mut reads = AvatarReads::default();
        let first = reads.ask(person()).expect("a first read");
        assert_eq!(reads.ask(person()), None, "once a run");
        assert!(reads.landed(person(), first, Some(photo())));
        assert_eq!(reads.ask(person()), None);
    }

    #[test]
    fn a_read_landing_after_a_newer_one_is_dropped() {
        let mut reads = AvatarReads::default();
        let first = reads.ask(person()).expect("a first read");
        let after_change = reads.request();
        assert!(reads.landed(person(), after_change, Some(photo())));
        assert!(
            !reads.landed(person(), first, None),
            "the older read lands last"
        );
        assert!(reads.photos().get(person().0, &person().1).is_some());
    }

    #[test]
    fn missed_changes_read_again_everyone_the_account_read_or_is_reading() {
        let mut reads = AvatarReads::default();
        let first = reads.ask(person()).expect("a first read");
        assert_eq!(reads.asked_by(person().0), [person().1], "still on its way");
        reads.landed(person(), first, None);
        assert_eq!(
            reads.asked_by(person().0),
            [person().1],
            "no photo, read all the same"
        );
    }

    #[test]
    fn the_same_photo_landing_again_changes_nothing_shown() {
        let mut reads = AvatarReads::default();
        let shown = photo();
        let first = reads.ask(person()).expect("a first read");
        assert!(reads.landed(person(), first, Some(shown.clone())));
        let again = reads.request();
        assert!(!reads.landed(person(), again, Some(shown)));
    }
}
