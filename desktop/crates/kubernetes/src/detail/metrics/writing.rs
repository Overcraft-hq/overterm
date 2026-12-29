//! What Sizing suggests, handed to an agent that writes it into the checkout that the person
//! bound to this place.

use std::path::PathBuf;

use gpui::{App, Context as Cx};
use overterm_kube_gitops::manifests::Named;
use overterm_kube_gitops::suggested::Suggested;

use crate::page::Page;

impl Page {
    /// The checkout that goes to where the open object is.
    pub(super) fn checkout_of_shown(&self, cx: &App) -> Option<PathBuf> {
        self.checkout_of(self.opened_detail()?.place.namespace.as_deref()?, cx)
    }

    /// Reads which files name the workload, and tells an agent of them in the window's sheet.
    pub(super) fn write_to_checkout(&mut self, values: String, reasons: String, cx: &mut Cx<Self>) {
        let Some(top) = self.checkout_of_shown(cx) else { return };
        let Some(opened) = self.opened_detail() else { return };
        let of = &opened.place;
        let object = Named {
            group: of.kind.group.clone(),
            kind: of.title.clone(),
            namespace: of.namespace.clone(),
            name: of.name.clone(),
        };
        let hands = self.tell_checkout(top, object, cx, move |object, it| {
            Suggested {
                object,
                values: &values,
                reasons: &reasons,
                place: it.place,
                top: it.top,
                manifests: it.manifests,
                home: it.home,
            }
            .brief()
        });
        // Another object's, or a card that is closed, wants none of it.
        if let Some(sizing) = self.charts_mut().and_then(|it| it.sizing.as_mut()) {
            sizing.writes = Some(hands);
        }
    }
}
