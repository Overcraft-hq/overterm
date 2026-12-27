use super::*;

fn at(seconds: f64) -> Timestamp {
    Timestamp::from_microsecond((seconds * 1_000_000.0) as i64).unwrap()
}

/// A command that its shell ran: it began at 100, was seen at 130, and missed
/// at 132.
fn ran(pid: u32) -> Ended {
    let process = Remembered {
        id: Id { start: 1, pid },
        name: "acme-build".into(),
        tab: TabId(1),
        title: None,
        pane: Some("pane-a".into()),
        started: at(100.0),
        most_cpu: None,
        most_memory: None,
        parent: Parent::Shell,
        last_seen: at(130.0),
    };
    Ended { process, at: at(132.0), ending: None, cpu: None, memory: None }
}

fn command(code: i32, began: f64, finished: f64) -> Finished {
    Finished { code, began: at(began), at: at(finished) }
}

fn its(code: i32) -> Finished {
    command(code, 99.5, 131.0)
}

fn resolve(ended: &Ended, finished: &[Finished], others: &[Ended], now: f64) -> Option<Ending> {
    Ending::resolve(ended, Some(finished), others, None, at(now))
}

fn unknown(why: &str) -> Option<Ending> {
    Some(Ending::Unknown(why.to_owned()))
}

const SILENT: &str = "its shell said nothing of it (shell integration reports a command’s end)";

#[test]
fn its_shell_says_its_code_or_its_signal() {
    let ended = ran(9);
    let killed = Ending::Signalled { signal: 9, code: 137 };
    assert_eq!(resolve(&ended, &[its(0)], &[], 133.0), Some(Ending::Exited(0)));
    let earlier = command(0, 10.0, 20.0);
    assert_eq!(resolve(&ended, &[earlier, its(2)], &[], 133.0), Some(Ending::Exited(2)));
    assert_eq!(resolve(&ended, &[its(137)], &[], 133.0), Some(killed));
    assert_eq!(Ending::Exited(2).words(), "exited with code 2");
    assert_eq!(Ending::Exited(0).words(), "exited 0");
    assert_eq!(Ending::of_code(143).words(), "ended by SIGTERM (its shell said 143)");
    assert!(Ending::of_code(130).is_killed());
    assert_eq!(Ending::of_code(200), Ending::Exited(200));
}

#[test]
fn another_commands_code_isnt_its() {
    let ended = ran(9);
    let earlier = command(1, 99.5, 120.0);
    // Its own may still come.
    assert_eq!(resolve(&ended, &[earlier], &[], 133.0), None);
    let later = command(1, 110.0, 131.0);
    assert_eq!(resolve(&ended, &[later], &[], 150.0), unknown(SILENT));
}

/// A reading sees what the prompt runs shortly after a command ended.
#[test]
fn what_starts_right_after_a_command_hasnt_its_code() {
    let one = ran(9);
    let mut next = ran(10);
    next.process.started = at(131.2);
    next.process.last_seen = at(131.8);
    next.at = at(132.8);
    let others = [one.clone(), next.clone()];
    assert_eq!(resolve(&next, &[its(3)], &others, 150.0), unknown(SILENT));
    assert_eq!(resolve(&one, &[its(3)], &others, 150.0), Some(Ending::Exited(3)));
    next.process.started = at(130.9);
    assert_eq!(resolve(&next, &[its(3)], &others, 150.0), unknown(SILENT));
}

#[test]
fn what_runs_in_the_shells_own_group_is_no_command() {
    let one = ran(9);
    let mut hook = ran(10);
    hook.process.parent = Parent::ShellItself;
    let others = [one.clone(), hook.clone()];
    let Some(Ending::Unknown(why)) = resolve(&hook, &[its(3)], &others, 150.0) else {
        panic!("nothing says how it ended");
    };
    assert!(why.starts_with("its shell ran it in its own process group"));
    assert_eq!(resolve(&one, &[its(3)], &others, 150.0), Some(Ending::Exited(3)));
}

#[test]
fn a_pipelines_code_is_its_last_processs() {
    let one = ran(9);
    let together = [one.clone(), ran(10)];
    let Some(Ending::Unknown(why)) = resolve(&one, &[its(1)], &together, 133.0) else {
        panic!("whose code it is isn't known");
    };
    assert!(why.contains("exited 1") && why.contains("2 of its processes"), "{why}");

    let mut earlier = ran(10);
    (earlier.at, earlier.process.last_seen) = (at(128.0), at(127.0));
    let others = [one.clone(), earlier];
    assert_eq!(resolve(&one, &[its(3)], &others, 150.0), Some(Ending::Exited(3)));

    let mut later = ran(11);
    later.process.name = "tee".into();
    (later.at, later.process.last_seen) = (at(134.0), at(133.0));
    let finished = [command(3, 99.5, 133.5)];
    let said = resolve(&one, &finished, &[one.clone(), later], 150.0);
    assert_eq!(
        said,
        unknown("its pane’s command exited 3 — that is “tee”’s, which ended after it")
    );
}

