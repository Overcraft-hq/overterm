//! An image's Vulnerabilities tab (`v`): what Docker Scout does and what it
//! sends, until Scan is pressed; then its progress, and what it found — by
//! severity, worst first, filtered as the page last filtered it. It reads
//! only what the app's scans hold: nothing runs because it shows.

use std::collections::HashSet;

use gpui::accesskit::Role;
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, Entity, FontWeight, Hsla, MouseButton,
    MouseDownEvent, SharedString, Window, div, prelude::*, px,
};
use jiff::Timestamp;
use overterm_docker::image_reference::ImageReference;
use overterm_docker::models::ImageSummary;
use overterm_docker::scans::State;
use overterm_docker::scout::{self, Failure, Finding, Report, Severity};
use overterm_field::{Field, FieldEvent};
use overterm_resource_list::words;
use overterm_window::{ChromeTheme, Entry, Icon, MenuItem, color, push, status, tip};

use crate::page::DockerPage;
use crate::panel::Typed;

/// How the tab is looked at: kept while the page lives, one for every image.
pub struct Scout {
    pub filter: scout::Filter,
    /// The filter's words: a CVE or a package.
    pub find: Entity<Field>,
    /// The findings opened on their advisory's words, by id.
    pub expanded: HashSet<String>,
}

impl Scout {
    pub fn new(cx: &mut Context<DockerPage>) -> Self {
        Self {
            filter: scout::Filter::default(),
            find: cx.new(|cx| Field::new("CVE or package", cx)),
            expanded: HashSet::new(),
        }
    }
}

/// A severity's colour: red, orange, yellow, then the theme's quieter text.
pub fn severity_color(severity: Severity, theme: &ChromeTheme) -> Hsla {
    match severity {
        Severity::Critical => color(status::FAILED),
        Severity::High => color(status::WAITING),
        Severity::Medium => color(status::SIGNAL),
        Severity::Low => theme.text2,
        Severity::Unspecified => theme.text3,
    }
}

/// `0:07`, `12:30`.
pub fn elapsed(seconds: i64) -> String {
    let whole = seconds.max(0);
    format!("{}:{:02}", whole / 60, whole % 60)
}

/// `just now`, `3 min ago`, `2 h ago`.
pub fn ago(at: Timestamp) -> String {
    let seconds = Timestamp::now().as_second() - at.as_second();
    match seconds {
        ..60 => "just now".into(),
        60..3_600 => format!("{} min ago", seconds / 60),
        3_600..86_400 => format!("{} h ago", seconds / 3_600),
        _ => format!("{} d ago", seconds / 86_400),
    }
}

fn dot(ink: Hsla) -> Div {
    div().flex_none().size(px(7.0)).rounded(px(4.0)).bg(ink)
}

/// The page, with the tab of what is wrong with the image that another page names. Nothing
/// is scanned before the person presses it there.
pub fn show_image(name: String, digest: Option<String>, window: &mut Window, cx: &mut App) {
    crate::panel::on_page(window, cx, move |page, window, cx| {
        page.go(crate::rows::Section::Images, window, cx);
        page.wanted_image = Some((name, digest));
        page.find_wanted(cx);
    });
}

impl DockerPage {
    /// Opens the image that another page asked for, once the images are read.
    pub(crate) fn find_wanted(&mut self, cx: &mut Context<Self>) {
        if self.section != crate::rows::Section::Images {
            self.wanted_image = None;
        }
        let Some((name, digest)) = &self.wanted_image else { return };
        let snapshot = &self.hub.read(cx).snapshot;
        if snapshot.images.is_empty() {
            return;
        }
        let same = |it: &str| {
            let key = |it: &str| ImageReference::parse(it).and_then(|it| it.key());
            it == name || key(it).is_some_and(|its| Some(its) == key(name))
        };
        // What the cluster ran, before what is called the same here.
        let is_it = |it: &&ImageSummary| {
            let mut digests = it.repo_digests.iter().flatten();
            digest.as_ref().is_some_and(|wanted| digests.any(|it| it.ends_with(&**wanted)))
        };
        let images = &snapshot.images;
        let found = images.iter().find(is_it);
        let found = found.or_else(|| images.iter().find(|it| it.tags().iter().any(|it| same(it))));
        let (found, name) = (found.map(|it| it.id.clone()), name.clone());
        self.wanted_image = None;
        match found {
            Some(id) => {
                self.open_detail(crate::rows::Name::Image(id), cx);
                self.set_tab(crate::page::Tab::Vulnerabilities, cx);
            }
            None => self.refuse(format!("{name} isn't on this engine: pull it first."), cx),
        }
    }

