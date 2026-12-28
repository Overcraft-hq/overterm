//! Where a page's detail has been: back and forward, as a browser keeps it.

/// A visit from a list replaces the one before it that came from the same list: whoever
/// walks down a list doesn't go back over every row they passed. Another list's row, and a
/// link that is followed, is a visit of its own.
#[derive(Clone, Debug)]
pub struct Visits<T> {
    back: Vec<T>,
    current: Option<T>,
    forward: Vec<T>,
    is_walking: bool,
}

/// How many are kept behind.
const MOST: usize = 50;

impl<T> Default for Visits<T> {
    fn default() -> Self {
        Self { back: Vec::new(), current: None, forward: Vec::new(), is_walking: false }
    }
}

impl<T: PartialEq> Visits<T> {
    pub fn current(&self) -> Option<&T> {
        self.current.as_ref()
    }

    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    /// From a list; `is_same`: whether two are of one.
    pub fn walk(&mut self, to: T, is_same: impl Fn(&T, &T) -> bool) {
        let is_walking =
            self.is_walking && self.current.as_ref().is_some_and(|it| is_same(it, &to));
        self.go(to, is_walking);
        self.is_walking = true;
    }

    /// By a link.
    pub fn follow(&mut self, to: T) {
        self.go(to, false);
        self.is_walking = false;
    }

    fn go(&mut self, to: T, replaces: bool) {
        if self.current.as_ref() == Some(&to) {
            return;
        }
        match self.current.take() {
            Some(current) if !replaces => self.keep(current),
            // The one that was closed just now, opened again: back goes past it.
            None if self.back.last() == Some(&to) => drop(self.back.pop()),
            _ => {}
        }
        self.current = Some(to);
        self.forward.clear();
    }

    fn keep(&mut self, one: T) {
        if self.back.len() == MOST {
            self.back.remove(0);
        }
        self.back.push(one);
    }

    pub fn go_back(&mut self) -> Option<&T> {
        let before = self.back.pop()?;
        self.forward.extend(self.current.replace(before));
        self.is_walking = false;
        self.current.as_ref()
    }

    pub fn go_forward(&mut self) -> Option<&T> {
        let next = self.forward.pop()?;
        if let Some(current) = self.current.replace(next) {
            self.keep(current);
        }
        self.is_walking = false;
        self.current.as_ref()
    }

    /// The detail is closed: back opens it again.
    pub fn leave(&mut self) {
        if let Some(current) = self.current.take() {
            self.keep(current);
            self.forward.clear();
        }
        self.is_walking = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same(a: &&str, b: &&str) -> bool {
        a.split('/').next() == b.split('/').next()
    }

    #[test]
    fn walking_down_a_list_is_one_visit() {
        let mut visits = Visits::default();
        for row in ["pods/a", "pods/b", "pods/c"] {
            visits.walk(row, same);
        }
        assert!(!visits.can_go_back());
        visits.follow("nodes/n");
        visits.walk("pods/d", same);
        assert_eq!(visits.go_back(), Some(&"nodes/n"));
        assert_eq!(visits.go_back(), Some(&"pods/c"));
        assert_eq!(visits.go_back(), None);
        assert_eq!(visits.go_forward(), Some(&"nodes/n"));
        visits.follow("svc/web");
        assert!(!visits.can_go_forward());
    }

    #[test]
    fn a_closed_one_is_a_step_back() {
        let mut visits = Visits::default();
        visits.follow("pods/a");
        visits.leave();
        assert_eq!(visits.current(), None);
        assert_eq!(visits.go_back(), Some(&"pods/a"));
        visits.leave();
        // Opened again, it isn't behind itself.
        visits.follow("pods/a");
        assert!(!visits.can_go_back());
    }

    #[test]
    fn it_forgets_what_is_long_ago() {
        let mut visits = Visits::default();
        for number in 0..200 {
            visits.follow(number);
        }
        assert_eq!(std::iter::from_fn(|| visits.go_back().copied()).count(), MOST);
    }
}
