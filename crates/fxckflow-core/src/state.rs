//! Deterministic dictation lifecycle state machine with generation fencing
//! and deadline-based timeout tracking.

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DictationErrorKind {
    MicPermissionDenied,
    AudioCaptureFailed,
    NetworkUnavailable,
    TransportFailed,
    Timeout,
    NoSpeechDetected,
    StorageFull,
    Internal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DictationStatus {
    Idle,
    Initializing,
    Listening,
    Processing,
    Error {
        reason: DictationErrorKind,
        message: String,
    },
    Dismissed,
}

impl DictationStatus {
    pub fn is_active(&self) -> bool {
        matches!(
            self,
            Self::Initializing | Self::Listening | Self::Processing
        )
    }

    pub fn is_valid_transition(from: &Self, to: &Self) -> bool {
        match from {
            Self::Idle => matches!(to, Self::Initializing),
            Self::Initializing => {
                matches!(to, Self::Listening | Self::Error { .. } | Self::Dismissed)
            }
            Self::Listening => {
                matches!(to, Self::Processing | Self::Error { .. } | Self::Dismissed)
            }
            Self::Processing => {
                matches!(to, Self::Idle | Self::Error { .. } | Self::Dismissed)
            }
            Self::Error { .. } | Self::Dismissed => matches!(to, Self::Idle),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateTimeouts {
    pub initializing_timeout_ms: u64,
    pub processing_timeout_ms: u64,
    pub error_auto_reset_ms: u64,
}

impl Default for StateTimeouts {
    fn default() -> Self {
        Self {
            initializing_timeout_ms: 8_000,
            processing_timeout_ms: 20_000,
            error_auto_reset_ms: 3_000,
        }
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum TransitionError {
    #[error("invalid transition from {from:?} to {to:?}")]
    InvalidTransition {
        from: DictationStatus,
        to: DictationStatus,
    },
    #[error("stale session generation {attempted} (current is {current})")]
    StaleGeneration { attempted: u64, current: u64 },
}

#[derive(Debug, Clone)]
pub struct DictationStateMachine {
    status: DictationStatus,
    generation: u64,
    entered_at_ms: u64,
    timeouts: StateTimeouts,
}

impl Default for DictationStateMachine {
    fn default() -> Self {
        Self::new(StateTimeouts::default())
    }
}

impl DictationStateMachine {
    pub fn new(timeouts: StateTimeouts) -> Self {
        Self {
            status: DictationStatus::Idle,
            generation: 0,
            entered_at_ms: 0,
            timeouts,
        }
    }

    pub fn status(&self) -> &DictationStatus {
        &self.status
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn is_active(&self) -> bool {
        self.status.is_active()
    }

    pub fn begin_session(&mut self, now_ms: u64) -> Result<u64, TransitionError> {
        let next = DictationStatus::Initializing;
        if !DictationStatus::is_valid_transition(&self.status, &next) {
            return Err(TransitionError::InvalidTransition {
                from: self.status.clone(),
                to: next,
            });
        }
        self.generation += 1;
        self.status = next;
        self.entered_at_ms = now_ms;
        Ok(self.generation)
    }

    pub fn transition(
        &mut self,
        generation: u64,
        to: DictationStatus,
        now_ms: u64,
    ) -> Result<(), TransitionError> {
        if generation != self.generation {
            return Err(TransitionError::StaleGeneration {
                attempted: generation,
                current: self.generation,
            });
        }
        if !DictationStatus::is_valid_transition(&self.status, &to) {
            return Err(TransitionError::InvalidTransition {
                from: self.status.clone(),
                to,
            });
        }
        self.status = to;
        self.entered_at_ms = now_ms;
        Ok(())
    }

    pub fn tick(&mut self, now_ms: u64) -> bool {
        let elapsed = now_ms.saturating_sub(self.entered_at_ms);
        match &self.status {
            DictationStatus::Initializing if elapsed >= self.timeouts.initializing_timeout_ms => {
                self.status = DictationStatus::Error {
                    reason: DictationErrorKind::Timeout,
                    message: "Audio initialization timed out".to_string(),
                };
                self.entered_at_ms = now_ms;
                true
            }
            DictationStatus::Processing if elapsed >= self.timeouts.processing_timeout_ms => {
                self.status = DictationStatus::Error {
                    reason: DictationErrorKind::Timeout,
                    message: "Transcription processing timed out".to_string(),
                };
                self.entered_at_ms = now_ms;
                true
            }
            DictationStatus::Error { .. } if elapsed >= self.timeouts.error_auto_reset_ms => {
                self.status = DictationStatus::Idle;
                self.entered_at_ms = now_ms;
                true
            }
            _ => false,
        }
    }

    pub fn force_reset(&mut self, now_ms: u64) {
        self.generation += 1;
        self.status = DictationStatus::Idle;
        self.entered_at_ms = now_ms;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn happy_path_lifecycle_and_generation_fencing() {
        let mut sm = DictationStateMachine::default();
        assert!(!sm.is_active());

        let gen1 = sm.begin_session(100).unwrap();
        assert_eq!(gen1, 1);
        assert!(sm.is_active());

        sm.transition(gen1, DictationStatus::Listening, 200).unwrap();
        sm.transition(gen1, DictationStatus::Processing, 2000).unwrap();
        sm.transition(gen1, DictationStatus::Idle, 2500).unwrap();
        assert!(!sm.is_active());

        let gen2 = sm.begin_session(3000).unwrap();
        assert_eq!(gen2, 2);
        let err = sm
            .transition(gen1, DictationStatus::Listening, 3100)
            .unwrap_err();
        assert_eq!(
            err,
            TransitionError::StaleGeneration {
                attempted: 1,
                current: 2
            }
        );
    }

    #[test]
    fn invalid_transition_is_rejected() {
        let mut sm = DictationStateMachine::default();
        let session_id = sm.begin_session(0).unwrap();
        let err = sm
            .transition(session_id, DictationStatus::Processing, 10)
            .unwrap_err();
        assert!(matches!(err, TransitionError::InvalidTransition { .. }));
    }

    #[test]
    fn timeouts_transition_to_error_and_auto_reset_to_idle() {
        let mut sm = DictationStateMachine::new(StateTimeouts {
            initializing_timeout_ms: 500,
            processing_timeout_ms: 1000,
            error_auto_reset_ms: 300,
        });
        sm.begin_session(1000).unwrap();
        assert!(!sm.tick(1499));
        assert!(sm.tick(1500));
        assert!(matches!(
            sm.status(),
            DictationStatus::Error {
                reason: DictationErrorKind::Timeout,
                ..
            }
        ));

        assert!(!sm.tick(1799));
        assert!(sm.tick(1800));
        assert_eq!(sm.status(), &DictationStatus::Idle);
    }
}

#[cfg(test)]
mod stress_tests {
    use super::*;

    #[test]
    fn ten_thousand_cancel_restart_and_late_callback_cycles() {
        let mut machine = DictationStateMachine::default();
        for cycle in 0..10_000 {
            let now = cycle * 100_000;
            let previous = machine.begin_session(now).unwrap();
            machine.transition(previous, DictationStatus::Listening, now + 1).unwrap();
            machine.force_reset(now + 2);
            let next = machine.begin_session(now + 3).unwrap();
            assert!(matches!(
                machine.transition(previous, DictationStatus::Processing, now + 4),
                Err(TransitionError::StaleGeneration { .. })
            ));
            machine.transition(next, DictationStatus::Listening, now + 5).unwrap();
            machine.transition(next, DictationStatus::Processing, now + 6).unwrap();
            if cycle % 2 == 0 {
                assert!(machine.tick(now + 20_006));
                assert!(machine.tick(now + 23_006));
            } else {
                machine.transition(next, DictationStatus::Idle, now + 7).unwrap();
            }
            assert_eq!(machine.status(), &DictationStatus::Idle);
        }
    }
}
