use crate::machine::Version;
use overterm_platform::App;

/// The icon's file, without its ending.
pub const ICON: &str = "AppIcon";

/// What macOS says to a person when a program in a terminal wants one of these.
/// Without a reason here it refuses without asking: what a program in a tab asks
/// for is asked in the app's name.
const WANTS: [(&str, &str); 4] = [
    ("NSMicrophoneUsageDescription", "use your microphone"),
    ("NSCameraUsageDescription", "use your camera"),
    ("NSSpeechRecognitionUsageDescription", "use speech recognition"),
    ("NSAudioCaptureUsageDescription", "access your system's audio"),
];

/// `<name> <version> (<commit>)`, as the app says it: the version and the commit.
pub fn read<'a>(says: &'a str, name: &str) -> Option<(&'a str, &'a str)> {
    let (number, commit) = says.strip_prefix(name)?.strip_prefix(' ')?.split_once(" (")?;
    let is_number = |it: &str| !it.is_empty() && it.bytes().all(|it| it.is_ascii_digit());
    // A preview's is a SemVer pre-release: `3.0.0-preview.1`.
    let (release, pre) = number.split_once('-').map_or((number, None), |(a, b)| (a, Some(b)));
    let is_identifier =
        |it: &str| !it.is_empty() && it.bytes().all(|it| it.is_ascii_alphanumeric());
    let is_version = release.split('.').count() == 3
        && release.split('.').all(is_number)
        && pre.is_none_or(|it| it.split('.').all(is_identifier));
    let commit = commit.strip_suffix(')')?;
    (is_version && !commit.is_empty()).then_some((number, commit))
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

pub fn text(
    app: &App,
    program: &str,
    number: &str,
    build: &str,
    commit: &str,
    smallest: Version,
) -> String {
    let smallest = smallest.to_string();
    let words = [
        ("CFBundleName", app.name),
        ("CFBundleDisplayName", app.name),
        ("CFBundleIdentifier", app.id),
        ("CFBundleExecutable", program),
        ("CFBundlePackageType", "APPL"),
        ("CFBundleInfoDictionaryVersion", "6.0"),
        ("CFBundleShortVersionString", number),
        ("CFBundleVersion", build),
        ("CFBundleIconFile", ICON),
        ("LSMinimumSystemVersion", &smallest),
        // As the shipped app has it: which commit a report is about.
        ("OvertermCommit", commit),
    ];
    let words = words.map(|(key, value)| (key, value.to_owned()));
    let wants = WANTS.map(|(key, what)| {
        (key, format!("A program running within {} would like to {what}.", app.name))
    });
    let entry = |(key, value): (&str, String)| {
        format!("    <key>{key}</key>\n    <string>{}</string>\n", escaped(&value))
    };
    let entries: String = words.into_iter().chain(wants).map(entry).collect();
    // Whatever else claims a scheme takes its links from the app that people have.
    let links = format!(
        "    <key>CFBundleURLTypes</key>\n    <array>\n        <dict>\n            \
         <key>CFBundleURLName</key>\n            <string>{}</string>\n            \
         <key>CFBundleURLSchemes</key>\n            <array>\n                \
         <string>{}</string>\n            </array>\n        </dict>\n    </array>\n",
        app.id,
        app.scheme()
    );
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
         \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n<dict>\n{entries}{links}    \
         <key>NSHighResolutionCapable</key>\n    <true/>\n</dict>\n</plist>\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_says_its_version_and_its_commit() {
        assert_eq!(read("Overterm 2.0.4 (a5c642dbe)", "Overterm"), Some(("2.0.4", "a5c642dbe")));
        for odd in ["", "Overterm", "Overterm 2.0 (a)", "Overterm 2.0.x (a)", "Other 2.0.4 (a)"] {
            assert_eq!(read(odd, "Overterm"), None, "{odd}");
        }
        assert_eq!(read("Overterm 2.0.4 ()", "Overterm"), None);
        let preview = read("Overterm Preview 3.0.0-preview.1 (a5c642dbe)", "Overterm Preview");
        assert_eq!(preview, Some(("3.0.0-preview.1", "a5c642dbe")));
        for odd in ["3.0.0-", "3.0.0-preview..1", "3.0.0-pre view", "3.0-preview.1"] {
            let said = format!("Overterm {odd} (a)");
            assert_eq!(read(&said, "Overterm"), None, "{odd}");
        }
    }

    /// Whatever claims a file, a link or a service takes it from the app that
    /// people have, as soon as macOS has seen the bundle.
    #[test]
    fn it_claims_nothing_but_links_of_its_own() {
        let said = text(&App::PREVIEW, "app", "1.2.3", "45", "a&b", Version(15, 4, 0));
        for claim in
            ["<string>overterm</string>", "DocumentTypes", "NSServices", "UTExported", "LoginItem"]
        {
            assert!(!said.contains(claim), "{claim}");
        }
        assert!(
            said.contains("<string>a&amp;b</string>") && said.contains("<string>15.4</string>")
        );
        assert_eq!(said.matches("CFBundleURLSchemes").count(), 1);
        assert!(said.contains("<string>overterm-preview</string>"));
        assert!(said.contains(App::PREVIEW.id) && App::PREVIEW.id != App::OVERTERM.id);
    }

    #[test]
    fn links_are_the_shipped_apps() {
        let said = text(&App::OVERTERM, "app", "1.2.3", "45", "a", Version(15, 4, 0));
        assert!(said.contains("<key>CFBundleURLSchemes</key>"));
        assert!(!said.contains("overterm-preview"));
        assert_eq!(said.matches("<string>overterm</string>").count(), 1);
    }
}
