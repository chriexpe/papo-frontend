//! System notifications (`docs/design.md` §8, D9 additions): every signed-in
//! account's deliveries from the SDK, shown through `rune-notify` (the
//! Notification portal in Flatpak, `org.freedesktop.Notifications` outside
//! it), and a click that opens the message.
//!
//! Which messages notify, with what content and whether with sound, is the
//! SDK's policy: the account's own switches and each channel's mode. This
//! device adds no switch of its own, so each account's device layer is set
//! to let the account decide. Owns the delivery loop, the words' posting and
//! the targets a click opens; the words are `text`'s, opening the message is
//! the shell's (`shell/notified`).

pub(crate) mod text;
#[cfg(test)]
mod visibility_workload;

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

use papo_sdk::{
    ClientHandle, MessageKey, NotificationDelivery, NotificationService, NotificationSettings,
    NotificationTarget, Session,
};
use tokio::sync::watch;

use crate::timeline::TimelineKey;

/// How many shown notifications a click can still open: the newest ones.
const CLICKABLE: usize = 256;

/// What a click on a shown notification opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Notified {
    pub(crate) target: NotificationTarget,
    /// The message's place in history, for opening the conversation at it.
    pub(crate) at: Option<MessageKey>,
    /// It is a direct message.
    pub(crate) direct: bool,
}

/// The notifications shown this run that a click can open, newest last; the
/// delivery loop writes it, the shell reads it on a click.
#[derive(Default)]
pub(crate) struct Shown {
    entries: Mutex<VecDeque<(String, Notified)>>,
}

impl Shown {
    fn insert(&self, id: String, notified: Notified) {
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        entries.retain(|(shown, _)| *shown != id);
        if entries.len() == CLICKABLE {
            entries.pop_front();
        }
        entries.push_back((id, notified));
    }

    /// What notification `id` opens, if it is still one of the newest.
    pub(crate) fn get(&self, id: &str) -> Option<Notified> {
        self.entries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|(shown, _)| shown == id)
            .map(|(_, notified)| notified.clone())
    }
}

/// Runs until the client closes: one delivery loop per open session.
pub(crate) async fn run(client: ClientHandle, shown: Arc<Shown>) {
    let registry = client.clone();
    crate::session_tasks::run(
        client,
        |session| deliver_all(session, registry.clone(), Arc::clone(&shown)),
        |_| {},
    )
    .await;
}

/// Routes the window's focused conversation to the existing per-session policy. An account
/// with no focused conversation already has an empty visibility set when its session opens.
pub(crate) async fn tell_seen(
    client: ClientHandle,
    mut seen: watch::Receiver<Option<TimelineKey>>,
) {
    let mut sessions = client.subscribe_session_changes();
    let mut applied: Option<(TimelineKey, Session)> = None;
    loop {
        sessions.borrow_and_update();
        let wanted = *seen.borrow_and_update();
        let open =
            wanted.and_then(|key| client.session(key.account).ok().map(|owner| (key, owner)));

        // Clear the actual former owner. A same-account channel switch replaces the set
        // directly, so the SDK never sees an intermediate empty set.
        if let Some((was, previous)) = &applied {
            if previous.is_closed() {
                applied = None;
            } else if open
                .as_ref()
                .is_none_or(|(next, _)| next.account != was.account)
            {
                set_seen(previous, None);
                applied = None;
            }
        }
        if let Some((key, owner)) = open
            && applied
                .as_ref()
                .is_none_or(|(previous, _)| *previous != key)
            && set_seen(&owner, Some(key.channel))
        {
            applied = Some((key, owner));
        }
        if client.is_closed() {
            break;
        }
        tokio::select! {
            result = seen.changed() => if result.is_err() { break; },
            result = sessions.changed() => if result.is_err() { break; },
        }
    }
    if let Some((_, owner)) = applied
        && !owner.is_closed()
    {
        set_seen(&owner, None);
    }
}

fn set_seen(owner: &Session, channel: Option<papo_sdk::Uuid>) -> bool {
    let notifications = owner.notifications();
    loop {
        match notifications.set_visible_channels(channel.into_iter().collect()) {
            Ok(()) => break,
            // This local synchronous setter fences its write to the current epoch. Re-read
            // that epoch after a concurrent reconnect; the session owner stays the same.
            Err(papo_sdk::NotificationError::Session(papo_sdk::ClientError::Superseded)) => {}
            Err(error) => {
                log::debug!("the seen channel was not told: {error}");
                return false;
            }
        }
    }
    #[cfg(test)]
    visibility_workload::record(owner.account(), channel);
    true
}

