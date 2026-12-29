//! A canvas's plane under the window's own keys.

use overterm_webview::quoted;

/// What a key does on a canvas: the page's own for it, or the wheel's.
pub fn on_canvas(key: &str) -> Option<String> {
    let (x, y) = match key {
        "+" | "=" | "-" | "0" => {
            let key = quoted(key);
            return Some(format!(
                "document.dispatchEvent(new KeyboardEvent('keydown', {{ key: {key} }}))"
            ));
        }
        "left" => ("-48", "0"),
        "right" => ("48", "0"),
        "up" => ("0", "-48"),
        "down" => ("0", "48"),
        "pageup" => ("0", "-0.9 * innerHeight"),
        "pagedown" => ("0", "0.9 * innerHeight"),
        _ => return None,
    };
    Some(format!(
        "document.getElementById('viewport').dispatchEvent(new WheelEvent('wheel', {{ deltaX: {x}, deltaY: {y}, cancelable: true }}))"
    ))
}
