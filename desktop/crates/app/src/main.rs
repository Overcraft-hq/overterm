//! Overterm, the app. For now an empty window.

// A release on Windows opens no console beside its window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use gpui::{
    App, Bounds, Context, IntoElement, Render, TitlebarOptions, Window, WindowBounds,
    WindowOptions, div, prelude::*, px, rgb, size,
};

struct Workspace;

impl Render for Workspace {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(rgb(0x0e0f12))
    }
}

fn main() {
    gpui_platform::application().run(|cx: &mut App| {
        // The app ends with its last window, on every system.
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(1200.), px(800.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("Overterm".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let window = cx.open_window(options, |_, cx| cx.new(|_| Workspace));
        cx.spawn(async move |cx| {
            if let Err(error) = window.await {
                eprintln!("overterm: no window could be opened: {error:#}");
                std::process::exit(1);
            }
            cx.update(|cx| cx.activate(true));
        })
        .detach();
    });
}