#[test]
fn what_was_sent_is_said_and_otherwise_why_nothing_is_known() {
    let mut ended = ran(9);
    let resolve = |ended: &Ended, finished: Option<&[Finished]>, sent: Option<f64>| {
        let sent = sent.map(|when| ("SIGTERM", at(when)));
        Ending::resolve(ended, finished, &[], sent, at(200.0)).unwrap()
    };
    let sent = resolve(&ended, Some(&[]), Some(131.0));
    assert_eq!(sent.words(), "ended after Activity sent SIGTERM");
    let closed = resolve(&ended, None, None).words();
    assert_eq!(closed, "how it ended isn’t known: its pane closed before its shell said");
    ended.process.parent = Parent::ShellInBackground;
    let words = resolve(&ended, Some(&[its(0)]), None).words();
    assert!(words.contains("says nothing of a background job’s end"));
    ended.process.parent = Parent::Other(Some("zsh".into()));
    let words = resolve(&ended, Some(&[its(0)]), None).words();
    assert!(words.contains("only its parent (“zsh”) learns that"));
    // One that had its number before it was sent that.
    assert!(!resolve(&ended, None, Some(50.0)).is_killed());
}

#[test]
fn each_panes_commands_are_read_once_and_what_is_settled_stays() {
    let mut other = ran(10);
    other.process.pane = Some("pane-b".into());
    other.process.parent = Parent::Other(None);
    let mut settled = ran(11);
    settled.process.started = at(0.0);
    settled.ending = Some(Ending::Exited(0));
    let mut list = [ran(9), other.clone(), settled];
    let asked = std::cell::RefCell::new(Vec::new());
    let sent = [(other.process.id, ("SIGTERM".to_owned(), at(131.0)))].into();
    let finished = |tag: &str| {
        asked.borrow_mut().push(tag.to_owned());
        (tag == "pane-a").then(|| vec![its(3)])
    };
    Ended::settle(&mut list, finished, &sent, at(140.0));
    let endings = list.each_ref().map(|ended| ended.ending.clone().unwrap());
    let expected = [Ending::Exited(3), Ending::Sent("SIGTERM".into()), Ending::Exited(0)];
    assert_eq!(endings, expected);
    assert_eq!(*asked.borrow(), ["pane-a", "pane-b"]);
}

#[test]
fn it_is_said_in_words() {
    for (seconds, words) in
        [(45, "45 s"), (200, "3 min 20 s"), (120, "2 min"), (7_500, "2 h 5 min"), (7_200, "2 h")]
    {
        assert_eq!(duration(Duration::from_secs(seconds)), words);
    }
    let mut ended = ran(9);
    ended.at = at(300.0);
    ended.process.most_cpu = Some(98.0);
    ended.process.most_memory = Some(3 << 20);
    ended.ending = Some(Ending::Exited(2));
    let calendar = Calendar::new(jiff::tz::TimeZone::UTC, at(400.0));
    let words = "ran 3 min 20 s · ended 00:05 · exited with code 2 · CPU at most 98.0% · memory \
                 at most 3 MB";
    assert_eq!(ended.summary(&calendar), words);
}

#[test]
fn a_filter_finds_them_by_how_they_ended() {
    use crate::filter::Filter;

    let mut failed = ran(9);
    failed.ending = Some(Ending::Exited(2));
    failed.process.most_cpu = Some(90.0);
    let mut killed = ran(10);
    killed.process.name = "globex-worker".into();
    killed.ending = Some(Ending::of_code(137));
    let mut fine = ran(11);
    fine.ending = Some(Ending::Exited(0));
    let list = [failed, killed, fine];
    for (words, expected) in [
        ("is:ended", &[9, 10, 11][..]),
        ("-is:ended", &[]),
        ("status:ended", &[9, 10, 11]),
        ("exit:>0", &[9, 10]),
        ("exit:0", &[11]),
        ("is:killed", &[10]),
        ("is:failed", &[9, 10]),
        ("globex", &[10]),
        ("cpu:>50", &[9]),
        ("pid:11", &[11]),
        ("port:3000", &[]),
    ] {
        let filter = Filter::new(words);
        let fits = list.iter().filter(|ended| filter.fits_ended(ended, at(200.0)));
        let pids: Vec<u32> = fits.map(|ended| ended.process.id.pid).collect();
        assert_eq!(pids, expected, "{words}");
    }
}
