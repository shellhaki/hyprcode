//! One shared clock for decorative loops: spinners, mascots, avatars and the
//! composer runner.
//!
//! A view that paints a loop leases the clock for itself. Each tick notifies
//! every leased view together, so all loops land in one frame instead of one
//! frame per spinner. Hidden windows resume on their next visible frame.
use gpui::{
    AnyElement, App, Element, ElementId, EntityId, Global, GlobalElementId, InspectorElementId,
    IntoElement, LayoutId, Pixels, Window,
};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

pub(crate) const TICK: Duration = Duration::from_millis(84);
const STREAM: Duration = Duration::from_millis(28);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Rate {
    Smooth,
    Half,
    Low,
}
impl Rate {
    fn stride(self) -> u64 {
        match self {
            Rate::Smooth | Rate::Half => 3,
            Rate::Low => 6,
        }
    }
}

type FrameCallback = Box<dyn FnOnce(&mut App)>;
struct Lease {
    window: gpui::AnyWindowHandle,
    rate: Rate,
    /// Painted a loop since the clock last notified it.
    painted: bool,
    on_tick: Option<FrameCallback>,
}

#[derive(Default)]
struct Clock {
    epoch: Option<Instant>,
    leases: HashMap<EntityId, Lease>,
    /// Waiters for the next tick, see [`beat`].
    beats: Vec<async_channel::Sender<()>>,
    watching_windows: bool,
    observed: std::collections::HashSet<gpui::AnyWindowHandle>,
    tick: u64,
    running: bool,
}
impl Global for Clock {}

/// Keeps the view being drawn repainting at `rate`. Call it while rendering
/// or painting a loop, every time the loop is drawn. Returns false, and
/// leases nothing, under reduced motion: draw the loop's resting frame.
pub(crate) fn request(rate: Rate, window: &Window, cx: &mut App) -> bool {
    request_inner(rate, window, cx, None)
}

/// Stream presentation shares the clock with decorative
/// loops, advancing its state before notifying rather than spawning a timer.
pub(crate) fn request_frame(
    rate: Rate,
    window: &Window,
    cx: &mut App,
    on_tick: impl FnOnce(&mut App) + 'static,
) -> bool {
    request_inner(rate, window, cx, Some(Box::new(on_tick)))
}

fn request_inner(
    rate: Rate,
    window: &Window,
    cx: &mut App,
    mut on_tick: Option<FrameCallback>,
) -> bool {
    if cx.reduce_motion() {
        return false;
    }
    let view = window.current_view();
    if cx
        .try_global::<Clock>()
        .is_none_or(|clock| !clock.watching_windows)
    {
        cx.default_global::<Clock>().watching_windows = true;
        cx.on_window_closed(|cx, id| {
            cx.global_mut::<Clock>()
                .observed
                .retain(|handle| handle.window_id() != id);
        })
        .detach();
    }
    let clock = cx.default_global::<Clock>();
    let handle = window.window_handle();
    if clock.observed.insert(handle) {
        window
            .observe_window_visibility(move |visibility, window, cx| {
                if visibility.is_visible() {
                    window.refresh();
                } else {
                    cx.global_mut::<Clock>()
                        .leases
                        .retain(|_, lease| lease.window != handle || lease.on_tick.is_some());
                }
            })
            .detach();
    }
    if !window.is_visible() && on_tick.is_none() {
        return false;
    }
    clock
        .leases
        .entry(view)
        .and_modify(|lease| {
            lease.painted = true;
            if on_tick.is_some() {
                lease.on_tick = on_tick.take();
            }
            if lease.rate.stride() > rate.stride() {
                lease.rate = rate;
            }
        })
        .or_insert_with(|| Lease {
            window: handle,
            rate,
            painted: true,
            on_tick,
        });
    if !clock.running {
        clock.running = true;
        cx.spawn(async move |cx| {
            loop {
                let interval = cx.update(|cx| {
                    if cx
                        .global::<Clock>()
                        .leases
                        .values()
                        .any(|l| l.on_tick.is_some())
                    {
                        STREAM
                    } else {
                        TICK
                    }
                });
                cx.background_executor().timer(interval).await;
                if !cx.update(|cx| tick(cx, interval)) {
                    break;
                }
            }
        })
        .detach();
    }
    true
}

/// Time on the shared clock, so loops of one period stay in step.
pub(crate) fn elapsed(cx: &mut App) -> Duration {
    let now = cx.background_executor().now();
    let clock = cx.default_global::<Clock>();
    let elapsed = now - *clock.epoch.get_or_insert(now);
    Duration::from_millis((elapsed.as_millis() / TICK.as_millis() * TICK.as_millis()) as u64)
}

