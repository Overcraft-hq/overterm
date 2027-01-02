//! What a merge leaves in a text, as git writes it and as people leave it.

use std::time::Instant;

use overterm_text::{
    Buffer, Cancel, Edit, Kind, MARK_SIZE, MergeConflict, Rope, Side, Taken, has_mark,
    may_begin_conflict,
};
use proptest::prelude::*;

fn all(text: &str) -> Vec<MergeConflict> {
    sized(text, MARK_SIZE)
}

fn sized(text: &str, size: usize) -> Vec<MergeConflict> {
    MergeConflict::all_in(&Rope::from_str(text), size, &Cancel::default()).unwrap()
}

/// A side as "name: its lines", a conflict as its sides, or why it has none.
fn said(text: &str) -> Vec<String> {
    let side = |side: &Side| format!("{}: {}", side.name, &text[side.lines.clone()]);
    let one = |one: &MergeConflict| match &one.sides {
        Ok(sides) => [Some(&sides.ours), sides.base.as_ref(), Some(&sides.theirs)]
            .into_iter()
            .flatten()
            .map(side)
            .collect::<Vec<_>>()
            .join("|"),
        Err(why) => format!("{why:?} {}", &text[one.place.clone()]),
    };
    all(text).iter().map(one).collect()
}

/// `text` once all of its conflicts that can be are taken, in one step.
fn taken(text: &str, taken: Taken) -> String {
    let changes = all(text).iter().filter_map(|one| one.take(taken)).flatten().collect();
    let mut buffer = Buffer::new(text);
    buffer.edit(Edit::carrying(changes, &[]), Kind::Command, &[]).unwrap();
    buffer.text().to_string()
}

const TWO: &str = "\
let a = 1
<<<<<<< HEAD
let b = 3
=======
let b = 2
>>>>>>> feature/cart
let c = 1
<<<<<<< HEAD
let d = \"ours\"
||||||| base of both
let d = \"base\"
=======
let d = \"theirs\"
let e = 5
>>>>>>> feature/cart
let f = 1
";

#[test]
fn both_sides_and_what_they_had() {
    assert_eq!(
        said(TWO),
        [
            "HEAD: let b = 3\n|feature/cart: let b = 2\n",
            "HEAD: let d = \"ours\"\n|base of both: let d = \"base\"\n|\
             feature/cart: let d = \"theirs\"\nlet e = 5\n",
        ]
    );
    let all = all(TWO);
    assert!(TWO[all[0].place.clone()].starts_with("<<<<<<< HEAD\n"));
    assert!(TWO[all[0].place.clone()].ends_with(">>>>>>> feature/cart\n"));
    let marks = |at: usize| -> Vec<_> {
        all[at].marks().into_iter().map(|mark| TWO[mark].trim_end()).collect()
    };
    assert_eq!(marks(0), ["<<<<<<< HEAD", "=======", ">>>>>>> feature/cart"]);
    assert_eq!(
        marks(1),
        ["<<<<<<< HEAD", "||||||| base of both", "=======", ">>>>>>> feature/cart"]
    );
}

#[test]
fn one_side_is_taken_or_both() {
    let with = |b: &str, d: &str| format!("let a = 1\n{b}let c = 1\n{d}let f = 1\n");
    let (ours, theirs) = ("let d = \"ours\"\n", "let d = \"theirs\"\nlet e = 5\n");
    assert_eq!(taken(TWO, Taken::Ours), with("let b = 3\n", ours));
    assert_eq!(taken(TWO, Taken::Theirs), with("let b = 2\n", theirs));
    let both = with("let b = 3\nlet b = 2\n", &format!("{ours}{theirs}"));
    assert_eq!(taken(TWO, Taken::Both), both);
}

#[test]
fn a_side_may_have_nothing() {
    let gone = "<<<<<<< HEAD\n=======\ny\n>>>>>>> b";
    assert_eq!(said(gone), ["HEAD: |b: y\n"]);
    assert_eq!((taken(gone, Taken::Ours), taken(gone, Taken::Both)), ("".into(), "y\n".into()));
    let neither = "<<<<<<< a\n||||||| c\nx\n=======\n>>>>>>> b\n";
    assert_eq!(said(neither), ["a: |c: x\n|b: "]);
    assert_eq!(taken(neither, Taken::Both), "");
}

