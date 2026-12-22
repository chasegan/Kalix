use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};
use std::collections::HashMap;
use chrono::{DateTime, Utc};
use crate::model::Model;
use crate::apis::stdio::messages::StateInfo;
use rand::RngCore;
use base64::{Engine as _, engine::general_purpose};

#[derive(Debug, Clone)]
pub enum SessionState {
    Ready,
    Busy { 
        command: String,
        interruptible: bool,
        started_at: DateTime<Utc>,
    },
}

/// The length of a session id: 9 random bytes as unpadded base64url.
pub const SESSION_ID_LENGTH: usize = 12;

pub struct Session {
    pub id: String,
    pub state: Arc<Mutex<SessionState>>,
    pub interrupt_flag: Arc<AtomicBool>,
    pub model: Option<Model>,
    pub results: HashMap<String, serde_json::Value>,
}

/// Cheap, clonable handle onto a session's shared control state (id, state
/// machine, interrupt flag). The session loop keeps one of these while the
/// `Session` itself — model included — is owned by a worker thread executing
/// a command, so interrupts and state queries keep working mid-command.
#[derive(Clone)]
pub struct SessionControl {
    pub id: String,
    state: Arc<Mutex<SessionState>>,
    interrupt_flag: Arc<AtomicBool>,
}

impl SessionControl {
    pub fn check_interrupt(&self) -> bool {
        self.interrupt_flag.load(Ordering::Relaxed)
    }

    pub fn request_interrupt(&self) -> Result<(), SessionError> {
        let state = self.state.lock().unwrap();
        match &*state {
            SessionState::Busy { interruptible: true, .. } => {
                self.interrupt_flag.store(true, Ordering::Relaxed);
                Ok(())
            }
            SessionState::Busy { interruptible: false, .. } => {
                Err(SessionError::NonInterruptibleTask)
            }
            SessionState::Ready => {
                Err(SessionError::InvalidStateTransition("No task running".to_string()))
            }
        }
    }
}

impl Session {
    pub fn new() -> Self {
        Self::from_valid_id(Self::generate_session_id())
    }

    /// A session with an id the caller supplies (`kalix new-session --uid`),
    /// so a client can name a session before the process exists. The id must
    /// have the form of a generated one (per ADR-0037 §2).
    pub fn with_id(id: &str) -> Result<Self, SessionError> {
        if !Self::is_valid_session_id(id) {
            return Err(SessionError::InvalidId(id.to_string()));
        }
        Ok(Self::from_valid_id(id.to_string()))
    }

    fn from_valid_id(id: String) -> Self {
        Self {
            id,
            state: Arc::new(Mutex::new(SessionState::Ready)),
            interrupt_flag: Arc::new(AtomicBool::new(false)),
            model: None,
            results: HashMap::new(),
        }
    }

    /// Whether `id` has the form of a generated id: 12 characters of the
    /// base64url alphabet, which is 9 bytes unpadded.
    pub fn is_valid_session_id(id: &str) -> bool {
        id.len() == SESSION_ID_LENGTH
            && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    }

    fn generate_session_id() -> String {
        // Generate 9 random bytes
        let mut bytes = [0u8; 9];
        rand::thread_rng().fill_bytes(&mut bytes);

        // Encode to base64url and take first 12 characters
        let encoded = general_purpose::URL_SAFE_NO_PAD.encode(&bytes);
        encoded[..SESSION_ID_LENGTH].to_string()
    }

    pub fn is_ready(&self) -> bool {
        matches!(*self.state.lock().unwrap(), SessionState::Ready)
    }

    pub fn is_busy(&self) -> bool {
        matches!(*self.state.lock().unwrap(), SessionState::Busy { .. })
    }

    pub fn set_busy(&self, command: String, interruptible: bool) -> Result<(), SessionError> {
        let mut state = self.state.lock().unwrap();
        match *state {
            SessionState::Ready => {
                *state = SessionState::Busy {
                    command,
                    interruptible,
                    started_at: Utc::now(),
                };
                // Clear any previous interrupt flag
                self.interrupt_flag.store(false, Ordering::Relaxed);
                Ok(())
            }
            SessionState::Busy { .. } => {
                Err(SessionError::InvalidStateTransition("Already busy".to_string()))
            }
        }
    }

    pub fn set_ready(&self) -> Result<(), SessionError> {
        let mut state = self.state.lock().unwrap();
        *state = SessionState::Ready;
        // Clear interrupt flag when returning to ready
        self.interrupt_flag.store(false, Ordering::Relaxed);
        Ok(())
    }

    pub fn get_current_command(&self) -> Option<String> {
        let state = self.state.lock().unwrap();
        match &*state {
            SessionState::Busy { command, .. } => Some(command.clone()),
            SessionState::Ready => None,
        }
    }

    /// Create a control handle sharing this session's state and interrupt flag.
    pub fn control(&self) -> SessionControl {
        SessionControl {
            id: self.id.clone(),
            state: Arc::clone(&self.state),
            interrupt_flag: Arc::clone(&self.interrupt_flag),
        }
    }

