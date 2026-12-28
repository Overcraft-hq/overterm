//! "Tell me when" a process ends, a port listens, or is let go: looked after for
//! as long as somebody waits, whether a page shows or not, and said once on the
//! tab that it was asked in.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{App, ClickEvent, Context, EventEmitter, Task, Window};
use overterm_activity::context::TabId;
use overterm_activity::ports::typed;
use overterm_activity::snapshot::{Demand, Snapshot};
use overterm_activity::watch::{Wait, Watch, Watches};
use overterm_agents::attention::Source;
use overterm_agents::shown;
use overterm_window::{Corner, Entry, MenuItem, Workspace, windows};

use crate::page::ActivityPage;
use crate::reads::Reads;
use crate::saying::{Said, say_on};
use crate::typed::{Asked, Typed};

type IsOn = Rc<dyn Fn(&App) -> bool>;

/// Every watch of the app's. It notifies whoever observes it of one more, or
/// one less.
#[derive(Default)]
pub(crate) struct Watching {
    watches: Watches,
    /// Reads the computer, while anything is watched.
    looking: Option<Task<()>>,
    /// Whether Activity is on.
    is_on: Option<IsOn>,
}

/// One came true, with what is said of it.
#[derive(Clone)]
pub(crate) struct Came {
    watch: Watch,
    words: String,
}

impl EventEmitter<Came> for Watching {}

impl Watching {
    pub fn all(&self) -> &[Watch] {
        self.watches.all()
    }

    pub fn cancel(&mut self, number: u64, cx: &mut Context<Self>) {
        self.watches.cancel(number);
        cx.notify();
    }

    fn check(&mut self, snapshot: &Snapshot, cx: &mut Context<Self>) {
        let before = self.watches.all().len();
        for (watch, words) in self.watches.check(snapshot) {
            cx.emit(Came { watch, words });
        }
        if self.watches.all().len() != before {
            cx.notify();
        }
    }
}

/// A port that is typed, and what is waited for there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WaitsFor {
    Listens,
    /// And its address is opened then.
    Opens,
    Frees,
}

impl WaitsFor {
    fn asked(self) -> Asked {
        const OWN: &str = "Only your own processes’ ports are seen.";
        let (title, about, does) = match self {
            Self::Listens => (
                "Tell Me When a Port Listens",
                format!("Said on this tab and in the Inbox once something listens there. {OWN}"),
                "Tell Me",
            ),
            Self::Opens => (
                "Open a Port When It Listens",
                format!("Its address is opened in the browser once something listens there. {OWN}"),
                "Open It Then",
            ),
            Self::Frees => (
                "Tell Me When a Port Is Free",
                format!("Said on this tab and in the Inbox once its process lets it go. {OWN}"),
                "Tell Me",
            ),
        };
        Asked { title, about: about.into(), hint: "3000, or 5353/udp", text: String::new(), does }
    }

    fn wait(self, text: &str) -> Result<Wait, String> {
        let (port, protocol) = typed(text).ok_or_else(|| {
            let text = shown::line(text);
            format!("“{text}” isn’t a port: type a number from 1 to 65535, or one like 5353/udp.")
        })?;
        Ok(match self {
            Self::Listens => Wait::Listens { port, protocol, opens: false },
            Self::Opens => Wait::Listens { port, protocol, opens: true },
            Self::Frees => Wait::Frees { port, protocol },
        })
    }
}

impl Reads {
    /// The error is why nothing is waited for.
    pub(crate) fn watch(
        &self,
        wait: Wait,
        tab: Option<TabId>,
        cx: &mut App,
    ) -> Task<Result<(), String>> {
        let reads = self.clone();
        cx.spawn(async move |cx| {
            let unread = || "The processes couldn’t be read now: nothing is watched.".to_owned();
            let (snapshot, _) = reads.whole(cx).await.ok_or_else(unread)?;
            cx.update(|cx| {
                reads.watching.update(cx, |it, cx| {
                    it.watches.add(wait, tab, &snapshot)?;
                    cx.notify();
                    // It may be so already.
                    it.check(&snapshot, cx);
                    Ok::<_, String>(())
                })?;
                reads.look_on(cx);
                Ok(())
            })
        })
    }

    fn look_on(&self, cx: &mut App) {
        let watching = self.watching.read(cx);
        if watching.looking.is_some() || watching.watches.is_empty() {
            return;
        }
        let reads = self.clone();
        let looking = cx.spawn(async move |cx| {
            let (often, seldom) = (Watches::pace(true), Watches::pace(false));
            let mut waited = Duration::ZERO;
            loop {
                cx.background_executor().timer(often).await;
                waited += often;
                // What somebody else had read says it as well.
                let mut read = cx.update(|cx| reads.fresh(often, cx));
                if read.is_none() && waited >= seldom {
                    read = reads.whole(cx).await.map(|it| it.0);
                }
                let is_over = cx.update(|cx| {
                    reads.watching.update(cx, |it, cx| {
                        if it.is_on.clone().is_some_and(|is_on| !is_on(cx)) {
                            it.watches = Watches::default();
                            cx.notify();
                        }
                        if let Some(read) = read {
                            waited = Duration::ZERO;
                            it.check(&read, cx);
                        }
                        it.watches.is_empty()
                    })
                });
                if is_over {
                    break;
                }
            }
            cx.update(|cx| reads.watching.update(cx, |it, _| it.looking = None));
        });
        self.watching.update(cx, |it, _| it.looking = Some(looking));
    }

