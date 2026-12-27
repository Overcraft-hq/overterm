//! How much of what a question is about has been before the person. A yes allows
//! all of it, so it is there once all of it was in sight, and a list scrolls.

/// Of one question: for each of its lines whether its upper and its lower end were
/// in sight. One that is broken over many rows may never be whole at once.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Sight(Vec<[bool; 2]>);

impl Sight {
    /// The line at `at` was drawn from `top` to `bottom`, where from `first` to
    /// `last` can be seen. Whether that is news.
    pub fn see(&mut self, at: usize, (top, bottom): (f32, f32), (first, last): (f32, f32)) -> bool {
        /// Less than a point is no line that is cut.
        const NEAR: f32 = 0.5;
        if self.0.len() <= at {
            self.0.resize(at + 1, [false; 2]);
        }
        let is_there = |edge: f32| edge >= first - NEAR && edge <= last + NEAR && first < last;
        let before = self.0[at];
        let ends = &mut self.0[at];
        ends[0] |= is_there(top);
        ends[1] |= is_there(bottom);
        *ends != before
    }

    /// So many lines from the first on, without one missing between.
    pub fn count(&self) -> usize {
        self.0.iter().take_while(|it| **it == [true; 2]).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_counts_once_both_its_ends_were_there() {
        let mut sight = Sight::default();
        let lines = |sight: &mut Sight, scrolled: f32| {
            let line =
                |at: usize| (at as f32 * 10.0 - scrolled, at as f32 * 10.0 + 10.0 - scrolled);
            for at in 0..10 {
                sight.see(at, line(at), (0.0, 45.0));
            }
            sight.count()
        };
        // The fifth is cut in the middle.
        assert_eq!(lines(&mut sight, 0.0), 4);
        assert_eq!(lines(&mut sight, 0.0), 4);
        // Scrolled past some: what is between wasn't there.
        assert_eq!(lines(&mut sight, 55.0), 4);
        assert_eq!(lines(&mut sight, 20.0), 10);
        // One that is higher than the list, seen from end to end.
        let mut long = Sight::default();
        assert!(long.see(0, (0.0, 100.0), (0.0, 45.0)));
        assert_eq!(long.count(), 0);
        assert!(!long.see(0, (-30.0, 70.0), (0.0, 45.0)));
        assert!(long.see(0, (-60.0, 40.0), (0.0, 45.0)));
        assert_eq!(long.count(), 1);
        // Where nothing can be seen nothing was.
        let mut hidden = Sight::default();
        assert!(!hidden.see(0, (0.0, 0.0), (0.0, 0.0)));
        assert_eq!(hidden.count(), 0);
    }
}