#[test]
fn one_right_after_the_other() {
    let text = "<<<<<<< a\n1\n=======\n2\n>>>>>>> b\n<<<<<<< a\n3\n=======\n4\n>>>>>>> b\n";
    assert_eq!(said(text), ["a: 1\n|b: 2\n", "a: 3\n|b: 4\n"]);
    assert_eq!(all(text)[0].place.end, all(text)[1].place.start);
    assert_eq!(taken(text, Taken::Theirs), "2\n4\n");
}

#[test]
fn as_windows_ends_its_lines() {
    let text = TWO.replace('\n', "\r\n");
    let plain: Vec<_> = said(&text).iter().map(|one| one.replace("\r\n", "\n")).collect();
    assert_eq!(plain, said(TWO));
    assert_eq!(taken(&text, Taken::Both), taken(TWO, Taken::Both).replace('\n', "\r\n"));
    // An older git ended its own lines with `\n` alone.
    let mixed = "<<<<<<< a\n1\r\n=======\n2\r\n>>>>>>> b\n";
    assert_eq!(said(mixed), ["a: 1\r\n|b: 2\r\n"]);
    // The last line ends with nothing, and this isn't its name.
    assert_eq!(said("<<<<<<< a\r\n=======\r\n>>>>>>>\r"), ["a: |: "]);
}

#[test]
fn a_mark_is_a_whole_line_of_its_own() {
    let looks_like = |line: &str| {
        let text = format!("<<<<<<< a\n{line}\n=======\n2\n>>>>>>> b\n");
        assert_eq!(said(&text), [format!("a: {line}\n|b: 2\n")]);
    };
    looks_like("let s = \"=======\"");
    looks_like(" =======");
    looks_like("x =======");
    looks_like("======");
    looks_like("========");
    looks_like("=======>");
    looks_like("<<<<<<<a");
    looks_like(">>>>>>>>> b");
    // What both had in common was a conflict itself: git writes longer marks.
    let base = "<<<<<<<<< x\n1\n=========\n2\n>>>>>>>>> y\n";
    let text = format!("<<<<<<< a\n3\n||||||| c\n{base}=======\n4\n>>>>>>> b\n");
    assert_eq!(said(&text), [format!("a: 3\n|c: {base}|b: 4\n")]);
    assert_eq!(taken(&text, Taken::Both), "3\n4\n");
}

#[test]
fn half_of_one() {
    let not_closed = "NotClosed <<<<<<< a\n";
    assert_eq!(said("<<<<<<< a\n1\n=======\n2\n"), [not_closed]);
    assert_eq!(said("<<<<<<< a\n1\n>>>>>>> b\n"), ["Uneven <<<<<<< a\n1\n>>>>>>> b\n"]);
    assert_eq!(said("1\n=======\n2\n>>>>>>> b\n3\n"), ["NotOpened =======\n2\n>>>>>>> b\n"]);
    // The next one is whole all the same.
    let next = "<<<<<<< c\n3\n=======\n4\n>>>>>>> d\n";
    assert_eq!(said(&format!("<<<<<<< a\n1\n{next}")), [not_closed, "c: 3\n|d: 4\n"]);
    assert_eq!(
        said(&format!("<<<<<<< a\n1\n=======\n2\n{next}{next}")),
        [not_closed, "c: 3\n|d: 4\n", "c: 3\n|d: 4\n"]
    );
    assert_eq!(said(&format!("{next}=======\n>>>>>>> b\n")).len(), 2);
    assert_eq!(taken("<<<<<<< a\n1\n=======\n2\n", Taken::Ours), "<<<<<<< a\n1\n=======\n2\n");
}

#[test]
fn one_within_another() {
    let inner = "<<<<<<< c\n3\n=======\n4\n>>>>>>> d\n";
    for text in [
        format!("<<<<<<< a\n{inner}=======\n2\n>>>>>>> b\n"),
        format!("<<<<<<< a\n1\n||||||| c\n{inner}=======\n2\n>>>>>>> b\n"),
        format!("<<<<<<< a\n1\n=======\n{inner}>>>>>>> b\n"),
    ] {
        assert_eq!(said(&text), [format!("Nested {text}")]);
        assert_eq!(taken(&text, Taken::Ours), text);
    }
}

