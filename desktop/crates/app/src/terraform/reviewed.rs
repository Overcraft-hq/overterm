//! Terraform's section of a review: neither of the two knows the other.

use gpui::{AnyView, App};
use overterm_review::Section;
use overterm_terraform_view::{Reviewed, ReviewedRoots};
use overterm_window::ChromeTheme;

pub struct InReview(pub ReviewedRoots);

impl Section for InReview {
    fn view(&self) -> AnyView {
        self.0.view()
    }

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.apply(theme, cx);
    }

    fn look(&self, reviewed: Option<overterm_review::Reviewed>, cx: &mut App) {
        let reviewed = reviewed.map(|it| {
            let overterm_review::Reviewed { root, source, changed } = it;
            Reviewed { root, source, changed }
        });
        self.0.look(reviewed, cx);
    }
}
