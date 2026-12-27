use overterm_platform::App;
use overterm_platform::process::warden::Guard;

use super::*;

const APP: App = App { id: "com.example.test", name: "Example", folder: "example" };

fn sources() -> (Platform, Sources) {
    let platform = Platform::isolated(APP).unwrap();
    let processes = Processes::new(Guard::Nobody).unwrap();
    let sources = Sources::new(&platform, &processes);
    (platform, sources)
}

/// A test's Overterm asks nothing of the person's launchd or `nettop`.
#[test]
fn an_isolated_run_asks_nobody() {
    let (_platform, sources) = sources();
    assert!(!sources.can_ask_others() && sources.ask_others(&Expected::new()).is_none());
    assert_eq!(sources.job_process("com.example.server"), None);
    assert_eq!(sources.launchd(), Launchd::default());
    let others = sources.others(true, &Expected::new());
    let expected = match Os::HERE {
        Os::Mac => Others::Unavailable("not read in a test run".to_owned()),
        Os::Linux => Others::Known { with_process: false },
        Os::Windows => Others::Known { with_process: true },
    };
    assert_eq!(others, expected);
}

#[cfg(target_os = "macos")]
mod mac {
    use std::os::unix::fs::PermissionsExt;
    use std::sync::Arc;

    use super::*;
    use crate::ports::Outcome;

    /// Programs of the test's own in place of the system's.
    fn with(script: &str) -> (tempfile::TempDir, Sources) {
        let (platform, mut sources) = sources();
        drop(platform);
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("program");
        std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        sources.mac.nettop = Some(path.clone());
        sources.mac.launchctl = Some(path);
        (folder, sources)
    }

    fn expected(port: u16, pid: u32) -> Expected {
        [(port, [pid].into())].into()
    }

    const LISTENS: &str = "printf ',state,\\nacme.42,,\\ntcp4 127.0.0.1:4180<->*:*,Listen,\\n'";

    #[test]
    fn an_answer_is_kept_and_checked_with_what_is_known() {
        let (_folder, sources) = with(LISTENS);
        let mine = expected(4180, 42);
        assert_eq!(sources.others(false, &mine), Others::Off);
        assert_eq!(sources.others(true, &mine), Others::Reading);
        let asked = sources.ask_others(&mine).unwrap();
        assert_eq!((asked.listeners.len(), &asked.outcome), (1, &Outcome::Checked));
        assert_eq!(sources.others(true, &mine), Others::Asked { asked, every: Sources::EVERY });
        // It lacks one of this user's: so it isn't believed.
        let asked = sources.ask_others(&expected(4181, 42)).unwrap();
        assert_eq!(asked.outcome, Outcome::Blind(1));
        let Others::Asked { asked, .. } = sources.others(true, &Expected::new()) else { panic!() };
        assert_eq!(asked.outcome, Outcome::Unchecked);
    }

    #[test]
    fn an_answer_that_is_none_says_why() {
        for (script, why) in [
            ("exit 3", "nettop failed"),
            ("echo hello", "couldn’t be read"),
            ("yes ',state,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,'", "over 1 MB"),
        ] {
            let (_folder, sources) = with(script);
            let asked = sources.ask_others(&Expected::new()).unwrap();
            let Outcome::Failed(said) = &asked.outcome else { panic!("{asked:?}") };
            assert!(said.contains(why), "{said}");
        }
    }

    #[test]
    fn whoever_asks_meanwhile_gets_the_same_answer() {
        let (folder, sources) = with(&format!("echo x >> \"$0.runs\"; sleep 0.3; {LISTENS}"));
        let sources = Arc::new(sources);
        let ask = |_| {
            let sources = sources.clone();
            std::thread::spawn(move || sources.ask_others(&Expected::new()).unwrap().at)
        };
        let all: Vec<_> = (0..4).map(ask).collect::<Vec<_>>();
        let all: Vec<_> = all.into_iter().map(|one| one.join().unwrap()).collect();
        let runs = std::fs::read_to_string(folder.path().join("program.runs")).unwrap();
        // Those that came once it was over ask again.
        assert!(runs.lines().count() < 4, "{all:?}");
    }

    #[test]
    fn launchd_is_asked_which_process_a_job_is() {
        let (_folder, sources) = with(
            "[ \"$1\" = print ] && case \"$2\" in gui/*/com.example.server) \
             printf 'job = {\\n\\t\\tpid = 9\\n\\tpid = 4242\\n}\\n';; *) exit 113;; esac",
        );
        assert_eq!(sources.job_process("com.example.server"), Some(4242));
        assert_eq!(sources.job_process("com.example.other"), None);
        assert_eq!(sources.job_process("com.example; rm"), None);
    }
}