/// The fraction of `period` the shared clock is into, in `0..1`.
pub(crate) fn phase(period: Duration, cx: &mut App) -> f32 {
    if period.is_zero() {
        return 0.;
    }
    let into = elapsed(cx).as_nanos() % period.as_nanos();
    into as f32 / period.as_nanos() as f32
}

#[cfg(test)]
pub(crate) fn running(cx: &App) -> bool {
    cx.try_global::<Clock>().is_some_and(|clock| clock.running)
}

/// Waits for the clock's next tick, or returns at once while no loop runs.
/// Work that would otherwise draw a frame of its own, such as a streamed
/// reply's updates, lands in the loops' frame instead.
pub(crate) async fn beat(cx: &mut gpui::AsyncApp) {
    // Tests park the executor without advancing the clock, so a tick would
    // never come; they apply updates as soon as they arrive.
    if cfg!(test) {
        return;
    }
    let beat = cx.update(|cx| {
        let clock = cx.default_global::<Clock>();
        clock.running.then(|| {
            let (tx, rx) = async_channel::bounded(1);
            clock.beats.push(tx);
            rx
        })
    });
    if let Some(beat) = beat {
        beat.recv().await.ok();
    }
}

fn tick(cx: &mut App, interval: Duration) -> bool {
    let reduced = cx.reduce_motion();
    let clock = cx.global_mut::<Clock>();
    // Before the loops notify, so whatever the waiters change draws with them.
    for beat in clock.beats.drain(..) {
        beat.try_send(()).ok();
    }
    // Count stream intervals so changing pace never starts another timer.
    let steps = (interval.as_millis() / STREAM.as_millis()) as u64;
    clock.tick = clock.tick.wrapping_add(steps);
    let tick = clock.tick;
    let mut due = Vec::new();
    clock.leases.retain(|view, lease| {
        if reduced && lease.on_tick.is_none() {
            return false;
        }
        if lease.on_tick.is_none() && tick % lease.rate.stride() >= steps {
            return true;
        }
        if !lease.painted {
            return false;
        }
        lease.painted = false;
        due.push((*view, lease.on_tick.take()));
        true
    });
    if clock.leases.is_empty() {
        clock.running = false;
        return false;
    }
    for (view, callback) in due {
        if let Some(callback) = callback {
            callback(cx);
        } else {
            // A loop's frames keep its size; views can keep their measurements.
            cx.notify_paint(view);
        }
    }
    true
}

/// Whether one of the app's windows has focus.
pub(crate) fn app_active(cx: &mut App) -> bool {
    cx.windows().into_iter().any(|window| {
        window
            .update(cx, |_, window, _| window.is_window_active())
            .unwrap_or(false)
    })
}

/// A repeating animation on the shared clock: `build` gets the fraction of
/// `period` elapsed and returns the frame. Reduced motion draws phase zero.
pub(crate) fn looping<E: IntoElement>(
    id: impl Into<ElementId>,
    period: Duration,
    rate: Rate,
    build: impl FnOnce(f32) -> E + 'static,
) -> Looping {
    Looping {
        id: id.into(),
        period,
        rate,
        build: Some(Box::new(move |phase| build(phase).into_any_element())),
    }
}

