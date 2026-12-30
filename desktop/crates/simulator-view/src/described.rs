//! The column as a scenario reads it and presses it (issue-tracker#188).
//!
//! ```text
//! status #simulator.device "iPhone 17 Pro — iOS 26.2"
//! row #simulator.device.<udid> [selected, booted] "iPhone 17 Pro — iOS 26.2"
//! screen #simulator.screen "screenshots 1206×2622"
//! status #simulator.status "Screenshots, a few a second — no taps"
//! said #simulator.note "iPhone 17 Pro: dark appearance"
//! said #simulator.asked "Simulator: iPhone 17 Pro\nOS: iOS 26.2\n…"
//! ```
//!
//! A device's row is pressed as its line in the picker; Boot, Home and the
//! Device menu's settings (`simulator.setting.<name>`) as their buttons.

use gpui::{App, Context, Window};
use overterm_simulator::mirror::Status;
use overterm_simulator::setting::Setting;
use overterm_window::Node;

use crate::column::Column;

/// The Device menu's settings a scenario presses, by name.
const SETTINGS: [(&str, Setting); 4] = [
    ("light", Setting::Appearance { dark: false }),
    ("dark", Setting::Appearance { dark: true }),
    ("shutdown", Setting::Shutdown),
    ("erase", Setting::Erase),
];

impl Column {
    /// What it shows now, as text.
    pub(crate) fn nodes(&self, cx: &App) -> Vec<Node> {
        if !self.is_on(cx) {
            return vec![Node::new("status").id("simulator.off").text("off in Settings")];
        }
        if !self.has_simctl() {
            return vec![Node::new("status").id("simulator.absent").text("no simctl")];
        }
        let shown = self.shown_device();
        let label = shown.map_or_else(|| "No device".to_owned(), |it| it.label());
        let mut nodes = vec![Node::new("status").id("simulator.device").text(&label)];
        for device in &self.devices {
            let mut node = Node::new("row")
                .id(&format!("simulator.device.{}", device.udid))
                .text(&device.label());
            if shown.is_some_and(|it| it.udid == device.udid) {
                node = node.state("selected");
            }
            if device.is_booted {
                node = node.state("booted");
            }
            nodes.push(node);
        }
        if let Some(device) = shown.filter(|it| !it.is_booted) {
            if self.booting.as_deref() == Some(device.udid.as_str()) {
                nodes.push(Node::new("status").id("simulator.booting").text(&device.name));
            } else {
                nodes.push(Node::new("button").id("simulator.boot").text("Boot"));
            }
        }
        if self.showing.is_some() {
            let way = match self.status {
                Status::Live => "live",
                Status::Polling => "screenshots",
                Status::Waiting => "waiting",
                Status::Stopped => "stopped",
            };
            nodes.push(Node::new("screen").id("simulator.screen").text(way));
            nodes.push(Node::new("status").id("simulator.status").text(&self.status_words()));
        }
        if self.shown_device().is_some_and(|it| it.is_booted) {
            nodes.push(Node::new("button").id("simulator.camera").text("Screenshot"));
        }
        if self.devices.iter().any(|it| it.is_booted) {
            nodes.push(Node::new("button").id("simulator.askAgent").text("Ask Agent"));
        }
        if let Some((file, caption)) = &self.shot {
            let name = file.file_name().map(|it| it.to_string_lossy().into_owned());
            let text = format!("{} · {caption}", name.unwrap_or_default());
            nodes.push(Node::new("file").id("simulator.shot").text(&text));
        }
        let home = Node::new("button").id("simulator.home").text("Home");
        nodes.push(if self.has_home() { home } else { home.state("disabled") });
        for (at, file) in self.apns.iter().enumerate() {
            let name =
                file.file_name().map(|it| it.to_string_lossy().into_owned()).unwrap_or_default();
            nodes.push(Node::new("row").id(&format!("simulator.push.{at}")).text(&name));
        }
        if let Some(asking) = &self.asking {
            let mut node = Node::new("field").id("simulator.asking").text(asking.ask.title());
            if let Some(why) = &asking.why {
                node = node.child(Node::new("said").id("simulator.asking.why").text(why));
            }
            nodes.push(node);
        }
        if let Some(asked) = &self.asked {
            nodes.push(Node::new("said").id("simulator.asked").text(asked));
        }
        if let Some(note) = &self.note {
            nodes.push(Node::new("said").id("simulator.note").text(note));
        }
        nodes
    }

    /// One of its nodes pressed; None when none has that id.
    pub(crate) fn press(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Result<(), String>> {
        if let Some(udid) = id.strip_prefix("simulator.device.") {
            if !self.devices.iter().any(|it| it.udid == udid) {
                return Some(Err(format!("no device {udid} is listed")));
            }
            self.pick(udid, window, cx);
            return Some(Ok(()));
        }
        if let Some(name) = id.strip_prefix("simulator.ask.") {
            let ask = crate::asks::Ask::ALL.into_iter().find(|it| it.name() == name)?;
            self.ask(ask, window, cx);
            return Some(Ok(()));
        }
        if let Some(at) = id.strip_prefix("simulator.push.") {
            let file = at.parse::<usize>().ok().and_then(|it| self.apns.get(it).cloned())?;
            self.push(file, window, cx);
            return Some(Ok(()));
        }
        if let Some(name) = id.strip_prefix("simulator.setting.") {
            let (_, setting) = SETTINGS.iter().find(|(it, _)| *it == name)?;
            self.apply(setting.clone(), window, cx);
            return Some(Ok(()));
        }
        match id {
            "simulator.boot" => self.boot(window, cx),
            "simulator.askAgent" => self.ask_agent(window, cx),
            "simulator.camera" => self.take_screenshot(true, cx),
            "simulator.cameraUnmasked" => self.take_screenshot(false, cx),
            "simulator.home" if self.has_home() => self.home(cx),
            "simulator.home" => return Some(Err("Home is grey: no live input".to_owned())),
            _ => return None,
        }
        Some(Ok(()))
    }
}
