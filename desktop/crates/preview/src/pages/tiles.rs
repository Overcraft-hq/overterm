//! What is drawn of the pages: a page as one picture, or as tiles once it is
//! too large for that; and what there is of it meanwhile.

use std::sync::Arc;

use gpui::RenderImage;
use overterm_pages::{Area, Page};

/// A page of as many pixels is one picture. The program draws all of a page
/// for each of its tiles, so few large ones cost less than many small ones.
const WHOLE: u32 = 8 << 20;
/// The longest side of one picture.
const SIDE: u32 = overterm_pages::SIDE;
/// A tile's.
pub(crate) const TILE: u32 = 2048;

/// A page's size in pixels at so many of them a point.
pub(crate) fn size(page: Page, scale: f32) -> [u32; 2] {
    [page.width, page.height].map(|side| (side * scale).round().max(1.0) as u32)
}

/// The pictures that this part of a page is on: left, top, right and bottom in
/// the page's pixels, however far beside it.
pub(crate) fn areas(number: usize, page: Page, scale: f32, part: [f64; 4]) -> Vec<Area> {
    let [width, height] = size(page, scale);
    let [left, top, right, bottom] = part;
    if right <= 0.0 || bottom <= 0.0 || left >= f64::from(width) || top >= f64::from(height) {
        return Vec::new();
    }
    let number = number as u32;
    if width <= SIDE && height <= SIDE && width * height <= WHOLE {
        return vec![Area { page: number, scale, left: 0, top: 0, width, height }];
    }
    let tiles = |from: f64, to: f64, side: u32| {
        let first = from.max(0.0) as u32 / TILE;
        let last = (to.min(f64::from(side)).ceil() as u32).div_ceil(TILE);
        (first..last).map(move |at| (at * TILE, TILE.min(side - at * TILE)))
    };
    let columns = |(top, height)| {
        tiles(left, right, width).map(move |(left, width)| Area {
            page: number,
            scale,
            left,
            top,
            width,
            height,
        })
    };
    tiles(top, bottom, height).flat_map(columns).collect()
}

struct Drawn {
    area: Area,
    image: Arc<RenderImage>,
    is_old: bool,
}

#[derive(Default)]
pub(crate) struct Pictures {
    all: Vec<Drawn>,
    /// Not shown any more: the window lets go of them when it draws the next.
    pub gone: Vec<Arc<RenderImage>>,
}

/// One of them, and which part of its page it is: left, top, right and bottom,
/// from 0 to 1.
pub(crate) type Part = (Arc<RenderImage>, [f64; 4]);

impl Pictures {
    pub fn has(&self, area: &Area) -> bool {
        self.all.iter().any(|one| !one.is_old && one.area == *area)
    }

    pub fn has_some(&self, page: usize) -> bool {
        self.all.iter().any(|one| one.area.page as usize == page)
    }

    pub fn put(&mut self, area: Area, image: Arc<RenderImage>) {
        self.remove(|one| one.area == area);
        self.all.push(Drawn { area, image, is_old: false });
    }

    pub fn all(&self) -> impl Iterator<Item = &Arc<RenderImage>> {
        self.all.iter().map(|one| &one.image)
    }

    /// They are of another file: each stands in for the one that comes.
    pub fn outdate(&mut self) {
        self.all.iter_mut().for_each(|one| one.is_old = true);
    }

    pub fn clear(&mut self) {
        self.remove(|_| true);
    }

    fn remove(&mut self, is_gone: impl Fn(&Drawn) -> bool) {
        let (gone, rest) = std::mem::take(&mut self.all).into_iter().partition(is_gone);
        self.all = rest;
        self.gone.extend(<Vec<Drawn>>::into_iter(gone).map(|one| one.image));
    }

    /// Lets go of what is neither `wanted` nor stands in for something that is
    /// and isn't there yet.
    pub fn keep(&mut self, wanted: &[Area], pages: &[Page]) {
        let is_whole = |area: &Area| {
            let page = pages.get(area.page as usize);
            page.is_some_and(|page| size(*page, area.scale) == [area.width, area.height])
        };
        // Behind tiles there is always something, for the ones to come.
        let is_tiled = |page| wanted.iter().any(|area| area.page == page && !is_whole(area));
        let lacks = |page| wanted.iter().any(|area| area.page == page && !self.has(area));
        let kept: Vec<bool> = self
            .all
            .iter()
            .map(|Drawn { area, is_old, .. }| {
                (!is_old && wanted.contains(area))
                    || lacks(area.page)
                    || (!is_old && is_whole(area) && is_tiled(area.page))
            })
            .collect();
        let mut kept = kept.into_iter();
        let (rest, gone) =
            std::mem::take(&mut self.all).into_iter().partition(|_| kept.next() == Some(true));
        self.all = rest;
        self.gone.extend(<Vec<Drawn>>::into_iter(gone).map(|one| one.image));
    }

