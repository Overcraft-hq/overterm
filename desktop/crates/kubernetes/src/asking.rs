//! An agent is asked why something of a cluster isn't well: by what the page has read of it
//! and the object's events, never by more. The words are `overterm-kube-detail`'s `brief`
//! and `overterm-kube-gitops`'; which agent it goes to is said in the window's own sheet
//! (`Workspace::ask_agent`), where all that is sent stands before it goes.

use std::path::PathBuf;

use gpui::{App, Context as Cx, Window};
use overterm_agents::brief::{Brief, Part, With};
use overterm_kube_detail::object::Place;
use overterm_kube_gitops::brief::Brief as Told;
use overterm_window::{Confirmation, Selected};

use crate::changing::in_context;
use crate::detail::From;
use crate::page::{NO_OBJECT, Page};

const NO_NOTES: &str = "There is no notes vault: Notes says how to open one.";

impl Page {
    /// Which cluster it is in, and what an agent may do there.
    pub fn agents_place(&self) -> String {
        let Some(looks) = &self.looks else { return String::new() };
        let context = &looks.context;
        match context.is_production() {
            true => format!("PRODUCTION context {} (change nothing there)", context.name),
            false => format!("context {}", context.name),
        }
    }

    /// `a`: of the row that is chosen, else of what shows.
    pub fn ask_why(&mut self, cx: &mut Cx<Self>) {
        // An object of an app that is open lies over the app's page.
        let has_gone = self.gitops().is_some_and(|it| it.read(cx).has_gone_to().is_some());
        if has_gone && self.opened_detail().is_some() {
            return self.ask_about_shown(cx);
        }
        let chosen = match self.gitops().cloned() {
            Some(gitops) => match gitops.read(cx).chosen() {
                Some(of) => match of.app() {
                    Some(key) => {
                        let key = key.clone();
                        self.leave_detail(cx);
                        return gitops.update(cx, |it, cx| {
                            it.open_app(key, cx);
                            it.ask_app(cx);
                        });
                    }
                    None => match self.place_of_gitops(&of) {
                        Some(place) => Some(place),
                        None => return self.say(NO_OBJECT, cx),
                    },
                },
                None => None,
            },
            None => {
                let chosen = overterm_resource_list::chosen_names(self);
                chosen.first().and_then(|it| self.place_of_row(it))
            }
        };
        match chosen {
            Some(place) => self.ask_about(place, cx),
            None => self.ask_about_shown(cx),
        }
    }

    pub fn ask_about_shown(&mut self, cx: &mut Cx<Self>) {
        match self.opened_detail().map(|it| it.place.clone()) {
            Some(place) => self.ask_about(place, cx),
            None => self.say("Nothing is selected.", cx),
        }
    }

    /// Of the object that is open, with what somebody else knows of it.
    pub fn ask_with(&mut self, besides: Vec<overterm_kube_gitops::brief::Part>, cx: &mut Cx<Self>) {
        if let Some(place) = self.opened_detail().map(|it| it.place.clone()) {
            self.read_for_telling(place, false, besides, cx);
        }
    }

    /// What an agent would be told of it is put into today's note, once the person said so.
    pub fn ask_for_snapshot(&mut self, place: Place, cx: &mut Cx<Self>) {
        let may = self.window.upgrade().is_some_and(|it| it.read(cx).may_keep_text(cx));
        if !may {
            return self.say(NO_NOTES, cx);
        }
        self.read_for_telling(place, true, Vec::new(), cx);
    }

    fn ask_about(&mut self, place: Place, cx: &mut Cx<Self>) {
        self.read_for_telling(place, false, Vec::new(), cx);
    }

    /// It is read where the person sees it.
    fn read_for_telling(
        &mut self,
        place: Place,
        is_kept: bool,
        besides: Vec<overterm_kube_gitops::brief::Part>,
        cx: &mut Cx<Self>,
    ) {
        if self.opened_detail().is_none_or(|it| it.place != place) {
            self.open_place(place, From::List, cx);
        }
        let Some(opened) = self.opened_detail() else { return };
        opened.kept.with(|it, _| it.ask());
        (self.told_is_kept, self.told_besides) = (is_kept, besides);
        self.say(if is_kept { "Reading it for the note…" } else { "Reading it for an agent…" }, cx);
        self.tell_agent(cx);
    }

