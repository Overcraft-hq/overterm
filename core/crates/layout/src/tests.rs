//! Swift's cases with the same answers, and runs of anything at all against
//! what has to hold.

mod activity;
mod aside;
mod closing;
mod dropping;
mod glance;
mod groups;
mod hover;
mod list;
mod moving;
mod names;
mod random;
mod session;
mod sidebar;
mod splits;
mod switcher;
mod tabs;
mod tiles;

use crate::*;

/// Tabs known by their names, as Swift's tests have them.
#[derive(Default)]
struct Strip {
    tabs: Tabs,
    frames: Frames,
}

impl Strip {
    fn of(names: &str) -> Self {
        let mut strip = Self::default();
        for name in names.split_whitespace() {
            strip.add(name);
        }
        strip
    }

    fn named(name: &str) -> Tab {
        let mut tab = Tab::new(PaneId::new(), None);
        tab.custom_title = Some(name.into());
        tab
    }

    /// A tab after all of them.
    fn add(&mut self, name: &str) -> TabId {
        let tab = Self::named(name);
        let id = tab.id;
        self.tabs.insert(tab, self.tabs.iter().last().map(|it| it.id), None);
        id
    }

    fn id(&self, name: &str) -> TabId {
        let found = self.tabs.iter().find(|it| it.title() == name);
        found.unwrap_or_else(|| panic!("no tab {name}")).id
    }

    fn ids(&self, names: &str) -> Vec<TabId> {
        names.split_whitespace().map(|it| self.id(it)).collect()
    }

    fn group(&mut self, names: &str, name: &str) -> GroupId {
        let members = self.ids(names);
        self.tabs.add_to_new_group(&members, Some(name.into()), None).unwrap()
    }

    fn title(&self, id: TabId) -> &str {
        self.tabs.get(id).unwrap().title()
    }

    fn order(&self) -> String {
        self.tabs.iter().map(Tab::title).collect::<Vec<_>>().join(" ")
    }

    fn selected(&self) -> &str {
        self.tabs.selected().map_or("none", Tab::title)
    }

    fn drawn(&self) -> String {
        self.tabs.drawn().into_iter().map(|it| self.title(it)).collect::<Vec<_>>().join(" ")
    }

    /// `x [work: a b] y`
    fn islands(&self) -> String {
        self.said(&self.tabs.strip())
    }

    fn said(&self, pieces: &[Piece]) -> String {
        let said = pieces.iter().map(|piece| match piece {
            Piece::Loose(id) => self.title(*id).into(),
            Piece::Group(id, run) => {
                let titles: Vec<_> = run.iter().map(|it| self.title(*it)).collect();
                format!("[{}: {}]", self.tabs.group(*id).unwrap().name, titles.join(" "))
            }
        });
        said.collect::<Vec<String>>().join(" ")
    }

    /// Where the strip would draw them: each chip 20 wide, each tab 100.
    fn lay_out(&mut self) {
        self.frames = laid_out(&self.tabs);
    }

    fn drag(&mut self, name: &str, at: f32) {
        self.tabs.drop_tab(self.id(name), at, &self.frames);
    }
}

fn laid_out(tabs: &Tabs) -> Frames {
    let mut frames = Frames::default();
    let mut x = 0.0;
    let mut next = |width: f32| {
        x += width;
        Span::new(x - width, x)
    };
    for piece in tabs.focused_strip() {
        let run = match piece {
            Piece::Loose(id) => vec![id],
            Piece::Group(id, run) => {
                frames.chips.insert(id, next(20.0));
                if tabs.group(id).unwrap().is_collapsed() { Vec::new() } else { run }
            }
        };
        for id in run {
            frames.tabs.insert(id, next(100.0));
        }
    }
    frames
}
