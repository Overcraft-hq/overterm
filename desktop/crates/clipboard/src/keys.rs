//! The key that opens the history from any app: the system's, or a recorder.

use std::cell::RefCell;
use std::rc::Rc;

use overterm_platform::hot_key::{HotKey, HotKeys, Pressed, Refused, Registration};
use overterm_settings::keys::KeyCombo;

use crate::board::StandIn;

/// What asking for the key came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyState {
    /// Nothing asked: the history is off.
    Off,
    Registered,
    /// Another app holds it: the system's status, said, never a key that
    /// silently does nothing.
    Taken(i32),
    /// No key is set, or none on the keyboard is called that.
    Unusable,
    /// This system takes no key from every app.
    NotHere,
}

impl KeyState {
    pub fn word(&self) -> &'static str {
        match self {
            KeyState::Off => "off",
            KeyState::Registered => "registered",
            KeyState::Taken(_) => "taken",
            KeyState::Unusable => "unusable",
            KeyState::NotHere => "not here",
        }
    }
}

/// Who takes a key from every app.
pub trait Keys: 'static {
    fn register(&mut self, combo: &KeyCombo, pressed: Pressed) -> KeyState;
    fn unregister(&mut self);
    /// `system` or `recorded`, to a scenario.
    fn kind(&self) -> &'static str;
}

/// The system's.
pub struct SystemKeys {
    keys: HotKeys,
    taken: Option<Registration>,
}

impl SystemKeys {
    pub fn new(keys: HotKeys) -> Self {
        Self { keys, taken: None }
    }
}

impl Keys for SystemKeys {
    fn register(&mut self, combo: &KeyCombo, pressed: Pressed) -> KeyState {
        self.taken = None;
        let key = HotKey {
            key: combo.key.clone(),
            command: combo.command,
            option: combo.option,
            control: combo.control,
            shift: combo.shift,
        };
        match self.keys.register(&key, pressed) {
            Ok(taken) => {
                self.taken = Some(taken);
                KeyState::Registered
            }
            Err(Refused::Taken(status)) => KeyState::Taken(status),
            Err(Refused::Unusable) => KeyState::Unusable,
            Err(Refused::NotHere) => KeyState::NotHere,
        }
    }

    fn unregister(&mut self) {
        self.taken = None;
    }

    fn kind(&self) -> &'static str {
        "system"
    }
}

/// An isolated run's or a test's: registrations recorded, never the system's.
/// What the next one gets is `answer`, or what a scenario's stand-in says
/// (`"key": "taken"`); [`fire`](Self::fire) is a press.
#[derive(Clone, Default)]
pub struct RecordedKeys(Rc<RefCell<Recorded>>);

#[derive(Default)]
pub struct Recorded {
    pub answer: Option<KeyState>,
    pub registered: Option<String>,
    pub registrations: Vec<String>,
    pressed: Option<Pressed>,
    stand_in: Option<StandIn>,
}

impl RecordedKeys {
    pub fn new(stand_in: Option<StandIn>) -> Self {
        Self(Rc::new(RefCell::new(Recorded { stand_in, ..Recorded::default() })))
    }

    pub fn recorded(&self) -> std::cell::Ref<'_, Recorded> {
        self.0.borrow()
    }

    pub fn answer_next(&self, answer: KeyState) {
        self.0.borrow_mut().answer = Some(answer);
    }

    /// A press of the key, where it is registered.
    pub fn fire(&self) {
        let pressed = self.0.borrow().pressed.clone();
        if let Some(pressed) = pressed {
            pressed();
        }
    }
}

impl Keys for RecordedKeys {
    fn register(&mut self, combo: &KeyCombo, pressed: Pressed) -> KeyState {
        let mut recorded = self.0.borrow_mut();
        let text = combo.text();
        recorded.registrations.push(text.clone());
        let said = recorded.stand_in.as_ref().and_then(StandIn::key_answer);
        let answer = match said.as_deref() {
            Some("taken") => KeyState::Taken(-9878),
            _ => recorded.answer.clone().unwrap_or(KeyState::Registered),
        };
        if let Some(stand_in) = &recorded.stand_in {
            stand_in.record("keys", serde_json::json!({ "key": text, "said": answer.word() }));
        }
        if answer == KeyState::Registered {
            recorded.registered = Some(text);
            recorded.pressed = Some(pressed);
        } else {
            recorded.registered = None;
            recorded.pressed = None;
        }
        answer
    }

    fn unregister(&mut self) {
        let mut recorded = self.0.borrow_mut();
        recorded.registered = None;
        recorded.pressed = None;
    }

    fn kind(&self) -> &'static str {
        "recorded"
    }
}
