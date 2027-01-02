//! What makes a drawing of skeletons, an agent's (`notes_draw`) or a diagram's: Excalidraw's
//! own page lays them out, in a web view that is never shown and is gone after it. The tools
//! are on threads of their own and the page is on the interface's, so the one asks the other
//! here.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use futures::channel::{mpsc, oneshot};
use futures::future::{Either, select};
use futures::{FutureExt as _, StreamExt as _};
use gpui::{App, AsyncApp};
use overterm_notes::drawing::{self, Drawing, Encoding, Text};
use overterm_webview::{Own, WebView};
use overterm_window::windows;
use serde_json::Value;

use crate::drawn;
use crate::{render, serve};

/// How long the page may take to be there, and then to lay it out.
const PATIENCE: Duration = Duration::from_secs(10);
const LATE: &str = "The drawing page didn't answer.";

/// A scene as a file is to have it, and the words in it.
pub(crate) struct Made {
    pub scene: String,
    pub texts: Vec<Text>,
}

impl Made {
    /// A new file of the plugin's with it in.
    pub fn file(&self, saves: Encoding) -> Option<String> {
        let empty = drawing::new(true, None);
        Drawing::parse(&empty, true)?.redrawn(&self.scene, saves, &self.texts)
    }
}

pub(crate) enum Ask {
    Make { elements: Value, saves: Encoding, answer: oneshot::Sender<Result<Made, String>> },
    Open(PathBuf),
}

/// Opens a file in the window in front.
pub type OpensInFront = Rc<dyn Fn(&Path, &mut App)>;

/// The interface's side of it, for a thread to ask.
#[derive(Clone)]
pub struct Drawer(pub(crate) mpsc::UnboundedSender<Ask>);

impl Drawer {
    /// None where no page can be laid.
    pub fn new(opens: OpensInFront, cx: &App) -> Option<Self> {
        if !crate::can_draw() {
            return None;
        }
        let (asks, mut asked) = mpsc::unbounded();
        cx.spawn(async move |cx| {
            while let Some(asked) = asked.next().await {
                match asked {
                    Ask::Make { elements, saves, answer } => {
                        let _ = answer.send(make(&elements, saves, cx).await);
                    }
                    Ask::Open(file) => cx.update(|cx| opens(&file, cx)),
                }
            }
        })
        .detach();
        Some(Self(asks))
    }

    pub(crate) fn make(
        &self,
        elements: Value,
        saves: Encoding,
    ) -> impl Future<Output = Result<Made, String>> + use<> {
        let (answer, made) = oneshot::channel();
        let _ = self.0.unbounded_send(Ask::Make { elements, saves, answer });
        made.map(|it| it.unwrap_or_else(|_| Err(LATE.into())))
    }

    pub(crate) fn open(&self, file: PathBuf) {
        let _ = self.0.unbounded_send(Ask::Open(file));
    }
}

async fn make(elements: &Value, saves: Encoding, cx: &mut AsyncApp) -> Result<Made, String> {
    let (said, mut heard) = mpsc::unbounded();
    let own = Own {
        scheme: render::SCHEME,
        serves: Arc::new(|asked| serve::serve(asked, None)),
        hears: "draw",
        said,
        goes: Rc::new(|going| serve::goes(serve::DRAW, going)),
        is_enlarged: false,
    };
    let page = cx.update(|cx| {
        let window = windows(cx).into_iter().next()?;
        window.update(cx, |_, window, _| WebView::own(window, own)).ok().flatten()
    });
    let page = page.ok_or("Overterm has no window open to draw in.")?;
    page.load(serve::DRAW);
    let is_there = async {
        while let Some(said) = heard.next().await {
            if serde_json::from_str::<Value>(&said).is_ok_and(|it| it.get("ready").is_some()) {
                return true;
            }
        }
        false
    };
    if !within(is_there, cx).await.unwrap_or(false) {
        return Err(LATE.into());
    }
    let answer = page.evaluate(&render::converted(elements, saves));
    let answer = within(answer, cx).await.and_then(Result::ok).ok_or(LATE)?;
    read(&answer?).ok_or_else(|| "it made nothing of them".into())
}

async fn within<T>(does: impl Future<Output = T>, cx: &AsyncApp) -> Option<T> {
    let does = std::pin::pin!(does);
    match select(does, cx.background_executor().timer(PATIENCE)).await {
        Either::Left((done, _)) => Some(done),
        Either::Right(_) => None,
    }
}

/// What the page answered: a scene with something in it.
fn read(answer: &str) -> Option<Made> {
    let answer: Value = serde_json::from_str(answer).ok()?;
    if answer["count"].as_u64()? == 0 {
        return None;
    }
    let texts = drawn::texts(&answer["texts"])?;
    Some(Made { scene: answer["scene"].as_str()?.to_owned(), texts })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_without_a_scene_is_none() {
        let made = read(r#"{"scene":"{}","count":1,"texts":[{"id":"a","text":"b"}]}"#).unwrap();
        assert_eq!((&*made.scene, &*made.texts[0].text), ("{}", "b"));
        for bad in ["null", "{", r#"{"scene":"{}","count":0,"texts":[]}"#, r#"{"count":1}"#] {
            assert!(read(bad).is_none(), "{bad}");
        }
    }
}
