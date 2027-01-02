//! Device Mode, user agents and profiles, against what Swift answered
//! (`Tests/Answers/browser`, `BrowserDeviceAnswerTests`).

use overterm_answers::load;
use overterm_browser::device::{self, Choice, Mode};
use overterm_browser::profiles::{self, Color, Profile};
use serde_json::{Value, json};

/// A number as Swift's JSON writes it: a whole one without its point.
fn number(it: f64) -> Value {
    if it.fract() == 0.0 && it.abs() < 1e15 { json!(it as i64) } else { json!(it) }
}

fn said(mode: &Mode) -> Value {
    let (width, height) = mode.viewport();
    json!({
        "preset": mode.preset_id, "width": mode.width, "height": mode.height,
        "landscape": mode.landscape, "ratio": mode.pixel_ratio, "viewport": [width, height],
        "title": mode.title(), "userAgent": mode.user_agent_id(),
    })
}

#[test]
fn presets() {
    load("browser", "device-presets").check(|input| {
        let it = device::preset_of(input.as_str().unwrap()).unwrap();
        json!({"title": it.title, "width": it.width, "height": it.height, "ratio": it.pixel_ratio, "userAgent": it.user_agent})
    });
}

#[test]
fn modes() {
    load("browser", "device-mode").check(|input| {
        let mut mode = Mode::default();
        let mut set = Vec::new();
        for step in input.as_array().unwrap() {
            let words: Vec<&str> = step.as_str().unwrap().split(' ').collect();
            match words[0] {
                "rotate" => mode.rotate(),
                "choose" => mode.choose(device::preset_of(words[1]).unwrap()),
                _ => {
                    set.push(mode.set_custom(words[1].parse().unwrap(), words[2].parse().unwrap()))
                }
            }
        }
        let mut answer = said(&mode);
        answer["set"] = json!(set);
        answer
    });
}

#[test]
fn sizes() {
    load("browser", "device-size").check(|input| json!(Mode::size(input.as_str().unwrap())));
}

#[test]
fn fit() {
    load("browser", "device-fit").check(|input| {
        let pair = |key: &str| {
            let it = input[key].as_array().unwrap();
            (it[0].as_f64().unwrap(), it[1].as_f64().unwrap())
        };
        let ((x, y, width, height), scale) =
            device::fit(pair("viewport"), pair("area"), input["scale"].as_bool().unwrap());
        json!({
            "frame": [number(x), number(y), number(width), number(height)],
            "scale": number((scale * 1_000_000.0).round() / 1_000_000.0),
            "says": device::scale_text(scale),
        })
    });
}

#[test]
fn user_agents() {
    let all = device::user_agents("26.2");
    load("browser", "user-agents").check(|input| {
        let rows = &all[input.as_u64().unwrap() as usize];
        json!(
            rows.iter()
                .map(|it| json!({"id": it.id, "title": it.title, "value": it.value}))
                .collect::<Vec<_>>()
        )
    });
    load("browser", "user-agent-custom").check(|input| {
        match device::custom(input.as_str().unwrap()) {
            Ok(value) => json!({"value": value}),
            Err(refused) => json!({"error": refused.message()}),
        }
    });
    load("browser", "user-agent-fallback").check(|input| {
        let choice = Choice::from_name(input["choice"].as_str().unwrap()).unwrap();
        json!({
            "fallback": device::fallback(choice, input["custom"].as_str().unwrap()),
            "application": device::application_name(choice, "26.2"),
        })
    });
}

#[test]
fn effective_user_agent() {
    load("browser", "user-agent-effective").check(|input| {
        let device = input["preset"].as_str().map(|preset| {
            let mut mode = Mode::default();
            if let Some(chosen) = device::preset_of(preset) {
                mode.choose(chosen);
            }
            if input["custom"].as_bool().unwrap() {
                mode.set_custom(500, 800);
            }
            mode.device_user_agent = input["deviceAgent"].as_bool().unwrap();
            mode
        });
        json!(device::effective(input["develop"].as_str(), device.as_ref(), "26.2"))
    });
}

const WORK: &str = "5F0C9B0E-2D3A-4B1C-9E8F-0A1B2C3D4E5F";
const HOME: &str = "a1b2c3d4-e5f6-4a7b-8c9d-0e1f2a3b4c5d";

fn entries() -> Value {
    json!({
        WORK: {"name": " Work ", "color": "green"}, HOME: {"name": "home"}, "not-a-uuid": {"name": "Bad"},
        "11111111-2222-4333-8444-555555555555": {"name": "  "},
        "22222222-3333-4444-8555-666666666666": {"name": "Art", "color": "plaid"},
    })
}

fn listed(list: &[Profile]) -> Value {
    json!(
        list.iter()
            .map(|it| [it.id.as_str(), it.name.as_str(), it.color.name()])
            .collect::<Vec<_>>()
    )
}

#[test]
fn profiles() {
    let list = profiles::list(&entries());
    let fixed = "99999999-8888-4777-8666-555555555555";
    let home = HOME.to_uppercase();
    load("browser", "profiles").check(|input| match input.as_str().unwrap() {
        "list" => listed(&list),
        "list empty" => listed(&profiles::list(&json!({}))),
        "shows" => json!([
            profiles::shows_profiles(&list),
            profiles::shows_profiles(&[Profile::default_profile()])
        ]),
        "resolve" => json!(
            [None, Some("default"), Some(WORK), Some(home.as_str()), Some(HOME), Some("gone")]
                .map(|it| profiles::resolve(it, &list))
        ),
        "profile" => {
            json!([None, Some(WORK), Some("gone")].map(|it| profiles::profile(it, &list).name))
        }
        "adding" => json!(
            [
                ("Work", Color::Red),
                ("  ", Color::Blue),
                ("work", Color::Teal),
                ("Home", Color::Pink)
            ]
            .map(|(name, color)| listed(&profiles::list(&profiles::adding(
                name,
                color,
                &entries(),
                fixed
            ))))
        ),
        "updating" => json!([
            listed(&profiles::list(&profiles::updating(
                &WORK.to_lowercase(),
                Some(" Job "),
                Some(Color::Purple),
                &entries()
            ))),
            listed(&profiles::list(&profiles::updating(WORK, Some("  "), None, &entries()))),
            listed(&profiles::list(&profiles::updating("default", Some("X"), None, &entries()))),
        ]),
        "removing" => {
            listed(&profiles::list(&profiles::removing(&WORK.to_lowercase(), &entries())))
        }
        "matches" => json!(
            [
                (None, None),
                (Some("default"), None),
                (None, Some("default")),
                (Some(WORK), Some("default")),
                (Some(WORK), Some(WORK))
            ]
            .map(|(profile, filter)| profiles::matches(profile, filter))
        ),
        "agent" => json!(
            [
                ("tab", None, "default"),
                ("tab", Some(WORK), "default"),
                (WORK, None, "default"),
                ("gone", Some(WORK), "default"),
                ("tab", Some("gone"), WORK)
            ]
            .map(|(setting, showing, new)| profiles::agent_profile(setting, showing, new, &list))
        ),
        "delete question" => json!([0, 1, 3].map(|pages| {
            let (title, detail) =
                profiles::delete_question(&profiles::profile(Some(WORK), &list), pages);
            [title, detail]
        })),
        "colors" => json!(Color::ALL.map(|it| {
            let (r, g, b) = it.rgb();
            json!([it.name(), it.label(), r, g, b])
        })),
        other => panic!("{other}"),
    });
}
