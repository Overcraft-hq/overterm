//! A folder's parts as tiles whose areas are their sizes, squarified (Bruls,
//! Huizing and van Wijk): the largest first, in rows along the shorter side,
//! a row growing only while its tiles don't get longer. One level at a time,
//! as the list opens it.

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    fn right(self) -> f64 {
        self.x + self.width
    }

    fn bottom(self) -> f64 {
        self.y + self.height
    }

    fn middle(self) -> (f64, f64) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    /// The same with its two sides changed: what is right is down.
    fn turned(self) -> Self {
        Self { x: self.y, y: self.x, width: self.height, height: self.width }
    }

    fn has(self, (x, y): (f64, f64)) -> bool {
        (self.x..self.right()).contains(&x) && (self.y..self.bottom()).contains(&y)
    }
}

/// `item` is its place among the sizes that were given.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tile {
    pub item: usize,
    pub rect: Rect,
}

/// The sizes laid over `rect`, the largest first. The tiles cover all of it;
/// what has no size has no tile.
pub fn layout(sizes: &[u64], rect: Rect) -> Vec<Tile> {
    let mut items: Vec<usize> = (0..sizes.len()).filter(|at| sizes[*at] > 0).collect();
    items.sort_by_key(|at| std::cmp::Reverse(sizes[*at]));
    let total: f64 = items.iter().map(|at| sizes[*at] as f64).sum();
    if items.is_empty() || rect.width <= 0.0 || rect.height <= 0.0 {
        return Vec::new();
    }
    let scale = rect.width * rect.height / total;
    let areas: Vec<f64> = items.iter().map(|at| sizes[*at] as f64 * scale).collect();
    let mut tiles = Vec::with_capacity(items.len());
    let mut free = rect;
    let mut start = 0;
    while start < items.len() {
        let side = free.width.min(free.height);
        let (mut end, mut sum) = (start + 1, areas[start]);
        // They go down in size: a row's longest tiles are its two ends.
        while end < items.len() {
            let grown = sum + areas[end];
            if longest(areas[start], areas[end], grown, side)
                > longest(areas[start], areas[end - 1], sum, side)
            {
                break;
            }
            sum = grown;
            end += 1;
        }
        // Laid down the left of what is free, or turned, along its top.
        let is_turned = free.width < free.height;
        let mut left = if is_turned { free.turned() } else { free };
        let is_last = end == items.len();
        let width = if is_last { left.width } else { sum / left.height };
        let mut y = left.y;
        for at in start..end {
            let height = if at + 1 == end { left.bottom() - y } else { areas[at] / width };
            let rect = Rect { x: left.x, y, width, height };
            let rect = if is_turned { rect.turned() } else { rect };
            tiles.push(Tile { item: items[at], rect });
            y += height;
        }
        left.x += width;
        left.width = (left.width - width).max(0.0);
        free = if is_turned { left.turned() } else { left };
        start = end;
    }
    tiles
}

/// How many times longer than wide the worst tile of a row is.
fn longest(largest: f64, smallest: f64, sum: f64, side: f64) -> f64 {
    if sum <= 0.0 || side <= 0.0 || smallest <= 0.0 {
        return f64::INFINITY;
    }
    let (side, sum) = (side * side, sum * sum);
    (side * largest / sum).max(sum / (side * smallest))
}

