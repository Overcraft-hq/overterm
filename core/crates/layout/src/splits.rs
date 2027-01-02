//! A tab's panes: a binary tree of splits with the panes at its leaves. A
//! value: whoever draws it lays it out, and its tab holds it.

/// Side by side, a divider standing between them; or one above the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Horizontal,
    Vertical,
}

impl Axis {
    fn turned(self) -> Self {
        match self {
            Self::Horizontal => Self::Vertical,
            Self::Vertical => Self::Horizontal,
        }
    }
}

/// Where a new pane goes beside the one that is split.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Right,
    Down,
    Left,
    Up,
}

impl Direction {
    pub fn axis(self) -> Axis {
        match self {
            Self::Right | Self::Left => Axis::Horizontal,
            Self::Down | Self::Up => Axis::Vertical,
        }
    }

    /// Along the longer side, so that neither half is a sliver.
    pub fn best_fit(width: f32, height: f32) -> Self {
        if width >= height { Self::Right } else { Self::Down }
    }

    fn comes_second(self) -> bool {
        matches!(self, Self::Right | Self::Down)
    }
}

/// Moving the keyboard between panes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Previous,
    Next,
    Left,
    Right,
    Up,
    Down,
}

/// Measured from the top left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self { x, y, width, height }
    }

    fn right(self) -> f32 {
        self.x + self.width
    }

    fn bottom(self) -> f32 {
        self.y + self.height
    }
}

/// A split's line, the split's whole area, and where it is in the tree: what
/// dragging it needs.
#[derive(Clone, Debug, PartialEq)]
pub struct Divider {
    /// From the root, false for the first child.
    pub path: Vec<bool>,
    pub line: Rect,
    pub area: Rect,
    pub axis: Axis,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SplitTree<P> {
    Leaf(P),
    Split {
        axis: Axis,
        /// The first's share of the space, 0 to 1.
        ratio: f32,
        first: Box<Self>,
        second: Box<Self>,
    },
}

/// No pane is made to disappear.
fn kept(ratio: f32) -> f32 {
    ratio.clamp(0.05, 0.95)
}

impl<P: Copy + PartialEq> SplitTree<P> {
    /// How thick a divider is.
    pub const DIVIDER: f32 = 1.0;

    pub fn split(axis: Axis, ratio: f32, first: Self, second: Self) -> Self {
        Self::Split { axis, ratio: kept(ratio), first: Box::new(first), second: Box::new(second) }
    }

    /// The panes as they are read: left to right, top to bottom.
    pub fn leaves(&self) -> Vec<P> {
        let mut leaves = Vec::new();
        self.collect(&mut leaves);
        leaves
    }

    fn collect(&self, into: &mut Vec<P>) {
        match self {
            Self::Leaf(leaf) => into.push(*leaf),
            Self::Split { first, second, .. } => {
                first.collect(into);
                second.collect(into);
            }
        }
    }

    pub fn contains(&self, pane: P) -> bool {
        match self {
            Self::Leaf(leaf) => *leaf == pane,
            Self::Split { first, second, .. } => first.contains(pane) || second.contains(pane),
        }
    }

    /// Splits `at` in two, `new` on that side of it, half each.
    #[must_use]
    pub fn inserting(self, new: P, at: P, direction: Direction) -> Self {
        self.grafting(Self::Leaf(new), at, direction)
    }

    /// The same with panes that stand in splits of their own.
    #[must_use]
    pub fn grafting(self, new: Self, at: P, direction: Direction) -> Self {
        match self {
            Self::Leaf(leaf) if leaf == at => {
                let (first, second) =
                    if direction.comes_second() { (self, new) } else { (new, self) };
                Self::split(direction.axis(), 0.5, first, second)
            }
            Self::Leaf(_) => self,
            Self::Split { axis, ratio, first, second } => {
                let (first, second) = match first.contains(at) {
                    true => (Box::new(first.grafting(new, at, direction)), second),
                    false => (first, Box::new(second.grafting(new, at, direction))),
                };
                Self::Split { axis, ratio, first, second }
            }
        }
    }

    /// Without a pane, the one beside it taking their split's place. None when
    /// it was the last.
    #[must_use]
    pub fn removing(self, pane: P) -> Option<Self> {
        match self {
            Self::Leaf(leaf) => (leaf != pane).then_some(self),
            Self::Split { axis, ratio, first, second } => {
                match (first.removing(pane), second.removing(pane)) {
                    (Some(first), Some(second)) => Some(Self::split(axis, ratio, first, second)),
                    (first, second) => first.or(second),
                }
            }
        }
    }

    /// The pane that gets the room of another when it goes: of those in the
    /// other half of its split, the nearest as they are read.
    pub fn beside(&self, pane: P) -> Option<P> {
        let Self::Split { first, second, .. } = self else { return None };
        let own = |it: &Self| matches!(it, Self::Leaf(leaf) if *leaf == pane);
        if own(first) {
            second.leaves().first().copied()
        } else if own(second) {
            first.leaves().last().copied()
        } else {
            first.beside(pane).or_else(|| second.beside(pane))
        }
    }

    /// Every split sized so that the panes along it are alike.
    #[must_use]
    pub fn equalized(self) -> Self {
        let Self::Split { axis, first, second, .. } = self else { return self };
        let (a, b) = (first.count(axis) as f32, second.count(axis) as f32);
        Self::split(axis, a / (a + b), first.equalized(), second.equalized())
    }

    /// The panes side by side along `along`: a split across it counts once.
    fn count(&self, along: Axis) -> usize {
        match self {
            Self::Leaf(_) => 1,
            Self::Split { axis, first, second, .. } => {
                let (a, b) = (first.count(along), second.count(along));
                if *axis == along { a + b } else { a.max(b) }
            }
        }
    }

