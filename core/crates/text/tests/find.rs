#![allow(clippy::single_range_in_vec_init, reason = "one selection is a list of one range")]
use std::time::{Duration, Instant};

use overterm_text::{Buffer, Cancel, Change, Edit, Finder, Kind, Query, Rope, joined};

fn finder(text: &str, change: impl FnOnce(&mut Query)) -> Finder {
    let mut query = Query { text: text.into(), ..Default::default() };
    change(&mut query);
    Finder::new(&query).expect("a good pattern").expect("not empty")
}

fn all(finder: &Finder, text: &str) -> Vec<String> {
    let found =
        finder.find_all(&Rope::from_str(text), 0..text.len(), usize::MAX, &Cancel::default());
    assert!(!found.stopped);
    found.matches.into_iter().map(|one| format!("{}:{}", one.start, &text[one.clone()])).collect()
}

#[test]
fn text_case_and_words() {
    assert_eq!(all(&finder("a.b", |_| {}), "a.b A.B axb"), ["0:a.b", "4:A.B"]);
    assert_eq!(all(&finder("ŞEY", |_| {}), "şey Şey"), ["0:şey", "5:Şey"]);
    assert_eq!(all(&finder("Şey", |query| query.match_case = true), "şey Şey"), ["5:Şey"]);
    let word = finder("foo", |query| query.whole_word = true);
    assert_eq!(all(&word, "foobar foo, foo_ şfoo foo"), ["7:foo", "23:foo"]);
    assert!(Finder::new(&Query::default()).unwrap().is_none());
}

#[test]
fn patterns() {
    let pattern = |text: &str| finder(text, |query| query.regex = true);
    assert_eq!(all(&pattern("^b.$"), "ab\r\nbc\r\nbd\nb"), ["4:bc", "8:bd"]);
    assert_eq!(all(&pattern(r"a\nb"), "a\nb"), ["0:a\nb"]);
    assert_eq!(all(&pattern("^"), "a\nb\n"), ["0:", "2:", "4:"]);
    let error = Finder::new(&Query { text: "(".into(), regex: true, ..Default::default() });
    assert!(error.unwrap_err().contains("unclosed group"));
}

#[test]
fn only_within_what_is_asked() {
    let text = Rope::from_str("aa aa aa");
    let found = finder("a", |_| {}).find_all(&text, 1..7, 3, &Cancel::default());
    assert_eq!((found.matches, found.stopped), (vec![1..2, 3..4, 4..5], true));
    let next = |at| finder("aa", |_| {}).find_next(&text, at, &Cancel::default());
    assert_eq!((next(1), next(7)), (Some(3..5), Some(0..2)));
    assert_eq!(finder("b", |_| {}).find_next(&text, 1, &Cancel::default()), None);
}

#[test]
fn replacing() {
    let replace = |finder: Finder, text: &str, with: &str| {
        let mut buffer = Buffer::new(text);
        let changes =
            finder.replace_all(buffer.text(), 0..text.len(), with, &Cancel::default()).unwrap();
        buffer.edit(Edit { changes, selections: vec![] }, Kind::Command, &[]).unwrap();
        let replaced = buffer.text().to_string();
        buffer.undo();
        assert_eq!(*buffer.text(), text);
        replaced
    };
    let pattern = |text: &str| finder(text, |query| query.regex = true);
    assert_eq!(replace(finder("a", |_| {}), "banana", "$1\\n"), "b$1\\nn$1\\nn$1\\n");
    assert_eq!(replace(pattern(r"(\w+)=(\w+)"), "a=1\nb=2", "$2st$$\\t$0"), "1st$\ta=1\n2st$\tb=2");
    // What is before a match counts for it still.
    assert_eq!(replace(pattern(r"\bx"), "x ax x", "y"), "y ax y");
    // A new line as the text has them, and none that wasn't meant.
    let crlf = |text| pattern(text).with_new_line("\r\n");
    assert_eq!(replace(crlf(", "), "a, b\r\n", r"\n\\n"), "a\r\n\\nb\r\n");
    assert_eq!(replace(crlf("^"), "a\r\nb", "- "), "- a\r\n- b");
}

#[test]
fn replacing_line_by_line() {
    let replace = |text: &str, pattern: &str, all: bool, with: &str| {
        let mut buffer = Buffer::new(text);
        let finder = finder(pattern, |query| query.regex = true);
        let changes = finder.replace_in_lines(buffer.text(), 0..9, all, with);
        buffer.edit(Edit { changes, selections: vec![] }, Kind::Command, &[]).unwrap();
        buffer.text().to_string()
    };
    assert_eq!(replace("aa\r\naa\nb", "a", false, "x"), "xa\r\nxa\nb");
    assert_eq!(replace("aa\naa\nb", "a", true, "[$0]"), "[a][a]\n[a][a]\nb");
    // A pattern that could take the line's end doesn't.
    assert_eq!(replace("a \n\n b", r"\s+", true, ""), "a\n\nb");
    assert_eq!(replace("a\r\nb", "$", true, ";"), "a;\r\nb;");
    // As Vim: nothing at the end of a line that had a match.
    assert_eq!(replace("aaa b\n", "a*", true, "-"), "- -b\n-");
}

/// Many small ones are as few as is wanted, and say the same.
#[test]
fn neighbours_are_joined() {
    let text = "one, two, şey, four, five\r\nsix, 👩‍👩‍👧, eight".repeat(20);
    let finder = finder(r"(\w*), ", |query| query.regex = true);
    let rope = Rope::from_str(&text);
    for range in [0..text.len(), 5..text.len() - 9] {
        let all = finder.replace_all(&rope, range, "<$1>", &Cancel::default()).unwrap();
        let made = |changes: Vec<Change>| {
            let mut buffer = Buffer::new(rope.clone());
            let edit = Edit { changes, selections: vec![] };
            buffer.edit(edit, Kind::Command, &[]).unwrap();
            buffer.text().to_string()
        };
        let wanted = made(all.clone());
        for most in [1, 2, 7, 50, all.len() - 1, all.len(), 5_000] {
            let fewer = joined(&all, &rope, most);
            assert!(fewer.len() <= most, "{} for {most}", fewer.len());
            assert_eq!(made(fewer), wanted);
        }
        assert_eq!(joined(&all, &rope, all.len()), all);
    }
    assert!(joined(&[], &rope, 3).is_empty());
}

/// The interface doesn't wait for a search, and one no longer wanted stops.
#[test]
fn a_long_search_stops_when_told() {
    let line = "nothing to find on this line, whatever it is\n";
    let text = Rope::from_str(&line.repeat(1_000_000));
    let finder = finder(r"(\w+\s){12}zzz$", |query| query.regex = true);
    let cancel = Cancel::default();
    let stop = cancel.clone();
    let searching = std::thread::spawn(move || {
        let found = finder.find_all(&text, 0..text.len(), usize::MAX, &cancel);
        (found.stopped, Instant::now())
    });
    std::thread::sleep(Duration::from_millis(50));
    let told = Instant::now();
    stop.cancel();
    let (stopped, at) = searching.join().unwrap();
    assert!(!stopped || at.saturating_duration_since(told) < Duration::from_secs(5));
}