    /// Scan for Vulnerabilities: the image's tab, and Scout asked of it by its
    /// name — pressed, never by itself.
    pub fn scan_image(&mut self, image: &ImageSummary, cx: &mut Context<Self>) {
        let Some(name) = image.tags().into_iter().next() else {
            return self.refuse("Scout scans an image by its name; this one has none.", cx);
        };
        self.open_detail(crate::rows::Name::Image(image.id.clone()), cx);
        self.set_tab(crate::page::Tab::Vulnerabilities, cx);
        let _ = name;
        self.run_scan(image, cx);
    }

    /// Scout asked of the image, its tab left as it is.
    pub fn run_scan(&mut self, image: &ImageSummary, cx: &mut Context<Self>) {
        let Some(name) = image.tags().into_iter().next() else { return };
        let id = image.id.clone();
        self.hub.update(cx, |it, cx| it.scan(&id, &name, cx));
    }

    /// Docker Scout on an image, in a terminal tab: it signs in, sends the
    /// image's packages to Docker's service and prints as it goes.
    pub fn scout_in_a_tab(
        &mut self,
        verb: &str,
        image: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let endpoint = self.hub.read(cx).snapshot.endpoint.clone();
        let line = overterm_docker::commands::scout(verb, image, endpoint.as_ref());
        self.type_line(Typed { line, folder: None }, window, cx);
    }

