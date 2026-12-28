//! The page's left: the sections, and how full the disk is that the home is on.

use gpui::accesskit::Role;
use gpui::{ClickEvent, Context, div, prelude::*, px, relative};
use overterm_disk::space::{Level, Volume};
use overterm_disk::system::Os;
use overterm_disk::text;
use overterm_layout::Symbol;
use overterm_resource_list::{caption, side_number, side_row};
use overterm_window::{Icon, icon, tip};

use crate::page::DiskPage;
use crate::rows::Section;

const WIDE: f32 = 210.0;

fn picture(section: Section) -> Icon {
    match section {
        Section::Checkouts => Icon::BRANCH,
        Section::Tools => Icon::SHELF,
        Section::Folders => Icon::FOLDER,
        Section::Volume => Icon::DISK,
        Section::Agents => Symbol::Spark.into(),
        Section::Grew => Icon::BACK_IN_TIME,
    }
}

impl DiskPage {
    pub(crate) fn side(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let sections = Section::ALL.map(|section| self.section_row(section, cx));
        div()
            .id("sections")
            .flex_none()
            .w(px(WIDE))
            .h_full()
            .bg(self.theme.card)
            .p(px(12.0))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .overflow_y_scroll()
            .child(caption("Disk", &self.theme))
            .children(sections)
            .child(div().flex_1().min_h(px(16.0)))
            .children(self.reads.guard.volumes().first().map(|it| self.volume(it)))
    }

    fn section_row(&self, section: Section, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let is_shown = self.section == section;
        let shade = if is_shown { theme.text } else { theme.text2 };
        let (title, sign) = (section.title(), (section as usize + 1).to_string());
        let help = format!("{title}  {sign}");
        side_row(title, title, 28.0, theme)
            .when(is_shown, |it| it.bg(theme.row_selected))
            .text_color(shade)
            .child(icon(picture(section), px(15.0), shade))
            .child(div().flex_1().min_w_0().truncate().child(title))
            .child(side_number(sign, theme))
            .tooltip(tip(help, theme))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                window.focus(&this.focus, cx);
                this.go(section, cx);
            }))
    }

    fn volume(&self, volume: &Volume) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let line = self.reads.guard.line();
        let level = line.map_or(Level::Enough, |it| it.level(volume.space.available));
        let is_low = level != Level::Enough;
        let title = match Os::HERE {
            Os::Mac => "This Mac’s disk",
            _ => "This computer’s disk",
        };
        let share = volume.space.used_share().clamp(0.0, 1.0) as f32;
        let filled = if is_low { theme.orange_text } else { theme.text2 };
        let bar = div().h(px(6.0)).w_full().rounded(px(3.0)).bg(theme.text3.opacity(0.25));
        let full = div().h_full().w(relative(share)).rounded(px(3.0)).bg(filled);
        let said = volume.space.said();
        let used = text::size(volume.space.used());
        let help = format!("{used} of {} used", text::size(volume.space.total));
        div()
            .id("volume")
            .role(Role::Group)
            .aria_label(format!("{title}: {said}"))
            .px(px(12.0))
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(5.0))
            .text_size(px(11.0))
            .child(div().text_color(theme.text3).child(title))
            .child(bar.child(full))
            .child(
                div().text_color(if is_low { theme.orange_text } else { theme.text2 }).child(said),
            )
            .tooltip(tip(help, theme))
    }
}
