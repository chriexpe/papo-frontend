//! Exact-window access to existing shared message selection policy.

use papo_sdk::Generation;

use super::{Timeline, TimelineError};
use crate::{CapabilityService, EditTarget};

impl Timeline {
    /// Selects the newest editable message from an exact displayed publication of this window.
    ///
    /// This delegates to [`crate::newest_editable`] with the window's original account and
    /// current channel capabilities. Clients still decide whether their viewport is at the
    /// newest edge before offering that shortcut. Unknown capabilities fail closed.
    /// # Errors
    /// Returns source closure, projection failure or a stale version/generation pair.
    pub fn newest_editable(
        &self,
        version: u64,
        generation: Generation,
    ) -> Result<Option<EditTarget>, TimelineError> {
        let mut state = self.inner.lock();
        state.refresh(&self.inner.config)?;
        if state.publisher.version != version || state.publisher.generation != generation {
            return Err(TimelineError::StaleSnapshot);
        }
        let capabilities = CapabilityService::new(self.inner.session.clone())
            .channel(self.inner.history.channel())
            .ok()
            .filter(|value| value.generation == generation)
            .map(|value| value.value);
        Ok(crate::newest_editable(
            &state.publisher.items,
            self.inner.session.account().user(),
            capabilities,
        ))
    }
}
