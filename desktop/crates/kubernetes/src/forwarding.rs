//! Port forwards as the page has them: the card that asks for one, the question on
//! production, and the section that lists them.

use gpui::accesskit::Role;
use gpui::{
    AnyElement, App, Context as Cx, Div, FontWeight, SharedString, Window, div, prelude::*, px,
};
use overterm_command_line::quote::quoted;
use overterm_kube::Context;
use overterm_kube::forward::{Offered, Target, free_port, typed, unusable};
use overterm_kube_detail::object::Place;
use overterm_resource_list::head;
use overterm_window::{Confirmation, color, push, status, tip};

use crate::changing::{BUSY, OFF, ONE, in_context};
use crate::detail::view::alone;
use crate::forwards::{Forward, Goes, Kept, State, Wanted};
use crate::page::{Over, Page, Shows};
use crate::panel::Typed;

const NO_PORTS: &str = "Only a pod, a Service, a Deployment or a StatefulSet is forwarded to.";
const NO_FREE: &str = "No free port was found on this computer.";
const MOVED: &str = "Nothing was forwarded: the page went elsewhere while it was checked.";
const FOR_ALL: &str = "of all contexts, until Overterm quits; listed again after that";
const NONE: &str = "No forward leads to it now  f starts one";

#[derive(Clone, Copy)]
enum Begins {
    /// Whether it is opened once it listens.
    New(bool),
    /// One of the list, which stopped.
    Again(u64),
}

/// What the card asks about.
pub struct Asks {
    pub context: Context,
    pub target: Target,
    /// Each with a near end that was free as the card came.
    pub offered: Vec<(Offered, u16)>,
    /// The one the field was filled by.
    pub chosen: usize,
    /// That nobody knows whether this person may.
    pub note: Option<String>,
}

impl Asks {
    fn pair(&self) -> String {
        let of = |(it, local): &(Offered, u16)| format!("{local}:{}", it.port);
        self.offered.get(self.chosen).map(of).unwrap_or_default()
    }

    /// Goes along the ports; what the field is to say then.
    pub fn step(&mut self, by: isize) -> Option<String> {
        let count = self.offered.len();
        if count == 0 {
            return None;
        }
        self.chosen = (self.chosen as isize + by).rem_euclid(count as isize) as usize;
        Some(self.pair())
    }
}

impl Page {
    /// Why nobody forwards to those, as far as it is known without asking.
    pub fn why_not_forward(&self, places: &[Place], cx: &App) -> Option<String> {
        let looks = self.looks.as_ref()?;
        let target = match places {
            [] => return Some("Nothing is selected.".into()),
            [one] => Target::of(one),
            _ => return Some(ONE.into()),
        };
        let Some(target) = target else { return Some(NO_PORTS.into()) };
        self.clusters.read(cx).ways()?.refused_forward(&looks.context, &target)
    }

    /// `f`, and `F` with `is_quick`: the first port, at once, and opened when it is there.
    pub fn forward_chosen(&mut self, is_quick: bool, window: &mut Window, cx: &mut Cx<Self>) {
        match self.target() {
            Ok(places) => self.forward_these(places, is_quick, window, cx),
            Err(why) => self.say(why, cx),
        }
    }

    pub fn forward_these(
        &mut self,
        places: Vec<Place>,
        is_quick: bool,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) {
        let why = match self.changing {
            Some(_) => Some(BUSY.to_owned()),
            None => self.why_not_forward(&places, cx),
        };
        if let Some(why) = why {
            return self.say(why, cx);
        }
        let Some(target) = places.first().and_then(Target::of) else { return };
        let clusters = self.clusters.read(cx);
        let (Some(looks), Some(ways)) = (&self.looks, clusters.ways().cloned()) else {
            return self.say(OFF, cx);
        };
        let (context, taken) = (looks.context.clone(), clusters.taken_ports());
        let may = ways.may_forward(&context, &target);
        let offers = ways.offers(&context, &target);
        let reads = cx.background_executor().spawn(async move {
            let (note, offered) = futures::future::try_join(may, offers).await?;
            let near = |it: Offered| {
                // The same number is easier to remember; a quick one takes any.
                let wanted = Some(it.port).filter(|it| !is_quick && *it >= 1024);
                free_port(wanted, &taken).map(|local| (it, local))
            };
            let some = if is_quick { 1 } else { offered.len() };
            let offered: Option<Vec<_>> = offered.into_iter().take(some).map(near).collect();
            Ok::<_, String>((note, offered.ok_or(NO_FREE)?))
        });
        self.say(format!("Checking… {target}"), cx);
        self.changing = Some(cx.spawn_in(window, async move |this, cx| {
            let read = reads.await;
            let _ = this.update_in(cx, |this, window, cx| {
                (this.changing, this.says) = (None, None);
                cx.notify();
                let (note, offered) = match read {
                    Ok(read) => read,
                    Err(why) => return this.say(why, cx),
                };
                if !this.is_still(&context) {
                    return this.say(MOVED, cx);
                }
                let asks = Asks { context, target, offered, chosen: 0, note };
                match (is_quick, asks.offered.first()) {
                    (true, Some((it, local))) => {
                        let goes = Goes {
                            target: asks.target.clone(),
                            remote: it.port,
                            local: *local,
                            is_https: it.is_https(),
                        };
                        let wanted = Wanted { context: asks.context.clone(), goes };
                        this.forwards_to(wanted, Begins::New(true), asks.note, window, cx);
                    }
                    (true, None) => {
                        this.say(
                            format!("{} names no port  f takes one you type", asks.target),
                            cx,
                        );
                    }
                    (false, _) => this.open_forward_card(asks, window, cx),
                }
            });
        }));
    }