pub(crate) struct Looping {
    id: ElementId,
    period: Duration,
    rate: Rate,
    build: Option<Box<dyn FnOnce(f32) -> AnyElement>>,
}
impl IntoElement for Looping {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}
impl Element for Looping {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();
    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, AnyElement) {
        let phase = if request(self.rate, window, cx) {
            phase(self.period, cx)
        } else {
            0.
        };
        let build = self.build.take().expect("a loop lays out once");
        let mut element = build(phase);
        (element.request_layout(window, cx), element)
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: gpui::Bounds<Pixels>,
        element: &mut AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) {
        element.prepaint(window, cx);
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: gpui::Bounds<Pixels>,
        element: &mut AnyElement,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        element.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Context, Render, TestAppContext, div, prelude::*};
    use std::{cell::Cell, rc::Rc};

    const SAMPLE_TICKS: u32 = 8;
    struct Spinner {
        spinning: bool,
        renders: Rc<Cell<usize>>,
    }
    impl Render for Spinner {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.renders.set(self.renders.get() + 1);
            let spinning = self.spinning;
            div().size_4().when(spinning, |d| {
                d.child(looping(
                    "spin",
                    Duration::from_secs(1),
                    Rate::Smooth,
                    |_| div(),
                ))
            })
        }
    }

    #[gpui::test]
    fn a_loop_repaints_on_the_clock_and_parks_once_it_is_gone(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_reduce_motion(false));
        let renders = Rc::new(Cell::new(0));
        let (view, cx) = cx.add_window_view(|_, _| Spinner {
            spinning: true,
            renders: renders.clone(),
        });
        cx.run_until_parked();
        let first = renders.get();
        cx.executor().advance_clock(TICK * 2);
        cx.run_until_parked();
        assert!(renders.get() > first, "a leased view repaints on ticks");

        view.update(cx, |view, cx| {
            view.spinning = false;
            cx.notify();
        });
        cx.run_until_parked();
        cx.executor().advance_clock(TICK * SAMPLE_TICKS * 3);
        cx.run_until_parked();
        let stopped = renders.get();
        cx.executor().advance_clock(TICK * SAMPLE_TICKS * 3);
        cx.run_until_parked();
        assert_eq!(
            renders.get(),
            stopped,
            "an unpainted loop releases the clock"
        );
        cx.update(|_, cx| assert!(!cx.global::<Clock>().running));
    }

    #[gpui::test]
    fn a_visible_window_keeps_full_pace_and_a_hidden_one_stops(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_reduce_motion(false));
        let renders = Rc::new(Cell::new(0));
        let (_view, cx) = cx.add_window_view(|_, _| Spinner {
            spinning: true,
            renders: renders.clone(),
        });
        cx.run_until_parked();
        // A test window is visible but never active, like one behind another app.
        let start = renders.get();
        cx.executor().advance_clock(TICK * SAMPLE_TICKS);
        cx.run_until_parked();
        assert_eq!(renders.get() - start, SAMPLE_TICKS as usize);

        cx.simulate_visibility_change(gpui::WindowVisibility::Hidden);
        cx.run_until_parked();
        let hidden = renders.get();
        cx.executor().advance_clock(TICK * SAMPLE_TICKS * 2);
        cx.run_until_parked();
        assert_eq!(renders.get(), hidden);
        cx.update(|_, cx| assert!(!running(cx)));
        cx.simulate_visibility_change(gpui::WindowVisibility::Visible);
        cx.run_until_parked();
        let resumed = renders.get();
        cx.executor().advance_clock(TICK * 2);
        cx.run_until_parked();
        assert!(renders.get() > resumed);
    }

    #[gpui::test]
    fn reduced_motion_leases_nothing(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_reduce_motion(true));
        let renders = Rc::new(Cell::new(0));
        let (_view, cx) = cx.add_window_view(|_, _| Spinner {
            spinning: true,
            renders: renders.clone(),
        });
        cx.run_until_parked();
        let first = renders.get();
        cx.executor().advance_clock(TICK * SAMPLE_TICKS * 3);
        cx.run_until_parked();
        assert_eq!(renders.get(), first);
    }

    #[gpui::test]
    fn stream_callbacks_share_the_clock_and_release_their_lease(cx: &mut TestAppContext) {
        struct Stream {
            active: bool,
            ticks: Rc<Cell<usize>>,
        }
        impl Render for Stream {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let active = self.active;
                let view = cx.entity().downgrade();
                div().size_4().child(gpui::canvas(
                    move |_, window, cx| {
                        if active {
                            request_frame(Rate::Smooth, window, cx, move |cx| {
                                let _ = view.update(cx, |stream, cx| {
                                    if stream.active {
                                        stream.ticks.set(stream.ticks.get() + 1);
                                        cx.notify();
                                    }
                                });
                            });
                        }
                    },
                    |_, _, _, _| {},
                ))
            }
        }
        cx.update(|cx| cx.set_reduce_motion(false));
        let ticks = Rc::new(Cell::new(0));
        let (view, cx) = cx.add_window_view(|_, _| Stream {
            active: true,
            ticks: ticks.clone(),
        });
        cx.run_until_parked();
        cx.executor().advance_clock(STREAM);
        cx.run_until_parked();
        assert_eq!(ticks.get(), 1);
        view.update(cx, |stream, cx| {
            stream.active = false;
            cx.notify();
        });
        cx.run_until_parked();
        cx.executor().advance_clock(TICK * SAMPLE_TICKS * 3);
        cx.run_until_parked();
        assert_eq!(ticks.get(), 1);
        cx.update(|_, cx| assert!(!running(cx)));
    }
}
