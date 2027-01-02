//! The column: what it read, what it shows, what a press does.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt as _;
use gpui::{
    AnyElement, App, Bounds, Context, FocusHandle, Hsla, Image, ImageFormat, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit, Pixels, Render,
    ScrollEvent, Subscription, Task, WeakEntity, Window, canvas, div, fill, img, prelude::*, px,
};
use overterm_platform::process::Cancel;
use overterm_simulator::agent;
use overterm_simulator::geometry::{self, Layout, Point, Rect, Size};
use overterm_simulator::hid::{self, Button, Direction, Touch};
use overterm_simulator::list::{self, Device};
use overterm_simulator::mirror::{self, Reached, Status};
use overterm_simulator::setting::{self, ContentSize, PrivacyAction, PrivacyService, Setting};
use overterm_simulator::simctl;
use overterm_simulator::verbs::Picture;
use overterm_simulator_kit::{Frameworks, Input, Place, Screen, ScreenView};
use overterm_window::{
    ChromeTheme, Confirmation, Entry, Icon, MenuItem, Workspace, button, panel_header,
};

use crate::agents::{Gesture, Seen};
use crate::{Reach, SIMULATOR, Wishes};
use overterm_agents::brief::Brief;

/// How often the list is read again while the column shows: a device booted
/// or shut down elsewhere (Simulator.app, a terminal) is followed.
const LIST_EVERY: Duration = Duration::from_secs(5);

/// Between two screenshots: a few a second.
const SHOT_EVERY: Duration = Duration::from_millis(250);

/// The phone's body around its screen.
const BODY: Hsla = Hsla { h: 0.0, s: 0.0, l: 0.08, a: 1.0 };

/// Xcode's frameworks: not asked yet, being opened, opened, or not here.
enum Kit {
    Untried,
    Opening,
    Open(Frameworks),
    Absent,
}

/// A device's own screen, and the way back to it.
struct Live {
    screen: Screen,
    input: Option<Input>,
    /// CoreSimulator 1155.4+ drops taps from other apps.
    takes_input: bool,
    _drawn: Task<()>,
}

pub(crate) struct Column {
    workspace: WeakEntity<Workspace>,
    pub(crate) reach: Reach,
    /// The line the Device menu asks for, while it does.
    pub(crate) asking: Option<crate::asks::Asking>,
    /// The app launched or installed last: what Terminate offers.
    pub(crate) launched: Option<String>,
    /// What waits on a bundle identifier typed: a push, a privacy change.
    pub(crate) pending: Option<crate::asks::Pending>,
    /// Where the tab in front is, and its checkout's `.apns` files.
    front: Option<PathBuf>,
    pub(crate) apns: Vec<PathBuf>,
    wishes: Rc<dyn Fn(&App) -> Wishes>,
    pub theme: ChromeTheme,
    pub focus: FocusHandle,
    is_shown: bool,
    /// The list, booted first; read at least once since shown.
    pub(crate) devices: Vec<Device>,
    pub(crate) listed: bool,
    picked: Option<String>,
    pub(crate) booting: Option<String>,
    /// The device the picture is of, while there is one.
    pub(crate) showing: Option<String>,
    pub(crate) status: Status,
    frame: Option<(Arc<Image>, Size)>,
    /// What the last verb did, or why it didn't.
    pub(crate) note: Option<String>,
    /// What Ask Agent handed the window's sheet last.
    pub(crate) asked: Option<String>,
    /// The camera's last picture, and what it hid.
    pub(crate) shot: Option<(PathBuf, String)>,
    kit: Kit,
    live: Option<Live>,
    view: Option<Rc<ScreenView>>,
    covered: bool,
    _covers: Option<Subscription>,
    reading: Option<Task<()>>,
    polling: Option<Task<()>>,
    /// Where the device's screen was laid, in the window's points.
    picture: Rc<Cell<Option<Rect>>>,
    /// A finger down on the screen, a ratio of it.
    finger: Option<Point>,
    /// The wheel's finger, lifted a moment after the last turn.
    scrolling: Option<(Point, Task<()>)>,
    /// What the agents' tools read of it, and how they press.
    seen: Arc<Seen>,
    _gestures: Task<()>,
}

impl Column {
    pub fn new(
        workspace: WeakEntity<Workspace>,
        reach: Reach,
        wishes: Rc<dyn Fn(&App) -> Wishes>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let covers = workspace.upgrade().map(|workspace| {
            cx.observe_in(&workspace, window, |this: &mut Self, workspace, _, cx| {
                let covered = workspace.read(cx).is_covered();
                if covered != this.covered {
                    this.covered = covered;
                    if covered && let Some(view) = &this.view {
                        view.place(None, 0.0);
                    }
                    cx.notify();
                }
            })
        });
        let (gestures, mut asked) = futures::channel::mpsc::unbounded::<Gesture>();
        let seen = Seen::new(gestures);
        let pressing = cx.spawn(async move |this, cx| {
            while let Some(gesture) = asked.next().await {
                if !Self::perform(&this, gesture, cx).await {
                    return;
                }
            }
        });
        Self {
            seen,
            _gestures: pressing,
            workspace,
            reach,
            asking: None,
            launched: None,
            pending: None,
            front: None,
            apns: Vec::new(),
            wishes,
            theme: ChromeTheme::default(),
            focus: cx.focus_handle(),
            is_shown: false,
            devices: Vec::new(),
            listed: false,
            picked: None,
            booting: None,
            showing: None,
            status: Status::Stopped,
            frame: None,
            note: None,
            asked: None,
            shot: None,
            kit: Kit::Untried,
            live: None,
            view: None,
            covered: false,
            _covers: covers,
            reading: None,
            polling: None,
            picture: Rc::new(Cell::new(None)),
            finger: None,
            scrolling: None,
        }
    }

