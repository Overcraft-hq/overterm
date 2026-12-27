//! The page's left: the three lists with how much is in each, the busiest, and
//! what the computer as a whole does.

use gpui::accesskit::Role;
use gpui::{
    ClickEvent, Context, Div, FontWeight, SharedString, Stateful, div, font, prelude::*, px,
};
use overterm_activity::column::MISSING;
use overterm_activity::page::{Section, Summary, thousands};
use overterm_window::{Icon, color, icon, status, tip};

use crate::page::ActivityPage;

const WIDE: f32 = 210.0;
/// From so much of a core's time on, its bar warns.
const FULL: f64 = 0.8;
const HIGH: f32 = 22.0;
/// More bars than this have no room beside one another: each stands for
/// several cores then, by the busiest of them.
const BARS: usize = 48;

fn picture(section: Section) -> Icon {
    match section {
        Section::Processes => Icon::ACTIVITY,
        Section::Listening => Icon::BROADCAST,
        Section::LeftBehind => Icon::SHELF,
    }
}

/// Each core's part, or of several the most, in no more than `most`.
pub(crate) fn bars(cores: &[f64], most: usize) -> Vec<f64> {
    let each = cores.len().div_ceil(most.max(1)).max(1);
    cores.chunks(each).map(|it| it.iter().copied().fold(0.0, f64::max)).collect()
}