/// The device layer that lets the account decide: every switch on, no muted
/// channel and no channel override, the content allowed where the account
/// allows it.
fn follow_the_account() -> NotificationSettings {
    NotificationSettings {
        preview: true,
        ..NotificationSettings::default()
    }
}

/// One account's deliveries, until its session closes.
async fn deliver_all(session: Session, client: ClientHandle, shown: Arc<Shown>) {
    let notifications = session.notifications();
    if let Err(error) = follow_account(&notifications).await {
        // The SDK's own device defaults still apply: notifications come,
        // without the message.
        log::warn!("an account's notifications do not follow it: {error}");
    }
    log::debug!("an account's notifications are delivered");
    while let Ok(delivery) = notifications.next_delivery().await {
        // A banner for a channel the account no longer reads is dropped.
        if let Err(error) = notifications.validate_target(&delivery.target) {
            log::debug!("a notification's target is gone: {error}");
            continue;
        }
        let resources = Arc::clone(&session.subscribe_resources().borrow());
        let several_servers = client.subscribe_registry().borrow().servers.len() >= 2;
        let facts = papo_sdk_ui::notification_text(&delivery, &resources);
        let words = text::words(&text::Facts::of(&facts), &resources, several_servers);
        post(&delivery, words, &shown).await;
    }
}

/// Sets this device's layer for the account to follow it, if it does not.
async fn follow_account(
    notifications: &NotificationService,
) -> Result<(), papo_sdk::NotificationError> {
    let wanted = follow_the_account();
    if notifications.settings().await? != wanted {
        notifications.set_settings(wanted).await?;
    }
    Ok(())
}

/// Shows `delivery` as `words`, with the desktop's sound when the policy
/// allows one. `rune-notify`'s first call can wait for the notification
/// server, so it runs off the SDK's workers.
async fn post(delivery: &NotificationDelivery, words: text::Words, shown: &Shown) {
    // Two accounts can be told of one message: each has its own banner.
    let target = &delivery.target;
    let id = format!(
        "{}-{}-{}",
        target.account.server(),
        target.account.user(),
        target.message
    );
    let notification = rune_notify::Notification::new(id.clone(), words.title)
        .body(words.body)
        .sound(delivery.sound);
    let posted = tokio::task::spawn_blocking(move || rune_notify::post(&notification)).await;
    match posted {
        Ok(true) => {
            log::debug!("a notification was posted");
            shown.insert(
                id,
                Notified {
                    target: delivery.target.clone(),
                    at: delivery.at,
                    direct: delivery.direct,
                },
            );
        }
        Ok(false) => log::debug!("no notification server took a notification"),
        Err(error) => log::warn!("a notification was not posted: {error}"),
    }
}

#[cfg(test)]
mod tests {
    //! The clickable list, and the real notification server, which runs only
    //! on request: `cargo test -p papo-desktop -- --ignored real_notification`
    //! (inside the Flatpak runtime it goes through the Notification portal).

    use papo_sdk::{AccountId, Generation, ServerAddress, Uuid};

    use super::*;

    fn notified(message: u128) -> Notified {
        let server = ServerAddress::parse("https://lumen.example.invalid")
            .unwrap()
            .id();
        Notified {
            target: NotificationTarget {
                account: AccountId::new(server, Uuid::nil()),
                generation: Generation::for_test(1),
                channel: Uuid::from_u128(1),
                message: Uuid::from_u128(message),
            },
            at: None,
            direct: false,
        }
    }

    #[test]
    fn a_click_opens_only_one_of_the_newest_notifications() {
        let shown = Shown::default();
        for message in 0..=u128::try_from(CLICKABLE).unwrap() {
            shown.insert(message.to_string(), notified(message));
        }
        assert_eq!(shown.get("0"), None, "the oldest went");
        assert_eq!(shown.get("1"), Some(notified(1)));
        shown.insert("1".to_owned(), notified(1));
        assert_eq!(
            shown.get("1"),
            Some(notified(1)),
            "posting again replaces it"
        );
    }

    #[test]
    #[ignore = "posts to the real notification server"]
    fn the_real_notification_server_takes_a_notification() {
        rune_notify::register(&rune_notify::Identity::new(crate::window::APP_ID, "Papo")).unwrap();
        let notification = rune_notify::Notification::new("papo-real-notification", "Papo")
            .body("A test notification: <b> & </b> stay text")
            .sound(false);
        assert!(
            rune_notify::post(&notification),
            "no notification server took it"
        );
        // The worker posts on its own thread; give it the call's time.
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}
