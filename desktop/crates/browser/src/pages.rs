//! One terminal tab's pages (Swift's `BrowserWorkspace`), apart from their
//! views: which there are, in what order, which shows, which were closed.
//! Each page has a number for the app's life, which its view is kept by.

use overterm_browser::links::{Placement, placement};
use overterm_browser::url::Url;

/// So many closed pages can be opened again.
const CLOSED: usize = 20;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    pub id: u64,
    /// Where it is, as its view last said or as it was sent; empty for a new page.
    pub address: String,
    pub title: String,
    /// 🔒: no agent sees it (Swift's kept page); else ✦, its tab's agents do.
    pub locked: bool,
    /// Open, but an agent's first call on it asks the person first.
    pub ask_first: bool,
    /// The profile whose store it has: its cookies and storage.
    pub profile: String,
    /// Device Mode, while it is on: never kept.
    pub device: Option<overterm_browser::device::Mode>,
}

impl Page {
    /// What its chip says: the title, else the address, else that it is new.
    pub fn label(&self) -> String {
        let label = if self.title.trim().is_empty() { &self.address } else { &self.title };
        if label.is_empty() { "New Page".to_owned() } else { label.clone() }
    }
}

/// What the view is to do after a change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Then {
    /// Nothing to load.
    Nothing,
    /// The page of this number goes to the address.
    Load(u64, String),
}

#[derive(Debug, Default)]
pub struct Pages {
    list: Vec<Page>,
    active: usize,
    /// The addresses of closed pages, the last closed at the end.
    closed: Vec<String>,
}

impl Pages {
    pub fn list(&self) -> &[Page] {
        &self.list
    }

    pub fn active(&self) -> Option<&Page> {
        self.list.get(self.active)
    }

    pub fn active_index(&self) -> usize {
        self.active
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut Page> {
        self.list.iter_mut().find(|it| it.id == id)
    }

    pub fn ids(&self) -> impl Iterator<Item = u64> + '_ {
        self.list.iter().map(|it| it.id)
    }

    /// A page after the one that shows, which shows from then on.
    pub fn open(&mut self, id: u64, address: &str) -> Then {
        let at = if self.list.is_empty() { 0 } else { self.active + 1 };
        let page = Page { id, address: address.to_owned(), ..Page::default() };
        self.list.insert(at, page);
        self.active = at;
        if address.is_empty() { Then::Nothing } else { Then::Load(id, address.to_owned()) }
    }

    /// A link from outside the browser: where `placement` says, a new page
    /// with `id` where it says none fits.
    pub fn take(&mut self, id: u64, url: &Url) -> Then {
        let addresses: Vec<_> = self.list.iter().map(|it| Url::parse(&it.address)).collect();
        let active = if self.list.is_empty() { -1 } else { self.active as i64 };
        match placement(url, &addresses, active) {
            Placement::Show(at) => {
                self.active = at;
                Then::Nothing
            }
            Placement::Load(at) => {
                self.active = at;
                let page = &mut self.list[at];
                page.address = url.as_str().to_owned();
                Then::Load(page.id, page.address.clone())
            }
            Placement::New => self.open(id, url.as_str()),
        }
    }

    /// The one that shows goes to an address; a new one where there is none.
    pub fn load(&mut self, id: u64, address: &str) -> Then {
        match self.list.get_mut(self.active) {
            Some(page) => {
                page.address = address.to_owned();
                Then::Load(page.id, address.to_owned())
            }
            None => self.open(id, address),
        }
    }

    /// The pages agents see — every one not locked — with their place in the
    /// whole list.
    pub fn own(&self) -> Vec<(usize, &Page)> {
        self.list.iter().enumerate().filter(|(_, it)| !it.locked).collect()
    }

    pub fn select(&mut self, at: usize) {
        if at < self.list.len() {
            self.active = at;
        }
    }

