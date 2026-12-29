//! A new Deployment from a template: a text on the page that the person edits, and that goes
//! the way of every text that is applied. No Secret is made so: its values would be typed.

use gpui::{AnyElement, Context as Cx, FontWeight, div, prelude::*, px};
use overterm_kube::Context;
use overterm_kube::change::Act;
use overterm_kube_detail::object::Place;

use crate::editing::Edit;
use crate::page::{Page, Shows};

pub const DEPLOYMENTS: &str = "deployments.apps";
const DEPLOYMENT: &str = include_str!("../../../../Resources/kubernetes/templates/deployment.yaml");
const NOT_HERE: &str = "A new Deployment begins over the list of Deployments.";
const NAMESPACE: &str = "${namespace}";

/// The template for that `namespace`, under where it would go.
fn text(context: &Context, namespace: &str) -> String {
    let production = if context.is_as_production() { "PRODUCTION · " } else { "" };
    let whose: String = context.title().chars().filter(|it| !it.is_control()).collect();
    // A name of digits alone would be a number.
    let quoted = serde_json::Value::from(namespace).to_string();
    // A checkout on Windows may have given its lines another end.
    let template = DEPLOYMENT.replace("\r\n", "\n").replace(NAMESPACE, &quoted);
    format!(
        "# A new Deployment — {production}{whose} · namespace {namespace}\n\
         # In memory only. Apply… has the server try it, shows what it makes of it, and asks.\n\
         {template}"
    )
}

impl Page {
    /// `T`: its text in the detail's place. No request is made for it.
    pub fn new_deployment(&mut self, cx: &mut Cx<Self>) {
        if self.shows != Shows::List || self.kind != DEPLOYMENTS {
            return self.say(NOT_HERE, cx);
        }
        if self.holds(None, Self::new_deployment, cx) {
            return;
        }
        let Some(looks) = &self.looks else { return };
        let (context, kinds) = (&looks.context, looks.discovery.as_ref().map(|it| it.kinds()));
        let served = kinds.and_then(|all| {
            all.iter().find(|it| it.kind.group == "apps" && it.kind.resource == "deployments")
        });
        let Some(served) = served else { return };
        let (own, scope) = (context.opens_in(), &looks.scope);
        let namespace = scope.one(own).or(own).unwrap_or("default");
        let place = Place::new(served.kind.clone(), &served.name, Some(namespace), "");
        let text = text(context, namespace);
        if !self.may(Act::Apply, std::slice::from_ref(&place), cx) {
            return;
        }
        self.leave_detail(cx);
        self.in_window(|it, window, cx| it.edit_new(place, text, window, cx), cx);
    }

    pub fn new_drawn(&self, edit: &Edit, cx: &mut Cx<Self>) -> AnyElement {
        let title = div().flex_none().px(px(12.0)).pt(px(10.0)).pb(px(6.0));
        let title = title.font_weight(FontWeight::SEMIBOLD).text_color(self.theme.text);
        div()
            .debug_selector(|| "new object".into())
            .size_full()
            .flex()
            .flex_col()
            .child(title.child(format!("New {}", edit.place.title)))
            .child(div().flex_1().min_h_0().child(self.edit_drawn(edit, cx)))
            .into_any_element()
    }
}