    /// Whether the page is still where something was asked for, with nothing over it.
    fn is_still(&self, context: &Context) -> bool {
        self.is_shown
            && self.over.is_none()
            && self.looks.as_ref().is_some_and(|it| it.context.name == context.name)
    }

    fn open_forward_card(&mut self, asks: Asks, window: &mut Window, cx: &mut Cx<Self>) {
        let (field, _hears) = self.asks("local:remote", window, cx);
        field.update(cx, |it, cx| {
            it.set_text(&asks.pair(), cx);
            it.select_all(cx);
        });
        self.over = Some(Over::Forward { asks: Box::new(asks), field, why: None, _hears });
        cx.notify();
    }

    /// `↩` in the card. Whether the near end is free is asked of the system beside the
    /// interface.
    pub fn forward_typed(&mut self, window: &mut Window, cx: &mut Cx<Self>) {
        let is_busy = self.changing.is_some();
        let Some(Over::Forward { asks, field, why, .. }) = &mut self.over else { return };
        if is_busy {
            return;
        }
        let (local, remote) = match typed(field.read(cx).text()) {
            Ok(pair) => pair,
            Err(it) => {
                *why = Some(it);
                return cx.notify();
            }
        };
        let offered = asks.offered.iter().map(|it| &it.0).find(|it| it.port == remote);
        let is_https = offered.map_or(matches!(remote, 443 | 8443), Offered::is_https);
        let (context, target) = (asks.context.clone(), asks.target.clone());
        let wanted = Wanted { context, goes: Goes { target, remote, local, is_https } };
        let taken = self.clusters.read(cx).taken_ports();
        let looks = cx.background_executor().spawn(async move { unusable(local, &taken) });
        self.changing = Some(cx.spawn_in(window, async move |this, cx| {
            let unusable = looks.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.changing = None;
                cx.notify();
                // It was closed meanwhile.
                let Some(Over::Forward { asks, why, .. }) = &mut this.over else { return };
                if unusable.is_some() {
                    *why = unusable;
                    return;
                }
                let note = asks.note.take();
                this.close_over(window, cx);
                this.forwards_to(wanted, Begins::New(false), note, window, cx);
            });
        }));
    }

    /// On production it is asked first, once for each target as long as the app runs.
    fn forwards_to(
        &mut self,
        wanted: Wanted,
        begins: Begins,
        note: Option<String>,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) {
        let Wanted { context, goes: Goes { target, .. } } = &wanted;
        let has_agreed = self.clusters.read(cx).has_agreed(context, target);
        if !context.is_as_production() || has_agreed {
            return self.begins_forward(wanted, begins, cx);
        }
        let stands = self.window.read_with(cx, |it, cx| it.confirmation(cx).is_some());
        // One that is listed is of any context.
        let is_still = match begins {
            Begins::New(_) => self.is_still(context),
            Begins::Again(_) => self.is_shown && self.over.is_none(),
        };
        if !is_still || stands.unwrap_or(true) {
            return self.say(MOVED, cx);
        }
        let asks = question(&wanted, note);
        let page = cx.weak_entity();
        let answered = move |yes: bool, _: &mut Window, cx: &mut App| {
            let _ = page.update(cx, |it, cx| {
                if !yes {
                    return it.say("Nothing was forwarded.", cx);
                }
                let (context, target) = (&wanted.context, &wanted.goes.target);
                it.clusters.update(cx, |it, _| it.agrees(context, target));
                it.begins_forward(wanted, begins, cx);
            });
        };
        let _ = self.window.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
    }

    fn begins_forward(&mut self, wanted: Wanted, begins: Begins, cx: &mut Cx<Self>) {
        let opens = match begins {
            Begins::New(opens) => opens,
            Begins::Again(id) => {
                return self.clusters.update(cx, |it, cx| it.start_forward_again(id, cx));
            }
        };
        self.say(format!("Forwarding {}…  9 lists it", wanted.goes.said()), cx);
        let id = self.clusters.update(cx, |it, cx| it.start_forward(wanted, cx));
        (self.started, self.forward) = (Some((id, opens)), Some(id));
    }

    /// What became of the one that this page started last.
    pub fn hear_forward(&mut self, cx: &mut Cx<Self>) {
        let Some((id, opens)) = self.started else { return };
        let of = |it: &Forward| (it.state.clone(), it.kept.goes.said(), it.kept.goes.url());
        let Some((state, said, url)) = self.clusters.read(cx).forward(id).map(of) else {
            self.started = None;
            return;
        };
        let words = match state {
            State::Checks | State::Finds | State::Starts(_) => return,
            State::Goes(_) if opens => {
                self.open_address(url, cx);
                said
            }
            State::Goes(_) => format!("{said}  o opens it, 9 lists it"),
            State::Kept | State::Waits(_) | State::Stopped(_) => {
                format!("{said}: {}", state.said())
            }
        };
        self.started = None;
        self.says = Some(words);
    }

    /// In the browser beside the terminal.
    fn open_address(&self, url: String, cx: &mut Cx<Self>) {
        let (own, workspace, types) = (self.own, self.window.clone(), self.types.clone());
        cx.defer(move |cx| {
            let _ = own.update(cx, |_, window, cx| {
                let _ = workspace.update(cx, |it, cx| types(it, Typed::Address(url), window, cx));
            });
        });
    }

    /// `o`: the one that is selected, else the one that leads to the chosen object.
    pub fn open_forward(&mut self, cx: &mut Cx<Self>) {
        let clusters = self.clusters.read(cx);
        let found = if self.shows == Shows::Forwards {
            self.forward.and_then(|id| clusters.forward(id))
        } else {
            let target = match self.target() {
                Ok(places) => places.first().filter(|_| places.len() == 1).and_then(Target::of),
                Err(why) => return self.say(why, cx),
            };
            let name = self.looks.as_ref().map(|it| &it.context.name);
            let is_its = |it: &&Forward| {
                Some(&it.kept.goes.target) == target.as_ref() && Some(&it.kept.context) == name
            };
            clusters.forwards().iter().filter(is_its).max_by_key(|it| goes(it))
        };
        match found.map(|it| (goes(it), it.kept.goes.url(), it.state.said())) {
            Some((true, url, _)) => self.open_address(url, cx),
            Some((false, _, said)) => self.say(said, cx),
            None if self.shows == Shows::Forwards => self.say("Nothing is selected.", cx),
            None => self.say(NONE, cx),
        }
    }

    // The section.

    /// Along the list. Whether the key was for that.
    pub fn forwards_key(&mut self, key: &str, cx: &mut Cx<Self>) -> bool {
        if self.shows != Shows::Forwards {
            return false;
        }
        let ids: Vec<_> = self.clusters.read(cx).forwards().iter().map(|it| it.id).collect();
        let at = ids.iter().position(|it| Some(*it) == self.forward);
        let Some(last) = ids.len().checked_sub(1) else { return false };
        let to = match key {
            "down" | "j" => at.map_or(0, |at| (at + 1).min(last)),
            "up" => at.map_or(last, |at| at.saturating_sub(1)),
            "home" => 0,
            "end" => last,
            "enter" => {
                self.open_forward(cx);
                return true;
            }
            _ => return false,
        };
        self.forward = Some(ids[to]);
        cx.notify();
        true
    }

    /// What a sign does to the one that is selected. Whether it is one of the section's.
    pub fn forwards_press(&mut self, sign: &str, window: &mut Window, cx: &mut Cx<Self>) -> bool {
        if self.shows != Shows::Forwards || !matches!(sign, "k" | "r" | "⌫" | "/" | "w") {
            return false;
        }
        if matches!(sign, "/" | "w") {
            self.say("The forwards have no filter and no wide columns.", cx);
            return true;
        }
        let chosen = self.forward.and_then(|id| self.clusters.read(cx).forward(id));
        let Some((id, line)) = chosen.map(|it| (it.id, as_kubectl(&it.kept))) else {
            self.say("Nothing is selected.", cx);
            return true;
        };
        match sign {
            "k" => {
                self.copy(line, cx);
                self.say("Copied as kubectl.", cx);
            }
            "r" => self.starts_again(id, window, cx),
            _ => self.stops_forward(id, cx),
        }
        true
    }

    fn starts_again(&mut self, id: u64, window: &mut Window, cx: &mut Cx<Self>) {
        let Some(it) = self.clusters.read(cx).forward(id) else { return };
        if !it.state.is_stopped() {
            return self.say("It isn't stopped.", cx);
        }
        let Some(wanted) = it.wanted() else { return self.say(it.state.said(), cx) };
        if self.changing.is_some() {
            return self.say(BUSY, cx);
        }
        // Somebody else may have its near end by now.
        let (local, taken) = (wanted.goes.local, self.clusters.read(cx).taken_ports());
        let looks = cx.background_executor().spawn(async move { unusable(local, &taken) });
        self.changing = Some(cx.spawn_in(window, async move |this, cx| {
            let unusable = looks.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.changing = None;
                cx.notify();
                if let Some(why) = unusable {
                    return this.say(format!("It wasn't started: {why}"), cx);
                }
                // As it is now: it may have been marked, moved or removed meanwhile.
                let now = this.clusters.read(cx).forward(id);
                let now = now.filter(|it| it.state.is_stopped()).and_then(Forward::wanted);
                let Some(wanted) = now else { return this.say(MOVED, cx) };
                this.forwards_to(wanted, Begins::Again(id), None, window, cx);
            });
        }));
    }

    fn stops_forward(&mut self, id: u64, cx: &mut Cx<Self>) {
        let all = self.clusters.read(cx).forwards();
        let at = all.iter().position(|it| it.id == id).unwrap_or(0);
        let others: Vec<_> = all.iter().map(|it| it.id).filter(|it| *it != id).collect();
        self.forward = others.get(at).or(others.last()).copied();
        self.clusters.update(cx, |it, cx| it.stop_forward(id, cx));
    }

    pub fn forwards_header(&self, cx: &mut Cx<Self>) -> Option<Div> {
        let (theme, count) = (&self.theme, self.clusters.read(cx).forwards().len());
        let title = div().text_size(px(20.0)).font_weight(FontWeight::SEMIBOLD).child("Forwards");
        let words = match count {
            0 => FOR_ALL.to_owned(),
            _ => format!("{count} · {FOR_ALL}"),
        };
        let small = div().min_w_0().truncate().text_size(px(12.0)).text_color(theme.text3);
        let left = div().min_w_0().flex().items_center().gap(px(10.0));
        let left = left.child(title).child(small.child(words));
        Some(head(left, [] as [AnyElement; 0], self.help_chip(cx)))
    }

    pub fn forwards_drawn(&self, cx: &mut Cx<Self>) -> AnyElement {
        let clusters = self.clusters.clone();
        let all = clusters.read(cx).forwards();
        let unkept = clusters.read(cx).unkept_forwards();
        if let Some(why) = unkept.filter(|_| all.is_empty()) {
            return alone(why, &self.theme).into_any_element();
        }
        if all.is_empty() {
            let words = "Nothing is forwarded. On a pod, a Service, a Deployment or a \
                         StatefulSet, f forwards a port of it to this computer.";
            return alone(words, &self.theme).into_any_element();
        }
        let unkept = unkept.map(|it| {
            let it = div().px(px(16.0)).py(px(7.0)).text_size(px(11.0)).child(it.to_owned());
            it.text_color(self.theme.text2)
        });
        let of = |it: &Forward| (it.id, it.kept.clone(), it.context.clone(), it.state.clone());
        let rows: Vec<_> = all.iter().map(of).collect();
        let rows = rows.into_iter().map(|it| self.forward_row(it, cx)).collect::<Vec<_>>();
        let all = div().id("forwards").size_full().overflow_y_scroll();
        all.flex().flex_col().children(unkept).children(rows).into_any_element()
    }

    fn forward_row(
        &self,
        (id, kept, context, state): (u64, Kept, Option<Context>, State),
        cx: &mut Cx<Self>,
    ) -> AnyElement {
        let (theme, said) = (self.theme, state.said());
        let ink = match &state {
            State::Goes(_) => color(status::DONE),
            State::Waits(_) => color(status::WAITING),
            State::Stopped(_) => color(status::FAILED),
            State::Kept => theme.text3,
            _ => color(status::WORKING),
        };
        let small = || div().min_w_0().truncate().text_size(px(11.0)).text_color(theme.text3);
        let goes = kept.goes;
        let is_production = context.as_ref().is_some_and(Context::is_as_production);
        let title = context.as_ref().map_or(&*kept.context, Context::title);
        let place = format!("{title} · {}", goes.target.namespace);
        let place = small()
            .when(is_production, |it| it.text_color(color(status::FAILED)))
            .child(if is_production { format!("{place} · PRODUCTION") } else { place });
        let words = div()
            .flex_1()
            .min_w_0()
            .child(div().truncate().child(goes.said()))
            .child(place)
            .child(small().text_color(theme.text2).child(said.clone()));
        let act = |name: &'static str, help: &'static str| {
            push(name, false, &theme)
                .id(SharedString::from(format!("{name} {id}")))
                .debug_selector(move || format!("{name} {id}"))
                .h(px(22.0))
                .text_size(px(11.0))
                .tooltip(tip(help, &theme))
        };
        let url = goes.url();
        let opened = url.clone();
        let opens = matches!(state, State::Goes(_)).then(|| {
            act("Open", "In the browser beside the terminal  o").on_click(cx.listener(
                move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.open_address(opened.clone(), cx);
                },
            ))
        });
        let copies = act("Copy", "Its address; k copies the kubectl line").on_click(cx.listener(
            move |this, _, _, cx| {
                cx.stop_propagation();
                this.copy(url.clone(), cx);
                this.say("Copied.", cx);
            },
        ));
        let again = (state.is_stopped() && context.is_some()).then(|| {
            act("Start Again", "Looks for its pod anew  r").on_click(cx.listener(
                move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.starts_again(id, window, cx);
                },
            ))
        });
        let stop = if state.is_stopped() { "Remove" } else { "Stop" };
        let stops = act(stop, "Ends it and takes it from the list  ⌫").on_click(cx.listener(
            move |this, _, _, cx| {
                cx.stop_propagation();
                this.stops_forward(id, cx);
            },
        ));
        let is_chosen = self.forward == Some(id);
        div()
            .id(("forward", id))
            .debug_selector(move || format!("forward {id}"))
            .role(Role::Row)
            .aria_label(format!("{}, {said}", goes.said()))
            .aria_selected(is_chosen)
            .flex_none()
            .flex()
            .items_center()
            .gap(px(10.0))
            .px(px(16.0))
            .py(px(7.0))
            .border_b_1()
            .border_color(theme.border)
            .hover(move |it| it.bg(theme.row_hovered))
            .when(is_chosen, |it| it.bg(theme.row_selected))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.forward = Some(id);
                cx.notify();
            }))
            .child(div().flex_none().size(px(7.0)).rounded_full().bg(ink))
            .child(words)
            .children(opens)
            .child(copies)
            .children(again)
            .child(stops)
            .into_any_element()
    }
}

