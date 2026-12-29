//! A drawing on Excalidraw's own canvas (`Resources/notes/draw.html`), in the reading
//! view's place. The canvas is made of the file's text, and what is drawn on it comes back
//! as the file's text with another scene in it (`overterm_notes::drawing`): the owner puts
//! that into the editor, so a drawing is saved and undone like any file.
//!
//! What another program wrote meanwhile is never drawn over unsaid: a change says of which
//! text it is, and the page is asked for what it holds back before it shows another one.

use std::path::PathBuf;
use std::sync::Arc;

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use gpui::{App, ClipboardItem, Context, Image, ImageFormat, SharedString, Task};
use overterm_notes::drawing::{Drawing, Encoding, Settings, Text};
use overterm_notes::live::To;
use overterm_notes::vault::Kind;
use overterm_webview::World;
use serde_json::{Map, Value};

use crate::links;
use crate::reader::{Reader, ReaderEvent};
use crate::render;

const NONE: &str = "This isn’t a drawing that can be read. What is in the file is under Text.";
pub(crate) const ELSEWHERE: &str = "A drawing is laid in the window on a Mac only, for now. What is in its file, the words in it first, is under Text.";
const NO_PICTURE: &str = "The drawing couldn’t be made into a picture: it may be empty.";
const NOT_KEPT: &str = "What was drawn last can’t be kept in this file: one of its texts would be taken for the drawing itself. Undo it, or change that text.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Png,
    Svg,
}

impl Format {
    const fn name(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Svg => "svg",
        }
    }

    /// The bytes in what the page answered: an SVG's text, a PNG as an address of its data.
    fn bytes(self, answer: &str) -> Option<Vec<u8>> {
        match self {
            Self::Svg => answer.starts_with("<svg").then(|| answer.into()),
            Self::Png => {
                let packed = answer.strip_prefix("data:image/png;base64,")?;
                BASE64_STANDARD.decode(packed).ok()
            }
        }
    }
}

/// Where a picture of a drawing goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Picture {
    Clipboard(Format),
    /// An SVG by the name's ending, else a PNG.
    File(PathBuf),
}

impl Picture {
    fn format(&self) -> Format {
        match self {
            Self::Clipboard(format) => *format,
            Self::File(to) => {
                let is_svg = to.extension().is_some_and(|it| it.eq_ignore_ascii_case("svg"));
                if is_svg { Format::Svg } else { Format::Png }
            }
        }
    }
}

/// What is on the canvas.
#[derive(Default)]
pub(crate) struct Board {
    /// The file's text that it shows, or that was made of what was drawn; None until one is
    /// on it, and where one couldn't be read. Nothing is taken from the page then.
    pub text: Option<Arc<str>>,
    /// The text that couldn't be shown, and why.
    pub refused: Option<(Arc<str>, SharedString)>,
    /// Brings another text.
    bringing: Option<Task<()>>,
}

impl Board {
    /// Nothing more is to be done to show it.
    fn has(&self, text: &Arc<str>) -> bool {
        let refused = self.refused.as_ref().map(|it| &it.0);
        self.text.as_ref().or(refused) == Some(text)
    }
}

/// The scene and the texts in what the page says of a change.
fn change(said: &Value) -> Option<(&str, Encoding, Vec<Text>)> {
    let scene = said["scene"].as_str()?;
    let encoding = Encoding::named(said["encoding"].as_str()?)?;
    Some((scene, encoding, texts(&said["texts"])?))
}

pub(crate) fn texts(said: &Value) -> Option<Vec<Text>> {
    let text = |it: &Value| {
        Some(Text { id: it["id"].as_str()?.to_owned(), text: it["text"].as_str()?.to_owned() })
    };
    said.as_array()?.iter().map(text).collect()
}

