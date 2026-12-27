//! What a line of text was before, to be had again.

use crate::Line;

/// More than anybody goes back in one line.
const STEPS: usize = 100;

#[derive(Debug, Default)]
pub(crate) struct Past {
    before: Vec<Line>,
    after: Vec<Line>,
    /// Where the last letter was typed, while the next one is of its step.
    typing: Option<usize>,
}

impl Past {
    pub fn can_undo(&self) -> bool {
        !self.before.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.after.is_empty()
    }

    /// The line was changed. What is typed is one step up to the next word, and
    /// so is what an input method makes.
    pub fn changed(&mut self, before: Line, now: &Line) {
        self.after.clear();
        let typed = typed(&before, now);
        let goes_on = before.composing.is_some()
            || (typed.is_some_and(|it| !it.starts_with(' '))
                && self.typing.is_some_and(|at| before.is_at(at)));
        if !goes_on {
            self.before.push(before);
            let over = self.before.len().saturating_sub(STEPS);
            self.before.drain(..over);
        }
        self.typing = typed.map(|_| now.head);
    }

    pub fn undo(&mut self, now: &mut Line) -> bool {
        self.typing = None;
        exchange(&mut self.before, &mut self.after, now)
    }

    pub fn redo(&mut self, now: &mut Line) -> bool {
        self.typing = None;
        exchange(&mut self.after, &mut self.before, now)
    }
}

fn exchange(from: &mut Vec<Line>, to: &mut Vec<Line>, now: &mut Line) -> bool {
    let Some(line) = from.pop() else { return false };
    to.push(std::mem::replace(now, line));
    true
}

/// The text that came in at the cursor, when that is all that happened.
fn typed<'a>(before: &Line, now: &'a Line) -> Option<&'a str> {
    let at = before.head;
    let is_typed = before.is_at(at)
        && now.is_at(now.head)
        && at < now.head
        && now.text.get(..at) == Some(&before.text[..at])
        && now.text[now.head..] == before.text[at..];
    is_typed.then(|| &now.text[at..now.head])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Types each of these at the cursor, or takes a letter out for a `<`.
    fn write(line: &mut Line, past: &mut Past, keys: &str) {
        for key in keys.chars() {
            let before = line.clone();
            match key {
                '<' => line.erase(Line::before),
                key => drop(line.put(None, &key.to_string())),
            }
            past.changed(before, line);
        }
    }

    fn all_of(line: &mut Line, step: impl FnMut(&mut Line) -> bool) -> Vec<String> {
        let mut step = step;
        std::iter::from_fn(|| step(line).then(|| line.text.clone())).collect()
    }

    #[test]
    fn a_word_is_a_step() {
        let (mut line, mut past) = (Line::default(), Past::default());
        assert!(!past.can_undo());
        write(&mut line, &mut past, "one two<<x");
        assert_eq!(line.text, "one tx");
        let back = all_of(&mut line, |line| past.undo(line));
        assert_eq!(back, ["one t", "one tw", "one two", "one", ""]);
        let again = all_of(&mut line, |line| past.redo(line));
        assert_eq!(again, ["one", "one two", "one tw", "one t", "one tx"]);
        assert!(past.can_undo() && !past.can_redo());
    }

    /// The cursor is where it was, and what was selected is selected.
    #[test]
    fn it_comes_back_as_it_stood() {
        let (mut line, mut past) = (Line::default(), Past::default());
        write(&mut line, &mut past, "name.rs");
        line.select(0..4);
        write(&mut line, &mut past, "x");
        assert_eq!(line.text, "x.rs");
        assert!(past.undo(&mut line));
        assert_eq!((line.text.as_str(), line.selected()), ("name.rs", 0..4));
        // Typed from there it is another past.
        write(&mut line, &mut past, "y");
        assert!(!past.redo(&mut line));
        assert_eq!(line.text, "y.rs");
    }

    #[test]
    fn what_was_typed_elsewhere_is_a_step_of_its_own() {
        let (mut line, mut past) = (Line::default(), Past::default());
        write(&mut line, &mut past, "ab");
        line.go(0, false);
        write(&mut line, &mut past, "c");
        assert_eq!(line.text, "cab");
        assert_eq!(all_of(&mut line, |line| past.undo(line)), ["ab", ""]);
    }

    /// にほ becomes 日本: one step, whatever it went through.
    #[test]
    fn what_an_input_method_makes_is_one_step() {
        let (mut line, mut past) = (Line::default(), Past::default());
        write(&mut line, &mut past, "a ");
        for making in ["n", "に", "にh", "にほ"] {
            let before = line.clone();
            line.compose(None, making, None);
            past.changed(before, &line);
        }
        let before = line.clone();
        line.put(None, "日本");
        past.changed(before, &line);
        assert_eq!(line.text, "a 日本");
        assert!(past.undo(&mut line));
        assert_eq!((line.text.as_str(), &line.composing), ("a", &None));
        assert!(past.redo(&mut line));
        assert_eq!(line.text, "a 日本");
    }

    #[test]
    fn it_forgets_what_is_long_ago() {
        let (mut line, mut past) = (Line::default(), Past::default());
        write(&mut line, &mut past, &"a<".repeat(STEPS));
        assert_eq!(all_of(&mut line, |line| past.undo(line)).len(), STEPS);
    }
}
