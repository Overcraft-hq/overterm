//! The notices that stand, and what is held back.

use std::collections::{HashMap, VecDeque};

use overterm_agents::attention::Source;
use overterm_layout::TabId;

use crate::about::{About, Place, Way, way};
use crate::notice::{InWindow, Notice, NoticeId, Order, Press, Pressed};
use crate::settings::{Settings, Sound};
use crate::words::{self, News, Page, Said};

/// So many are known by what they were about once they are gone.
const REMEMBERED: usize = 100;

/// The lines of a summary, before the rest is counted.
const LINES: usize = 6;

/// One for the app: of every window's tabs, and of what is about none.
#[derive(Debug)]
pub struct Notices {
    run: String,
    count: u64,
    standing: HashMap<About, Standing>,
    /// What each of the last was about, by its number.
    before: VecDeque<(u64, About)>,
    /// What waits for the focus to end: of a tab the newest, and it last.
    held: Vec<Held>,
}

#[derive(Debug)]
struct Standing {
    /// Whose word it is; `None` for a tab's terminal, and where it is of no tab.
    from: Option<Source>,
    notice: Notice,
}

#[derive(Debug)]
struct Held {
    about: About,
    from: Option<Source>,
    line: String,
}

impl Notices {
    /// `run` is what no other run of the app is called: when it started, and its
    /// process's number.
    pub fn new(run: impl Into<String>) -> Self {
        let (standing, before, held) = (HashMap::new(), VecDeque::new(), Vec::new());
        Self { run: run.into(), count: 0, standing, before, held }
    }

    /// Something of a tab is news: `Attention::tell`, `hear` and `read` say when.
    pub fn tell(&mut self, news: &News<'_>, place: Place, settings: &Settings) -> Vec<Order> {
        let about = news.about();
        let way = way(news.mark, place, settings);
        if way == Way::System {
            self.held.retain(|it| it.about != about);
            let sound = settings.sound(news.mark).clone();
            return self.show(about, news.from, words::of_tab(news, settings), sound);
        }
        // Whatever stood there said something else.
        let mut orders = self.take_back(|it, _| *it == about);
        match way {
            Way::InWindow => {
                let (title, body) = words::in_window(news);
                orders.push(Order::InWindow(InWindow { about, title, body }));
            }
            Way::Held => {
                let group = news.group.map(|it| words::name(it) + " · ").unwrap_or_default();
                let title = words::name(news.title);
                let line = format!("{group}{title} — {}", words::short(news));
                self.held.push(Held { about, from: news.from, line });
            }
            Way::Nowhere | Way::System => {}
        }
        orders
    }

    /// Something of all tabs: what was spent, a disk that is nearly full. It is said
    /// wherever the person is, for no tab says it. The next one of this `name` takes
    /// its place.
    pub fn tell_all(
        &mut self,
        name: &str,
        title: &str,
        words: &str,
        settings: &Settings,
    ) -> Vec<Order> {
        if !settings.is_on {
            return Vec::new();
        }
        let sound = if settings.has_sound { Sound::Standard } else { Sound::Silent };
        self.show(About::App(name.to_owned()), None, words::of_app(title, words, settings), sound)
    }

    /// A page sends a notice, which the person lets its site do: that is for the
    /// browser to know, and no switch of ours takes it back.
    pub fn tell_page(&mut self, page: &Page<'_>, place: Place, settings: &Settings) -> Vec<Order> {
        if place.is_app_in_front && place.is_on_screen {
            return Vec::new();
        }
        // Without a tag each is one of its own.
        let tag = match page.tag {
            "" => format!("#{}", self.count),
            tag => tag.chars().take(100).collect(),
        };
        let about = About::Page { site: page.site.to_owned(), tag };
        self.show(about, None, words::of_page(page, settings), Sound::Silent)
    }

    /// What `from` said of the tab isn't so any more: answered, green again, room
    /// again. To be called with every `Attention::over`.
    pub fn over(&mut self, tab: TabId, from: Source) -> Vec<Order> {
        self.take_back(|it, own| it.tab() == Some(tab) && own == Some(from))
    }

    /// What was said of all tabs under this name isn't so any more.
    pub fn over_for_all(&mut self, name: &str) -> Vec<Order> {
        self.take_back(|it, _| matches!(it, About::App(own) if own == name))
    }

    /// What the agent in the tab asked was answered, or it asks something else: a tab
    /// can wait on all the same.
    pub fn answered(&mut self, tab: TabId) -> Vec<Order> {
        self.take_back(|it, _| *it == About::Tab(tab))
    }

