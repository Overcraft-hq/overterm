//! What a browser screenshot boxes out and how it says so, against what
//! Swift answered (`Tests/Answers/browser`, `BrowserScreenshotMaskAnswerTests`).

use overterm_answers::load;
use overterm_browser::screenshot::{self, Field, Rect};
use serde_json::{Value, json};

fn values() -> Vec<String> {
    vec!["s3cr3t-value".into(), "hunter22".into()]
}

#[test]
fn sensitive_fields() {
    load("browser", "screenshot-sensitive").check(|input| {
        let text = |name: &str| input[name].as_str().unwrap_or_default().to_owned();
        let field = Field {
            r: vec![0.0, 0.0, 10.0, 10.0],
            kind: text("type"),
            autocomplete: text("ac"),
            name: text("name"),
            id: text("id"),
            label: text("label"),
            value: input["value"].as_str().map(ToOwned::to_owned),
        };
        json!(screenshot::is_sensitive(&field, &values()))
    });
}

#[test]
fn text_ranges() {
    load("browser", "screenshot-text-ranges").check(|input| {
        let ranges = screenshot::text_ranges(input.as_str().unwrap(), &values());
        json!(ranges.into_iter().map(|(a, b)| [a, b]).collect::<Vec<_>>())
    });
}

fn rects(value: &Value) -> Vec<Rect> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|it| {
            let it: Vec<f64> =
                it.as_array().unwrap().iter().map(|it| it.as_f64().unwrap()).collect();
            [it[0], it[1], it[2], it[3]]
        })
        .collect()
}

/// A number as JSON writes Swift's: whole ones without a fraction.
fn number(it: f64) -> Value {
    if it.fract() == 0.0 { json!(it as i64) } else { json!(it) }
}

fn said(all: &[Rect]) -> Value {
    Value::Array(
        all.iter().map(|it| Value::Array(it.iter().map(|it| number(*it)).collect())).collect(),
    )
}

#[test]
fn regions() {
    load("browser", "screenshot-regions").check(|input| {
        let regions: Vec<Vec<Rect>> = input.as_array().unwrap().iter().map(rects).collect();
        let distinct = screenshot::distinct(&regions);
        let pixels = screenshot::pixel_rects(&distinct, (400.0, 300.0), (800.0, 600.0));
        let odd = screenshot::pixel_rects(&distinct, (333.0, 250.0), (500.0, 375.0));
        let distinct: Vec<Value> = distinct.iter().map(|it| said(it)).collect();
        json!({"distinct": distinct, "pixels": said(&pixels), "odd": said(&odd)})
    });
}

#[test]
fn words() {
    load("browser", "screenshot-words").check(|input| {
        let hidden = input["hidden"].as_u64().unwrap() as usize;
        let masked = input["masked"].as_bool().unwrap();
        let unread = input["unread"].as_u64().unwrap() as usize;
        json!({
            "summary": screenshot::summary(hidden, masked, unread),
            "caption": screenshot::caption(hidden, masked),
        })
    });
}

#[test]
fn boxes_are_drawn_over_the_pixels() {
    let mut picture = image::RgbaImage::from_pixel(20, 10, image::Rgba([255, 255, 255, 255]));
    picture.put_pixel(0, 0, image::Rgba([1, 2, 3, 255]));
    let mut png = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let drawn = screenshot::draw(png.get_ref(), &[[2.0, 1.0, 5.0, 3.0]]).unwrap();
    assert_eq!(screenshot::size(&drawn), Some((20, 10)));
    let back = image::load_from_memory(&drawn).unwrap().to_rgba8();
    assert_eq!(back.get_pixel(2, 1).0, screenshot::BOX);
    assert_eq!(back.get_pixel(6, 3).0, screenshot::BOX);
    assert_eq!(back.get_pixel(7, 3).0, [255, 255, 255, 255]);
    assert_eq!(back.get_pixel(0, 0).0, [1, 2, 3, 255]);
}