    /// Each pane's rectangle in `area`, and each split's divider.
    pub fn layout(&self, area: Rect) -> (Vec<(P, Rect)>, Vec<Divider>) {
        let (mut panes, mut dividers) = (Vec::new(), Vec::new());
        self.lay_out(area, &mut Vec::new(), &mut panes, &mut dividers);
        (panes, dividers)
    }

    fn lay_out(
        &self,
        area: Rect,
        path: &mut Vec<bool>,
        panes: &mut Vec<(P, Rect)>,
        dividers: &mut Vec<Divider>,
    ) {
        match self {
            Self::Leaf(leaf) => panes.push((*leaf, area)),
            Self::Split { axis, ratio, first, second } => {
                let (a, line, b) = divide(area, *axis, *ratio, Self::DIVIDER);
                dividers.push(Divider { path: path.clone(), line, area, axis: *axis });
                for (part, area, second) in [(first, a, false), (second, b, true)] {
                    path.push(second);
                    part.lay_out(area, path, panes, dividers);
                    path.pop();
                }
            }
        }
    }

    /// Gives the split at `path` another ratio.
    pub fn set_ratio(&mut self, to: f32, path: &[bool]) {
        let Self::Split { ratio, first, second, .. } = self else { return };
        match path.split_first() {
            None => *ratio = kept(to),
            Some((false, rest)) => first.set_ratio(to, rest),
            Some((true, rest)) => second.set_ratio(to, rest),
        }
    }

    /// The pane to go to from another. Previous and next go around in reading
    /// order; a direction picks the nearest pane on that side beside it, the
    /// one with most of it first.
    pub fn neighbor(&self, of: P, focus: Focus) -> Option<P> {
        let leaves = self.leaves();
        let index = leaves.iter().position(|it| *it == of).filter(|_| leaves.len() > 1)?;
        let around = |by| Some(leaves[(index + by) % leaves.len()]);
        match focus {
            Focus::Previous => return around(leaves.len() - 1),
            Focus::Next => return around(1),
            _ => {}
        }
        let (panes, _) = self.layout(Rect::new(0.0, 0.0, 1000.0, 1000.0));
        let from = panes.iter().find(|it| it.0 == of)?.1;
        let beside = |to: Rect| from.bottom().min(to.bottom()) - from.y.max(to.y);
        let above = |to: Rect| from.right().min(to.right()) - from.x.max(to.x);
        let mut best: Option<(P, f32, f32)> = None;
        for (pane, to) in panes.into_iter().filter(|it| it.0 != of) {
            let (gap, overlap) = match focus {
                Focus::Left => (from.x - to.right(), beside(to)),
                Focus::Right => (to.x - from.right(), beside(to)),
                Focus::Up => (from.y - to.bottom(), above(to)),
                _ => (to.y - from.bottom(), above(to)),
            };
            let nearer = best.is_none_or(|it| (gap, -overlap) < (it.1, -it.2));
            if gap >= -0.5 && overlap > 0.0 && nearer {
                best = Some((pane, gap, overlap));
            }
        }
        best.map(|it| it.0)
    }

    /// The nearest split around a pane along that direction's axis moves its
    /// divider that way, by a share of its size.
    pub fn resize(&mut self, pane: P, toward: Direction, by: f32) -> bool {
        let Self::Split { axis, ratio, first, second } = self else { return false };
        if !first.contains(pane) && !second.contains(pane) {
            return false;
        }
        if first.resize(pane, toward, by) || second.resize(pane, toward, by) {
            return true;
        }
        let here = *axis == toward.axis();
        if here {
            *ratio = kept(if toward.comes_second() { *ratio + by } else { *ratio - by });
        }
        here
    }

    /// Two panes trade places; every split keeps its shape.
    pub fn swap(&mut self, a: P, b: P) {
        match self {
            Self::Leaf(leaf) if *leaf == a => *leaf = b,
            Self::Leaf(leaf) if *leaf == b => *leaf = a,
            Self::Leaf(_) => {}
            Self::Split { first, second, .. } => {
                first.swap(a, b);
                second.swap(a, b);
            }
        }
    }

    /// The split right around a pane turned: side by side becomes one above
    /// the other, and back, its panes and its ratio kept.
    pub fn rotate(&mut self, pane: P) {
        let Self::Split { axis, first, second, .. } = self else { return };
        let own = |it: &Self| matches!(it, Self::Leaf(leaf) if *leaf == pane);
        if own(first) || own(second) {
            *axis = axis.turned();
        } else {
            first.rotate(pane);
            second.rotate(pane);
        }
    }
}

/// An area cut along `axis`: the first part, the divider, the second. A divider is
/// never thicker than what there is to cut.
fn divide(area: Rect, axis: Axis, ratio: f32, divider: f32) -> (Rect, Rect, Rect) {
    let Rect { x, y, width, height } = area;
    match axis {
        Axis::Horizontal => {
            let divider = divider.min(width);
            let first = ((width - divider).max(0.0) * ratio).round();
            let rest = (width - first - divider).max(0.0);
            (
                Rect::new(x, y, first, height),
                Rect::new(x + first, y, divider, height),
                Rect::new(x + first + divider, y, rest, height),
            )
        }
        Axis::Vertical => {
            let divider = divider.min(height);
            let first = ((height - divider).max(0.0) * ratio).round();
            let rest = (height - first - divider).max(0.0);
            (
                Rect::new(x, y, width, first),
                Rect::new(x, y + first, width, divider),
                Rect::new(x, y + first + divider, width, rest),
            )
        }
    }
}