    /// The person looks at the tab, muted it or closed it: nothing is left to say.
    pub fn quiet(&mut self, tab: TabId) -> Vec<Order> {
        self.take_back(|it, _| it.tab() == Some(tab))
    }

    /// No island is focused any more. What waited is one notice, and none where the
    /// person is here and sees the marks.
    pub fn focus_ended(&mut self, is_app_in_front: bool, settings: &Settings) -> Vec<Order> {
        let held = std::mem::take(&mut self.held);
        if held.is_empty() || is_app_in_front || !settings.is_on {
            return Vec::new();
        }
        let count = held.len();
        let mut lines: Vec<_> = held.into_iter().rev().take(LINES).map(|it| it.line).collect();
        if count > LINES {
            lines.push(format!("and {} more", count - LINES));
        }
        // He focused so as not to be disturbed.
        self.show(About::Held, None, words::of_held(count, &lines, settings), Sound::Silent)
    }

    /// The app quits: nobody is there to hear a press.
    pub fn quit(&mut self) -> Vec<Order> {
        self.take_back(|_, _| true)
    }

    /// The person pressed the notice `id`; `None` where he only put it away.
    ///
    /// A choice counts once, and only on the notice that stands. On one that was
    /// taken back, or whose place another took, it opens the tab: he sees what it
    /// asks now, and is told that nothing was answered.
    pub fn pressed(&mut self, id: NoticeId, press: Press) -> Option<Pressed> {
        let number = id.of(&self.run);
        let known = self.before.iter().find(|(it, _)| Some(*it) == number);
        let about = known.map(|(_, about)| about.clone());
        // A system takes down what was pressed.
        let standing = match &about {
            Some(about) if self.standing.get(about).is_some_and(|it| it.notice.id == id) => {
                self.standing.remove(about)
            }
            _ => None,
        };
        let is_offered = standing.is_some_and(|Standing { notice, .. }| match &press {
            Press::Reply(words) => notice.reply.is_some() && !words.trim().is_empty(),
            press => notice.buttons.iter().any(|button| button.press == *press),
        });
        let is_late = match &press {
            Press::Choice(_) => !is_offered,
            Press::Reply(words) => !is_offered && !words.trim().is_empty(),
            Press::Open | Press::Dismiss => false,
        };
        match press {
            Press::Dismiss => None,
            press if is_offered => Some(Pressed { about, notice: id, press, is_late }),
            _ => Some(Pressed { about, notice: id, press: Press::Open, is_late }),
        }
    }

    fn show(&mut self, about: About, from: Option<Source>, said: Said, sound: Sound) -> Vec<Order> {
        // It stands there already. Said again, it would only be heard again.
        if let Some(standing) = self.standing.get_mut(&about)
            && said.is_in(&standing.notice)
        {
            standing.from = from;
            return Vec::new();
        }
        self.count += 1;
        self.remember(about.clone());
        let (id, tag) = (NoticeId::new(&self.run, self.count), about.tag());
        let is_for_all = about.tab().is_none();
        let Said { title, from: site, body, buttons, reply } = said;
        let notice = Notice { id, tag, title, from: site, body, buttons, reply, sound, is_for_all };
        self.standing.insert(about, Standing { from, notice: notice.clone() });
        vec![Order::Show(Box::new(notice))]
    }

    /// What the newest is about. A page may send any number, and nobody says when one
    /// of them is over: they are forgotten with their numbers.
    fn remember(&mut self, about: About) {
        self.before.push_back((self.count, about));
        if self.before.len() <= REMEMBERED {
            return;
        }
        let Some((number, about)) = self.before.pop_front() else { return };
        let is_it = |it: &Standing| it.notice.id.of(&self.run) == Some(number);
        if matches!(about, About::Page { .. }) && self.standing.get(&about).is_some_and(is_it) {
            self.standing.remove(&about);
        }
    }

    fn take_back(&mut self, is_over: impl Fn(&About, Option<Source>) -> bool) -> Vec<Order> {
        self.held.retain(|it| !is_over(&it.about, it.from));
        let gone = self.standing.extract_if(|about, it| is_over(about, it.from));
        let mut tags: Vec<_> = gone.map(|(_, it)| it.notice.tag).collect();
        tags.sort();
        if tags.is_empty() { Vec::new() } else { vec![Order::TakeBack(tags)] }
    }
}