/// Where an element's link goes: an address, or a note by its name, in brackets or not.
fn link(written: &str) -> Option<To> {
    let written = written.trim();
    let inner = written.strip_prefix("[[").and_then(|it| it.split_once("]]")).map(|it| it.0);
    if inner.is_none() && written.split_once(':').is_some_and(|it| is_scheme(it.0)) {
        return Some(To::Address(written.to_owned()));
    }
    let target = inner.unwrap_or(written);
    let target = target.split_once('|').map_or(target, |it| it.0);
    let (target, anchor) = match target.split_once('#') {
        Some((target, anchor)) => (target, Some(anchor.to_owned())),
        None => (target, None),
    };
    let target = target.trim().to_owned();
    (!target.is_empty()).then_some(To::Note { target, anchor, is_markdown: false })
}

fn is_scheme(word: &str) -> bool {
    word.starts_with(|it: char| it.is_ascii_alphabetic())
        && word.chars().all(|it| it.is_ascii_alphanumeric() || "+-.".contains(it))
}

impl Reader {
    /// The file's text is drawn as a drawing, whatever its name says it is.
    pub fn is_drawing(&self) -> bool {
        self.kind == Kind::Drawing
    }

    fn is_markdown(&self) -> bool {
        Kind::is_markdown(&self.file().to_string_lossy())
    }

    /// Nothing is on the canvas any more: the page is another, or none.
    pub(crate) fn wipe(&mut self) {
        self.board = Board::default();
    }

    /// Brings the text to the canvas where that has another, once the page has told what it
    /// holds back of the one before.
    pub(crate) fn bring(&mut self, cx: &mut Context<Self>) {
        let is_due = self.text.as_ref().is_some_and(|it| !self.board.has(it));
        if !self.is_ready || !is_due || self.board.bringing.is_some() {
            return;
        }
        let vault = self.known(cx).map(|it| it.0);
        let flushed = self.flush(cx);
        self.board.bringing = Some(cx.spawn(async move |this, cx| {
            // What the page posts for that is heard before it is answered.
            flushed.await;
            loop {
                let asked = this.update(cx, |this, _| {
                    let text = this.text.clone().filter(|it| !this.board.has(it));
                    text.map(|text| (text, this.is_markdown(), this.look.is_dark))
                });
                let Ok(Some((text, is_markdown, is_dark))) = asked else { break };
                let (of, vault) = (text.clone(), vault.clone());
                let made = cx.background_executor().spawn(async move {
                    let saves = vault.map(|it| Settings::read(&it).encoding());
                    render::on_canvas(
                        &of,
                        is_markdown,
                        saves.unwrap_or(Encoding::Compressed),
                        is_dark,
                    )
                });
                let why = match made.await {
                    None => Some(NONE.into()),
                    Some(script) => match this.update(cx, |this, _| this.ask_page(script)) {
                        Ok(Some(answer)) => refusal(answer.await.ok()),
                        // There is no page, and so nothing to answer.
                        _ => break,
                    },
                };
                let _ = this.update(cx, |this, cx| this.is_laid(text, why, cx));
            }
            let _ = this.update(cx, |this, _| this.board.bringing = None);
        }));
    }

    /// The page has `text` on its canvas, or says why not.
    pub(crate) fn is_laid(
        &mut self,
        text: Arc<str>,
        why: Option<SharedString>,
        cx: &mut Context<Self>,
    ) {
        (self.board.text, self.board.refused) = match why {
            None => (Some(text), None),
            Some(why) => (None, Some((text, why))),
        };
        self.is_drawn = true;
        for to in std::mem::take(&mut self.pictures) {
            self.picture(to, cx);
        }
        cx.notify();
    }

