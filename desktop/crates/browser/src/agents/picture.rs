//! `browser_screenshot` (Swift's `BrowserSession.screenshot(masking:)` and
//! `ScreenshotMask`): the page's secret places read first, in a world of
//! their own, then the picture taken, then opaque boxes drawn over it — and
//! the viewport read again: scrolled or resized meanwhile, it is all done
//! again, three times at most. Where the places can't be read, no picture
//! leaves.

use base64::Engine as _;
use overterm_bridge::{Answer, Call, ToolError, Why};
use overterm_browser::agent_hosts;
use overterm_browser::screenshot::{self, Field, Rect};
use overterm_browser::url::Url;
use serde_json::{Value, json};

use super::{Ask, Reply, Tools};

/// The secret values of the app's environment, which every pane starts with:
/// what a shell exported after it started isn't known here.
fn secret_values() -> Vec<String> {
    let env: Vec<(String, String)> = std::env::vars().collect();
    let mut out: Vec<String> = Vec::new();
    for value in overterm_masking::names::values(&env, &[]) {
        if !out.iter().any(|it| it == value) {
            out.push(value.to_owned());
        }
    }
    out
}

impl Tools {
    fn mask_json(&self, call: &Call, script: String) -> Result<Value, String> {
        match self.ask(call, Ask::Mask(script)) {
            Ok(Reply::Value(text)) => serde_json::from_str(&text).map_err(|it| it.to_string()),
            Ok(_) => Err("The page didn't answer.".to_owned()),
            Err(ToolError::Arguments(why) | ToolError::Refused(why)) => Err(why),
        }
    }

    fn picture(&self, call: &Call) -> Result<Vec<u8>, ToolError> {
        match self.ask(call, Ask::Picture)? {
            Reply::Picture(png) => Ok(png),
            _ => Err(ToolError::refused("No screenshot.")),
        }
    }

    pub(super) fn screenshot(&self, call: &Call) -> Result<Answer, ToolError> {
        let page = self.on_allowed_host(call, "take a screenshot of the page")?;
        let Some(page) = page else {
            return Err(ToolError::refused("No page open: browser_navigate opens one."));
        };
        let masked = (self.wishes)().mask_screenshots;
        if self.production(call) {
            let place = Url::parse(&page.address).map(|it| agent_hosts::shown(&it));
            let mut question = overterm_bridge::Question::new(
                "Let the agent take a screenshot of the page?",
                format!(
                    "This tab is pinned to production. The picture goes into the agent's transcript{}",
                    if masked {
                        ", with what looks secret boxed out — masking may miss some."
                    } else {
                        ", unmasked: browser.agentScreenshotMasking is off."
                    }
                ),
                "Take Screenshot",
            );
            question.scope = place;
            question.production = true;
            question.critical = true;
            match call.ask(question) {
                Ok(_) => {}
                Err(no) if no.why == Why::Declined => {
                    return Err(ToolError::refused(
                        "The screenshot was declined in Overterm: this tab is pinned to production.",
                    ));
                }
                Err(_) => {
                    return Err(ToolError::refused("Nobody answered: no screenshot was taken."));
                }
            }
        }
        let (png, hidden, unread) =
            if masked { self.masked_picture(call)? } else { (self.picture(call)?, 0, 0) };
        let data = base64::engine::general_purpose::STANDARD.encode(&png);
        Ok(Answer::image(data, "image/png").and_text(screenshot::summary(hidden, masked, unread)))
    }

    /// The picture with its secrets boxed: how many regions, and the frames
    /// of other sites it couldn't read.
    fn masked_picture(&self, call: &Call) -> Result<(Vec<u8>, usize, usize), ToolError> {
        let values = secret_values();
        for _ in 0..3 {
            let scan = self.mask_json(call, screenshot::SCAN_SCRIPT.to_owned()).map_err(|it| {
                ToolError::refused(format!(
                    "The page's secret fields couldn't be read, so no screenshot was taken ({it})."
                ))
            })?;
            let number = |name: &str| scan[name].as_f64().unwrap_or(0.0);
            let mut regions: Vec<Vec<Rect>> = scan["fields"]
                .as_array()
                .map(|all| {
                    all.iter()
                        .map(Field::from_json)
                        .filter(|it| screenshot::is_sensitive(it, &values))
                        .filter_map(|it| it.rect().map(|rect| vec![rect]))
                        .collect()
                })
                .unwrap_or_default();
            let mut asked = Vec::new();
            for node in scan["texts"].as_array().cloned().unwrap_or_default() {
                let (Some(k), Some(text)) = (node["k"].as_u64(), node["t"].as_str()) else {
                    continue;
                };
                for (start, end) in screenshot::text_ranges(text, &values) {
                    asked.push(json!([k, start, end]));
                }
            }
            if !asked.is_empty() {
                let script = format!(
                    "const ranges = {};\n{}",
                    Value::Array(asked),
                    screenshot::RECTS_SCRIPT
                );
                let rects = self.mask_json(call, script).map_err(|it| {
                    ToolError::refused(format!(
                        "The page's secret text couldn't be placed, so no screenshot was taken ({it})."
                    ))
                })?;
                // The page changed between the two reads: read it again.
                let Some(rects) = rects.as_array() else { continue };
                for region in rects {
                    let region: Vec<Rect> = region
                        .as_array()
                        .map(|all| {
                            all.iter()
                                .filter_map(|it| {
                                    let it: Vec<f64> =
                                        it.as_array()?.iter().filter_map(Value::as_f64).collect();
                                    (it.len() == 4).then(|| [it[0], it[1], it[2], it[3]])
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    regions.push(region);
                }
            }
            let distinct = screenshot::distinct(&regions);
            let png = self.picture(call)?;
            let Some((width, height)) = screenshot::size(&png) else {
                return Err(ToolError::refused("No screenshot."));
            };
            let boxes = screenshot::pixel_rects(
                &distinct,
                (number("vw"), number("vh")),
                (f64::from(width), f64::from(height)),
            );
            let drawn = screenshot::draw(&png, &boxes).map_err(|_| {
                ToolError::refused(
                    "The screenshot's secrets couldn't be boxed, so it was not taken.",
                )
            })?;
            // Scrolled or resized while it was taken: the boxes may be off.
            let place = self.mask_json(call, screenshot::PLACE_SCRIPT.to_owned()).ok();
            let now: Option<Vec<f64>> = place.and_then(|it| {
                it.as_array().map(|all| all.iter().filter_map(Value::as_f64).collect())
            });
            if now != Some(vec![number("vw"), number("vh"), number("sx"), number("sy")]) {
                continue;
            }
            let unread = scan["unread"].as_u64().unwrap_or(0) as usize;
            return Ok((drawn, distinct.len(), unread));
        }
        Err(ToolError::refused(
            "The page kept moving while its secrets were being found, so no screenshot was taken.",
        ))
    }
}