    pub fn check_interrupt(&self) -> bool {
        self.interrupt_flag.load(Ordering::Relaxed)
    }

    pub fn request_interrupt(&self) -> Result<(), SessionError> {
        self.control().request_interrupt()
    }

    pub fn get_state_info(&self) -> StateInfo {
        StateInfo {
            model_loaded: self.model.is_some(),
            data_loaded: self.model.as_ref()
                .map(|m| !m.input_sources.is_empty())
                .unwrap_or(false),
            last_simulation: self.results.get("last_simulation")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
        }
    }

    pub fn store_result(&mut self, key: String, value: serde_json::Value) {
        self.results.insert(key, value);
    }

    pub fn get_result(&self, key: &str) -> Option<&serde_json::Value> {
        self.results.get(key)
    }

    pub fn clear_results(&mut self) {
        self.results.clear();
    }

    pub fn set_model(&mut self, model: Model) {
        self.model = Some(model);
    }

    pub fn get_model_mut(&mut self) -> Option<&mut Model> {
        self.model.as_mut()
    }

    pub fn get_model(&self) -> Option<&Model> {
        self.model.as_ref()
    }

    pub fn clear_model(&mut self) {
        self.model = None;
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    #[error("Invalid state transition: {0}")]
    InvalidStateTransition(String),
    
    #[error("Task is not interruptible")]
    NonInterruptibleTask,
    
    #[error("Session lock error")]
    LockError,

    #[error("Invalid session uid '{0}': a uid is 12 characters from A-Z, a-z, 0-9, '-' and '_'")]
    InvalidId(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_session_creation() {
        let session = Session::new();
        assert!(session.is_ready());
        assert!(!session.is_busy());
        assert_eq!(session.id.len(), 12);
        assert!(session.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));

        // Test that session IDs are unique
        let session2 = Session::new();
        let session3 = Session::new();
        assert_ne!(session.id, session2.id);
        assert_ne!(session.id, session3.id);
        assert_ne!(session2.id, session3.id);
    }

    #[test]
    fn a_supplied_id_of_the_generated_form_is_kept() {
        let generated = Session::new().id;
        assert!(Session::is_valid_session_id(&generated));

        let session = Session::with_id("q3Zx-8Lk_a2B").unwrap();
        assert_eq!(session.id, "q3Zx-8Lk_a2B");
        assert!(session.is_ready());
    }

    #[test]
    fn a_supplied_id_of_another_form_is_refused() {
        // The last is 12 characters but 13 bytes.
        for bad in ["", "short", "q3Zx-8Lk_a2Bx", "q3Zx-8Lk_a2=", "q3Zx 8Lk_a2B", "q3Zx/8Lk+a2B", "q3Zx-8Lk_a2é"] {
            match Session::with_id(bad) {
                Err(SessionError::InvalidId(id)) => assert_eq!(id, bad),
                _ => panic!("'{}' was accepted as a session id", bad),
            }
        }
    }

    #[test]
    fn test_state_transitions() {
        let session = Session::new();
        
        // Ready -> Busy
        session.set_busy("test_command".to_string(), true).unwrap();
        assert!(session.is_busy());
        assert_eq!(session.get_current_command().unwrap(), "test_command");
        
        // Busy -> Ready
        session.set_ready().unwrap();
        assert!(session.is_ready());
        assert!(session.get_current_command().is_none());
    }

    #[test]
    fn test_interrupt_handling() {
        let session = Session::new();

        // Set busy with interruptible task
        session.set_busy("long_task".to_string(), true).unwrap();

        // Request interrupt
        session.request_interrupt().unwrap();
        assert!(session.check_interrupt());

        // Return to ready state clears interrupt
        session.set_ready().unwrap();
        assert!(!session.check_interrupt());
    }

    /// A SessionControl handle must keep working after the Session has moved
    /// elsewhere (e.g. onto a command worker thread) — this is the mechanism
    /// that lets the session loop interrupt a running command.
    #[test]
    fn test_control_handle_interrupts_moved_session() {
        let session = Session::new();
        let control = session.control();

        session.set_busy("long_task".to_string(), true).unwrap();

        // Simulate the session moving to a worker thread.
        let worker = std::thread::spawn(move || {
            // Worker sees the interrupt requested through the control handle.
            for _ in 0..500 {
                if session.check_interrupt() {
                    return true;
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            false
        });

        control.request_interrupt().unwrap();
        assert!(control.check_interrupt());
        assert!(worker.join().unwrap(), "worker never observed the interrupt");
    }

    /// Interrupting a non-interruptible or idle session must be rejected
    /// through the control handle, same as through the session itself.
    #[test]
    fn test_control_handle_rejects_invalid_interrupts() {
        let session = Session::new();
        let control = session.control();

        // Ready: nothing to interrupt.
        assert!(control.request_interrupt().is_err());

        // Busy but not interruptible.
        session.set_busy("blocking_task".to_string(), false).unwrap();
        assert!(matches!(control.request_interrupt(), Err(SessionError::NonInterruptibleTask)));
    }
}