    /// Something of what shows has come: whether that was the last an agent is to be told.
    pub fn tell_agent(&mut self, cx: &mut Cx<Self>) {
        let place = self.agents_place();
        let Some(opened) = self.opened_detail() else { return };
        let now = opened.kept.now().clock;
        let Some(told) = opened.kept.read(|it| it.brief(&place, now)) else { return };
        self.says = None;
        match told {
            Ok(mut told) => {
                told.parts.append(&mut self.told_besides);
                if let Some(line) = self.detail_as_kubectl() {
                    told.text += &format!("\nRead more of it with: {line}");
                }
                match std::mem::take(&mut self.told_is_kept) {
                    true => self.ask_to_keep(told, cx),
                    false => self.hand_over(told, cx),
                }
            }
            Err(why) => self.say(why, cx),
        }
    }

    pub fn hand_over(&mut self, told: Told, cx: &mut Cx<Self>) {
        self.hand_over_in(told, None, cx);
    }

    /// `folder`: where an agent begins that is started for it.
    pub fn hand_over_in(&mut self, told: Told, folder: Option<PathBuf>, cx: &mut Cx<Self>) {
        let brief = Brief { folder, ..brief_of(told) };
        let (window, workspace) = (self.own, self.window.clone());
        // This page is at work now, and the window looks at it as the sheet opens.
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                let _ = workspace.update(cx, |it, cx| it.ask_agent(brief, window, cx));
            });
        });
    }
}

impl Page {
    /// The text is the one that would be sent, masked as that is: a vault may be synced.
    fn ask_to_keep(&mut self, told: Told, cx: &mut Cx<Self>) {
        let Some(looks) = &self.looks else { return };
        let brief = brief_of(told);
        let subject = brief.subject.clone();
        let text = brief.prompt("", With::default()).text;
        let parts: Vec<_> = brief.parts.iter().map(|it| it.title.to_lowercase()).collect();
        let holds =
            if parts.is_empty() { String::new() } else { format!(", {}", parts.join(", ")) };
        let line = self.detail_as_kubectl();
        let at = looks.scope.title();
        let question = Confirmation {
            title: format!("Put a snapshot of {subject} into today's note?").into(),
            lines: vec![
                format!(
                    "{} lines, as an agent would be told: what it is{holds}.",
                    text.lines().count()
                )
                .into(),
                "What looks like a credential is masked. Nothing is changed in the cluster.".into(),
            ],
            button: "Put into Note".into(),
            ..in_context(&looks.context, &at)
        };
        let (own, workspace, page) = (self.own, self.window.clone(), cx.weak_entity());
        cx.defer(move |cx| {
            let into = workspace.clone();
            let answered = move |yes: bool, window: &mut Window, cx: &mut App| {
                if yes {
                    let what =
                        Selected { text, command: Some(line.unwrap_or(subject)), folder: None };
                    let _ = into.update(cx, |it, cx| it.keep_text(what, window, cx));
                    let _ = page.update(cx, |it, cx| it.say("Put into today's note.", cx));
                }
            };
            let _ = own.update(cx, |_, window, cx| {
                let _ = workspace.update(cx, |it, cx| it.confirm(question, answered, window, cx));
            });
        });
    }
}

fn brief_of(told: Told) -> Brief {
    let parts = told.parts.into_iter().map(|it| Part::new(capitalized(it.title), it.text));
    Brief {
        subject: told.subject,
        text: told.text,
        parts: parts.collect(),
        question: told.question,
        is_made: true,
        ..Brief::default()
    }
}

fn capitalized(title: &str) -> String {
    let mut letters = title.chars();
    letters.next().map(|it| it.to_uppercase().chain(letters).collect()).unwrap_or_default()
}
