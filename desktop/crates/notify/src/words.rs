//! What a notice says, and what it offers.

use overterm_agents::attention::{Activity, Attention, Mark, Source};
use overterm_agents::card::Agent;
use overterm_agents::question::{Asks, Question};
use overterm_agents::shown;
use overterm_layout::TabId;

use crate::about::About;
use crate::notice::{Button, Notice, Press};
use crate::settings::Settings;

/// So many characters a title has, a line in a list, a body and a button; and so
/// many lines a body. A system cuts what is longer where it likes.
const TITLE: usize = 80;
const LINE: usize = 120;
const BODY: usize = 400;
const LINES: usize = 8;
const BUTTON: usize = 48;

/// A question with more choices than these is answered in its pane.
const CHOICES: usize = 4;

/// So many rows of its words a notice shows on Windows, and so many letters fit into
/// one at least. What is longer is cut there, with the buttons under it.
const SEEN: usize = 4;
const ROW: usize = 40;

/// Something of a tab that the person doesn't know yet.
#[derive(Debug, Clone)]
pub struct News<'a> {
    pub tab: TabId,
    /// The tab's title.
    pub title: &'a str,
    pub mark: Mark,
    /// Whose word it is; `None` for the terminal's.
    pub from: Option<Source>,
    /// What there is to say of it.
    pub words: Option<&'a str>,
    /// It isn't what the tab's mark is about.
    pub is_beside: bool,
    /// The name of the tab's island.
    pub group: Option<&'a str>,
    /// The agent seen in the pane that wants the person, and what that pane shows.
    /// Without one nothing can be answered: a choice typed into a shell would run.
    pub agent: Option<(Agent, &'a Asks)>,
}

impl<'a> News<'a> {
    /// What the tab's mark says.
    pub fn of(tab: TabId, title: &'a str, attention: &'a Attention) -> Self {
        let (mark, from, words) = (attention.mark(), attention.from(), attention.words());
        Self { tab, title, mark, from, words, is_beside: false, group: None, agent: None }
    }

    /// What a tab's terminal says of it, where nobody else has a word.
    pub fn by_terminal(tab: TabId, title: &'a str, activity: &'a Activity) -> Self {
        let (mark, words) = (activity.mark(), activity.note());
        Self { tab, title, mark, from: None, words, is_beside: false, group: None, agent: None }
    }

    /// What `Attention::tell` was told and said is news: the tab's mark, or
    /// something under one that is more urgent.
    pub fn told(
        (tab, title): (TabId, &'a str),
        attention: &'a Attention,
        (from, mark, words): (Source, Mark, &'a str),
    ) -> Self {
        let own = Self::of(tab, title, attention);
        match own.from == Some(from) {
            true => own,
            false => Self { from: Some(from), mark, words: Some(words), is_beside: true, ..own },
        }
    }

    /// An agent was seen in the pane that wants the person, and this is on its
    /// screen.
    #[must_use]
    pub fn asked_by(self, agent: Agent, asks: &'a Asks) -> Self {
        Self { agent: Some((agent, asks)), ..self }
    }

    #[must_use]
    pub fn in_group(self, name: Option<&'a str>) -> Self {
        Self { group: name, ..self }
    }

    pub(crate) fn about(&self) -> About {
        if self.is_beside { About::Beside(self.tab) } else { About::Tab(self.tab) }
    }

    /// What the agent asks, where the notice may answer it. What waits for a word
    /// elsewhere (a write of Overterm's own tools, the clipboard) has its own place
    /// to say it, and the agent isn't what waits there.
    fn asked(&self) -> Option<(Agent, &'a Asks)> {
        let is_the_agents = matches!(self.from, None | Some(Source::Hook | Source::Screen));
        self.agent.filter(|_| is_the_agents && !self.is_beside && self.mark == Mark::Waiting)
    }
}

/// What a page in the browser sends. All of it is the page's words, so whose it is
/// is said beside them.
#[derive(Debug, Clone, Copy)]
pub struct Page<'a> {
    /// `https://ci.example`.
    pub site: &'a str,
    pub title: &'a str,
    pub body: &'a str,
    pub tag: &'a str,
}

#[derive(Debug)]
pub(crate) struct Said {
    pub(crate) title: String,
    pub(crate) from: Option<String>,
    pub(crate) body: String,
    pub(crate) buttons: Vec<Button>,
    pub(crate) reply: Option<String>,
}

impl Said {
    fn new(title: String, body: String) -> Self {
        Self { title, from: None, body, buttons: vec![Button::open()], reply: None }
    }

