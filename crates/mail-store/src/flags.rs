//! Persistent on/off switches for every M2 enhancement.
//!
//! Each feature writes one `settings` row (`feature.<key> = "1" | "0"`), so
//! turning a feature off is immediate, survives restarts, and leaves no
//! residual UI or background behaviour (callers gate on the flag before
//! rendering or dispatching).

use std::collections::HashMap;

use crate::{Store, StoreError};

/// All enhancement switches, in display order.
pub const FEATURE_KEYS: &[&str] = &[
    "threading",
    "rules",
    "signatures",
    "templates",
    "scheduled_send",
    "undo_send",
    "contact_autocomplete",
    "saved_searches",
    "command_palette",
    "custom_shortcuts",
    "exports",
];

/// Whether a feature is enabled when the user has never changed it.
pub const fn default_enabled(key: &str) -> bool {
    // All enhancements default on; undo-send has a 5s delay by default.
    !key.is_empty()
}

fn setting_key(key: &str) -> String {
    format!("feature.{key}")
}

/// Read all feature switches, filling in defaults for untouched keys.
pub fn get_flags(store: &Store) -> Result<HashMap<String, bool>, StoreError> {
    let mut flags = HashMap::new();
    for &key in FEATURE_KEYS {
        let value = store
            .get_setting(&setting_key(key))?
            .map(|raw| raw == "1")
            .unwrap_or_else(|| default_enabled(key));
        flags.insert(key.to_string(), value);
    }
    Ok(flags)
}

/// Persist one switch. Returns an error for unknown keys so typos cannot
/// silently create stray settings rows.
pub fn set_flag(store: &Store, key: &str, enabled: bool) -> Result<(), StoreError> {
    if !FEATURE_KEYS.contains(&key) {
        return Err(StoreError::UnknownFeature(key.to_string()));
    }
    store.set_setting(&setting_key(key), if enabled { "1" } else { "0" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_default_on_and_round_trip() {
        let store = Store::open_in_memory().unwrap();
        let flags = get_flags(&store).unwrap();
        assert_eq!(flags.len(), FEATURE_KEYS.len());
        assert!(flags.values().all(|value| *value));

        set_flag(&store, "threading", false).unwrap();
        set_flag(&store, "exports", false).unwrap();
        let flags = get_flags(&store).unwrap();
        assert!(!flags["threading"]);
        assert!(!flags["exports"]);
        assert!(flags["rules"]);
    }

    #[test]
    fn unknown_key_is_rejected() {
        let store = Store::open_in_memory().unwrap();
        assert!(matches!(
            set_flag(&store, "ads", true),
            Err(StoreError::UnknownFeature(_))
        ));
        assert_eq!(get_flags(&store).unwrap().len(), FEATURE_KEYS.len());
    }
}
