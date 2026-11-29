//! What counts as a stated nickname. The backend's profile save requires a nickname and stores
//! what it is sent, so an account that saved its profile without one holds `""` (one that never
//! saved holds none). A blank nickname is therefore read as none wherever the SDK takes one in:
//! admitted users and the saved account's name. A live presence update keeps what it sent,
//! since a blank one there says the nickname was just removed; its readers apply the rule.
//!
//! Owns only the rule; each admission site applies it.

/// Whether `nickname` names anyone: not empty and not only whitespace.
#[must_use]
pub fn is_stated(nickname: &str) -> bool {
    !nickname.trim().is_empty()
}

#[cfg(test)]
mod tests {
    use super::is_stated;

    #[test]
    fn a_blank_nickname_is_none() {
        assert!(!is_stated(""));
        assert!(!is_stated("   "));
        assert!(is_stated("Lia"));
        assert!(is_stated(" Lia "));
    }
}