pub fn tile_at(tiles: &[Tile], x: f64, y: f64) -> Option<Tile> {
    tiles.iter().copied().find(|tile| tile.rect.has((x, y)))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

/// The item an arrow goes to: beside this one before anything across a corner,
/// then the nearest. The largest where nothing is chosen, `None` where there
/// is nothing that way.
pub fn neighbour(tiles: &[Tile], of: Option<usize>, direction: Direction) -> Option<usize> {
    const SLACK: f64 = 0.5;
    let Some(from) = tiles.iter().find(|tile| Some(tile.item) == of) else {
        return tiles.first().map(|tile| tile.item);
    };
    // Turned so that the way there is always to the right or to the left.
    let is_turned = matches!(direction, Direction::Up | Direction::Down);
    let turn = |rect: Rect| if is_turned { rect.turned() } else { rect };
    let here = turn(from.rect);
    let score = |tile: &Tile| {
        let there = turn(tile.rect);
        let gap = match direction {
            Direction::Right | Direction::Down => there.x - here.right(),
            Direction::Left | Direction::Up => here.x - there.right(),
        };
        if tile.item == from.item || gap < -SLACK {
            return None;
        }
        let is_beside = there.y < here.bottom() && there.bottom() > here.y;
        let aside = (there.middle().1 - here.middle().1).abs();
        Some(if is_beside { 0.0 } else { 1e6 } + gap.max(0.0) * 4.0 + aside)
    };
    let scored = tiles.iter().filter_map(|tile| Some((tile.item, score(tile)?)));
    scored.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(item, _)| item)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
        Rect { x, y, width, height }
    }

    #[test]
    fn the_tiles_cover_it_by_size() {
        let sizes = [50, 500, 0, 250, 120, 80];
        let tiles = layout(&sizes, rect(0.0, 0.0, 400.0, 250.0));
        assert_eq!(tiles.iter().map(|tile| tile.item).collect::<Vec<_>>(), [1, 3, 4, 5, 0]);
        for (at, tile) in tiles.iter().enumerate() {
            let share = tile.rect.width * tile.rect.height / 100_000.0;
            assert!((share - sizes[tile.item] as f64 / 1_000.0).abs() < 1e-9, "{tile:?}");
            assert!(tile.rect.right() <= 400.001 && tile.rect.bottom() <= 250.001);
            for other in &tiles[at + 1..] {
                let (a, b) = (tile.rect, other.rect);
                let width = a.right().min(b.right()) - a.x.max(b.x);
                let height = a.bottom().min(b.bottom()) - a.y.max(b.y);
                assert!(width < 0.001 || height < 0.001, "{tile:?} and {other:?}");
            }
        }
        for tile in layout(&[100; 9], rect(0.0, 0.0, 300.0, 300.0)) {
            assert!(
                (tile.rect.width / tile.rect.height).max(tile.rect.height / tile.rect.width) < 3.0
            );
        }
    }

    #[test]
    fn nothing_has_no_tile() {
        assert!(layout(&[0, 0], rect(0.0, 0.0, 10.0, 10.0)).is_empty());
        assert!(layout(&[5], Rect::default()).is_empty());
        let one = layout(&[5], rect(0.0, 0.0, 10.0, 20.0));
        assert_eq!(one[0].rect, rect(0.0, 0.0, 10.0, 20.0));
    }

    #[test]
    fn an_arrow_goes_to_the_tile_beside() {
        // A large one on the left, two on the right of it.
        let tiles = [
            Tile { item: 0, rect: rect(0.0, 0.0, 200.0, 200.0) },
            Tile { item: 1, rect: rect(200.0, 0.0, 100.0, 120.0) },
            Tile { item: 2, rect: rect(200.0, 120.0, 100.0, 80.0) },
        ];
        let go = |of, direction| neighbour(&tiles, of, direction);
        assert_eq!(go(Some(0), Direction::Right), Some(1), "the middle nearer to its own");
        assert_eq!(go(Some(2), Direction::Left), Some(0));
        assert_eq!(go(Some(1), Direction::Down), Some(2));
        assert_eq!(go(Some(2), Direction::Up), Some(1));
        assert_eq!(go(Some(0), Direction::Left), None);
        assert_eq!(go(None, Direction::Right), Some(0));
        assert_eq!(tile_at(&tiles, 250.0, 150.0).unwrap().item, 2);
        assert_eq!(tile_at(&tiles, 350.0, 150.0), None);
    }
}