    pub(crate) fn is_on(&self, cx: &App) -> bool {
        (self.wishes)(cx).is_on
    }

    pub(crate) fn has_simctl(&self) -> bool {
        self.reach.simctl.is_some()
    }

    pub fn set_shown(&mut self, shown: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.is_shown = shown;
        if shown && self.is_on(cx) && self.reach.simctl.is_some() {
            self.reading = Some(cx.spawn_in(window, async move |this, cx| {
                loop {
                    let Ok(simctl) = this.update(cx, |it, _| it.reach.simctl.clone()) else {
                        return;
                    };
                    let Some(simctl) = simctl else { return };
                    let devices =
                        cx.background_spawn(async move { simctl.devices(&Cancel::new()) }).await;
                    let listed =
                        this.update_in(cx, |it, window, cx| it.listed(devices, window, cx));
                    if listed.is_err() {
                        return;
                    }
                    cx.background_executor().timer(LIST_EVERY).await;
                }
            }));
            self.find_apns(window, cx);
        } else {
            // Nothing read, nothing followed, while it isn't seen.
            self.reading = None;
            self.stop_picture();
            self.listed = false;
        }
        cx.notify();
    }

    /// Another tab came to the front: its checkout's `.apns` files, for Push.
    pub(crate) fn look_at(
        &mut self,
        folder: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if folder != self.front {
            self.front = folder;
            self.apns.clear();
            if self.is_shown {
                self.find_apns(window, cx);
            }
        }
    }

