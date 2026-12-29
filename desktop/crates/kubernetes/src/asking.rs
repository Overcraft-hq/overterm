//! An agent is asked why something of a cluster isn't well: by what the page has read of it
//! and the object's events, never by more. The words are `overterm-kube-detail`'s `brief`
//! and `overterm-kube-gitops`'; which agent it goes to is said in the window's own sheet
//! (`Workspace::ask_agent`), where all that is sent stands before it goes.

use std::path::PathBuf;

use gpui::Context as Cx;
use overterm_agents::brief::{Brief, Part};
use overterm_kube_detail::object::Place;
use overterm_kube_gitops::brief::Brief as Told;

use crate::detail::From;
use crate::page::{NO_OBJECT, Page};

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

    /// It is read where the person sees it.
    fn ask_about(&mut self, place: Place, cx: &mut Cx<Self>) {
        if self.opened_detail().is_none_or(|it| it.place != place) {
            self.open_place(place, From::List, cx);
        }
        let Some(opened) = self.opened_detail() else { return };
        opened.kept.with(|it, _| it.ask());
        self.say("Reading it for an agent…", cx);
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
                if let Some(line) = self.detail_as_kubectl() {
                    told.text += &format!("\nRead more of it with: {line}");
                }
                self.hand_over(told, cx);
            }
            Err(why) => self.say(why, cx),
        }
    }

    pub fn hand_over(&mut self, told: Told, cx: &mut Cx<Self>) {
        self.hand_over_in(told, None, cx);
    }

    /// `folder`: where an agent begins that is started for it.
    pub fn hand_over_in(&mut self, told: Told, folder: Option<PathBuf>, cx: &mut Cx<Self>) {
        let parts = told.parts.into_iter().map(|it| Part::new(capitalized(it.title), it.text));
        let brief = Brief {
            subject: told.subject,
            text: told.text,
            parts: parts.collect(),
            question: told.question,
            is_made: true,
            folder,
            ..Brief::default()
        };
        let (window, workspace) = (self.own, self.window.clone());
        // This page is at work now, and the window looks at it as the sheet opens.
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                let _ = workspace.update(cx, |it, cx| it.ask_agent(brief, window, cx));
            });
        });
    }
}

fn capitalized(title: &str) -> String {
    let mut letters = title.chars();
    letters.next().map(|it| it.to_uppercase().chain(letters).collect()).unwrap_or_default()
}
