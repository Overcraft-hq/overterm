//! The schema's own rules; `tests/answers.rs` holds every setting to Swift's.

use super::*;

#[test]
fn every_key_is_once_and_every_default_fits() {
    let mut seen = std::collections::HashSet::new();
    for spec in SPECS {
        assert!(seen.insert(spec.key), "{} twice", spec.key);
        if spec.default.is_some() {
            let value =
                spec.default_value().unwrap_or_else(|| panic!("{}'s default isn't read", spec.key));
            assert_eq!(spec.problem(&value), None, "{}'s default doesn't fit", spec.key);
        }
    }
}

#[test]
fn what_requires_another_names_a_setting() {
    for spec in SPECS {
        if let Some(required) = spec.requires {
            assert!(
                super::spec(required).is_some(),
                "{} requires {required}, which isn't a setting",
                spec.key
            );
        }
    }
}

#[test]
fn security_settings_are_held() {
    let held: Vec<&str> = held_keys().collect();
    assert!(held.contains(&"kubernetes.contexts"), "{held:?}");
    assert!(held.contains(&"terraform.roots"), "{held:?}");
}
