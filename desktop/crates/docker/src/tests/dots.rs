//! A row's dot says its state by a shape besides its colour where the theme
//! asks (Settings ▸ Accessibility ▸ Status shapes): a check running, a cross
//! failed, a ring on its way, a plain dot stopped — and colour alone unless asked.

use overterm_settings::status_dot::Shape;
use overterm_window::StatusDotKind;

use crate::rows::Tone;

#[test]
fn each_tone_is_a_kind_of_status_dot() {
    let kinds = [Tone::Running, Tone::Waiting, Tone::Failed, Tone::Stopped].map(Tone::dot_kind);
    let expected =
        [StatusDotKind::Good, StatusDotKind::Pending, StatusDotKind::Failed, StatusDotKind::Idle];
    assert_eq!(kinds, expected);
}

#[test]
fn shapes_only_where_the_theme_asks() {
    let shape = |tone: Tone, shapes| tone.dot_kind().shape(shapes);
    assert_eq!(shape(Tone::Running, true), Shape::Symbol("checkmark.circle.fill"));
    assert_eq!(shape(Tone::Failed, true), Shape::Symbol("xmark.circle.fill"));
    assert_eq!(shape(Tone::Waiting, true), Shape::Ring);
    assert_eq!(shape(Tone::Stopped, true), Shape::Dot);
    for tone in [Tone::Running, Tone::Waiting, Tone::Failed, Tone::Stopped] {
        assert_eq!(shape(tone, false), Shape::Dot, "{tone:?}: colour alone unless asked");
    }
}
