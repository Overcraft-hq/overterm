//! A command that finished, kept.

use overterm_palette::history;

#[test]
fn the_same_command_again_is_one_entry_moved_to_the_front() {
    let one =
        history::record(&[], "git status", Some("/a"), Some(0), Some(0.1), 10.0).expect("kept");
    let two = history::record(&one, "make", Some("/a"), Some(2), None, 20.0).expect("kept");
    let three =
        history::record(&two, "git status \n", Some("/b"), Some(1), None, 30.0).expect("kept");
    let commands: Vec<&str> = three.iter().map(|it| it.command.as_str()).collect();
    assert_eq!(commands, ["git status", "make"]);
    assert_eq!(three[0].runs, 2);
    assert_eq!(three[0].folder.as_deref(), Some("/b"));
    assert!(three[0].failed());
}

#[test]
fn a_hidden_or_secret_command_is_not_kept() {
    assert!(history::record(&[], " ls", None, None, None, 0.0).is_none());
    assert!(history::record(&[], "   ", None, None, None, 0.0).is_none());
    assert!(history::record(&[], "export TOKEN=abc123", None, None, None, 0.0).is_none());
}

#[test]
fn no_more_than_the_limit_are_kept() {
    let mut kept = Vec::new();
    for at in 0..history::LIMIT + 5 {
        kept = history::record(&kept, &format!("echo {at}"), None, None, None, at as f64)
            .expect("kept");
    }
    assert_eq!(kept.len(), history::LIMIT);
    assert_eq!(kept[0].command, format!("echo {}", history::LIMIT + 4));
}