fn goes(it: &Forward) -> bool {
    matches!(it.state, State::Goes(_))
}

/// For a terminal: there `kubectl` finds a pod by itself, once.
fn as_kubectl(Kept { context, goes: it, .. }: &Kept) -> String {
    let target = it.target.to_string();
    format!(
        "kubectl --context {} port-forward -n {} {} {}:{}",
        quoted(context),
        quoted(&it.target.namespace),
        quoted(&target),
        it.local,
        it.remote
    )
}

fn question(wanted: &Wanted, note: Option<String>) -> Confirmation {
    let Wanted { context, goes: Goes { target, remote, local, .. } } = wanted;
    let mut lines = vec![
        format!(
            "You are about to open 127.0.0.1:{local} into {target}:{remote} in {}, with your own \
             credentials.",
            target.namespace
        ),
        "Whatever runs on this computer reaches it there for as long as it forwards. It changes \
         no object."
            .to_owned(),
        "This is asked once for each target as long as Overterm runs.".to_owned(),
    ];
    lines.extend(note);
    Confirmation {
        title: "Forward a port of production?".into(),
        lines: lines.into_iter().map(Into::into).collect(),
        button: format!("Forward from {}", context.title()).into(),
        ..in_context(context, &format!("namespace {}", target.namespace))
    }
}