    /// All there is of a page, what is right for this scale last: it lies over
    /// the others.
    pub fn of(&self, number: usize, page: Page, scale: f32) -> Vec<Part> {
        let own = self.all.iter().filter(|one| one.area.page as usize == number);
        let (right, others): (Vec<&Drawn>, _) =
            own.partition(|one| !one.is_old && one.area.scale == scale);
        let part = |one: &Drawn| {
            let Area { left, top, width, height, .. } = one.area;
            let [w, h] = size(page, one.area.scale).map(f64::from);
            let [left, top] = [left, top].map(f64::from);
            let (right, bottom) = (left + f64::from(width), top + f64::from(height));
            (Arc::clone(&one.image), [left / w, top / h, right / w, bottom / h])
        };
        others.into_iter().chain(right).map(part).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bitmap::Bitmap;
    use crate::surface::image;

    const PAGE: Page = Page { width: 600.0, height: 800.0 };
    const ALL: [f64; 4] = [-1e9, -1e9, 1e9, 1e9];

    fn picture() -> Arc<RenderImage> {
        image(Bitmap { width: 1, height: 1, bgra: vec![0; 4] }).unwrap()
    }

    #[test]
    fn a_page_is_one_picture_until_it_is_large() {
        let [area] = areas(3, PAGE, 2.0, ALL)[..] else { panic!("one") };
        assert_eq!((area.page, area.width, area.height), (3, 1200, 1600));
        assert!(areas(3, PAGE, 2.0, [1200.0, 0.0, 9e9, 9e9]).is_empty());
        assert!(areas(3, PAGE, 2.0, [0.0, -50.0, 900.0, 0.0]).is_empty());
        // 6000 × 8000 pixels.
        let all = areas(0, PAGE, 10.0, ALL);
        assert_eq!(all.len(), 12);
        let pixels: u64 = all.iter().map(|one| u64::from(one.width) * u64::from(one.height)).sum();
        assert_eq!(pixels, 48_000_000);
        let seen = areas(0, PAGE, 10.0, [2000.0, 2100.0, 3000.0, 2200.0]);
        assert_eq!(
            seen.iter().map(|one| [one.left, one.top]).collect::<Vec<_>>(),
            [[0, 2048], [2048, 2048]]
        );
        // A strip isn't one picture, however few pixels it has.
        let strip = Page { width: 1.0, height: 10_000.0 };
        assert_eq!(areas(0, strip, 1.0, ALL).len(), 5);
    }

    #[test]
    fn an_old_picture_stays_until_the_new_one_is_there() {
        let mut pictures = Pictures::default();
        let pages = [PAGE; 9];
        let (old, new) = (areas(0, PAGE, 1.0, ALL), areas(0, PAGE, 2.0, ALL));
        pictures.put(old[0], picture());
        pictures.keep(&new, &pages);
        assert!(pictures.has(&old[0]) && pictures.gone.is_empty());
        assert_eq!(pictures.of(0, PAGE, 2.0)[0].1, [0.0, 0.0, 1.0, 1.0]);
        pictures.put(new[0], picture());
        assert_eq!(pictures.of(0, PAGE, 2.0).len(), 2);
        pictures.keep(&new, &pages);
        assert!(!pictures.has(&old[0]) && pictures.gone.len() == 1);
        // Tiles have the page as it was behind them.
        let tiles = areas(0, PAGE, 10.0, ALL);
        tiles.iter().for_each(|tile| pictures.put(*tile, picture()));
        pictures.keep(&tiles[..2], &pages);
        assert!(pictures.has(&new[0]) && pictures.has(&tiles[1]) && !pictures.has(&tiles[2]));
        let shown = pictures.of(0, PAGE, 10.0);
        assert_eq!(shown[1].1, [0.0, 0.0, 2048.0 / 6000.0, 2048.0 / 8000.0]);
        // The file is another one: they stay until there are new ones.
        pictures.outdate();
        assert!(!pictures.has(&tiles[1]) && pictures.has_some(0));
        pictures.put(tiles[1], picture());
        pictures.keep(&tiles[..2], &pages);
        assert_eq!(pictures.of(0, PAGE, 10.0).len(), 3);
        pictures.put(tiles[0], picture());
        pictures.keep(&tiles[..2], &pages);
        assert_eq!(pictures.of(0, PAGE, 10.0).len(), 2);
        // Another page is looked at.
        pictures.keep(&areas(4, PAGE, 1.0, ALL), &pages);
        assert!(!pictures.has_some(0));
    }
}