    fn find_apns(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) = self.front.clone() else { return };
        let home = self.reach.home.clone();
        cx.spawn_in(window, async move |this, cx| {
            let found = cx
                .background_spawn(async move {
                    overterm_simulator::push::files(
                        &folder,
                        &home,
                        overterm_simulator::push::Limits::default(),
                    )
                })
                .await;
            let _ = this.update(cx, |it, _| it.apns = found);
        })
        .detach();
    }

    fn listed(&mut self, devices: Vec<Device>, window: &mut Window, cx: &mut Context<Self>) {
        self.devices = devices;
        self.listed = true;
        if let Some(booting) = &self.booting
            && self.devices.iter().any(|it| &it.udid == booting && it.is_booted)
        {
            self.booting = None;
        }
        self.settle(window, cx);
        cx.notify();
    }

    /// The device the column shows: the one picked when it is up or being
    /// booted, else the first booted, else the one picked, else the first.
    pub(crate) fn shown_device(&self) -> Option<&Device> {
        list::shown(&self.devices, self.picked.as_deref(), self.booting.as_deref())
    }

    /// The picture follows the device shown: started when it is booted and
    /// shown, stopped when it isn't.
    fn settle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.shown_device().cloned();
        let Some(device) = shown.filter(|it| it.is_booted) else {
            self.stop_picture();
            return;
        };
        if self.showing.as_deref() == Some(device.udid.as_str()) {
            return;
        }
        self.stop_picture();
        self.showing = Some(device.udid.clone());
        self.status = Status::Waiting;
        self.tell_agents();
        self.connect(device.udid, window, cx);
    }

    /// What the agents' tools read: the device on screen, its input live.
    fn tell_agents(&self) {
        let shown =
            self.shown_device().filter(|_| self.is_shown && self.showing.is_some()).cloned();
        self.seen.set(shown, self.takes_input());
    }

    fn stop_picture(&mut self) {
        self.live = None;
        self.polling = None;
        self.frame = None;
        self.showing = None;
        self.finger = None;
        self.scrolling = None;
        self.status = Status::Stopped;
        self.picture.set(None);
        if let Some(view) = &self.view {
            view.clear();
            view.place(None, 0.0);
        }
        self.tell_agents();
    }

    /// Live where Xcode's frameworks reach the device, else screenshots.
    fn connect(&mut self, udid: String, window: &mut Window, cx: &mut Context<Self>) {
        match &self.kit {
            Kit::Untried if self.reach.live.is_some() => {
                self.kit = Kit::Opening;
                let Some((processes, environment)) = self.reach.live.clone() else { return };
                cx.spawn_in(window, async move |this, cx| {
                    let developer = cx
                        .background_spawn(async move {
                            let xcode_select = PathBuf::from(simctl::XCODE_SELECT);
                            simctl::developer_directory(
                                &processes,
                                &xcode_select,
                                environment,
                                &Cancel::new(),
                            )
                        })
                        .await;
                    let _ = this.update_in(cx, |it, window, cx| {
                        // Opened on the main thread, once for the process.
                        let opened = developer.and_then(|it| overterm_simulator_kit::load(&it));
                        it.kit = opened.map_or(Kit::Absent, Kit::Open);
                        if it.showing.as_deref() == Some(udid.as_str()) {
                            it.connect(udid, window, cx);
                        }
                    });
                })
                .detach();
                return;
            }
            Kit::Untried => self.kit = Kit::Absent,
            Kit::Opening => return,
            Kit::Open(_) | Kit::Absent => {}
        }
        let reached = match self.open_live(&udid, cx) {
            Some(live) => {
                self.live = Some(live);
                Reached::Screen
            }
            None if matches!(self.kit, Kit::Open(_)) => Reached::NoScreen,
            None => Reached::NoXcode,
        };
        self.status = mirror::start(reached);
        if self.status == Status::Polling {
            self.poll(udid, window, cx);
        }
        self.tell_agents();
        cx.notify();
    }

    fn open_live(&mut self, udid: &str, cx: &mut Context<Self>) -> Option<Live> {
        let Kit::Open(kit) = &self.kit else { return None };
        let device = kit.device(udid)?;
        let (tell, mut drawn) = futures::channel::mpsc::unbounded::<()>();
        let screen = device.screen(Box::new(move || {
            let _ = tell.unbounded_send(());
        }))?;
        let input = device.input();
        let takes_input = input.is_some() && !geometry::suppresses_legacy_input(kit.version());
        let task = cx.spawn(async move |this, cx| {
            while drawn.next().await.is_some() {
                // Many at once are one redraw.
                while drawn.try_recv().is_ok() {}
                if this.update(cx, |it, cx| it.drawn(cx)).is_err() {
                    return;
                }
            }
        });
        Some(Live { screen, input, takes_input, _drawn: task })
    }

    fn drawn(&mut self, cx: &mut Context<Self>) {
        let (Some(live), Some(view)) = (&self.live, &self.view) else { return };
        view.show(&live.screen);
        // A rotation changes how it sits.
        cx.notify();
    }

    fn poll(&mut self, udid: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(simctl) = self.reach.simctl.clone() else { return };
        self.polling = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                let (simctl, id) = (simctl.clone(), udid.clone());
                let shot = cx
                    .background_spawn(async move {
                        simctl.screenshot(&id, Picture::Bmp, &Cancel::new())
                    })
                    .await;
                let frame = shot.and_then(|bytes| Some((bmp_size(&bytes)?, bytes)));
                let (status, wait) = mirror::after_screenshot(frame.is_some());
                let kept = this.update(cx, |it, cx| {
                    it.status = status;
                    if let Some((size, bytes)) = frame {
                        it.frame =
                            Some((Arc::new(Image::from_bytes(ImageFormat::Bmp, bytes)), size));
                    }
                    cx.notify();
                });
                if kept.is_err() {
                    return;
                }
                cx.background_executor().timer(wait.unwrap_or(SHOT_EVERY)).await;
            }
        }));
    }

    /// The device's screen, in pixels: the live one's, else the last frame's.
    fn natural(&self) -> Option<Size> {
        if let Some(live) = &self.live {
            let (width, height) = live.screen.pixels()?;
            return Some(Size { width: f64::from(width), height: f64::from(height) });
        }
        self.frame.as_ref().map(|it| it.1)
    }

    pub(crate) fn takes_input(&self) -> bool {
        self.live.as_ref().is_some_and(|it| it.takes_input)
    }

    pub(crate) fn has_home(&self) -> bool {
        self.takes_input()
            && self.live.as_ref().and_then(|it| it.input.as_ref()).is_some_and(Input::has_buttons)
    }

    /// An agent's tap or keys, pressed here, on the interface's thread; false
    /// once the column has gone.
    async fn perform(this: &WeakEntity<Self>, gesture: Gesture, cx: &mut gpui::AsyncApp) -> bool {
        match gesture {
            Gesture::Tap(at) => {
                let down = this.update(cx, |it, _| {
                    it.input().filter(|input| input.is_usable()).map(|input| {
                        input.touch(Touch::Down, at.x, at.y);
                    })
                });
                match down {
                    Err(_) => return false,
                    Ok(None) => return true,
                    Ok(Some(())) => {}
                }
                cx.background_executor().timer(hid::TAP).await;
                this.update(cx, |it, _| {
                    if let Some(input) = it.input() {
                        input.touch(Touch::Up, at.x, at.y);
                    }
                })
                .is_ok()
            }
            Gesture::Type(strokes) => {
                for stroke in strokes {
                    let pressed = this.update(cx, |it, _| {
                        if let Some(input) = it.input() {
                            if stroke.shift {
                                input.key(Direction::Down, agent::SHIFT_CODE);
                            }
                            input.key(Direction::Down, stroke.code);
                        }
                    });
                    if pressed.is_err() {
                        return false;
                    }
                    cx.background_executor().timer(hid::KEY_GAP).await;
                    let lifted = this.update(cx, |it, _| {
                        if let Some(input) = it.input() {
                            input.key(Direction::Up, stroke.code);
                            if stroke.shift {
                                input.key(Direction::Up, agent::SHIFT_CODE);
                            }
                        }
                    });
                    if lifted.is_err() {
                        return false;
                    }
                    cx.background_executor().timer(hid::KEY_GAP).await;
                }
                true
            }
        }
    }

    // What a person does.

    /// A device picked: shown, and kept at the next read even with another
    /// booted; one that isn't up is booted, as Swift's pane does.
    pub(crate) fn pick(&mut self, udid: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(device) = self.devices.iter().find(|it| it.udid == udid).cloned() else { return };
        self.picked = Some(device.udid.clone());
        self.note = None;
        if !device.is_booted {
            self.boot_device(device, window, cx);
        }
        self.settle(window, cx);
        cx.notify();
    }

    /// Boots the device shown: the person's press, never on its own.
    pub(crate) fn boot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(device) = self.shown_device().cloned() else { return };
        self.picked = Some(device.udid.clone());
        self.boot_device(device, window, cx);
    }

    fn boot_device(&mut self, device: Device, window: &mut Window, cx: &mut Context<Self>) {
        let Some(simctl) = self.reach.simctl.clone() else { return };
        if device.is_booted || self.booting.is_some() {
            return;
        }
        self.booting = Some(device.udid.clone());
        self.note = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let udid = device.udid.clone();
            let booted =
                cx.background_spawn(async move { simctl.boot(&udid, &Cancel::new()) }).await;
            let simctl = this.update(cx, |it, _| it.reach.simctl.clone()).ok().flatten();
            let devices = match simctl {
                Some(simctl) => {
                    cx.background_spawn(async move { simctl.devices(&Cancel::new()) }).await
                }
                None => Vec::new(),
            };
            let _ = this.update_in(cx, |it, window, cx| {
                if it.booting.as_deref() == Some(device.udid.as_str()) {
                    it.booting = None;
                }
                if let Err(failure) = booted {
                    it.note = Some(mirror::boot_failure(&device.name, &failure.said()));
                }
                it.listed(devices, window, cx);
            });
        })
        .detach();
    }

    pub(crate) fn home(&mut self, cx: &mut Context<Self>) {
        let Some(input) =
            self.live.as_ref().filter(|it| it.takes_input).and_then(|it| it.input.as_ref())
        else {
            return;
        };
        if !input.is_usable() {
            return;
        }
        input.button(Direction::Down, Button::Home);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(hid::PRESS).await;
            let _ = this.update(cx, |it, _| {
                if let Some(input) = it.live.as_ref().and_then(|it| it.input.as_ref()) {
                    input.button(Direction::Up, Button::Home);
                }
            });
        })
        .detach();
    }

    /// One of the Device menu's settings on the device shown: Shut Down asked,
    /// Erase asked with the device's name typed.
    /// The header's Ask Agent (Swift's `askAboutSimulator`): the device the
    /// tools act on, whether it takes taps, and its masked screenshot kept as
    /// a file, to an agent the person picks in the window's sheet.
    pub(crate) fn ask_agent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(simctl) = self.reach.simctl.clone() else { return };
        let (seen, masked) = (self.seen.clone(), (self.wishes)(cx).mask_screenshots);
        let folder = self.front.clone();
        self.note = Some("Taking a screenshot for the agent…".to_owned());
        cx.notify();
        let made = cx.background_spawn(async move { crate::agents::brief(&simctl, &seen, masked) });
        cx.spawn_in(window, async move |this, cx| {
            let made = made.await;
            let _ = this.update_in(cx, |it, window, cx| {
                let Some(text) = made else {
                    it.note = Some(
                        "No simulator is booted: boot one to ask an agent about it.".to_owned(),
                    );
                    cx.notify();
                    return;
                };
                it.note = None;
                it.asked = Some(text.clone());
                cx.notify();
                let brief = Brief {
                    subject: "the simulator's screen".to_owned(),
                    text,
                    is_made: true,
                    folder,
                    ..Brief::default()
                };
                let workspace = it.workspace.clone();
                window.defer(cx, move |window, cx| {
                    let _ = workspace.update(cx, |it, cx| it.ask_agent(brief, window, cx));
                });
            });
        })
        .detach();
    }

    /// The camera (Swift's `takeScreenshot`): the booted device's screen at
    /// its own resolution, masked by what OCR reads on it unless `masked` is
    /// false (⌥-click), kept as a file in the run's own folder and copied —
    /// an isolated run's copy is its own clipboard's, the file's path. When
    /// the text can't be read, nothing is kept and the note says why.
    pub(crate) fn take_screenshot(&mut self, masked: bool, cx: &mut Context<Self>) {
        let Some(simctl) = self.reach.simctl.clone() else { return };
        let Some(device) = self.shown_device().filter(|it| it.is_booted).cloned() else { return };
        self.note = Some("Taking a screenshot…".to_owned());
        cx.notify();
        let folder = simctl.scratch().join("screenshots");
        let taken = cx.background_spawn(async move {
            let shot = crate::agents::picture(&device, &simctl, masked)?;
            let file = overterm_simulator::shots::save(&shot.png, &device.name, &folder)
                .map_err(|it| format!("The screenshot couldn't be kept: {it}"))?;
            Ok::<_, String>((shot, file))
        });
        cx.spawn(async move |this, cx| {
            let taken = taken.await;
            let _ = this.update(cx, |it, cx| {
                match taken {
                    Ok((shot, file)) => {
                        let name = file.file_name().map(|it| it.to_string_lossy().into_owned());
                        it.note = Some(format!(
                            "Copied {} — {}",
                            name.unwrap_or_default(),
                            shot.caption()
                        ));
                        it.shot = Some((file.clone(), shot.caption()));
                        if it.reach.isolated {
                            let path = file.display().to_string();
                            let _ = it.workspace.update(cx, |it, cx| it.copy(path, cx));
                        } else {
                            let image = Image::from_bytes(ImageFormat::Png, shot.png);
                            cx.write_to_clipboard(gpui::ClipboardItem::new_image(&image));
                        }
                    }
                    Err(why) => {
                        it.note = Some(format!("No screenshot was taken: {why}"));
                        it.shot = None;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn apply(&mut self, setting: Setting, window: &mut Window, cx: &mut Context<Self>) {
        let Some(device) = self.shown_device().cloned() else { return };
        if setting.needs_booted() && !device.is_booted {
            self.note = Some(format!("{} isn't booted.", device.name));
            cx.notify();
            return;
        }
        let asks = match &setting {
            Setting::Shutdown => Some(Confirmation {
                title: format!("Shut down {}?", device.name).into(),
                lines: vec![
                    format!("xcrun simctl shutdown {}", device.udid).into(),
                    "The apps running on it stop. Its contents are kept: boot it again from the picker.".into(),
                ],
                button: "Shut Down".into(),
                ..Confirmation::default()
            }),
            Setting::Erase => Some(Confirmation {
                title: format!("Erase {}?", device.name).into(),
                is_grave: true,
                lines: vec![
                    format!("xcrun simctl erase {}", device.udid).into(),
                    "Every app and all of its data on this simulator are deleted.".into(),
                ],
                typed: Some(device.name.clone().into()),
                button: "Erase".into(),
                is_destructive: true,
                ..Confirmation::default()
            }),
            _ => None,
        };
        let Some(asks) = asks else { return self.run_setting(setting, device, window, cx) };
        let (this, workspace) = (cx.weak_entity(), self.workspace.clone());
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| {
                let answered = move |yes: bool, window: &mut Window, cx: &mut App| {
                    if yes {
                        let _ =
                            this.update(cx, |it, cx| it.run_setting(setting, device, window, cx));
                    }
                };
                it.confirm(asks, answered, window, cx);
            });
        });
    }

    fn run_setting(
        &mut self,
        setting: Setting,
        device: Device,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(simctl) = self.reach.simctl.clone() else { return };
        cx.spawn_in(window, async move |this, cx| {
            let (asked, udid) = (setting.clone(), device.udid.clone());
            let done = cx
                .background_spawn(async move { simctl.apply(&asked, &udid, &Cancel::new()) })
                .await;
            let _ = this.update_in(cx, |it, window, cx| {
                it.note = Some(match done {
                    Ok(()) => setting.done(&device.name),
                    Err(failure) => {
                        format!("{}: {}", setting.failure(), setting::first_line(&failure.said()))
                    }
                });
                if setting.changes_devices() {
                    it.reread(window, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The list read again now, after a verb that changed it.
    fn reread(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(simctl) = self.reach.simctl.clone() else { return };
        cx.spawn_in(window, async move |this, cx| {
            let devices = cx.background_spawn(async move { simctl.devices(&Cancel::new()) }).await;
            let _ = this.update_in(cx, |it, window, cx| it.listed(devices, window, cx));
        })
        .detach();
    }

    pub(crate) fn device_entries(&self, cx: &Context<Self>) -> Vec<Entry> {
        let shown = self.shown_device().map(|it| it.udid.clone());
        self.devices
            .iter()
            .map(|device| {
                let (this, udid) = (cx.weak_entity(), device.udid.clone());
                let label = if device.is_booted {
                    format!("{} · booted", device.label())
                } else {
                    device.label()
                };
                MenuItem::new(label, move |window, cx| {
                    let _ = this.update(cx, |it, cx| it.pick(&udid, window, cx));
                })
                .checked(shown.as_deref() == Some(device.udid.as_str()))
                .into()
            })
            .collect()
    }

    pub(crate) fn settings_entries(&self, cx: &Context<Self>) -> Vec<Entry> {
        let booted = self.shown_device().is_some_and(|it| it.is_booted);
        let this = cx.weak_entity();
        let item = |label: &str, setting: Setting, enabled: bool| -> Entry {
            let this = this.clone();
            MenuItem::new(label.to_owned(), move |window, cx| {
                let setting = setting.clone();
                let _ = this.update(cx, |it, cx| it.apply(setting, window, cx));
            })
            .enabled(enabled)
            .into()
        };
        let sizes = ContentSize::ALL
            .into_iter()
            .map(|size| item(&size.title(), Setting::ContentSize(size), booted))
            .collect();
        let mut entries: Vec<Entry> = crate::asks::Ask::ALL
            .into_iter()
            .map(|ask| {
                let this = this.clone();
                MenuItem::new(ask.title(), move |window, cx| {
                    let _ = this.update(cx, |it, cx| it.ask(ask, window, cx));
                })
                .enabled(booted)
                .into()
            })
            .collect();
        entries.push(self.push_entry(booted, cx));
        entries.push(self.privacy_entry(booted, cx));
        entries.push(Entry::Line);
        entries.extend([
            item("Light Appearance", Setting::Appearance { dark: false }, booted),
            item("Dark Appearance", Setting::Appearance { dark: true }, booted),
            MenuItem::open("Content Size", sizes).enabled(booted).into(),
            item("Increase Contrast On", Setting::IncreaseContrast(true), booted),
            item("Increase Contrast Off", Setting::IncreaseContrast(false), booted),
            Entry::Line,
            item("Tidy Status Bar (9:41)", Setting::StatusBarOverride, booted),
            item("Clear Status Bar", Setting::StatusBarClear, booted),
            item("Clear Simulated Location", Setting::LocationClear, booted),
            Entry::Line,
            item("Shut Down…", Setting::Shutdown, booted),
            // Only a device that is shut down can be erased.
            item("Erase…", Setting::Erase, !booted && self.shown_device().is_some()),
        ]);
        entries
    }

    /// Push ▸ the checkout's `.apns` files.
    fn push_entry(&self, booted: bool, cx: &Context<Self>) -> Entry {
        if self.apns.is_empty() {
            return MenuItem::new("Push (no .apns file in this checkout)", |_, _| {})
                .enabled(false)
                .into();
        }
        let files = self
            .apns
            .iter()
            .map(|file| {
                let shown = self
                    .front
                    .as_ref()
                    .and_then(|front| file.strip_prefix(front).ok())
                    .unwrap_or(file)
                    .to_string_lossy()
                    .into_owned();
                let (this, file) = (cx.weak_entity(), file.clone());
                MenuItem::new(shown, move |window, cx| {
                    let file = file.clone();
                    let _ = this.update(cx, |it, cx| it.push(file, window, cx));
                })
                .into()
            })
            .collect();
        MenuItem::open("Push", files).enabled(booted).into()
    }

    /// Privacy ▸ grant, revoke or reset ▸ a service.
    fn privacy_entry(&self, booted: bool, cx: &Context<Self>) -> Entry {
        let actions = PrivacyAction::ALL
            .into_iter()
            .map(|action| {
                let services = PrivacyService::ALL
                    .into_iter()
                    .map(|service| {
                        let this = cx.weak_entity();
                        MenuItem::new(service.raw(), move |window, cx| {
                            let _ =
                                this.update(cx, |it, cx| it.privacy(action, service, window, cx));
                        })
                        .into()
                    })
                    .collect();
                MenuItem::open(action.title(), services).into()
            })
            .collect();
        MenuItem::open("Privacy", actions).enabled(booted).into()
    }

    fn open_menu(
        &self,
        entries: Vec<Entry>,
        at: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let workspace = self.workspace.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.open_menu(entries, at, window, cx));
        });
    }

    fn close(&self, window: &mut Window, cx: &mut Context<Self>) {
        let workspace = self.workspace.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.close_aside(SIMULATOR.id, window, cx));
        });
    }

    // The screen, pressed.

    fn ratio_at(&self, at: gpui::Point<Pixels>) -> Option<Point> {
        let point = Point { x: f64::from(at.x), y: f64::from(at.y) };
        geometry::ratio(point, self.picture.get()?, true)
    }

    fn input(&self) -> Option<&Input> {
        self.live.as_ref().filter(|it| it.takes_input).and_then(|it| it.input.as_ref())
    }

    fn pressed(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let Some(at) = self.ratio_at(event.position) else { return };
        let Some(input) = self.input() else { return };
        if !input.is_usable() {
            return;
        }
        input.touch(Touch::Down, at.x, at.y);
        self.finger = Some(at);
    }

    fn moved(&mut self, event: &MouseMoveEvent) {
        if self.finger.is_none() || event.pressed_button != Some(MouseButton::Left) {
            return;
        }
        let Some(picture) = self.picture.get() else { return };
        let point = Point { x: f64::from(event.position.x), y: f64::from(event.position.y) };
        let at = geometry::lifted(point, picture, true);
        if let Some(input) = self.input() {
            input.touch(Touch::Moved, at.x, at.y);
        }
        self.finger = Some(at);
    }

    fn released(&mut self, event: &MouseUpEvent) {
        if self.finger.take().is_none() {
            return;
        }
        let Some(picture) = self.picture.get() else { return };
        let point = Point { x: f64::from(event.position.x), y: f64::from(event.position.y) };
        let at = geometry::lifted(point, picture, true);
        if let Some(input) = self.input() {
            input.touch(Touch::Up, at.x, at.y);
        }
    }

    /// The wheel as a finger: down where it is, moved with the wheel, lifted
    /// a moment after the last turn.
    fn wheeled(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let Some(picture) = self.picture.get() else { return };
        let Some(input) = self.input() else { return };
        let delta = event.delta.pixel_delta(px(16.0));
        let delta = Point { x: -f64::from(delta.x), y: -f64::from(delta.y) };
        let size = Size { width: picture.width, height: picture.height };
        let finger = match &self.scrolling {
            Some((finger, _)) => *finger,
            None => {
                let start = self.ratio_at(event.position).unwrap_or(Point { x: 0.5, y: 0.5 });
                if !input.is_usable() {
                    return;
                }
                input.touch(Touch::Down, start.x, start.y);
                start
            }
        };
        let moved = geometry::scrolled(finger, delta, size);
        input.touch(Touch::Moved, moved.x, moved.y);
        let lifts = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(hid::SCROLL_END).await;
            let _ = this.update(cx, |it, _| {
                if let Some((at, _)) = it.scrolling.take()
                    && let Some(input) = it.input()
                {
                    input.touch(Touch::Up, at.x, at.y);
                }
            });
        });
        self.scrolling = Some((moved, lifts));
    }

    fn key(&mut self, event: &KeyDownEvent) {
        let Some(input) = self.input() else { return };
        let keystroke = &event.keystroke;
        if keystroke.modifiers.platform || keystroke.modifiers.control {
            return;
        }
        let stroke = named_key(&keystroke.key)
            .map(|code| agent::Stroke { code, shift: false })
            .or_else(|| agent::stroke(keystroke.key_char.as_deref()?));
        let Some(stroke) = stroke else { return };
        if !input.is_usable() {
            return;
        }
        if stroke.shift {
            input.key(Direction::Down, agent::SHIFT_CODE);
        }
        input.key(Direction::Down, stroke.code);
        input.key(Direction::Up, stroke.code);
        if stroke.shift {
            input.key(Direction::Up, agent::SHIFT_CODE);
        }
    }

    // Drawn.

    fn words(&self, text: impl Into<String>) -> AnyElement {
        div()
            .id("simulator.words")
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .px(px(24.0))
            .text_size(px(12.0))
            .text_color(self.theme.text2)
            .child(text.into())
            .into_any_element()
    }

    fn body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if !self.is_on(cx) {
            return self.words("The simulator is off: Settings ▸ Browser ▸ Simulator.");
        }
        if self.reach.simctl.is_none() {
            return self.words(
                "No iOS simulator here: xcrun simctl wasn't found. Install Xcode to have one.",
            );
        }
        if !self.listed {
            return self.words("Looking for the simulators…");
        }
        let Some(device) = self.shown_device().cloned() else {
            return self
                .words("This Mac has no iOS simulator. Add one in Xcode ▸ Settings ▸ Components.");
        };
        if !device.is_booted {
            let booting = self.booting.as_deref() == Some(device.udid.as_str());
            let says = if booting {
                format!("Booting {}…", device.name)
            } else {
                format!("{} isn't running.", device.name)
            };
            let theme = self.theme;
            let boot = (!booting).then(|| {
                div()
                    .id("simulator.boot")
                    .px(px(10.0))
                    .py(px(4.0))
                    .rounded(px(6.0))
                    .bg(theme.row_hovered)
                    .text_size(px(12.0))
                    .text_color(theme.text)
                    .cursor_pointer()
                    .child("Boot")
                    .on_click(cx.listener(|this, _, window, cx| this.boot(window, cx)))
            });
            return div()
                .size_full()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .items_center()
                .justify_center()
                .text_size(px(12.0))
                .text_color(theme.text2)
                .child(says)
                .children(boot)
                .into_any_element();
        }
        let Some(natural) = self.natural() else {
            return self.words(mirror::screen_value(Status::Waiting, false, true));
        };
        if self.live.is_some() && self.view.is_none() {
            self.view = ScreenView::new(window).map(Rc::new);
            if let (Some(view), Some(live)) = (&self.view, &self.live) {
                view.show(&live.screen);
            }
        }
        self.screen(natural, cx)
    }

    fn screen(&self, natural: Size, cx: &mut Context<Self>) -> AnyElement {
        let picture = self.picture.clone();
        let laid = self.live.is_some() && !self.covered && self.is_shown;
        let view = self.view.clone();
        let frame = self.frame.as_ref().filter(|_| self.live.is_none()).map(|it| it.0.clone());
        let thickness = geometry::THICKNESS;
        let painted = canvas(
            move |bounds, _, _| {
                let room = rect_of(bounds);
                let layout = geometry::layout(natural, room, thickness);
                picture.set(layout.map(|it| it.screen));
                if let Some(view) = &view {
                    let place = layout.filter(|_| laid).map(|it| place_of(it.screen));
                    view.place(place, layout.map_or(0.0, |it| it.radius));
                }
                layout
            },
            |_, layout: Option<Layout>, window, _| {
                if let Some(layout) = layout {
                    let body = bounds_of(layout.body);
                    window.paint_quad(
                        fill(body, BODY).corner_radii(px((layout.radius + 10.0) as f32)),
                    );
                }
            },
        )
        .absolute()
        .size_full();
        let inset = px((thickness + 2.0) as f32);
        let shot = frame.map(|image| {
            div()
                .absolute()
                .size_full()
                .p(inset)
                .child(img(image).size_full().object_fit(ObjectFit::Contain))
        });
        div()
            .id("simulator.screen")
            .relative()
            .size_full()
            .child(painted)
            .children(shot)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, window, cx| this.pressed(event, window, cx)),
            )
            .on_mouse_move(cx.listener(|this, event, _, _| this.moved(event)))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, event, _, _| this.released(event)))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, event, _, _| this.released(event)),
            )
            .on_scroll(cx.listener(|this, event, _, cx| this.wheeled(event, cx)))
            .into_any_element()
    }

    pub(crate) fn status_words(&self) -> String {
        let booted = self.shown_device().is_some_and(|it| it.is_booted);
        mirror::screen_value(self.status, self.takes_input(), booted).to_owned()
    }

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let label = self.shown_device().map_or_else(|| "No device".to_owned(), Device::label);
        let picker = div()
            .id("simulator.device")
            .flex()
            .items_center()
            .gap(px(4.0))
            .px(px(6.0))
            .py(px(2.0))
            .rounded(px(5.0))
            .min_w_0()
            .text_size(px(12.0))
            .text_color(theme.text)
            .cursor_pointer()
            .hover(move |it| it.bg(theme.row_hovered))
            .child(div().min_w_0().text_ellipsis().whitespace_nowrap().child(label))
            .child(overterm_window::icon(Icon::DOWN, px(10.0), theme.text3))
            .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                let entries = this.device_entries(cx);
                if !entries.is_empty() {
                    this.open_menu(entries, event.position(), window, cx);
                }
            }));
        let home = self.has_home().then(|| {
            button("simulator.home", Icon::UP, px(14.0), "Home", &theme)
                .on_click(cx.listener(|this, _, _, cx| this.home(cx)))
        });
        let booted = self.devices.iter().any(|it| it.is_booted);
        let ask = (booted && self.has_simctl()).then(|| {
            button("simulator.askAgent", Icon::SPEECH, px(14.0), "Ask Agent", &theme)
                .on_click(cx.listener(|this, _, window, cx| this.ask_agent(window, cx)))
        });
        let camera = self.shown_device().is_some_and(|it| it.is_booted).then(|| {
            button("simulator.camera", Icon::FOCUS, px(14.0), "Screenshot (⌥: unmasked)", &theme)
                .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                    this.take_screenshot(!event.modifiers().alt, cx);
                }))
        });
        let device_menu = button("simulator.menu", Icon::MORE, px(14.0), "Device", &theme)
            .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                let entries = this.settings_entries(cx);
                this.open_menu(entries, event.position(), window, cx);
            }));
        let close = button("simulator.close", Icon::CLOSE, px(14.0), "Close", &theme)
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        panel_header("Simulator", "The iOS simulator beside the terminal", &theme)
            .child(picker)
            .children(home)
            .children(camera)
            .children(ask)
            .child(device_menu)
            .child(close)
    }
}

