//! What is in a state: its outputs, and its objects by their modules, each with its values once
//! it is opened. What is sensitive in it is masked already, by where it was read. It is read
//! anew each time it is asked for, and an agent may be answered from it for a while.

use std::cell::Cell;
use std::collections::{BTreeSet, HashMap};
use std::time::SystemTime;

use gpui::accesskit::Role;
use gpui::{
    AnyElement, Context, FontWeight, SharedString, Window, div, prelude::*, px, uniform_list,
};
use overterm_terraform::disk::Root;
use overterm_terraform::opens::{Opens, opens};
use overterm_terraform::said::escaped;
use overterm_terraform::state::{Resource, grouped};
use overterm_terraform_run::Terraform as Program;
use overterm_terraform_run::session::{Contents, Place, Session, brings_another};
use overterm_window::{plain, tip};

use crate::card::{said, small};
use crate::jobs::{Job, Wanted};
use crate::known::Shared;
use crate::page::{HIGH, ago, wide};
use crate::plan::{PlanView, sentence};
use crate::reading::name;
use crate::results::{again, several};

/// Of a value on its line.
const LONG: usize = 120;

pub(crate) struct StateRead {
    pub contents: Contents,
    place: Place,
    at: SystemTime,
    /// The session's clock before it was read.
    since: usize,
    was_written: Cell<bool>,
    /// Why there are no values, where something failed.
    without: Option<String>,
}

impl StateRead {
    /// The addresses come first, which start no provider: they are there also where the
    /// values can't be had.
    pub async fn read(
        shared: &Shared,
        program: &Program,
        root: &Root,
        place: Place,
        has_values: bool,
    ) -> Result<Self, String> {
        let (at, since) = (SystemTime::now(), shared.session.clock());
        let state = program.state(root).await.map_err(|why| sentence(&why.to_string()))?;
        let listed = state.addresses().await.map_err(|why| sentence(&why.to_string()))?;
        // Of nothing there are no values to ask for.
        let brings = || shared.carried(&place.checkout.join(&place.root), true).is_some();
        let (state, without) = match has_values {
            // While the addresses were read, which may have waited for a lock.
            true if brings() => (None, Some(sentence(&brings_another("read it again")))),
            true => match state.values().await {
                Ok(values) => (Some(values), None),
                Err(why) => (None, Some(sentence(&why.to_string()))),
            },
            false => (None, None),
        };
        let contents = Contents { listed, state };
        shared.session.keep_state(place.clone(), contents.clone(), since);
        Ok(Self { contents, place, at, since, was_written: Cell::new(false), without })
    }

    #[cfg(test)]
    pub fn place(&self) -> &Place {
        &self.place
    }

    pub fn is_old(&self) -> bool {
        self.was_written.get()
    }