/// Nobody can say which of the two is git's.
#[test]
fn a_heading_that_looks_like_a_mark() {
    let text = "<<<<<<< a\nHistory\n=======\n1\n=======\n2\n>>>>>>> b\n";
    assert_eq!(said(text), [format!("Uneven {text}")]);
    // Where there is no conflict it is nothing.
    assert_eq!(said("History\n=======\ntext\n"), [""; 0]);
    let quoted = "> a\n>>>>>>> as you wrote\n";
    assert_eq!(said(quoted), ["Alone >>>>>>> as you wrote\n"]);
}

#[test]
fn marks_of_another_size() {
    let longer = TWO.replace("<<<<<<<", &"<".repeat(12)).replace(">>>>>>>", &">".repeat(12));
    let longer = longer.replace("=======", &"=".repeat(12)).replace("|||||||", &"|".repeat(12));
    assert_eq!(all(&longer), []);
    assert_eq!(sized(&longer, 12).len(), 2);
    // What such a file is about: it isn't a conflict.
    assert_eq!(sized(TWO, 12), []);
    assert_eq!(sized("<a\n=\n>b\n", 0), []);
    assert_eq!(sized("< a\n=\n> b\n", 1).len(), 1);
}

#[test]
fn a_long_name_is_cut_between_two_letters() {
    let text = format!("<<<<<<< {}\n=======\n>>>>>>>\t b \n", "ş".repeat(5_000));
    let all = all(&text);
    let sides = all[0].sides.as_ref().unwrap();
    assert_eq!((sides.ours.name.len(), sides.theirs.name.as_str()), (398, "b"));
}

/// What once came of the random lines, meant as none: it is a mark, alone.
#[test]
fn a_line_of_seven_bars_and_a_name_is_a_mark() {
    assert_eq!(said("||||||| x\n"), ["Alone ||||||| x\n"]);
    assert!(is_mark("||||||| x") && is_mark("=======") && is_mark(">>>>>>>\tb"));
    assert!(!is_mark("|||||||x") && !is_mark("======") && !is_mark("<<<<<<<<") && !is_mark("x"));
}

#[test]
fn whether_a_line_may_be_a_mark() {
    let text = Rope::from_str("one\ntwo\n======= \nfour");
    let has = |place| has_mark(&text, place, MARK_SIZE);
    assert_eq!((has(0..0), has(3..3), has(4..7)), (false, false, false));
    assert_eq!((has(8..8), has(12..12), has(3..9), has(0..20)), (true, true, true, true));
    assert_eq!((has(18..18), has(22..22)), (false, false));
    let begins =
        |text: &str, place| may_begin_conflict(&Rope::from_str(text), place, &Cancel::default());
    let text = "one\n<<<<<<<<<<<< a\n>>> b\n << c\n<< d\n";
    assert_eq!(
        (begins(text, 0..0), begins(text, 5..5), begins(text, 0..text.len())),
        (false, true, true)
    );
    assert!(!begins(text, 21..text.len()));
}

#[test]
fn stops_when_it_is_cancelled() {
    let cancel = Cancel::default();
    cancel.cancel();
    assert_eq!(MergeConflict::all_in(&Rope::from_str(TWO), MARK_SIZE, &cancel), None);
}

#[derive(Clone, Debug)]
enum Part {
    Plain(String),
    Conflict(String, Option<String>, String),
}

/// Lines among them that look like marks, and are none.
fn lines() -> impl Strategy<Value = String> {
    let line = prop_oneof![
        4 => "[a-c =<>|]{0,9}x",
        1 => Just("======".to_owned()),
        1 => Just("<<<<<<<<".to_owned()),
        1 => Just(">>>>>>>.".to_owned()),
        1 => "[şİığ日本語😀]{1,3}",
        // Past a leaf of the rope.
        1 => Just("ş".repeat(700)),
    ];
    // Seven of a sign and then a space and a name is a mark, of a conflict
    // half there: `||||||| x` once came of the letters above.
    let line = line.prop_filter("a mark", |line| !is_mark(line));
    proptest::collection::vec(line, 0..4)
        .prop_map(|lines| lines.into_iter().map(|line| line + "\n").collect())
}