    pub(crate) fn scout_find_said(
        &mut self,
        field: &Entity<Field>,
        event: &FieldEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            FieldEvent::Changed => {
                self.scout.filter.text = field.read(cx).text().to_owned();
                cx.notify();
            }
            FieldEvent::Entered(_) => window.focus(&self.focus, cx),
            FieldEvent::Escaped => {
                if field.read(cx).text().is_empty() {
                    window.focus(&self.focus, cx);
                } else {
                    field.update(cx, |it, cx| it.set_text("", cx));
                }
            }
            FieldEvent::Copied(_) | FieldEvent::Pasted => {
                let _ = self.window.update(cx, |it, cx| it.field_said(field, event, cx));
            }
        }
    }

    /// The tab as drawn for `image`.
    pub fn scout_tab(&self, image: &ImageSummary, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let hub = self.hub.read(cx);
        let body = match (image.tags().into_iter().next(), hub.scans.of(&image.id)) {
            (None, _) => padded().child(note(
                "Scout scans an image by its name; this one has none — tag it first.",
                &theme,
            )),
            (Some(name), Some(scan)) => match &scan.state {
                State::Scanning { since, progress } => {
                    self.scanning(&name, *since, progress.as_deref(), image, cx)
                }
                State::Done { report, at } => {
                    return self.scanned(report, *at, &name, image, cx);
                }
                State::Failed { failure, .. } => self.scan_failed(failure, &name, image, cx),
            },
            (Some(name), None) if hub.has_scout() => self.scout_intro(&name, image, cx),
            (Some(_), None) => padded().child(problem(&Failure::NotInstalled.message(), &theme)),
        };
        div()
            .id("scout")
            .debug_selector(|| "docker.scout".into())
            .size_full()
            .overflow_y_scroll()
            .child(body)
            .into_any_element()
    }

    fn scan_button(
        &self,
        label: &'static str,
        image: &ImageSummary,
        cx: &Context<Self>,
    ) -> AnyElement {
        let image = image.clone();
        push(label, false, &self.theme)
            .debug_selector(move || {
                format!("docker.scout.{}", label.to_lowercase().replace(' ', "-"))
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.scan_image(&image, cx)))
            .into_any_element()
    }

    fn in_a_tab(&self, label: &'static str, name: &str, cx: &Context<Self>) -> AnyElement {
        let name = name.to_owned();
        push(label, false, &self.theme)
            .tooltip(tip(format!("docker scout cves {name}, in a terminal tab"), &self.theme))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.scout_in_a_tab("cves", &name, window, cx);
            }))
            .into_any_element()
    }

    fn scout_intro(&self, name: &str, image: &ImageSummary, cx: &Context<Self>) -> Div {
        let theme = self.theme;
        // Scan is no default button: a scan sends the packages away — it
        // takes a press of its own, never Return out of habit.
        padded()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(overterm_window::icon(Icon::LOCK, px(18.0), theme.text3))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("Docker Scout")),
            )
            .child(note(
                format!(
                    "Scout matches the packages in {name} against known vulnerabilities: each CVE, the package it is in, the version here and the one that fixes it."
                ),
                &theme,
            ))
            .child(div().text_color(theme.text2).child(
                "A scan sends the image's list of packages to Docker's service, signed in as you. That is why it runs only when you press Scan.",
            ))
            .child(
                div()
                    .flex()
                    .gap(px(8.0))
                    .pt(px(4.0))
                    .child(self.scan_button("Scan", image, cx))
                    .child(self.in_a_tab("In a Tab", name, cx)),
            )
    }

    fn scanning(
        &self,
        name: &str,
        since: Timestamp,
        progress: Option<&str>,
        image: &ImageSummary,
        cx: &Context<Self>,
    ) -> Div {
        let theme = self.theme;
        let seconds = Timestamp::now().as_second() - since.as_second();
        let id = image.id.clone();
        let cancel = push("Cancel", false, &theme)
            .debug_selector(|| "docker.scout.cancel".into())
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                let id = id.clone();
                this.hub.update(cx, |it, cx| it.cancel_scan(&id, cx));
            }));
        padded()
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .child(format!("Scanning {name} — {}", elapsed(seconds))),
            )
            .child(
                div()
                    .debug_selector(|| "docker.scout.progress".into())
                    .font_family(overterm_fonts::TEXT)
                    .text_size(px(11.0))
                    .text_color(theme.text2)
                    .child(progress.unwrap_or("Starting Docker Scout…").to_owned()),
            )
            .child(div().flex().child(cancel))
    }

    fn scan_failed(
        &self,
        failure: &Failure,
        name: &str,
        image: &ImageSummary,
        cx: &Context<Self>,
    ) -> Div {
        let theme = self.theme;
        let mut buttons = div().flex().gap(px(8.0));
        if *failure == Failure::SignedOut {
            let endpoint = self.hub.read(cx).snapshot.endpoint.clone();
            let sign_in = push("Sign In in a Tab", false, &theme)
                .debug_selector(|| "docker.scout.signin".into())
                .tooltip(tip("docker login, in a terminal tab", &theme))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    let prefix = overterm_docker::commands::prefix(endpoint.as_ref());
                    this.type_line(
                        Typed { line: format!("{prefix}docker login"), folder: None },
                        window,
                        cx,
                    );
                }));
            buttons = buttons.child(sign_in).child(self.scan_button("Scan Again", image, cx));
        } else {
            buttons = buttons
                .child(self.scan_button("Scan Again", image, cx))
                .child(self.in_a_tab("Run in a Tab", name, cx));
        }
        padded().child(problem(&failure.message(), &theme)).child(buttons)
    }

    fn scanned(
        &self,
        report: &Report,
        at: Timestamp,
        name: &str,
        image: &ImageSummary,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        let groups = self.scout.filter.groups(&report.findings);
        let shown: Vec<Finding> = groups.iter().flat_map(|it| it.findings.clone()).collect();
        let chips = div().flex().flex_wrap().gap(px(6.0)).children(Severity::ALL.map(|severity| {
            let count = report.count(severity);
            let is_on = self.scout.filter.severities.contains(&severity);
            let lit = is_on && count > 0;
            let help = if is_on { "Hide" } else { "Show" };
            div()
                .id(SharedString::from(format!("severity {}", severity.title())))
                .debug_selector(move || format!("docker.scout.severity.{}", severity.title()))
                .role(Role::Button)
                .aria_selected(is_on)
                .flex()
                .items_center()
                .gap(px(4.0))
                .h(px(22.0))
                .px(px(8.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(theme.border)
                .when(lit, |it| it.bg(theme.row_hovered))
                .opacity(if lit { 1.0 } else { 0.45 })
                .child(dot(severity_color(severity, &theme)))
                .child(div().text_color(theme.text2).child(severity.title()))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(count.to_string()))
                .tooltip(tip(format!("{help} {}", severity.title().to_lowercase()), &theme))
                .when(count > 0, |it| {
                    it.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        let severities = &mut this.scout.filter.severities;
                        if !severities.remove(&severity) {
                            severities.insert(severity);
                        }
                        cx.notify();
                    }))
                })
        }));
        let fixable = self.scout.filter.fixable_only;
        let fixable = words(
            "fixable only",
            if fixable { "☑ Fixable only" } else { "☐ Fixable only" },
            "Only what a newer version fixes",
            &theme,
        )
        .debug_selector(|| "docker.scout.fixable".into())
        .aria_selected(fixable)
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            this.scout.filter.fixable_only = !this.scout.filter.fixable_only;
            cx.notify();
        }));
        let find = overterm_resource_list::filter_box(&self.scout.find, Icon::SEARCH, &theme)
            .debug_selector(|| "docker.scout.filter".into())
            .flex_1();
        let again = self.scan_button("Scan Again", image, cx);
        let (copied, name) = (report.lines(&shown, usize::MAX, None), name.to_owned());
        let more = push("More", false, &theme)
            .debug_selector(|| "docker.scout.more".into())
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                let page = cx.weak_entity();
                let (copied, name) = (copied.clone(), name.clone());
                let copy = MenuItem::new("Copy the List", {
                    let page = page.clone();
                    move |_, cx| {
                        let copied = copied.clone();
                        let _ = page.update(cx, |it, cx| {
                            let _ = it.window.update(cx, |it, cx| it.copy(copied, cx));
                        });
                    }
                });
                let tab = MenuItem::new("Vulnerabilities in a Tab", move |window, cx| {
                    let _ = page.update(cx, |it, cx| it.scout_in_a_tab("cves", &name, window, cx));
                });
                let entries: Vec<Entry> = vec![copy.into(), tab.into()];
                let at = event.position();
                let _ = this.window.update(cx, |it, cx| it.open_menu(entries, at, window, cx));
            }));
        let said = format!("scanned {} · {}", ago(at), report.sentence());
        let version = report
            .scout_version
            .as_ref()
            .map_or_else(|| "Docker Scout".to_owned(), |it| format!("Docker Scout {it}"));
        let toolbar = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .p(px(12.0))
            .border_b_1()
            .border_color(theme.border)
            .child(chips)
            .child(div().flex().items_center().gap(px(8.0)).child(fixable).child(find))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("scanned")
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(11.0))
                            .text_color(theme.text3)
                            .child(said)
                            .tooltip(tip(version, &theme)),
                    )
                    .child(again)
                    .child(more),
            );
        let list = if report.findings.is_empty() {
            let packages = report
                .packages_indexed
                .map(|it| format!(" in its {it} packages"))
                .unwrap_or_default();
            padded()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(overterm_window::icon(Icon::DONE, px(16.0), color(status::DONE)))
                        .child(format!("No known vulnerabilities{packages}")),
                )
                .into_any_element()
        } else if groups.is_empty() {
            let all = push("Show All", false, &theme).on_click(cx.listener(
                |this, _: &ClickEvent, _, cx| {
                    this.scout.filter = scout::Filter::default();
                    this.scout.find.update(cx, |it, cx| it.set_text("", cx));
                    cx.notify();
                },
            ));
            padded()
                .child(note("Nothing matches.", &theme))
                .child(div().flex().child(all))
                .into_any_element()
        } else {
            let mut list =
                div().id("findings").debug_selector(|| "docker.scout.list".into()).role(Role::List);
            for group in &groups {
                list = list.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .h(px(24.0))
                        .px(px(12.0))
                        .bg(theme.term)
                        .child(dot(severity_color(group.severity, &theme)))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text3)
                                .child(format!(
                                    "{} · {}",
                                    group.severity.title().to_uppercase(),
                                    group.findings.len()
                                )),
                        ),
                );
                list = list.children(group.findings.iter().map(|it| self.finding(it, cx)));
            }
            if report.dropped > 0 {
                list = list.child(
                    div()
                        .p(px(12.0))
                        .text_size(px(11.0))
                        .text_color(theme.text3)
                        .child(format!("… and {} more Scout listed, left out", report.dropped)),
                );
            }
            list.into_any_element()
        };
        div()
            .id("scout")
            .debug_selector(|| "docker.scout".into())
            .size_full()
            .flex()
            .flex_col()
            .child(toolbar)
            .child(div().id("scout list").flex_1().min_h_0().overflow_y_scroll().child(list))
            .into_any_element()
    }

    /// One vulnerability in one package: its id (the advisory a click away),
    /// Scout's score, the package, the version here and the fix. A click
    /// opens the advisory's words.
    fn finding(&self, finding: &Finding, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme;
        let id = finding.id();
        let is_open = self.scout.expanded.contains(&id);
        let small = |text: String, ink: Hsla| {
            div().min_w_0().truncate().text_size(px(11.0)).text_color(ink).child(text)
        };
        let mut package = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .pl(px(12.0))
            .child(small(finding.package.display_name(), theme.text));
        if let Some(version) = &finding.package.version {
            package = package.child(small(version.clone(), theme.text2));
        }
        package = package.child(match &finding.fixed_in {
            Some(fixed) => small(format!("→ fixed in {fixed}"), theme.green_text),
            None => small("no fix yet".into(), theme.text3),
        });
        package = package.child(div().flex_1());
        if let Some(kind) = &finding.package.kind {
            package = package.child(small(kind.clone(), theme.text3));
        }
        let advisory = finding.advisory.clone();
        let mut head = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(dot(severity_color(finding.severity, &theme)))
            .child(
                div()
                    .font_family(overterm_fonts::TEXT)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if advisory.is_some() { theme.accent } else { theme.text })
                    .child(finding.vulnerability.clone()),
            )
            .child(div().flex_1());
        if let Some(score) = finding.score.filter(|_| finding.severity != Severity::Unspecified) {
            head = head.child(small(scout::score_text(score), theme.text2));
        }
        let mut row = div()
            .id(SharedString::from(format!("finding {id}")))
            .debug_selector({
                let vulnerability = finding.vulnerability.clone();
                move || format!("docker.scout.row.{vulnerability}")
            })
            .role(Role::ListItem)
            .flex()
            .flex_col()
            .gap(px(4.0))
            .px(px(12.0))
            .py(px(6.0))
            .when(is_open, |it| it.bg(theme.row_hovered.opacity(0.6)))
            .child(head)
            .child(package);
        if is_open {
            let mut words = div().flex().flex_col().gap(px(4.0)).pl(px(12.0)).pt(px(2.0));
            if let Some(summary) = &finding.summary {
                words = words.child(
                    div().text_size(px(11.0)).text_color(theme.text2).child(summary.clone()),
                );
            }
            let facts: Vec<String> = [
                finding.affected.as_ref().map(|it| format!("affected {it}")),
                finding.epss.map(|it| format!("EPSS {:.2}%", it * 100.0)),
            ]
            .into_iter()
            .flatten()
            .collect();
            if !facts.is_empty() {
                words = words.child(small(facts.join(" · "), theme.text3));
            }
            row = row.child(words);
        }
        let (toggled, menu) = (id.clone(), self.finding_menu(finding, cx));
        row.on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                let entries = menu.clone();
                let at = event.position;
                let _ = this.window.update(cx, |it, cx| it.open_menu(entries, at, window, cx));
            }),
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            if !this.scout.expanded.remove(&toggled) {
                this.scout.expanded.insert(toggled.clone());
            }
            cx.notify();
        }))
        .into_any_element()
    }

    fn finding_menu(&self, finding: &Finding, cx: &Context<Self>) -> Vec<Entry> {
        let page = cx.weak_entity();
        let copy = |label: &'static str, text: String| -> Entry {
            let page = page.clone();
            MenuItem::new(label, move |_, cx| {
                let text = text.clone();
                let _ = page.update(cx, |it, cx| {
                    let _ = it.window.update(cx, |it, cx| it.copy(text, cx));
                });
            })
            .into()
        };
        let mut entries = Vec::new();
        if let Some(advisory) = finding.advisory.clone() {
            entries
                .push(MenuItem::new("Open Advisory", move |_, cx| cx.open_url(&advisory)).into());
        }
        entries.push(copy("Copy ID", finding.vulnerability.clone()));
        entries.push(copy("Copy Package", finding.package.reference()));
        if let Some(fixed) = &finding.fixed_in {
            entries.push(copy("Copy Fixed Version", fixed.clone()));
        }
        entries
    }
}

fn padded() -> Div {
    div().flex().flex_col().gap(px(8.0)).p(px(16.0))
}

fn note(text: impl Into<SharedString>, theme: &ChromeTheme) -> Div {
    div().text_color(theme.text).child(text.into())
}

fn problem(message: &str, theme: &ChromeTheme) -> gpui::Stateful<Div> {
    let failed = color(status::FAILED);
    div()
        .id("scout problem")
        .debug_selector(|| "docker.scout.problem".into())
        .role(Role::Alert)
        .p(px(12.0))
        .rounded(px(8.0))
        .bg(failed.opacity(0.12))
        .child(div().text_color(theme.text).child(message.to_owned()))
}