    pub fn look_again(&self, session: &Session) {
        self.was_written.set(session.was_written(&self.place, self.since));
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum StateLine {
    Title(String),
    Output {
        name: String,
        value: String,
        is_masked: bool,
        opens: Vec<Opens>,
    },
    Object {
        address: String,
        says: &'static str,
        is_open: bool,
    },
    /// Of the object above it.
    Value(String),
}

/// What has `filter` in its name, with the values of the objects that are in `open`.
pub(crate) fn lines(contents: &Contents, filter: &str, open: &BTreeSet<String>) -> Vec<StateLine> {
    let mut lines = Vec::new();
    let sought = filter.trim().to_lowercase();
    let outputs = contents.state.iter().flat_map(|it| &it.outputs);
    let outputs: Vec<_> = outputs.filter(|it| it.name.to_lowercase().contains(&sought)).collect();
    if !outputs.is_empty() {
        lines.push(StateLine::Title("Outputs".to_owned()));
    }
    for one in outputs {
        let value = one.value.as_ref().map(|it| it.said(LONG));
        lines.push(StateLine::Output {
            name: name(&one.name),
            is_masked: value.is_none(),
            opens: opens(one),
            value: value.unwrap_or_else(|| "sensitive".to_owned()),
        });
    }
    let mut objects: HashMap<&str, Vec<&Resource>> = HashMap::new();
    for one in contents.state.iter().flat_map(|it| &it.resources) {
        objects.entry(&one.address).or_default().push(one);
    }
    for group in grouped(contents.listed.addresses.iter().map(String::as_str), filter) {
        lines.push(StateLine::Title(group.module.map_or("Root module".to_owned(), name)));
        for address in group.addresses {
            let all = objects.get(address).map(Vec::as_slice).unwrap_or_default();
            let is_open = open.contains(address);
            let says = match all {
                _ if all.iter().any(|it| it.is_tainted) => "tainted: the next apply replaces it",
                _ if all.iter().any(|it| it.deposed.is_some()) => "one that was replaced is left",
                _ if all.iter().any(|it| it.is_data) => "read, not made",
                _ => "",
            };
            lines.push(StateLine::Object { address: address.to_owned(), says, is_open });
            if is_open {
                values(all, &mut lines);
            }
        }
    }
    lines
}

fn values(all: &[&Resource], lines: &mut Vec<StateLine>) {
    if all.is_empty() {
        lines.push(StateLine::Value("Its values weren’t read.".to_owned()));
    }
    for one in all {
        let deposed = one.deposed.as_ref();
        lines.extend(deposed.map(|key| StateLine::Value(format!("deposed {}:", name(key)))));
        let value = |(name, value)| StateLine::Value(format!("{name}: {value}"));
        lines.extend(one.attributes().into_iter().map(value));
        if !one.depends_on.is_empty() {
            let on = escaped(&one.depends_on.join(", ")).into_owned();
            lines.push(StateLine::Value(format!("depends on {on}")));
        }
    }
}

fn values_too(
    view: &mut PlanView,
    wanted: Wanted,
    window: &mut Window,
    cx: &mut Context<PlanView>,
) {
    view.run(Wanted { job: Job::Values, ..wanted }, None, window, cx);
}

impl PlanView {
    pub fn press_object(&mut self, address: &str, cx: &mut Context<Self>) {
        if !self.open_objects.remove(address) {
            self.open_objects.insert(address.to_owned());
        }
        self.set_lines(cx);
    }

    pub fn state_drawn(&self, read: &StateRead, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = &self.theme;
        let has_values = read.contents.state.is_some();
        let mut buttons = vec![self.does("Again", false, again, cx)];
        if !has_values && read.without.is_none() {
            buttons.insert(0, self.does("Read Values…", true, values_too, cx));
        }
        let age = read.at.elapsed().map(ago).unwrap_or_default();
        let says = format!("workspace {} · read {age}", name(&read.place.workspace));
        let mut all = vec![self.title(read.place.name(), says, buttons).into_any_element()];
        let listed = &read.contents.listed;
        let words = format!("{} in the state.", several(listed.addresses.len(), "object"));
        all.push(wide(words, theme.text2).into_any_element());
        let mut warns = |words: String| all.push(wide(words, theme.orange_text).into_any_element());
        if read.is_old() {
            warns("The state was written since: read it again.".to_owned());
        }
        if listed.others > 0 {
            let words = several(listed.others, "line");
            warns(format!("{words} of the list can’t be read as an address."));
        }
        match &read.without {
            Some(why) => warns(format!("Its values can’t be read. {why}")),
            None if !has_values => warns(
                "The values aren’t read: that starts providers that came with the repository."
                    .to_owned(),
            ),
            None => {}
        }
        let field = div().flex_none().px(px(12.0)).py(px(6.0)).child(self.framed(&self.find));
        all.push(field.into_any_element());
        if self.state_lines.is_empty() {
            let is_filtered = !self.find.read(cx).text().is_empty();
            let words = if is_filtered { "Nothing matches." } else { "There is nothing in it." };
            all.push(said(words, theme).into_any_element());
        }
        let count = self.state_lines.len();
        let rows = uniform_list("objects", count, cx.processor(Self::state_rows));
        all.push(rows.track_scroll(&self.scroll).flex_1().min_h_0().into_any_element());
        all
    }

    /// To where an output leads.
    fn leads(&self, output: &str, opens: &Opens, cx: &Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let (words, says) = match opens {
            Opens::Web(address) => ("Open", format!("Open {} in a browser", escaped(address))),
            Opens::Cluster(cluster) => {
                let service = cluster.service.name();
                ("Kubernetes", format!("Show this {service} cluster on the Kubernetes page"))
            }
            Opens::Database(it) => {
                let words = "without a user or a password: those are typed there";
                ("Database", format!("Open {} as a database connection, {words}", it.host))
            }
        };
        let (opens, id) = (opens.clone(), format!("{words} {output}"));
        let (selector, hovered) = (id.clone(), theme.row_hovered);
        small(theme)
            .id(SharedString::from(id))
            .debug_selector(move || selector.clone())
            .role(Role::Link)
            .aria_label(says.clone())
            .tab_index(0)
            .flex_none()
            .px(px(5.0))
            .rounded(px(4.0))
            .text_color(theme.accent_text)
            .cursor_pointer()
            .hover(move |style| style.bg(hovered))
            .tooltip(tip(says, theme))
            .child(words)
            .on_click(cx.listener(move |this, _, window, cx| this.go_to(&opens, window, cx)))
            .into_any_element()
    }

    fn state_rows(
        &mut self,
        range: std::ops::Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = self.theme;
        let row = || div().w_full().h(px(HIGH)).px(px(12.0)).flex().items_center().gap(px(8.0));
        let line = |line: &StateLine| match line {
            StateLine::Title(words) => {
                let words = small(&theme).font_weight(FontWeight::SEMIBOLD).child(words.clone());
                row().items_end().child(words).into_any_element()
            }
            StateLine::Output { name, value, is_masked, opens } => row()
                .child(div().flex_none().max_w(px(200.0)).truncate().child(name.clone()))
                .child(
                    small(&theme)
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .when(!is_masked, |it| it.font(plain()).text_color(theme.text2))
                        .child(value.clone()),
                )
                .children({
                    let there = opens.iter().filter(|it| self.around.has(it, cx));
                    there.map(|it| self.leads(name, it, cx)).collect::<Vec<_>>()
                })
                .into_any_element(),
            StateLine::Object { address, says, is_open } => {
                let (hovered, pressed) = (theme.row_hovered, address.clone());
                let selector = address.clone();
                row()
                    .id(SharedString::from(format!("object {address}")))
                    .debug_selector(move || format!("object {selector}"))
                    .role(Role::ListItem)
                    .aria_label(format!("{address} {says}"))
                    .aria_expanded(*is_open)
                    .cursor_pointer()
                    .hover(move |style| style.bg(hovered))
                    .child(div().min_w_0().truncate().child(address.clone()))
                    .child(small(&theme).flex_none().text_color(theme.orange_text).child(*says))
                    .tooltip(tip(address.clone(), &theme))
                    .on_click(cx.listener(move |this, _, _, cx| this.press_object(&pressed, cx)))
                    .into_any_element()
            }
            StateLine::Value(text) => row()
                .pl(px(28.0))
                .text_size(px(11.0))
                .font(plain())
                .text_color(theme.text2)
                .child(div().min_w_0().truncate().child(text.clone()))
                .into_any_element(),
        };
        self.state_lines[range].iter().map(line).collect()
    }
}
