use gpui::{Modifiers, TestAppContext, VisualTestContext};
use overterm_chart::{Level, Marker, Series, Tone, Unit, runs};
use overterm_window::Tone as Ink;

use super::*;

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod pictures;

const START: i64 = 1_800_000_000_000;
const MINUTE: i64 = 60_000;

fn theme(is_dark: bool) -> ChromeTheme {
    let (ground, text) = (Ink(0.086, 0.09, 0.102), Ink(0.922, 0.922, 0.941));
    if is_dark { ChromeTheme::of(ground, text) } else { ChromeTheme::of(Ink::WHITE, ground) }
}

/// An hour by the minute, of which a quarter wasn't measured.
fn line(name: &str, of: impl Fn(f64) -> f64) -> Series {
    let minutes = (0..=60).filter(|minute| !(20..35).contains(minute));
    let points: Vec<_> = minutes.map(|at| (START + at * MINUTE, of(at as f64))).collect();
    Series::new(name, name, runs(&points, MINUTE))
}

fn chart() -> Chart {
    let window = Time { start: START, end: START + 60 * MINUTE };
    let mut chart = Chart::new("CPU", Unit::Cores, window, MINUTE);
    chart.series = vec![
        line("app", |at| 0.3 + 0.1 * (at / 5.0).sin()),
        line("proxy", |at| 0.1 + at / 600.0),
        Series::level(Level::Limit, "limit", "limit", 0.6),
        Series::level(Level::Wanted, "request", "request", 0.25),
    ];
    chart.mark([Marker {
        id: "rollout".into(),
        at: START + 50 * MINUTE,
        tone: Tone::Change,
        title: "rev 14 at 08:50".into(),
        detail: None,
    }]);
    chart
}

/// Two charts of a page, one over the other, each 300 by 100.
struct Page(Vec<Entity<ChartView>>);

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let each = self.0.iter().map(|it| div().w(px(300.0)).h(px(100.0)).child(it.clone()));
        div().flex().flex_col().children(each)
    }
}

struct Set<'a> {
    charts: Vec<Entity<ChartView>>,
    pointer: Entity<Pointer>,
    heard: Rc<RefCell<Vec<ChartEvent>>>,
    cx: &'a mut VisualTestContext,
}

/// Bare, so that where something is can be counted out: 5 points to the minute.
fn set(cx: &mut TestAppContext) -> Set<'_> {
    let (page, cx) = cx.add_window_view(|_, cx| {
        let pointer = cx.new(|_| Pointer::default());
        let mut chart = || {
            let chart = Arc::new(self::chart());
            cx.new(|cx| {
                ChartView::new(chart, pointer.clone(), Zone::UTC, &theme(true), cx).bare().zooms()
            })
        };
        Page(vec![chart(), chart()])
    });
    let charts = page.read_with(cx, |page, _| page.0.clone());
    let pointer = charts[0].read_with(cx, |it, _| it.pointer.clone());
    let heard = Rc::new(RefCell::new(Vec::new()));
    let kept = heard.clone();
    cx.update(|_, cx| {
        cx.subscribe(&charts[0], move |_, event, _| kept.borrow_mut().push(event.clone())).detach();
    });
    cx.run_until_parked();
    Set { charts, pointer, heard, cx }
}

impl Set<'_> {
    fn drawn(&mut self, at: usize) -> usize {
        self.charts[at].read_with(self.cx, |it, cx| it.lines.read(cx).drawn.get())
    }

    fn moves(&mut self, x: f32, y: f32, button: impl Into<Option<MouseButton>>) {
        self.cx.simulate_mouse_move(point(px(x), px(y)), button, Modifiers::default());
    }

    fn minute(&mut self) -> Option<i64> {
        self.pointer.read_with(self.cx, |it, _| Some((it.moment()? - START) / MINUTE))
    }
}