/// As git writes one: [`MARK_SIZE`] of a sign, then nothing or a space or a tab.
fn is_mark(line: &str) -> bool {
    let Some(sign) = line.chars().next().filter(|sign| "<|=>".contains(*sign)) else {
        return false;
    };
    let rest = line.strip_prefix(&sign.to_string().repeat(MARK_SIZE));
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '\t']))
}

fn part() -> impl Strategy<Value = Part> {
    prop_oneof![
        lines().prop_map(Part::Plain),
        (lines(), proptest::option::of(lines()), lines())
            .prop_map(|(ours, base, theirs)| Part::Conflict(ours, base, theirs)),
    ]
}

fn written(parts: &[Part]) -> String {
    let one = |part: &Part| match part {
        Part::Plain(lines) => lines.clone(),
        Part::Conflict(ours, base, theirs) => {
            let base = base.as_ref().map(|base| format!("||||||| b\n{base}"));
            let base = base.unwrap_or_default();
            format!("<<<<<<< o\n{ours}{base}=======\n{theirs}>>>>>>> t\n")
        }
    };
    parts.iter().map(one).collect()
}

fn chosen(parts: &[Part], taken: Taken) -> String {
    let one = |part: &Part| match (part, taken) {
        (Part::Plain(lines), _) => lines.clone(),
        (Part::Conflict(ours, ..), Taken::Ours) => ours.clone(),
        (Part::Conflict(.., theirs), Taken::Theirs) => theirs.clone(),
        (Part::Conflict(ours, _, theirs), Taken::Both) => format!("{ours}{theirs}"),
    };
    parts.iter().map(one).collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn what_was_written_is_read(
        parts in proptest::collection::vec(part(), 0..8),
        ends_as_windows in any::<bool>(),
    ) {
        let ended = |text: String| {
            if ends_as_windows { text.replace('\n', "\r\n") } else { text }
        };
        let text = ended(written(&parts));
        let count = parts.iter().filter(|part| matches!(part, Part::Conflict(..))).count();
        prop_assert_eq!(all(&text).len(), count);
        for one in [Taken::Ours, Taken::Theirs, Taken::Both] {
            prop_assert_eq!(taken(&text, one), ended(chosen(&parts, one)));
        }
    }

    /// Whatever stands there: whole lines, in order, none in another, and
    /// nothing but its own marks in one that can be taken.
    #[test]
    fn marks_in_any_order(
        lines in proptest::collection::vec(
            prop_oneof![
                Just("<<<<<<< a"), Just("|||||||"), Just("======="), Just(">>>>>>> b"), Just("x"),
            ],
            0..24,
        ),
    ) {
        let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
        let mut end = 0;
        for one in all(&text) {
            prop_assert!(one.place.start >= end && !one.place.is_empty());
            prop_assert!(one.place.start == 0 || text[..one.place.start].ends_with('\n'));
            prop_assert!(text[one.place.clone()].ends_with('\n'));
            end = one.place.end;
            if let Ok(sides) = &one.sides {
                let marks = |text: &str| text.lines().filter(|line| *line != "x").count();
                let base = sides.base.as_ref().map_or(0..0, |base| base.lines.clone());
                for lines in [sides.ours.lines.clone(), base, sides.theirs.lines.clone()] {
                    prop_assert_eq!(marks(&text[lines]), 0);
                }
                prop_assert_eq!(marks(&text[one.place.clone()]), one.marks().len());
            }
        }
    }
}

/// `cargo test --release -p overterm-text --test merging -- --ignored --nocapture`
#[test]
#[ignore = "by hand"]
fn measure() {
    let line = "        let one = another(one, two); // three\n";
    let text = Rope::from_str(&format!("{}{TWO}", line.repeat(50_000_000 / line.len())));
    let began = Instant::now();
    let count = MergeConflict::all_in(&text, MARK_SIZE, &Cancel::default()).unwrap().len();
    println!("{} MB, {count} conflicts: {:?}", text.len() / 1_000_000, began.elapsed());
}