    /// Makes a picture of it as it is on the canvas, once it is there: light, on its own
    /// background, whatever the window looks like.
    pub fn picture(&mut self, to: Picture, cx: &mut Context<Self>) {
        if self.board.refused.is_some() {
            // Which is what is on screen.
            return;
        }
        if self.board.text.is_none() {
            return self.pictures.push(to);
        }
        let body = format!("return await OT.exportImage(\"{}\")", to.format().name());
        let answer = self.view.as_ref().map(|it| it.call(&body, World::Page));
        #[cfg(test)]
        self.ran.push(body);
        let Some(answer) = answer else { return };
        cx.spawn(async move |this, cx| {
            let answer = answer.await.ok().and_then(Result::ok);
            let _ = this.update(cx, |this, cx| this.is_pictured(to, answer.as_deref(), cx));
        })
        .detach();
    }

    pub(crate) fn is_pictured(
        &mut self,
        to: Picture,
        answer: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let format = to.format();
        let Some(bytes) = answer.and_then(|it| format.bytes(it)) else {
            return self.say(NO_PICTURE, cx);
        };
        let to = match (to, format) {
            // As the text that it is, which is what takes an SVG reads.
            (Picture::Clipboard(_), Format::Svg) => {
                let text = String::from_utf8_lossy(&bytes).into_owned();
                return cx.write_to_clipboard(ClipboardItem::new_string(text));
            }
            (Picture::Clipboard(_), Format::Png) => {
                let image = Image::from_bytes(ImageFormat::Png, bytes);
                return cx.write_to_clipboard(ClipboardItem::new_image(&image));
            }
            (Picture::File(to), _) => to,
        };
        let written = cx.background_executor().spawn(async move { std::fs::write(&to, bytes) });
        cx.spawn(async move |this, cx| {
            if let Err(why) = written.await {
                let said = format!("The drawing’s picture couldn’t be saved: {why}.");
                let _ = this.update(cx, |it, cx| it.say(said, cx));
            }
        })
        .detach();
    }

    /// Something was drawn: the file's text with it, for the owner.
    fn is_drawn_on(&mut self, said: &Value, cx: &mut Context<Self>) {
        let Some(over) = self.board.text.clone() else { return };
        let drawing = Drawing::parse(&over, self.is_markdown());
        let after = change(said)
            .zip(drawing)
            .and_then(|((scene, encoding, texts), it)| it.redrawn(scene, encoding, &texts));
        let Some(after) = after else { return self.say(NOT_KEPT, cx) };
        let text: Arc<str> = after.into();
        self.board.text = Some(text.clone());
        self.text = Some(text.clone());
        cx.emit(ReaderEvent::Drawn { over, text });
    }

    /// What a drawing's page says beside that it is there.
    pub(crate) fn heard_of_drawing(&mut self, said: &Map<String, Value>, cx: &mut Context<Self>) {
        if let Some(change) = said.get("change") {
            self.is_drawn_on(change, cx);
        } else if let Some(written) = said.get("link").and_then(Value::as_str) {
            self.failed = None;
            match link(written) {
                Some(To::Address(address)) => self.go(links::out(&address), cx),
                Some(to) => self.follow(&to, cx),
                None => self.say("The link says nothing.", cx),
            }
            cx.notify();
        }
    }

    /// Has the page tell now what it would in a moment: what was drawn last is heard by the
    /// time this is done.
    pub fn flush(&mut self, cx: &App) -> Task<()> {
        let asks = self.board.text.is_some();
        let answer = asks.then(|| self.ask_page("OT.flush()".into())).flatten();
        cx.background_executor().spawn(async move {
            if let Some(answer) = answer {
                let _ = answer.await;
            }
        })
    }
}

/// Why the page didn't lay it: what it answered, or that it gave no answer.
fn refusal(answer: Option<overterm_webview::Answer>) -> Option<SharedString> {
    let why = match answer {
        Some(Ok(answer)) => serde_json::from_str::<Option<String>>(&answer).unwrap_or(None)?,
        Some(Err(why)) => why,
        None => "its page went away".to_owned(),
    };
    Some(format!("This drawing can’t be shown: {why}. What is in its file is under Text.").into())
}