impl Render for Column {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if (self.live.is_none() || self.covered || !self.is_shown)
            && let Some(view) = &self.view
        {
            view.place(None, 0.0);
        }
        let theme = self.theme;
        let body = self.body(window, cx);
        let status = self.showing.as_ref().map(|_| self.status_words());
        let note = self.note.clone();
        div()
            .id("simulator")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event, _, _| this.key(event)))
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.card)
            .child(self.header(cx))
            .children(self.asking_row())
            .child(div().flex_1().min_h_0().child(body))
            .child(
                div()
                    .flex_none()
                    .px(px(12.0))
                    .py(px(6.0))
                    .text_size(px(11.0))
                    .text_color(theme.text3)
                    .children(note.or(status)),
            )
    }
}

/// A key AppKit names rather than types, by its virtual key code.
fn named_key(key: &str) -> Option<u16> {
    Some(match key {
        "enter" => 36,
        "tab" => 48,
        "space" => 49,
        "backspace" => 51,
        "escape" => 53,
        "delete" => 117,
        "left" => 123,
        "right" => 124,
        "down" => 125,
        "up" => 126,
        _ => return None,
    })
}

/// A BMP's width and height, from its header; none for anything else.
pub(crate) fn bmp_size(bytes: &[u8]) -> Option<Size> {
    if bytes.len() < 26 || &bytes[..2] != b"BM" {
        return None;
    }
    let word =
        |at: usize| i32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    let (width, height) = (word(18), word(22).unsigned_abs());
    (width > 0 && height > 0).then(|| Size { width: f64::from(width), height: f64::from(height) })
}