#[gpui::test]
fn the_mouse_never_draws_the_lines_again(cx: &mut TestAppContext) {
    let mut set = set(cx);
    let before = [set.drawn(0), set.drawn(1)];
    assert!(before[0] > 0);
    set.moves(51.0, 50.0, None);
    assert_eq!(set.minute(), Some(10));
    // In the gap it is on what was measured nearest to it.
    set.moves(105.0, 50.0, None);
    assert_eq!(set.minute(), Some(19));
    set.moves(200.0, 150.0, None);
    assert_eq!(set.minute(), Some(40));
    let on = set.pointer.read_with(set.cx, |it, _| it.at.map(|at| at.on));
    assert_eq!(on, Some(set.charts[1].entity_id()));
    set.moves(500.0, 150.0, None);
    assert_eq!(set.minute(), None);
    assert_eq!([set.drawn(0), set.drawn(1)], before);
    // Another chart does.
    let next = Arc::new(Chart { step: 1, ..chart() });
    set.charts[0].update(set.cx, |it, cx| it.set_chart(next.clone(), cx));
    set.cx.run_until_parked();
    assert_eq!([set.drawn(0) > before[0], set.drawn(1) > before[1]], [true, false]);
    let before = set.drawn(0);
    set.charts[0].update(set.cx, |it, cx| it.set_chart(Arc::new((*next).clone()), cx));
    set.cx.run_until_parked();
    assert_eq!(set.drawn(0), before, "it is the same chart");
}

#[gpui::test]
fn a_stretch_is_dragged_over(cx: &mut TestAppContext) {
    let mut set = set(cx);
    let none = Modifiers::default();
    let from = |x: f32| point(px(x), px(50.0));
    set.cx.simulate_mouse_down(from(200.0), MouseButton::Left, none);
    set.moves(50.0, 50.0, MouseButton::Left);
    let chosen = set.pointer.read_with(set.cx, |it, _| it.chosen);
    assert_eq!(chosen, Some((START + 40 * MINUTE, START + 10 * MINUTE)));
    set.cx.simulate_mouse_up(from(50.0), MouseButton::Left, none);
    let zoomed = Time { start: START + 10 * MINUTE, end: START + 40 * MINUTE };
    assert_eq!(set.heard.take(), [ChartEvent::Zoom(zoomed)]);
    // A press is no stretch.
    set.cx.simulate_click(from(100.0), none);
    assert_eq!(set.heard.take(), []);
    // Let go where nobody heard of it.
    set.cx.simulate_mouse_down(from(200.0), MouseButton::Left, none);
    set.moves(60.0, 50.0, None);
    assert_eq!(set.pointer.read_with(set.cx, |it, _| it.chosen), None);
}

#[gpui::test]
fn a_marker_is_pressed_at_its_foot(cx: &mut TestAppContext) {
    let set = set(cx);
    let (none, alt) = (Modifiers::default(), Modifiers { alt: true, ..Modifiers::default() });
    let foot = point(px(251.0), px(96.0));
    set.cx.simulate_click(foot, none);
    set.cx.simulate_click(foot, alt);
    set.cx.simulate_click(point(px(251.0), px(40.0)), none);
    let marker = |is_around| ChartEvent::Marker { id: "rollout".into(), at: foot, is_around };
    assert_eq!(set.heard.take(), [marker(false), marker(true)]);
}

#[gpui::test]
fn the_legend_shows_one_or_all(cx: &mut TestAppContext) {
    let set = set(cx);
    let view = &set.charts[0];
    let hidden = |cx: &mut VisualTestContext| -> Vec<String> {
        view.read_with(cx, |it, _| it.hidden().series.into_iter().collect())
    };
    let press = |id: &str, is_one_more, cx: &mut VisualTestContext| {
        view.update(cx, |it, cx| it.press(id, is_one_more, cx));
    };
    press("app", false, set.cx);
    assert_eq!(hidden(set.cx), ["proxy"]);
    // The last one stays.
    press("app", true, set.cx);
    assert_eq!(hidden(set.cx), ["proxy"]);
    press("app", false, set.cx);
    assert_eq!(hidden(set.cx), [""; 0]);
    press("app", true, set.cx);
    assert_eq!(hidden(set.cx), ["app"]);
    // It stays so when newer numbers come, and what is off by itself is off.
    let mut next = chart();
    next.series.push(Series { is_off: true, ..line("rss", |_| 1.0) });
    view.update(set.cx, |it, cx| it.set_chart(Arc::new(next), cx));
    assert_eq!(hidden(set.cx), ["app", "rss"]);
}

#[test]
fn a_length_is_said_as_people_do() {
    let said = [15, 60, 90, 1_440, 1_500, 10_080].map(|minutes| length(minutes * MINUTE));
    assert_eq!(said, ["15m", "1h", "1h 30m", "1d", "1d 1h", "7d"]);
    assert_eq!(length(i64::MIN), "0m");
}
