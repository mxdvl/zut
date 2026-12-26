//! What the program may use. Nothing is allowed unless a flag says so.

use std::cell::RefCell;

#[derive(Clone, Copy, PartialEq)]
pub enum Permission {
    Files,
    Environment,
}

thread_local! {
    static ALLOWED: RefCell<Vec<Permission>> = const { RefCell::new(Vec::new()) };
}

impl Permission {
    /// The permissions that a flag gives, or `None` if there is no such flag.
    pub fn from_flag(flag: &str) -> Option<Vec<Self>> {
        match flag {
            "--avec-fs" => Some(vec![Self::Files]),
            "--avec-env" => Some(vec![Self::Environment]),
            "--avec-tout" => Some(vec![Self::Files, Self::Environment]),
            _ => None,
        }
    }

    pub fn flag(self) -> &'static str {
        match self {
            Self::Files => "--avec-fs",
            Self::Environment => "--avec-env",
        }
    }

    pub fn is_allowed(self) -> bool {
        ALLOWED.with_borrow(|allowed| allowed.contains(&self))
    }
}

pub fn allow(permissions: Vec<Permission>) {
    ALLOWED.set(permissions);
}
