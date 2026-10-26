//! Where the voice turn stands, for whoever follows the conversation from
//! outside (the `voice` sensor of the Home Assistant device, ADR 0007):
//! a wall panel that shows the conversation while you talk, an
//! automation. The words are Home Assistant's own `assist_satellite`
//! states, so the duck reads the same on every backend as a satellite
//! does in Assist.
//!
//! Process-wide, like the walk in `body`: the backends set it where they
//! already know the phase, the MQTT thread publishes it when it changes.

use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Voice {
    /// Waiting for the wake word (or for nothing at all).
    Idle,
    /// Woken: the microphone is taking the turn.
    Listening,
    /// The turn is with the pipeline or the agent: no answer yet.
    Processing,
    /// The answer is being spoken.
    Responding,
}

pub const STATES: [&str; 4] = ["idle", "listening", "processing", "responding"];

impl Voice {
    pub fn as_str(self) -> &'static str {
        STATES[self as usize]
    }

    fn from_u8(value: u8) -> Self {
        match value {
            1 => Voice::Listening,
            2 => Voice::Processing,
            3 => Voice::Responding,
            _ => Voice::Idle,
        }
    }
}

static STATE: AtomicU8 = AtomicU8::new(Voice::Idle as u8);

/// The turn moved on. Cheap enough to call on every loop iteration.
pub fn set(voice: Voice) {
    let before = STATE.swap(voice as u8, Ordering::SeqCst);
    if before != voice as u8 {
        tracing::debug!(voice = voice.as_str(), "voice state");
    }
}

pub fn get() -> Voice {
    Voice::from_u8(STATE.load(Ordering::SeqCst))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_are_home_assistants() {
        assert_eq!(Voice::Idle.as_str(), "idle");
        assert_eq!(Voice::Listening.as_str(), "listening");
        assert_eq!(Voice::Processing.as_str(), "processing");
        assert_eq!(Voice::Responding.as_str(), "responding");
        for value in 0..4u8 {
            assert_eq!(Voice::from_u8(value) as u8, value);
        }
    }
}
