//! What differs between two texts, line by line.

/// Past this many pairs of lines what differs is said as one piece.
const MOST: usize = 4_000_000;
/// The lines around a difference that are shown with it.
const AROUND: usize = 2;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Line<'t> {
    Same(&'t str),
    Gone(&'t str),
    New(&'t str),
}

/// The lines of `after` that `before` hasn't got and the other way round, as `diff -u`
/// writes them. Empty where they are the same.
pub(crate) fn difference(before: &str, after: &str) -> String {
    let (old, new): (Vec<&str>, Vec<&str>) = (before.lines().collect(), after.lines().collect());
    let lines = lines(&old, &new);
    let is_near = |at: usize| {
        let around = &lines[at.saturating_sub(AROUND)..lines.len().min(at + AROUND + 1)];
        around.iter().any(|line| !matches!(line, Line::Same(_)))
    };
    let (mut out, mut was_near) = (String::new(), false);
    let (mut in_old, mut in_new) = (1, 1);
    for (at, line) in lines.iter().enumerate() {
        let is_near = is_near(at);
        if is_near && !was_near {
            out.push_str(&format!("@@ -{in_old} +{in_new} @@\n"));
        }
        was_near = is_near;
        let (sign, text) = match line {
            Line::Same(text) => (' ', text),
            Line::Gone(text) => ('-', text),
            Line::New(text) => ('+', text),
        };
        in_old += usize::from(sign != '+');
        in_new += usize::from(sign != '-');
        if is_near {
            out.push(sign);
            out.push_str(text);
            out.push('\n');
        }
    }
    out
}

fn lines<'t>(old: &[&'t str], new: &[&'t str]) -> Vec<Line<'t>> {
    let begin = old.iter().zip(new).take_while(|(old, new)| old == new).count();
    let (beginning, old) = old.split_at(begin);
    let new = &new[begin..];
    let same = old.iter().rev().zip(new.iter().rev()).take_while(|(old, new)| old == new).count();
    let (middle, end) = old.split_at(old.len() - same);
    let changed = &new[..new.len() - same];
    let mut out: Vec<_> = beginning.iter().map(|line| Line::Same(line)).collect();
    out.extend(middle_lines(middle, changed));
    out.extend(end.iter().map(|line| Line::Same(line)));
    out
}

/// By the longest lines they have in common.
fn middle_lines<'t>(old: &[&'t str], new: &[&'t str]) -> Vec<Line<'t>> {
    let gone = |old: &[&'t str]| old.iter().map(|line| Line::Gone(line)).collect::<Vec<_>>();
    if old.len().saturating_mul(new.len()) > MOST {
        return gone(old).into_iter().chain(new.iter().map(|line| Line::New(line))).collect();
    }
    let width = new.len() + 1;
    let mut longest = vec![0_u32; (old.len() + 1) * width];
    for at in (0..old.len()).rev() {
        for with in (0..new.len()).rev() {
            longest[at * width + with] = match old[at] == new[with] {
                true => longest[(at + 1) * width + with + 1] + 1,
                false => longest[(at + 1) * width + with].max(longest[at * width + with + 1]),
            };
        }
    }
    let (mut out, mut at, mut with) = (Vec::new(), 0, 0);
    while at < old.len() && with < new.len() {
        if old[at] == new[with] {
            out.push(Line::Same(old[at]));
            (at, with) = (at + 1, with + 1);
        } else if longest[(at + 1) * width + with] >= longest[at * width + with + 1] {
            out.push(Line::Gone(old[at]));
            at += 1;
        } else {
            out.push(Line::New(new[with]));
            with += 1;
        }
    }
    out.extend(gone(&old[at..]));
    out.extend(new[with..].iter().map(|line| Line::New(line)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_changes_stands_with_the_lines_around_it() {
        let before = "a\nb\nc\nd  = 1\ne\nf\ng\nh\ni\nj\nk = 2\n";
        let after = "a\nb\nc\nd = 1\ne\nf\ng\nh\ni\nj\nk = 2\nl\n";
        let expected =
            "@@ -2 +2 @@\n b\n c\n-d  = 1\n+d = 1\n e\n f\n@@ -10 +10 @@\n j\n k = 2\n+l\n";
        assert_eq!(difference(before, after), expected);
        assert_eq!(difference(before, before), "");
        assert_eq!(difference("", "a\n"), "@@ -1 +1 @@\n+a\n");
    }
}