    /// The last reading, if it has everything and is no older.
    fn fresh(&self, within: Duration, cx: &App) -> Option<Arc<Snapshot>> {
        let sampler = self.readings.read(cx).sampler();
        let is_fresh = |it: &Arc<Snapshot>| {
            it.demand.covers(&Demand::everything()) && sampler.age(it) < within
        };
        sampler.latest().filter(is_fresh)
    }

    /// Says from now on what came true. `told` hears of what is news to the
    /// person.
    pub fn tells_what_came_true(
        &self,
        is_on: impl Fn(&App) -> bool + 'static,
        told: impl Fn(Said, &mut App) + 'static,
        cx: &mut App,
    ) {
        self.watching.update(cx, |it, _| it.is_on = Some(Rc::new(is_on)));
        let told = Rc::new(told);
        let hears = move |_: gpui::Entity<Watching>, came: &Came, cx: &mut App| {
            let (came, told) = (came.clone(), told.clone());
            // Every window is read, and one of them may be at work now.
            cx.defer(move |cx| {
                if let Some(said) = say(&came, cx) {
                    told(said, cx);
                }
                if let Some(url) = came.watch.url() {
                    cx.open_url(&url);
                }
            });
        };
        cx.subscribe(&self.watching, hears).detach();
    }
}

/// On the tab that it was asked in, or where the person is if that is gone. What
/// is no news there is said in the corner of the window in front.
fn say(came: &Came, cx: &mut App) -> Option<Said> {
    let words = shown::line(&came.words);
    let front = cx.active_window().and_then(|it| it.downcast::<Workspace>());
    let open = windows(cx);
    let front = front.or_else(|| open.first().copied())?;
    let own = came.watch.tab.and_then(|tab| {
        open.iter().find_map(|window| {
            let it = window.read(cx).ok()?;
            let tab = it.tabs().iter().find(|it| it.id.number() == tab.0)?;
            Some((*window, (tab.id, tab.focused)))
        })
    });
    let place = own.or_else(|| {
        let tab = front.read(cx).ok()?.tabs().selected()?;
        Some((front, (tab.id, tab.focused)))
    });
    let said = place.and_then(|(window, at)| say_on(window, at, Source::Run, &words, cx));
    if said.is_none() {
        corner("What you waited for", words, front, cx);
    }
    said
}

fn corner(title: &'static str, words: String, front: gpui::WindowHandle<Workspace>, cx: &mut App) {
    let corner = Corner { title: title.into(), words: words.into(), open: None };
    let _ = front.update(cx, |it, window, cx| {
        it.show_corner(corner, |_, _, _| {}, window, cx);
    });
}

impl ActivityPage {
    /// Waits for it, and says under the list that it does, or why not.
    pub(crate) fn wait_for(&mut self, wait: Wait, tab: Option<TabId>, cx: &mut Context<Self>) {
        let says = format!("Waiting for {}", wait.said());
        let watched = self.reads.watch(wait, tab, cx);
        cx.spawn(async move |this, cx| {
            let watched = watched.await;
            let _ = this.update(cx, |this, cx| match watched {
                Ok(()) => this.say(says, cx),
                Err(why) => this.refuse(why, cx),
            });
        })
        .detach();
    }

    /// Asks which port, over whatever is in the window.
    pub(crate) fn wait_for_a_port(
        &mut self,
        what: WaitsFor,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !(self.wishes)(cx).is_on {
            // It says there how to have it.
            return crate::links::on_page(window, cx, |_, _| {});
        }
        let (reads, theme) = (self.reads.clone(), self.theme);
        self.with_window(window, cx, move |it, window, cx| {
            let tab = it.tabs().selected_id().map(|it| TabId(it.number()));
            let front = window.window_handle().downcast::<Workspace>();
            let takes = move |text: String, cx: &mut App| match what.wait(&text) {
                Err(why) => Task::ready(Err(why)),
                Ok(wait) => {
                    let says = format!("For {}", wait.said());
                    let (watched, front) = (reads.watch(wait, tab, cx), front);
                    let reads = reads.clone();
                    cx.spawn(async move |cx| {
                        watched.await?;
                        // One that came true at once was said just now.
                        cx.update(|cx| {
                            let waits = !reads.watching.read(cx).all().is_empty();
                            if let Some(front) = front.filter(|_| waits) {
                                corner("Waiting", says, front, cx);
                            }
                        });
                        Ok(())
                    })
                }
            };
            Typed::lay(what.asked(), theme, takes, it, window, cx);
        });
    }

    /// What is waited for, each to be let go of.
    pub(crate) fn watches_menu(
        &mut self,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let watching = &self.reads.watching;
        let of = |it: &Watch| {
            let (watching, number) = (watching.clone(), it.number);
            let title = format!("Stop Waiting for {}", it.wait.said());
            let stop = move |_: &mut Window, cx: &mut App| {
                watching.update(cx, |it, cx| it.cancel(number, cx));
            };
            Entry::from(MenuItem::new(title, stop))
        };
        let entries: Vec<Entry> = watching.read(cx).all().iter().map(of).collect();
        let at = event.position();
        self.with_window(window, cx, move |it, window, cx| it.open_menu(entries, at, window, cx));
    }
}
