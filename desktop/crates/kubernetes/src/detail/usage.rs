//! What a pod uses, on its Overview: each container against what it asked for, and the
//! last while as two small lines. Asked for only while that shows.

use std::time::Duration;

use gpui::{Bounds, Context, Div, Hsla, PathBuilder, Pixels, canvas, div, point, prelude::*, px};
use overterm_kube_detail::tab::Tab;
use overterm_kube_metrics::asked::Shown as Sampled;
use overterm_kube_metrics::objects::containers;
use overterm_kube_metrics::polls::Sample;
use overterm_kube_metrics::ring::{Key, PodKey, Point};
use overterm_kube_metrics::shares::{Line, lines};
use overterm_window::{ChromeTheme, color, push, status};

use super::view::caption;
use crate::page::Page;

const NEAR: &str = "Within a tenth of its memory limit: past it, the container is OOMKilled.";

/// What came of it.
#[derive(Clone, Debug, PartialEq)]
pub enum Uses {
    Read(Vec<Line>, Vec<Vec<Point>>),
    /// Why there is nothing, and whether asking again may help.
    Not(String, bool),
}

impl Page {
    /// The pod whose use the Overview says.
    pub(super) fn pod_measured(&self) -> Option<PodKey> {
        if !self.is_shown || self.tab != Tab::Overview || self.wants_no_numbers() {
            return None;
        }
        let place = &self.opened_detail()?.place;
        let namespace = place.namespace.as_deref().filter(|_| place.is_pod())?;
        Some(PodKey::new(namespace, &place.name))
    }

    pub fn pod_uses(&self, cx: &gpui::App) -> Option<Uses> {
        let key = self.pod_measured()?;
        let looks = self.looks.as_ref()?;
        let numbers = looks.numbers.read(cx);
        let object = self.opened_detail()?.kept.read(|it| {
            let object = it.object()?;
            containers(&serde_json::to_vec(object.json()).ok()?).ok()
        })?;
        let now = numbers.polls().now();
        numbers.polls().read(|polls| {
            if let Some(why) = polls.stopped() {
                return Some(Uses::Not(why.into(), true));
            }
            let shown = Sampled::Pod(key.clone());
            let reading = polls.readings(&shown).into_iter().next()?;
            let pod = match &reading.sample {
                Some(Sample::Pods(pods)) => pods.values().next(),
                _ => None,
            };
            if let Some(pod) = pod {
                let runs = polls.ring().runs(&Key::Pod(key), now);
                return Some(Uses::Read(lines(&object, pod), runs));
            }
            if let Some(why) = &reading.refusal {
                return Some(Uses::Not(why.clone(), true));
            }
            let why = reading.problem.as_ref()?;
            Some(Uses::Not(format!("Usage couldn't be read: {why}"), false))
        })
    }

    pub(super) fn usage_drawn(&self, cx: &mut Context<Self>) -> Option<Div> {
        let theme = &self.theme;
        let quiet = |words: String| div().text_size(px(11.0)).text_color(theme.text3).child(words);
        let all = div().flex_none().flex().flex_col().gap(px(6.0)).child(caption("Usage", theme));
        let (lines, runs) = match self.pod_uses(cx)? {
            Uses::Read(lines, runs) => (lines, runs),
            Uses::Not(why, has_button) => {
                let again = has_button.then(|| {
                    push("Try Again", false, theme).h(px(22.0)).on_click(cx.listener(
                        |this, _, _, cx| {
                            let Some(looks) = &this.looks else { return };
                            looks.numbers.update(cx, |it, cx| it.retry(cx));
                        },
                    ))
                });
                let row = div().flex().items_center().gap(px(8.0));
                return Some(all.child(row.child(quiet(why).flex_1().min_w_0()).children(again)));
            }
        };
        let near = color(status::FAILED);
        let rows = lines.into_iter().map(|it| {
            let small = div().text_size(px(12.0)).font_family(overterm_fonts::TEXT);
            let words = small
                .flex_1()
                .min_w_0()
                .child(format!("cpu {}", it.cpu))
                .child(
                    div()
                        .when(it.is_near_limit, |it| it.text_color(near))
                        .child(format!("memory {}", it.memory)),
                )
                .children(it.is_near_limit.then(|| quiet(NEAR.into())));
            let name = quiet(it.container).flex_none().w(px(128.0)).truncate();
            div().flex().gap(px(8.0)).child(name).child(words)
        });
        let rows: Vec<_> = rows.collect();
        let spans = || Some((runs.first()?.first()?.at, runs.last()?.last()?.at));
        let lines = spans().filter(|(from, to)| from < to).map(|(from, to)| {
            let line = |title: &str, of: fn(&Point) -> f64| {
                let small = div().flex().items_center().gap(px(6.0)).child(quiet(title.into()));
                small.child(spark(&runs, (from, to), of, theme))
            };
            let while_seen = Duration::from_millis((to - from).unsigned_abs()).as_secs();
            let while_seen = overterm_kube_rows::time::said(while_seen as i64);
            let words = format!("The pod's total over the last {while_seen}, sampled while shown");
            let both = div().flex().gap(px(16.0));
            let both = both.child(line("cpu", |it| it.usage.cpu));
            let both = both.child(line("memory", |it| it.usage.memory));
            div().flex().flex_col().gap(px(4.0)).child(both).child(quiet(words))
        });
        Some(all.children(rows).children(lines))
    }
}

/// From nought to the highest of it; where nobody looked is no line.
fn spark(
    runs: &[Vec<Point>],
    (from, to): (i64, i64),
    of: fn(&Point) -> f64,
    theme: &ChromeTheme,
) -> impl IntoElement + use<> {
    let top = runs.iter().flatten().map(of).fold(f64::MIN_POSITIVE, f64::max);
    let place = |it: &Point| [(it.at - from) as f64 / (to - from) as f64, 1.0 - of(it) / top];
    let runs: Vec<Vec<_>> = runs.iter().map(|run| run.iter().map(place).collect()).collect();
    let ink: Hsla = theme.accent_text;
    let paint = move |bounds: Bounds<Pixels>, window: &mut gpui::Window| {
        for run in runs.iter().filter(|it| it.len() > 1) {
            let mut path = PathBuilder::stroke(px(1.25));
            for (at, [x, y]) in run.iter().enumerate() {
                let to = point(
                    bounds.left() + bounds.size.width * *x as f32,
                    bounds.top() + bounds.size.height * *y as f32,
                );
                if at == 0 { path.move_to(to) } else { path.line_to(to) }
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, ink);
            }
        }
    };
    canvas(|_, _, _| (), move |bounds, (), window, _| paint(bounds, window))
        .w(px(120.0))
        .h(px(18.0))
}
