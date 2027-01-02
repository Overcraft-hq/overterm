//! What is pressed here and done on the page, which is the one that asks: this panel changes
//! nothing by itself.

use gpui::{AnyElement, Context as Cx, Window, div, prelude::*, px};
use overterm_kube::change::READ_ONLY;
use overterm_kube::tab::chart::Chart;
use overterm_kube_gitops::checkout::deploys::{Goes, Line};
use overterm_kube_gitops::object::{Key, Role, Tool};
use overterm_kube_gitops::section::Of;
use overterm_window::tip;

use super::Rail;
use crate::charting::Charting;
use crate::going::{Going, To};
use crate::page::Page;
use crate::panel::KUBERNETES;
use crate::view::greyed;

const DIFFS: &str = "What the checkout's chart would change of the release: rendered here by \
                     helm with the release's values, masked";
const UPGRADES: &str = "The same diff, then helm upgrade in a tab: asked first";

impl Rail {
    /// Opens the page at a place, and has it do something there.
    fn sends(
        &self,
        to: To,
        does: impl FnOnce(&mut Page, &mut Window, &mut Cx<Page>) + 'static,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) {
        let Some(looks) = &self.looks else { return };
        let (context, namespace) = (looks.binding.context.clone(), looks.binding.namespace.clone());
        let going = Going { context, namespace, to };
        let (workspace, page) = (self.workspace.clone(), self.page.clone());
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.show_page(KUBERNETES.id, window, cx));
            page.update(cx, |it, cx| it.go_and(going, window, cx, does));
        });
    }

    fn compares_chart(&mut self, upgrades: bool, window: &mut Window, cx: &mut Cx<Self>) {
        self.says = None;
        let Some((looks, place)) = self.looks.as_ref().zip(self.checkout()) else { return };
        let Some(release) = looks.binding.release.clone() else { return };
        let Some(folder) = place.manifests.chart_of(&release) else {
            self.says = Some(format!(
                "No chart for {release} in the checkout: a Chart.yaml named {release}, or a \
                 single one."
            ));
            return cx.notify();
        };
        // As git writes it, with `/`.
        let folder = folder.split('/').filter(|it| !it.is_empty());
        let folder = folder.fold(place.checkout.root.clone(), |at, part| at.join(part));
        let chart = Chart { folder, namespace: looks.binding.namespace.clone(), release };
        let it = Charting { chart, upgrades };
        self.sends(
            To::Helm,
            move |page, window, cx| page.compares_chart(it, window, cx),
            window,
            cx,
        );
    }

    /// The release that the checkout is bound to, against the checkout's chart.
    pub(super) fn of_release(&self, cx: &mut Cx<Self>) -> Option<AnyElement> {
        let looks = self.looks.as_ref()?;
        let release = looks.binding.release.as_ref()?;
        let diffs = |this: &mut Self, window: &mut Window, cx: &mut Cx<Self>| {
            this.compares_chart(false, window, cx);
        };
        let diffs = self.pressed("diff chart", "Diff Chart with Release", false, diffs, cx);
        let words = "Upgrade in a Tab…";
        let upgrades = match looks.context.is_writable() {
            true => {
                let does = |this: &mut Self, window: &mut Window, cx: &mut Cx<Self>| {
                    this.compares_chart(true, window, cx);
                };
                self.pressed("upgrade release", words, false, does, cx)
                    .tooltip(tip(UPGRADES, &self.theme))
                    .into_any_element()
            }
            false => greyed("upgrade release", words, READ_ONLY, &self.theme).into_any_element(),
        };
        let row = div().px(px(12.0)).pb(px(6.0)).flex().flex_wrap().gap(px(6.0));
        let row = row.child(diffs.tooltip(tip(DIFFS, &self.theme))).child(upgrades);
        let all = div().child(self.heading("Helm release"));
        Some(all.child(self.quiet(release.clone())).child(row).into_any_element())
    }

    /// Argo CD or Flux told to look now, by the object that deploys this.
    pub(super) fn tells(&self, of: &Line, cx: &mut Cx<Self>) -> Option<AnyElement> {
        let looks = self.looks.as_ref()?;
        let Some(Goes::Object(key)) = of.goes.clone() else { return None };
        let words = match key.role {
            Role::Application => "Refresh…",
            role if role.tool() == Tool::Flux => "Reconcile…",
            _ => return None,
        };
        let button = match looks.context.is_writable() {
            true => {
                let does = move |this: &mut Self, window: &mut Window, cx: &mut Cx<Self>| {
                    this.tells_it(key.clone(), window, cx);
                };
                self.pressed("tells", words, false, does, cx).into_any_element()
            }
            false => greyed("tells", words, READ_ONLY, &self.theme).into_any_element(),
        };
        let row = div().px(px(12.0)).pt(px(2.0)).pb(px(6.0)).flex();
        Some(row.child(button).into_any_element())
    }

    fn tells_it(&mut self, key: Key, window: &mut Window, cx: &mut Cx<Self>) {
        let of = Of::Object(key.clone());
        let does = move |page: &mut Page, window: &mut Window, cx: &mut Cx<Page>| {
            if let Some(place) = page.place_of_gitops(&of) {
                page.does_to("r", vec![place], window, cx);
            }
        };
        self.sends(To::Deploys(Goes::Object(key)), does, window, cx);
    }
}
