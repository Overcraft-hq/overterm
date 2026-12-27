//! What a task or a listener does, in the window that it was begun in.
//!
//! **GPUI's `update_in`, `subscribe_in`, `observe_in` and `defer_in` keep no
//! window.** They look for the entity's, and take the one that was drawn last
//! with it read, whichever that is. A window that asks another what it has while
//! it is drawn is that window from then on: a question comes up in it, and what
//! was to close the other closes this one, unasked.
//!
//! So nobody reads another window's things while drawing, and all that needs its
//! window goes by one of these.

use gpui::{AsyncWindowContext, Context, Entity, EventEmitter, Subscription, WeakEntity, Window};

/// As `update_in`, in the window of the task. None when that or the entity is
/// gone.
pub fn update<T: 'static, R>(
    entity: &WeakEntity<T>,
    cx: &mut AsyncWindowContext,
    update: impl FnOnce(&mut T, &mut Window, &mut Context<T>) -> R,
) -> Option<R> {
    let updated = cx.update(|window, cx| entity.update(cx, |it, cx| update(it, window, cx)));
    updated.ok()?.ok()
}

/// As `subscribe_in`, in this window as long as it is there.
pub fn subscribe<T: 'static, E: EventEmitter<Said>, Said: 'static>(
    emitter: &Entity<E>,
    window: &Window,
    cx: &mut Context<T>,
    mut hears: impl FnMut(&mut T, &Entity<E>, &Said, &mut Window, &mut Context<T>) + 'static,
) -> Subscription {
    let (this, own) = (cx.weak_entity(), window.window_handle());
    let app: &mut gpui::App = cx;
    app.subscribe(emitter, move |emitter, said, cx| {
        let _ = own.update(cx, |_, window, cx| {
            let _ = this.update(cx, |this, cx| hears(this, &emitter, said, window, cx));
        });
    })
}

/// As `observe_in`, in this window as long as it is there.
pub fn observe<T: 'static, O: 'static>(
    observed: &Entity<O>,
    window: &Window,
    cx: &mut Context<T>,
    mut sees: impl FnMut(&mut T, &Entity<O>, &mut Window, &mut Context<T>) + 'static,
) -> Subscription {
    let (this, own) = (cx.weak_entity(), window.window_handle());
    let app: &mut gpui::App = cx;
    app.observe(observed, move |observed, cx| {
        let _ = own.update(cx, |_, window, cx| {
            let _ = this.update(cx, |this, cx| sees(this, &observed, window, cx));
        });
    })
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui::{AppContext as _, IntoElement, Render, TestAppContext, WindowId, div};

    use super::*;

    struct Asked;
    impl EventEmitter<()> for Asked {}

    /// It reads whatever it has while it is drawn.
    struct Reads(Vec<Entity<Asked>>);

    impl Render for Reads {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            for it in &self.0 {
                let _ = it.read(cx);
            }
            div()
        }
    }

    #[gpui::test]
    fn in_its_own_window_whoever_read_it_last(cx: &mut TestAppContext) {
        let asked = cx.new(|_| Asked);
        let first = cx.add_window(|_, _| Reads(vec![asked.clone()]));
        let heard = Rc::new(RefCell::new(Vec::<(&str, WindowId)>::new()));
        let (hears, said) = (heard.clone(), heard.clone());
        let (_listening, task) = first
            .update(cx, |_, window, cx| {
                asked.update(cx, |_, cx| {
                    let own = cx.entity();
                    let listening = subscribe(&own, window, cx, move |_, _, (), window, _| {
                        hears.borrow_mut().push(("hears", window.window_handle().window_id()));
                    });
                    let task = cx.spawn_in(window, async move |this, cx| {
                        cx.background_executor().timer(std::time::Duration::from_secs(1)).await;
                        let id =
                            update(&this, cx, |_, window, _| window.window_handle().window_id());
                        said.borrow_mut().extend(id.map(|id| ("does", id)));
                    });
                    (listening, task)
                })
            })
            .unwrap();
        // Another one reads it, and is drawn last.
        let second = cx.add_window(|_, _| Reads(vec![asked.clone()]));
        cx.run_until_parked();
        let other = asked.update(cx, |_, cx| {
            cx.with_window(asked.entity_id(), |window, _| window.window_handle().window_id())
        });
        assert_eq!(other, Some(second.window_id()), "GPUI goes by that no more: is this needed?");
        asked.update(cx, |_, cx| cx.emit(()));
        cx.executor().advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        task.detach();
        let own = first.window_id();
        assert_eq!(*heard.borrow(), [("hears", own), ("does", own)]);
    }
}
