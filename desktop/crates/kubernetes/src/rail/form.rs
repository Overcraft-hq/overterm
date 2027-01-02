//! The binding, as a person types it.

use gpui::{App, AppContext as _, Context as Cx, Entity, Focusable as _, Subscription, Window};
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_kube_gitops::binding::Binding;

use super::Rail;

/// What each field is, and an example of it.
pub const PARTS: [(&str, &str); 5] = [
    ("Context", "fake-dev"),
    ("Namespace", "shop"),
    ("Release", "web (none: empty)"),
    ("Labels", "app.kubernetes.io/part-of=shop"),
    ("Workloads", "deploy/web, sts/db (empty: all)"),
];

pub struct Form {
    pub fields: [Entity<Field>; 5],
    /// Why it isn't kept.
    pub says: Option<String>,
    _hears: [Subscription; 5],
}

impl Form {
    fn binding(&self, checkout: &str, cx: &App) -> Result<Binding, String> {
        let [context, namespace, release, selector, workloads] =
            self.fields.each_ref().map(|it| it.read(cx).text().to_owned());
        let workloads = workloads.split([',', ' ']).filter(|it| !it.is_empty());
        let workloads = workloads.map(Into::into).collect();
        let (checkout, release, selector) = (checkout.into(), Some(release), Some(selector));
        Binding { checkout, context, namespace, release, selector, workloads }.cleaned()
    }
}

impl Rail {
    /// With what is bound, else with what the page and the files say.
    pub fn open_form(&mut self, window: &mut Window, cx: &mut Cx<Self>) {
        let Some(begins) = self.binding(cx).or_else(|| self.suggested(None, cx)) else { return };
        let texts = [
            begins.context,
            begins.namespace,
            begins.release.unwrap_or_default(),
            begins.selector.unwrap_or_default(),
            begins.workloads.join(", "),
        ];
        let mut texts = texts.into_iter();
        let fields = PARTS.map(|(_, example)| {
            let text = texts.next().unwrap_or_default();
            cx.new(|cx| {
                let mut field = Field::new(example, cx).stops();
                field.set_text(&text, cx);
                field
            })
        });
        let _hears = fields.each_ref().map(|field| {
            here::subscribe(field, window, cx, |this: &mut Self, field, event, window, cx| {
                match event {
                    FieldEvent::Entered(_) => this.keep_form(window, cx),
                    FieldEvent::Escaped => this.close_form(window, cx),
                    FieldEvent::Changed => {
                        if let Some(form) = &mut this.form {
                            form.says = None;
                        }
                        cx.notify();
                    }
                    _ => {
                        let _ = this.workspace.update(cx, |it, cx| it.field_said(field, event, cx));
                    }
                }
            })
        });
        window.focus(&fields[0].focus_handle(cx), cx);
        self.form = Some(Form { fields, says: None, _hears });
        self.color_form(cx);
        cx.notify();
    }

    pub fn close_form(&mut self, window: &mut Window, cx: &mut Cx<Self>) {
        self.form = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub fn color_form(&self, cx: &mut Cx<Self>) {
        let theme = &self.theme;
        let colors = FieldColors {
            text: theme.text,
            dim: theme.text3,
            selection: theme.accent.opacity(0.4),
        };
        let renamed = self.renames.iter().map(|it| &it.field);
        for field in self.form.iter().flat_map(|it| &it.fields).chain(renamed) {
            field.update(cx, |it, cx| {
                it.colors = colors;
                cx.notify();
            });
        }
    }

    /// Keeps what is typed, unless something is wrong with it.
    pub fn keep_form(&mut self, window: &mut Window, cx: &mut Cx<Self>) {
        let Some(place) = self.checkout().cloned() else { return };
        let Some(form) = &self.form else { return };
        let is_there = |it: &Binding| self.clusters.read(cx).contexts.get(&it.context).is_some();
        let binding = form.binding(&place.name, cx).and_then(|it| match is_there(&it) {
            true => Ok(it),
            false => Err(format!("The kubeconfig has no context “{}”.", it.context)),
        });
        match binding {
            Ok(binding) => {
                self.bind(binding, cx);
                self.close_form(window, cx);
            }
            Err(why) => {
                if let Some(form) = &mut self.form {
                    form.says = Some(why);
                }
                cx.notify();
            }
        }
    }

    pub fn bind(&mut self, binding: Binding, cx: &mut Cx<Self>) {
        self.clusters.update(cx, |it, cx| it.bind(binding, cx));
        self.sync(cx);
    }

    /// What the page points at and the files name, as a binding that nobody made yet.
    pub fn suggested(&self, namespace: Option<String>, cx: &App) -> Option<Binding> {
        let place = self.checkout()?;
        let point = self.page.read(cx).points_at(cx);
        let guess = place.guess.clone();
        let namespace = namespace.or_else(|| {
            let of_files = guess.namespaces.first().filter(|_| guess.namespaces.len() == 1);
            of_files.cloned().or(point.as_ref()?.namespace.clone())
        });
        Some(Binding {
            checkout: place.name.clone(),
            context: point.map(|it| it.context).unwrap_or_default(),
            namespace: namespace.unwrap_or_default(),
            release: guess.release,
            selector: guess.selector,
            workloads: guess.workloads,
        })
    }
}