impl ActivityPage {
    pub(crate) fn side(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let summary = self.page().map(|it| &it.summary);
        let sections = Section::ALL.map(|section| {
            let exposed = summary.map_or(0, |it| it.exposed);
            let has_exposed = section == Section::Listening && exposed > 0;
            div()
                .flex()
                .flex_col()
                .child(self.section_row(section, summary, cx))
                .children(has_exposed.then(|| self.exposed_row(exposed, cx)))
        });
        let busiest = summary.map(|it| it.busiest.as_slice()).unwrap_or_default();
        let busiest = (!busiest.is_empty()).then(|| {
            let rows = busiest.iter().map(|it| (it.id(), it.name().to_owned(), it.cpu()));
            let rows: Vec<_> = rows.collect();
            div().flex().flex_col().pt(px(12.0)).child(self.caption("Busiest")).children(
                rows.into_iter().enumerate().map(|(at, (id, name, cpu))| {
                    let cpu = cpu.unwrap_or_default();
                    let shade = if cpu >= 50.0 { theme.orange_text } else { theme.text3 };
                    let says = format!("{name}, {cpu:.1} percent CPU");
                    self.pressed(("busiest", at), says, 20.0)
                        .text_size(px(11.0))
                        .text_color(theme.text2)
                        .child(div().flex_1().min_w_0().text_ellipsis_middle().child(name))
                        .child(self.number(format!("{cpu:.1}%")).text_color(shade))
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            window.focus(&this.focus, cx);
                            this.reveal(id, cx);
                        }))
                }),
            )
        });
        div()
            .id("sections")
            .flex_none()
            .w(px(WIDE))
            .h_full()
            .bg(theme.card)
            .p(px(12.0))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .overflow_y_scroll()
            .children(sections)
            .children(busiest)
            .child(div().flex_1().min_h(px(16.0)))
            .child(self.figures(summary))
    }

    fn caption(&self, words: &str) -> Div {
        div()
            .px(px(12.0))
            .pb(px(2.0))
            .text_size(px(10.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(self.theme.text3)
            .child(words.to_uppercase())
    }

    fn number(&self, words: String) -> Div {
        div()
            .flex_none()
            .font(font(overterm_fonts::TEXT))
            .text_size(px(11.0))
            .text_color(self.theme.text3)
            .child(words)
    }

    /// A row that is a button.
    fn pressed(
        &self,
        id: impl Into<gpui::ElementId>,
        says: impl Into<SharedString>,
        high: f32,
    ) -> Stateful<Div> {
        let hovered = self.theme.row_hovered;
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(says.into())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .h(px(high))
            .px(px(12.0))
            .rounded(px(6.0))
            .hover(move |style| style.bg(hovered))
    }

    fn section_row(
        &self,
        section: Section,
        summary: Option<&Summary>,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let is_shown = self.section == section;
        let count = summary.map(|it| match section {
            Section::Processes => it.shown,
            Section::Listening => it.listening,
            Section::LeftBehind => it.left_behind,
        });
        let shade = if is_shown { theme.text } else { theme.text2 };
        let title = section.title();
        let says = match count {
            Some(count) => format!("{title}, {count}"),
            None => title.to_owned(),
        };
        self.pressed(title, says, 28.0)
            .when(is_shown, |it| it.bg(theme.row_selected))
            .text_color(shade)
            .child(icon(picture(section), px(15.0), shade))
            .child(div().flex_1().min_w_0().truncate().child(title))
            .children(count.map(|it| self.number(thousands(it))))
            .tooltip(tip(format!("{title}  {}", section as usize + 1), theme))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                window.focus(&this.focus, cx);
                this.go(section, cx);
            }))
    }

    /// Those that another computer can reach.
    fn exposed_row(&self, count: usize, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let help = "Listeners bound past this computer itself, or published by a tunnel client or \
                    an ssh -R: Listening filtered to them (is:exposed). The firewall isn’t read.";
        self.pressed("exposed", format!("Reachable from the network, {count}"), 22.0)
            .pl(px(14.0))
            .text_size(px(11.0))
            .text_color(theme.orange_text)
            .child(div().flex_1().min_w_0().truncate().child("Reachable from the network"))
            .child(self.number(count.to_string()).text_color(theme.orange_text))
            .tooltip(tip(help, theme))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                window.focus(&this.focus, cx);
                this.go(Section::Listening, cx);
                this.set_filter("is:listening is:exposed", cx);
            }))
    }

    fn figures(&self, summary: Option<&Summary>) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let meters = self.shown.as_ref().and_then(|it| it.census.snapshot.meters.as_ref());
        let line = |label: &'static str, value: String, help: Option<String>, warns: bool| {
            let shade = if warns { theme.orange_text } else { theme.text2 };
            div()
                .id(label)
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_size(px(11.0))
                .child(div().flex_none().text_color(theme.text3).child(label))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .justify_end()
                        .text_color(shade)
                        .child(div().min_w_0().truncate().child(value)),
                )
                .when_some(help, |it, help| it.tooltip(tip(help, theme)))
        };
        let cores = meters.map(|it| it.cores.as_slice()).unwrap_or_default();
        let cpu = meters.and_then(|it| it.cpu());
        let drawn = bars(cores, BARS).into_iter().map(|part| {
            let shade = if part >= FULL { color(status::WAITING) } else { theme.text2 };
            let part = part.clamp(0.0, 1.0) as f32;
            div().relative().flex_1().h_full().rounded(px(1.5)).bg(theme.text3.opacity(0.25)).child(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .w_full()
                    .h(px((HIGH * part).max(1.0)))
                    .rounded(px(1.5))
                    .bg(shade),
            )
        });
        let kinds = meters.and_then(|it| it.counters.kinds);
        let said = match cpu {
            Some(cpu) => format!("{:.1}% of {} cores", cpu * 100.0, cores.len()),
            None => MISSING.to_owned(),
        };
        let words = div()
            .flex()
            .text_size(px(11.0))
            .text_color(theme.text3)
            .child(div().flex_1().child(said))
            .children(kinds.map(|(fast, saving)| div().child(format!("P {fast} · E {saving}"))));
        let figures = meters.map(|it| it.figures()).unwrap_or_default();
        let figures = figures.into_iter().map(|it| line(it.label, it.value, it.help, it.warns));
        let figures: Vec<_> = figures.collect();
        let tasks = summary.map(|it| {
            let tasks = format!(
                "{} · {} threads yours",
                thousands(it.processes),
                thousands(it.threads as usize)
            );
            line("Tasks", tasks, None, false)
        });
        // Said only while its column is there: an estimate that nobody asked for.
        let has_energy = {
            let columns = &self.part().listing.columns;
            let energy = crate::rows::Col::Process(overterm_activity::column::Column::Energy);
            (0..).map_while(|at| columns.get(at)).any(|it| it.id == energy)
        };
        let energy = summary.and_then(|it| it.energy).filter(|_| has_energy).map(|watts| {
            let help =
                "The sum of your processes’ energy, from macOS’s energy counter: an estimate";
            line("Energy", format!("{watts:.2} W yours, estimate"), Some(help.into()), false)
        });
        div()
            .id("figures")
            .role(Role::Group)
            .aria_label("The computer")
            .px(px(12.0))
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(5.0))
            .child(self.caption("CPU").px_0())
            .children((!cores.is_empty()).then(|| {
                div()
                    .flex()
                    .items_end()
                    .gap(px(2.0))
                    .h(px(HIGH))
                    .children(drawn.collect::<Vec<_>>())
            }))
            .child(words)
            .children(self.computer.iter().map(|it| self.small_chart(it)))
            .children(figures)
            .children(tasks)
            .children(energy)
    }
}
