use super::*;
use crate::page::View;
use crate::page::tests::{Shown, small};

/// `words => what they find`.
fn cases(data: &str) -> impl Iterator<Item = (&str, Vec<&str>)> {
    data.lines().filter(|line| !line.is_empty() && !line.starts_with('#')).map(|line| {
        let (words, found) = line.split_once("=>").expect(line);
        (words.trim(), found.split_whitespace().collect())
    })
}

#[test]
fn a_filter_finds_what_its_words_say() {
    let mut shown = Shown::new(small());
    for (words, expected) in cases(include_str!("../../tests/data/filters.txt")) {
        let page = shown.page(&View {
            filter: words.to_owned(),
            is_tree: false,
            sort: crate::column::Sort::up(crate::column::Column::Pid),
            ..View::default()
        });
        let mut found: Vec<&str> = page.rows.iter().map(|row| row.name()).collect();
        if words == "-" {
            found.sort_unstable();
        }
        assert_eq!(found, expected, "{words}");
    }
}

#[test]
fn a_filter_finds_ports_by_words_of_their_own() {
    let mut shown = Shown::new(small());
    for (words, expected) in cases(include_str!("../../tests/data/port-filters.txt")) {
        let page = shown.page(&View { port_filter: words.to_owned(), ..View::default() });
        let found: Vec<String> = page.ports.iter().map(|row| row.port.to_string()).collect();
        assert_eq!(found, expected, "{words}");
    }
}

#[test]
fn numbers_are_read_with_their_units() {
    let mega = 1_024.0 * 1_024.0;
    for (text, unit, read) in [
        (">500m", Unit::Bytes, Some(Compared::More(500.0 * mega))),
        ("<=1.5gb", Unit::Bytes, Some(Compared::AtMost(1.5 * 1_024.0 * mega))),
        ("<5m", Unit::Seconds, Some(Compared::Less(300.0))),
        (">2d", Unit::Seconds, Some(Compared::More(172_800.0))),
        ("90", Unit::Seconds, Some(Compared::Equal(90.0))),
        (">=12", Unit::Plain, Some(Compared::AtLeast(12.0))),
        (">5x", Unit::Seconds, None),
        (">5m", Unit::Plain, None),
        (">", Unit::Plain, None),
        ("", Unit::Plain, None),
        (">+3", Unit::Plain, None),
        ("-3", Unit::Plain, None),
        ("=>3", Unit::Plain, None),
        ("٣", Unit::Plain, None),
    ] {
        assert_eq!(Compared::read(text, unit), read, "{text}");
    }
}

#[test]
fn connections_are_listed_when_a_filter_asks_for_them() {
    for (words, asks) in [
        ("is:connected", true),
        ("state:established node", true),
        ("-is:connected", false),
        ("is:listening", false),
        ("connected", false),
    ] {
        assert_eq!(Filter::new(words).asks_connections(), asks, "{words}");
    }
    assert!(Filter::new("  \t ").is_empty());
}
