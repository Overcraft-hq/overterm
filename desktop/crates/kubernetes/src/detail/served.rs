//! An object as its server sent it: with who wrote what, and with `kubectl`'s own copy of
//! what was applied. It is asked for once, by a press, and let go of with the next one, with
//! another tab or object, and when the page goes from the screen.

use gpui::{Context as Cx, Task};
use overterm_kube::{Answer, Unanswered};
use overterm_kube_detail::JSON;
use overterm_kube_detail::yaml::as_served;
use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::slots::For;
use overterm_kube_rows::status::Status;

use super::text::Text;
use crate::page::Page;

pub struct Served {
    /// `None` while it is read.
    pub came: Option<Result<Text, String>>,
    _reads: Task<()>,
}

fn text(answer: Result<Answer, Unanswered>, context: &str) -> Result<String, String> {
    let answer = answer.map_err(|why| why.said(context))?;
    match answer.code {
        200..300 => as_served(&answer.body).map_err(|why| why.to_string()),
        code => Err(Status::of_answer(code, answer.retry_after.as_deref(), &answer.body).message),
    }
}

impl Page {
    pub fn toggle_served(&mut self, cx: &mut Cx<Self>) {
        match self.opened_detail_mut().map(|it| &mut it.served) {
            Some(served @ Some(_)) => {
                *served = None;
                cx.notify();
            }
            Some(None) => self.read_served(cx),
            None => {}
        }
    }

    pub fn read_served(&mut self, cx: &mut Cx<Self>) {
        let Some(ways) = self.clusters.read(cx).ways().cloned() else { return };
        let Some(looks) = self.looks.as_mut().filter(|_| self.is_shown) else { return };
        let context = looks.context.clone();
        let Some(opened) = looks
            .opened
            .as_mut()
            .filter(|it| !it.place.is_secret() && !it.place.is("", "configmaps"))
        else {
            return;
        };
        let asked = ways.get(&context, For::Asked, Ask { path: opened.place.path(), accept: JSON });
        let reads = cx.background_executor().spawn(async move { text(asked.await, &context.name) });
        let _reads = cx.spawn(async move |this, cx| {
            let came = reads.await;
            let _ = this.update(cx, |this, cx| {
                // Dropped with this, if it is let go of before.
                if let Some(served) = this.opened_detail_mut().and_then(|it| it.served.as_mut()) {
                    served.came = Some(came.map(|it| Text::new(0, &it)));
                    cx.notify();
                }
            });
        });
        opened.served = Some(Served { came: None, _reads });
        cx.notify();
    }
}
