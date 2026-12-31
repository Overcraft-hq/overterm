//! Settings ▸ Accessibility's rows that follow the system (Swift's
//! `AccessibilityOptions`, A11Y-N1): Motion, Interface contrast and Status
//! shapes default to `system`, which means what the system says. The page names
//! that setting as this system calls it, and says what it says now and so what
//! holds. A system that has no such setting, or one that isn't read, is said
//! too: then the standard look holds.

use crate::keybindings::System;

/// The settings that follow the system with `system`.
pub const KEYS: [&str; 3] =
    ["accessibility.motion", "accessibility.contrast", "accessibility.statusShapes"];

/// What the system calls it, and what each answer means here.
struct Asked {
    /// "macOS's Reduce Motion".
    name: &'static str,
    /// Whether "on" asks for the change (Windows' Animation effects: off).
    on_asks: bool,
    /// What holds when the system asks, and when it doesn't.
    asks: &'static str,
    plain: &'static str,
}

fn asked(key: &str, system: System) -> Option<Option<Asked>> {
    let found = match (key, system) {
        ("accessibility.motion", System::Mac) => Some(Asked {
            name: "macOS's Reduce Motion",
            on_asks: true,
            asks: "motion is reduced",
            plain: "motion is full",
        }),
        ("accessibility.motion", System::Windows) => Some(Asked {
            name: "Windows' Animation effects",
            on_asks: false,
            asks: "motion is reduced",
            plain: "motion is full",
        }),
        ("accessibility.contrast", System::Mac) => Some(Asked {
            name: "macOS's Increase Contrast",
            on_asks: true,
            asks: "contrast is high",
            plain: "contrast is standard",
        }),
        ("accessibility.contrast", System::Windows) => Some(Asked {
            name: "Windows' contrast theme",
            on_asks: true,
            asks: "contrast is high",
            plain: "contrast is standard",
        }),
        ("accessibility.statusShapes", System::Mac) => Some(Asked {
            name: "macOS's Differentiate Without Colour",
            on_asks: true,
            asks: "status dots take shapes",
            plain: "status dots are colour alone",
        }),
        (key, _) if KEYS.contains(&key) => None,
        _ => return None,
    };
    Some(found)
}

/// What holds where the system's setting isn't there or isn't read.
fn plain(key: &str) -> &'static str {
    match key {
        "accessibility.motion" => "motion is full",
        "accessibility.contrast" => "contrast is standard",
        _ => "status dots are colour alone",
    }
}

/// The `system` choice's label on `system`: Swift's own on a Mac.
pub fn label(key: &str, system: System) -> Option<&'static str> {
    let label = match (key, system) {
        ("accessibility.motion", System::Mac) => "As macOS (Reduce Motion)",
        ("accessibility.contrast", System::Mac) => "As macOS (Increase Contrast)",
        ("accessibility.statusShapes", System::Mac) => "As macOS (Differentiate Without Colour)",
        ("accessibility.motion", System::Windows) => "As Windows (Animation effects)",
        ("accessibility.contrast", System::Windows) => "As Windows (Contrast themes)",
        (key, _) if KEYS.contains(&key) => "As the system",
        _ => return None,
    };
    Some(label)
}

/// What the system says now and what holds, under a row set to `system`:
/// `says` is its answer, None where it isn't known. None for another setting.
pub fn line(key: &str, system: System, says: Option<bool>) -> Option<String> {
    let Some(asked) = asked(key, system)? else {
        let (what, holds) = (system_name(system), plain(key));
        return Some(format!("{what} has no such setting that Overterm reads, so {holds}."));
    };
    let Some(on) = says else {
        return Some(format!("{} can't be read now, so {}.", asked.name, asked.plain));
    };
    let state = if on { "is on" } else { "is off" };
    let holds = if on == asked.on_asks { asked.asks } else { asked.plain };
    // Windows' Animation effects are several.
    let state =
        if asked.name.ends_with('s') { state.replacen("is", "are", 1) } else { state.into() };
    Some(format!("{} {state}, so {holds}.", asked.name))
}

fn system_name(system: System) -> &'static str {
    match system {
        System::Mac => "macOS",
        System::Windows => "Windows",
        System::Linux => "This desktop",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mac_names_its_own_settings_as_the_swift_app_does() {
        let spec = crate::schema::spec("accessibility.motion").unwrap();
        let crate::schema::Kind::Choice(choices) = spec.kind else { panic!() };
        assert_eq!(label("accessibility.motion", System::Mac), Some(choices[0].label));
        assert_eq!(
            line("accessibility.motion", System::Mac, Some(true)).as_deref(),
            Some("macOS's Reduce Motion is on, so motion is reduced.")
        );
        assert_eq!(
            line("accessibility.statusShapes", System::Mac, Some(false)).as_deref(),
            Some("macOS's Differentiate Without Colour is off, so status dots are colour alone.")
        );
        assert_eq!(line("accessibility.announceAgents", System::Mac, None), None);
        assert_eq!(label("editor.vimMode", System::Mac), None);
    }

    #[test]
    fn windows_animation_effects_off_ask_for_less() {
        assert_eq!(
            line("accessibility.motion", System::Windows, Some(false)).as_deref(),
            Some("Windows' Animation effects are off, so motion is reduced.")
        );
        assert_eq!(
            line("accessibility.statusShapes", System::Windows, None).as_deref(),
            Some(
                "Windows has no such setting that Overterm reads, so status dots are colour alone."
            )
        );
    }

    #[test]
    fn a_linux_desktop_is_not_read() {
        assert_eq!(label("accessibility.contrast", System::Linux), Some("As the system"));
        assert_eq!(
            line("accessibility.motion", System::Linux, None).as_deref(),
            Some("This desktop has no such setting that Overterm reads, so motion is full.")
        );
        assert_eq!(
            line("accessibility.contrast", System::Mac, None).as_deref(),
            Some("macOS's Increase Contrast can't be read now, so contrast is standard.")
        );
    }
}
