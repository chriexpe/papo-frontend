//! Reading the photos people's avatars show outside the profile cards (`docs/design.md` §10).
//! Each person the shown views name is read once a run through the SDK's media store (from
//! the disk when it holds the photo, else downloaded), decoded off the UI thread, and read
//! again from the disk when the SDK says one of the account's pictures changed: a photo the
//! change dropped is downloaded again. A read that started before a newer one is dropped when
//! it lands.
//!
//! What views draw is `avatar_photos`'; the profile cards' own reads, banner included, are
//! `profile_pictures`'.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use papo_sdk::{AccountId, MediaData, MediaError, MediaSource, Session, Uuid};
use rune::ImageCache;

use super::Shell;
use super::staged_files::decoded;
use crate::avatar_photos::{AVATAR_PHOTO_DECODE_PT, AvatarPhoto, AvatarPhotos};
use crate::sdk_bridge::Updates;

/// Whose photo: a person, as one account sees them.
type Person = (AccountId, Uuid);

/// The photos read this run.
#[derive(Default)]
pub(crate) struct AvatarReads {
    photos: AvatarPhotos,
    /// People whose photo was read, or is being read, this run.
    asked: HashSet<Person>,
    /// People whose first read failed: read again when their account comes back online. The
    /// backend saying a person has no photo fails it too, so that is once a connection.
    failed: HashSet<Person>,
    /// The request each person's shown photo, or its absence, came from.
    shown_from: HashMap<Person, u64>,
    /// The last request handed out; requests count up as reads start, on the UI thread.
    last_request: u64,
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
        self.landed((account, user), request, Some(photo));
    }

    fn request(&mut self) -> u64 {
        self.last_request += 1;
        self.last_request
    }

    /// The request for the first read of `person` this run, unless one ran.
    fn ask(&mut self, person: Person) -> Option<u64> {
        self.asked.insert(person).then(|| self.request())
    }

    /// Read `request` of `person` landed with `photo`. Returns whether what shows changed; a
    /// read older than the shown one changes nothing.
    fn landed(&mut self, person: Person, request: u64, photo: Option<AvatarPhoto>) -> bool {
        let newer = self
            .shown_from
            .get(&person)
            .is_none_or(|shown| request > *shown);
        if !newer {
            return false;
        }
        self.shown_from.insert(person, request);
        self.photos.set(person.0, person.1, photo)
    }

    /// The people `account` has a landed read of, and whether each shows a photo. A read still
    /// on its way lands on its own.
    fn landed_by(&self, account: AccountId) -> Vec<(Uuid, bool)> {
        self.shown_from
            .keys()
            .filter(|(by, _)| *by == account)
            .map(|&(by, user)| (user, self.photos.get(by, Some(user)).is_some()))
            .collect()
    }
}

/// How a read gets the photo.
#[derive(Clone, Copy)]
enum Read {
    /// From the disk when it holds it, else downloaded: the first read this run.
    First,
    /// From the disk, after a change to the account's pictures. `had_photo` says whether one
    /// showed: one the change dropped is downloaded again; a person who had none still has
    /// none, unless the disk now holds one.
    Again { had_photo: bool },
}

/// A read of one person's photo, ready to run off the UI thread.
struct AvatarRead {
    person: Person,
    request: u64,
    how: Read,
    updates: Updates<Shell>,
    images: Arc<ImageCache>,
    scale: f32,
}

impl AvatarRead {
    async fn run(self, session: &Session) {
        let media = session.media();
        let source = MediaSource::UserAvatar {
            user: self.person.1,
        };
        let read = match self.how {
            Read::First => media.fetch(source).await,
            Read::Again { had_photo } => match media.cached(source.clone()).await {
                Err(MediaError::Unavailable) if had_photo => media.fetch(source).await,
                read => read,
            },
        };
        let (person, request) = (self.person, self.request);
        let photo = match read {
            Ok(read) => self.decode(read.value).await,
            // Nothing on the disk after a change: what shows still stands.
            Err(_) if matches!(self.how, Read::Again { had_photo: false }) => return,
            Err(error) => {
                log::debug!("an avatar was not read: {error}");
                let first = matches!(self.how, Read::First);
                self.updates.send(move |shell| {
                    if first {
                        shell.avatar_reads.failed.insert(person);
                    }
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

    /// The avatars of `users`, as `account` sees them, are drawn: each not read this run is
    /// read.
    pub(super) fn want_avatars(
        &mut self,
        account: AccountId,
        users: impl IntoIterator<Item = Uuid>,
    ) {
        // Without them nothing can read: no one is marked asked.
        if self.sdk.is_none() || self.images.is_none() {
            return;
        }
        let reads: Vec<AvatarRead> = users
            .into_iter()
            .filter_map(|user| {
                let request = self.avatar_reads.ask((account, user))?;
                self.avatar_read((account, user), request, Read::First)
            })
            .collect();
        if reads.is_empty() {
            return;
        }
        self.watch_pictures(account);
        self.run_avatar_reads(account, reads);
    }

    /// The avatars of `people`, each as its account sees them, are drawn.
    pub(super) fn want_avatars_of(&mut self, people: impl IntoIterator<Item = Person>) {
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
        self.avatar_reads.failed.retain(|&(by, user)| {
            let theirs = by == account;
            if theirs {
                again.push(user);
            }
            !theirs
        });
        for user in &again {
            self.avatar_reads.asked.remove(&(account, *user));
        }
        self.want_avatars(account, again);
    }

    /// `account`'s pictures changed: the photos of everyone read are read again.
    pub(super) fn avatars_changed(&mut self, account: AccountId) {
        let reads: Vec<AvatarRead> = self
            .avatar_reads
            .landed_by(account)
            .into_iter()
            .filter_map(|(user, had_photo)| {
                let request = self.avatar_reads.request();
                self.avatar_read((account, user), request, Read::Again { had_photo })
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

    fn avatar_read(&self, person: Person, request: u64, how: Read) -> Option<AvatarRead> {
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

    fn person() -> Person {
        let server = ServerAddress::parse("https://lumen.example.invalid")
            .expect("an address")
            .id();
        (
            AccountId::new(server, Uuid::from_u128(1)),
            Uuid::from_u128(7),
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
        assert!(reads.photos().get(person().0, Some(person().1)).is_some());
    }

    #[test]
    fn a_change_reads_again_only_the_landed_and_knows_who_had_a_photo() {
        let mut reads = AvatarReads::default();
        let first = reads.ask(person()).expect("a first read");
        assert!(reads.landed_by(person().0).is_empty(), "still on its way");
        reads.landed(person(), first, Some(photo()));
        assert_eq!(reads.landed_by(person().0), [(person().1, true)]);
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
