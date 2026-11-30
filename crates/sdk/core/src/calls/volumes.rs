//! The person's own input and output volume for calls: a device setting the client stores and
//! passes at join and on change. Per-person playback gain is `PlaybackSettings`'.

/// Highest input or output volume, in percent (`100` leaves the sound as it is).
pub const MAX_LOCAL_VOLUME_PERCENT: u16 = 200;

/// Input volume (the microphone's gain before anything is sent) and output volume (the call's
/// sound as a whole, before other sounds join it), each in percent, `0..=200`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalVolumes {
    /// Microphone gain, in percent.
    pub input_percent: u16,
    /// The call's output gain, in percent. Sound off mutes it without changing it.
    pub output_percent: u16,
}

impl LocalVolumes {
    /// Volumes clamped to `0..=200` percent.
    #[must_use]
    pub fn new(input_percent: u16, output_percent: u16) -> Self {
        Self {
            input_percent: input_percent.min(MAX_LOCAL_VOLUME_PERCENT),
            output_percent: output_percent.min(MAX_LOCAL_VOLUME_PERCENT),
        }
    }

    /// The same volumes with the input at `percent`, clamped.
    #[must_use]
    pub fn with_input(self, percent: u16) -> Self {
        Self::new(percent, self.output_percent)
    }

    /// The same volumes with the output at `percent`, clamped.
    #[must_use]
    pub fn with_output(self, percent: u16) -> Self {
        Self::new(self.input_percent, percent)
    }
}

impl Default for LocalVolumes {
    fn default() -> Self {
        Self::new(100, 100)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volumes_start_unchanged_and_stay_within_two_hundred_percent() {
        assert_eq!(LocalVolumes::default(), LocalVolumes::new(100, 100));
        let loud = LocalVolumes::default().with_input(250).with_output(400);
        assert_eq!(loud, LocalVolumes::new(200, 200));
        assert_eq!(loud.with_output(0), LocalVolumes::new(200, 0));
    }
}