    /// Whether `notice` says and offers the same.
    pub(crate) fn is_in(&self, notice: &Notice) -> bool {
        let Self { title, from, body, buttons, reply } = self;
        (title, from, body, buttons, reply)
            == (&notice.title, &notice.from, &notice.body, &notice.buttons, &notice.reply)
    }

    /// With the words left out.
    fn nothing_but(body: &str) -> Self {
        Self::new("Overterm".into(), body.into())
    }
}

pub(crate) fn of_tab(news: &News<'_>, settings: &Settings) -> Said {
    if !settings.says_what {
        // Nor its title: a program gives that. Nor a button: nobody could know what
        // he allows.
        return Said::nothing_but(match (news.mark, news.agent) {
            (Mark::Waiting, Some(_)) => "An agent waits for you",
            (Mark::Failed, _) => "Something failed in a tab",
            (Mark::Done, _) => "Something has finished in a tab",
            (Mark::Waiting | Mark::None, _) => "A tab waits for you",
        });
    }
    let title = name(news.title);
    let asked = news.asked();
    let question = match asked {
        Some((_, Asks::Question(question))) => question,
        _ => {
            let agent = asked.filter(|(_, asks)| settings.answers && asks.takes_words());
            let reply = agent.map(|(agent, _)| format!("Reply to {}", agent.name()));
            return Said { reply, ..Said::new(title, body(&own_words(news))) };
        }
    };
    let (body, is_whole) = asks(question);
    let mut buttons = Vec::new();
    if settings.answers {
        buttons = choices(question, is_whole);
    }
    buttons.push(Button::open());
    Said { buttons, ..Said::new(title, body) }
}

/// What can be answered from here. A no, where it can be nothing else. A yes only to
/// what stands in the notice whole, as it is on the screen, and only the one that
/// allows this once: who allows more looks at the pane for it.
fn choices(question: &Question, is_whole: bool) -> Vec<Button> {
    if question.choices.len() > CHOICES {
        return Vec::new();
    }
    let is_read = is_whole && !question.is_masked;
    let allow = question
        .allow_once()
        .filter(|it| is_read && question.may_take(it.number, question.about.len()));
    // Nor is a write of Terraform's refused from afar.
    let deny = question.certain_no().filter(|it| question.may_take(it.number, 0));
    let offered = question.choices.iter().filter(|it| [allow, deny].contains(&Some(*it)));
    offered
        .map(|it| Button {
            press: Press::Choice(it.number),
            title: cut(&format!("{}. {}", it.number, it.label.trim()), BUTTON),
            is_no: deny == Some(it),
        })
        .collect()
}

pub(crate) fn in_window(news: &News<'_>) -> (String, String) {
    let title = name(news.title);
    let title = match news.agent {
        Some((agent, _)) => format!("{title} — {}", agent.name()),
        None => title,
    };
    let words = match news.asked() {
        Some((_, Asks::Question(question))) => question.text.clone(),
        _ => own_words(news),
    };
    (title, body(&words))
}

/// In one line, for a list of several.
pub(crate) fn short(news: &News<'_>) -> String {
    match news.words.map(str::trim).filter(|it| !it.is_empty()) {
        Some(words) => line(words, LINE),
        None => match news.mark {
            Mark::Waiting => "needs you",
            Mark::Failed => "failed",
            Mark::Done => "finished",
            Mark::None => "has something new",
        }
        .into(),
    }
}

/// Of all tabs: the app's own words.
pub(crate) fn of_app(title: &str, words: &str, settings: &Settings) -> Said {
    match settings.says_what {
        true => Said::new(name(title), body(words)),
        false => Said::nothing_but("There is something to look at"),
    }
}

pub(crate) fn of_page(page: &Page<'_>, settings: &Settings) -> Said {
    if !settings.says_what {
        return Said::nothing_but("A page in the browser has something to say");
    }
    let site = name(page.site.strip_prefix("https://").unwrap_or(page.site));
    let title = match page.title.trim() {
        "" => site.clone(),
        title => name(title),
    };
    Said { from: Some(site), ..Said::new(title, body(page.body)) }
}

/// Of what was held back: `lines` are cut and masked by now.
pub(crate) fn of_held(count: usize, lines: &[String], settings: &Settings) -> Said {
    let title = match count {
        1 => "1 tab waited while you focused".to_owned(),
        count => format!("{count} tabs waited while you focused"),
    };
    Said::new(title, if settings.says_what { lines.join("\n") } else { String::new() })
}

/// What it says itself, or the least there is to say.
fn own_words(news: &News<'_>) -> String {
    let asks = match news.asked() {
        Some((_, Asks::Permission(said))) => Some(said.as_str()),
        _ => None,
    };
    let own = asks.or(news.words).map(str::trim).filter(|it| !it.is_empty());
    let agent = news.agent.map(|(agent, _)| agent.name());
    own.map_or_else(
        || match (news.mark, agent) {
            (Mark::Waiting | Mark::None, Some(agent)) => format!("{agent} is waiting for you"),
            (Mark::Waiting | Mark::None, None) => "Needs your attention".into(),
            (Mark::Failed, agent) => format!("{} failed", agent.unwrap_or("Something in it")),
            (Mark::Done, agent) => format!("{} has finished", agent.unwrap_or("What ran in it")),
        },
        str::to_owned,
    )
}

/// `text` with nothing in it that may not be read by others, and with its end cut
/// off where it is too long.
fn body(text: &str) -> String {
    let lines = readable(first(text).lines());
    let most = lines.len().min(LINES);
    let text = lines[..most].join("\n");
    if most < lines.len() { cut(&(text + "\n…"), BODY) } else { cut(&text, BODY) }
}

/// What a question is about and the question, and whether who has the notice before
/// him sees all of it. What is too long loses its beginning: the question stands at
/// the end.
fn asks(question: &Question) -> (String, bool) {
    let lines = readable(question.about.iter().map(String::as_str).chain(question.text.lines()));
    let text = lines[lines.len().saturating_sub(LINES)..].join("\n");
    let count = text.chars().count();
    if lines.len() <= LINES && count <= BODY {
        // Other scripts have letters as wide as two.
        let wide = |line: &String| line.chars().map(|it| if it.is_ascii() { 1 } else { 2 }).sum();
        let rows = lines.iter().map(|it| usize::div_ceil(wide(it), ROW)).sum::<usize>();
        return (text, rows <= SEEN);
    }
    let end: String = text.chars().skip(count.saturating_sub(BODY - 1)).collect();
    (format!("…{end}"), false)
}

fn readable<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<String> {
    let lines: Vec<String> = lines.map(str::to_owned).collect();
    let lines = shown::lines(&lines, |_| false).into_iter();
    lines.map(|it| it.trim().to_owned()).filter(|it| !it.is_empty()).collect()
}

/// As much of a text of any length as is looked at. It ends where a word does: half
/// a password can't be told for one.
fn first(text: &str) -> &str {
    const MOST: usize = 4096;
    if text.len() <= MOST {
        return text;
    }
    let text = &text[..text.floor_char_boundary(MOST)];
    text.rfind(char::is_whitespace).map_or(text, |at| &text[..at])
}

/// The name of a tab, an island or a site, on one line.
pub(crate) fn name(text: &str) -> String {
    line(text, TITLE)
}

fn line(text: &str, most: usize) -> String {
    let line = first(text).split_whitespace().collect::<Vec<_>>().join(" ");
    cut(&shown::line(&line), most)
}

fn cut(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some(_) => text.chars().take(most - 1).chain(['…']).collect(),
        None => text.to_owned(),
    }
}
