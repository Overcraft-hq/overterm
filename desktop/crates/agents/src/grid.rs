//! The cards beside each other and under each other.

/// No card is narrower.
pub const LEAST: f32 = 280.0;
pub const GAP: f32 = 12.0;
/// Wider than this they aren't laid, however wide the window is.
pub const MOST: f32 = 1_100.0;

pub fn columns(width: f32) -> usize {
    // Of a width that is no number there is one.
    (((width.min(MOST) + GAP) / (LEAST + GAP)) as usize).max(1)
}

/// So many cards on from this one. At an end it stays: there is nothing below the last
/// row. From none it is the first.
pub fn moved(from: Option<usize>, by: isize, count: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    let Some(from) = from else { return Some(0) };
    Some(from.checked_add_signed(by).filter(|it| *it <= last).unwrap_or(from.min(last)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_many_as_there_is_room_for() {
        assert_eq!([0.0, 280.0, 571.0, 572.0, 1_100.0, 4_000.0].map(columns), [1, 1, 1, 2, 3, 3]);
        assert_eq!(columns(f32::NAN), 3);
    }

    #[test]
    fn the_keys_stay_within_the_cards() {
        assert_eq!(moved(None, 1, 0), None);
        assert_eq!(moved(None, 3, 5), Some(0));
        assert_eq!(moved(Some(1), 3, 5), Some(4));
        assert_eq!(moved(Some(3), 3, 5), Some(3));
        assert_eq!(moved(Some(1), -3, 5), Some(1));
        // One that was the last, and went.
        assert_eq!(moved(Some(7), 1, 5), Some(4));
    }
}
