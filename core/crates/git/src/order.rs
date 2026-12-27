//! Paths in the order Finder lists them (Foundation's
//! `localizedStandardCompare`): letters without regard to case, and runs of
//! digits by their value, so `file2` comes before `file10`.

use std::cmp::Ordering;

/// `a` against `b` as Finder sorts names.
pub fn standard(a: &str, b: &str) -> Ordering {
    let (mut left, mut right) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (left.peek().copied(), right.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let take = |chars: &mut std::iter::Peekable<std::str::Chars<'_>>| {
                    let mut run = String::new();
                    while let Some(c) = chars.peek().copied().filter(char::is_ascii_digit) {
                        run.push(c);
                        chars.next();
                    }
                    run
                };
                let (x, y) = (take(&mut left), take(&mut right));
                let (xs, ys) = (x.trim_start_matches('0'), y.trim_start_matches('0'));
                let by_value = xs.len().cmp(&ys.len()).then_with(|| xs.cmp(ys));
                if by_value != Ordering::Equal {
                    return by_value;
                }
            }
            (Some(x), Some(y)) => {
                let (lx, ly) =
                    (x.to_lowercase().collect::<String>(), y.to_lowercase().collect::<String>());
                if lx != ly {
                    return lx.cmp(&ly);
                }
                left.next();
                right.next();
            }
        }
    }
}