    /// The next one, or the first after the last; backwards with `-1`.
    pub fn step(&mut self, by: isize) {
        let count = self.list.len() as isize;
        if count > 0 {
            self.active = (self.active as isize + by).rem_euclid(count) as usize;
        }
    }

    /// The page of that number goes; the one before it shows, as a browser
    /// does. Its number, to drop its view.
    pub fn close(&mut self, id: u64) -> Option<u64> {
        let at = self.list.iter().position(|it| it.id == id)?;
        let page = self.list.remove(at);
        if !page.address.is_empty() {
            self.closed.push(page.address);
            if self.closed.len() > CLOSED {
                self.closed.remove(0);
            }
        }
        if at < self.active || self.active >= self.list.len() {
            self.active = self.active.saturating_sub(1);
        }
        Some(page.id)
    }

    /// The last closed page, again, as a new one with `id`.
    pub fn reopen(&mut self, id: u64) -> Then {
        match self.closed.pop() {
            Some(address) => self.open(id, &address),
            None => Then::Nothing,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addresses(pages: &Pages) -> Vec<&str> {
        pages.list().iter().map(|it| it.address.as_str()).collect()
    }

    #[test]
    fn a_page_opens_after_the_one_that_shows() {
        let mut pages = Pages::default();
        assert_eq!(pages.open(1, "http://a.test/"), Then::Load(1, "http://a.test/".into()));
        assert_eq!(pages.open(2, ""), Then::Nothing);
        pages.select(0);
        pages.open(3, "http://c.test/");
        assert_eq!(addresses(&pages), ["http://a.test/", "http://c.test/", ""]);
        assert_eq!(pages.active().map(|it| it.id), Some(3));
    }

    #[test]
    fn closing_shows_the_one_before_and_can_be_undone() {
        let mut pages = Pages::default();
        pages.open(1, "http://a.test/");
        pages.open(2, "http://b.test/");
        pages.open(3, "");
        assert_eq!(pages.close(3), Some(3));
        assert_eq!(pages.active().map(|it| it.id), Some(2));
        pages.select(0);
        assert_eq!(pages.close(2), Some(2));
        assert_eq!(pages.active().map(|it| it.id), Some(1));
        assert_eq!(pages.close(9), None);
        // A new page had nothing to open again.
        assert_eq!(pages.reopen(4), Then::Load(4, "http://b.test/".into()));
        assert_eq!(pages.reopen(5), Then::Nothing);
        pages.close(1);
        pages.close(4);
        assert!(pages.list().is_empty());
        assert_eq!(pages.active(), None);
    }

    #[test]
    fn a_link_from_outside_goes_to_a_page_of_its_site() {
        let mut pages = Pages::default();
        let url = |it: &str| Url::parse(it).expect("a URL");
        assert_eq!(
            pages.take(1, &url("http://localhost:3000/")),
            Then::Load(1, "http://localhost:3000/".into())
        );
        pages.open(2, "https://docs.test/");
        // On another site than the one that shows: the page that has it.
        assert_eq!(pages.take(3, &url("http://localhost:3000/")), Then::Nothing);
        assert_eq!(pages.active().map(|it| it.id), Some(1));
        assert_eq!(
            pages.take(3, &url("http://localhost:3000/users")),
            Then::Load(1, "http://localhost:3000/users".into())
        );
        assert_eq!(
            pages.take(3, &url("http://localhost:5173/")),
            Then::Load(3, "http://localhost:5173/".into())
        );
        assert_eq!(pages.list().len(), 3);
    }

    #[test]
    fn stepping_goes_round() {
        let mut pages = Pages::default();
        pages.step(1);
        (1..=3).for_each(|id| drop(pages.open(id, "")));
        pages.step(1);
        assert_eq!(pages.active_index(), 0);
        pages.step(-1);
        assert_eq!(pages.active_index(), 2);
        assert_eq!(Page::default().label(), "New Page");
    }
}
