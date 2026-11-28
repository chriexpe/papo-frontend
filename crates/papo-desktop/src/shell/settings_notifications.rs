//! Settings › Notifications from the shell's side (`docs/design.md` §8): a
//! switch saves the account's own setting through the SDK
//! (`change_notification_switch`, one field merged over what the server
//! holds), the row waiting meanwhile and showing the value the server
//! confirms; Channel notifications closes the panel and opens the server's
//! card, where each channel's mode is.

use papo_sdk::operations::settings::NotificationSwitch;
use rune::Tx;

use super::Shell;
use crate::settings::{RowId, Target};

impl Shell {
    /// A Notifications switch flipped to `on`: what it sets, or none for
    /// another row.
    pub(super) fn notification_switch(row: RowId, on: bool) -> Option<NotificationSwitch> {
        match row {
            RowId::MessageNotifications => Some(NotificationSwitch::Enabled(on)),
            RowId::NotifyMentions => Some(NotificationSwitch::Mentions(on)),
            RowId::ShowMessage => Some(NotificationSwitch::MessagePreview(on)),
            RowId::NotificationSound => Some(NotificationSwitch::Sound(on)),
            _ => None,
        }
    }

    /// Saves `switch` for `row` on the panel's account; the row waits until
    /// the SDK answers.
    pub(super) fn save_notification_switch(&mut self, row: RowId, switch: NotificationSwitch) {
        let Some(account) = self.subject_account() else {
            return;
        };
        self.account_call(
            row,
            Target::Notification(switch),
            move |client| async move {
                let session = client.session(account)?;
                session
                    .operations()
                    .change_notification_switch(switch)
                    .await?;
                Ok(())
            },
        );
    }

    /// Channel notifications: the panel gives way to the panel's server's
    /// card.
    pub(super) fn open_channel_notifications(&mut self, tx: &mut Tx) {
        let Some(account) = self.subject_account() else {
            return;
        };
        self.close_settings();
        self.nav.select_server(account.server());
        self.sync_timeline(Some(tx));
        self.nav.open_card();
        tx.focus(crate::server_card::COPY_ADDRESS_KEY, false);
    }
}