fn rect_of(bounds: Bounds<Pixels>) -> Rect {
    Rect {
        x: f64::from(bounds.origin.x),
        y: f64::from(bounds.origin.y),
        width: f64::from(bounds.size.width),
        height: f64::from(bounds.size.height),
    }
}

fn bounds_of(rect: Rect) -> Bounds<Pixels> {
    Bounds::new(
        gpui::point(px(rect.x as f32), px(rect.y as f32)),
        gpui::size(px(rect.width as f32), px(rect.height as f32)),
    )
}

fn place_of(rect: Rect) -> Place {
    Place { x: rect.x, y: rect.y, width: rect.width, height: rect.height }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bmp_says_its_size_and_nothing_else_does() {
        let mut header = b"BM".to_vec();
        header.resize(26, 0);
        header[18..22].copy_from_slice(&1206i32.to_le_bytes());
        header[22..26].copy_from_slice(&(-2622i32).to_le_bytes());
        assert_eq!(bmp_size(&header), Some(Size { width: 1206.0, height: 2622.0 }));
        assert_eq!(bmp_size(b"BM-pixels"), None);
        assert_eq!(bmp_size(&[0x89, b'P', b'N', b'G']), None);
    }

    #[test]
    fn keys_named_are_appkits_codes() {
        assert_eq!(named_key("enter"), Some(36));
        assert_eq!(named_key("a"), None);
    }
}
