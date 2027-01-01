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

const STREAM: Duration = Duration::from_millis(28);
type FrameCallback = Box<dyn FnOnce(&mut App)>;

#[derive(Default)]
struct Display {
    loops: std::collections::HashSet<EntityId>,
    streams: HashMap<EntityId, FrameCallback>,
    next: Option<Instant>,
    stream_due: Option<Instant>,
    scheduled: bool,
    visible: bool,
}

#[derive(Default)]
struct Clock {
    epoch: Option<Instant>,
    displays: HashMap<gpui::AnyWindowHandle, Display>,
    beats: Vec<async_channel::Sender<()>>,
}

impl Global for Clock {}

impl Clock {
    fn running(&self) -> bool {
        self.displays.values().any(|d| d.visible && d.scheduled)
    }

    fn wake(&mut self) {
        for beat in self.beats.drain(..) {
            beat.try_send(()).ok();
        }
    }
}

fn display<'a>(window: &Window, cx: &'a mut App) -> &'a mut Display {
    let handle = window.window_handle();
    if cx.try_global::<Clock>().is_none() {
        cx.set_global(Clock::default());
    }
    if !cx.global::<Clock>().displays.contains_key(&handle) {
        cx.on_window_closed(move |cx, id| {
            if id == handle.window_id() {
                let clock = cx.global_mut::<Clock>();
                clock.displays.remove(&handle);
                clock.wake();
            }
        })
        .detach();
        window
            .observe_window_visibility(move |visibility, window, cx| {
                let clock = cx.global_mut::<Clock>();
                let Some(display) = clock.displays.get_mut(&handle) else {
                    return;
                };
                display.visible = visibility.is_visible();
                display.next = None;
                if display.visible {
                    window.refresh();
                } else {
                    display.loops.clear();
                    clock.wake();
                }
            })
            .detach();
    }
    let display = cx.global_mut::<Clock>().displays.entry(handle).or_default();
    display.visible = window.is_visible();
    display
}

impl Display {
    fn schedule(&mut self, window: &Window) {
        if !self.scheduled && self.visible {
            self.scheduled = true;
            // request_animation_frame would invalidate the requesting view's layout.
            window.on_next_frame(tick);
        }
    }
}

pub(crate) fn request(window: &Window, cx: &mut App) -> bool {
    if cx.reduce_motion() || !window.is_visible() {
        return false;
    }
    let display = display(window, cx);
    display.loops.insert(window.current_view());
    display.schedule(window);
    true
}

pub(crate) fn request_frame(
    window: &Window,
    cx: &mut App,
    on_tick: impl FnOnce(&mut App) + 'static,
) {
    let now = cx.background_executor().now();
    let display = display(window, cx);
    display
        .streams
        .insert(window.current_view(), Box::new(on_tick));
    display.stream_due.get_or_insert(now + STREAM);
    display.schedule(window);
}

fn interval(active: bool, low_power: bool) -> Duration {
    Duration::from_secs_f64(
        1. / if !active {
            15.
        } else if low_power {
            30.
        } else {
            60.
        },
    )
}

fn low_power() -> bool {
    #[cfg(all(target_os = "macos", not(test)))]
    unsafe {
        use objc2::{class, msg_send, runtime::AnyObject, sel};
        let info: &AnyObject = msg_send![class!(NSProcessInfo), processInfo];
        let supported: bool = msg_send![info, respondsToSelector: sel!(isLowPowerModeEnabled)];
        supported && msg_send![info, isLowPowerModeEnabled]
    }
    #[cfg(any(not(target_os = "macos"), test))]
    false
}

fn tick(window: &mut Window, cx: &mut App) {
    let now = cx.background_executor().now();
    let reduced = cx.reduce_motion();
    let clock = cx.global_mut::<Clock>();
    let Some(display) = clock.displays.get_mut(&window.window_handle()) else {
        return;
    };
    display.scheduled = false;
    if !window.is_visible() {
        return;
    }
    if reduced {
        display.loops.clear()
    }
    let period = interval(window.is_window_active(), low_power());
    let next = display.next.unwrap_or(now);
    // Keep the deadline anchored through display jitter, skipping missed slots.
    if now + Duration::from_millis(2) < next {
        display.schedule(window);
        return;
    }
    display.next = Some(if next + period <= now {
        now + period
    } else {
        next + period
    });
    let loops = std::mem::take(&mut display.loops);
    let mut streams = HashMap::new();
    if display.stream_due.is_some_and(|due| now >= due) {
        streams = std::mem::take(&mut display.streams);
        display.stream_due = None;
    } else if !display.streams.is_empty() {
        display.schedule(window);
    }
    clock.wake();
    for view in loops {
        if !streams.contains_key(&view) {
            cx.notify_paint(view);
        }
    }
    for callback in streams.into_values() {
        callback(cx);
    }
}

/// Time on the shared clock, so loops of one period stay in step.
pub(crate) fn elapsed(cx: &mut App) -> Duration {
    let now = cx.background_executor().now();
    let clock = cx.default_global::<Clock>();
    now - *clock.epoch.get_or_insert(now)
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
    cx.try_global::<Clock>()
        .is_some_and(|clock| clock.running())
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
        clock.running().then(|| {
            let (tx, rx) = async_channel::bounded(1);
            clock.beats.push(tx);
            rx
        })
    });
    if let Some(beat) = beat {
        beat.recv().await.ok();
    }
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
    build: impl FnOnce(f32) -> E + 'static,
) -> Looping {
    Looping {
        id: id.into(),
        period,
        build: Some(Box::new(move |phase| build(phase).into_any_element())),
    }
}

pub(crate) struct Looping {
    id: ElementId,
    period: Duration,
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
        let phase = if request(window, cx) {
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
    const TICK: Duration = Duration::from_nanos(66_666_667);
    fn advance(cx: &mut gpui::VisualTestContext, frames: u32) {
        for _ in 0..frames {
            cx.executor().advance_clock(TICK);
            cx.update(|window, cx| {
                window.simulate_next_frame(cx);
            });
            cx.run_until_parked();
        }
    }

    #[gpui::test]
    fn phase_tracks_real_time_even_after_a_late_frame(cx: &mut TestAppContext) {
        let phase_now = |cx: &mut App| phase(Duration::from_secs(1), cx);
        assert_eq!(cx.update(phase_now), 0.);
        for (delta, expected) in [(17, 0.017), (91, 0.108), (911, 0.019)] {
            cx.executor().advance_clock(Duration::from_millis(delta));
            assert!((cx.update(phase_now) - expected).abs() < 0.00001);
        }
    }

    #[test]
    fn display_budgets() {
        for (front, low, fps) in [
            (true, false, 60.),
            (true, true, 30.),
            (false, false, 15.),
            (false, true, 15.),
        ] {
            assert!((interval(front, low).as_secs_f64() * fps - 1.).abs() < 1e-6);
        }
    }
    struct Spinner {
        spinning: bool,
        renders: Rc<Cell<usize>>,
    }
    impl Render for Spinner {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.renders.set(self.renders.get() + 1);
            let spinning = self.spinning;
            div().size_4().when(spinning, |d| {
                d.child(looping("spin", Duration::from_secs(1), |_| div()))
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
        advance(cx, 2);
        cx.run_until_parked();
        assert!(renders.get() > first, "a leased view repaints on ticks");

        view.update(cx, |view, cx| {
            view.spinning = false;
            cx.notify();
        });
        cx.run_until_parked();
        advance(cx, SAMPLE_TICKS * 3);
        cx.run_until_parked();
        let stopped = renders.get();
        advance(cx, SAMPLE_TICKS * 3);
        cx.run_until_parked();
        assert_eq!(
            renders.get(),
            stopped,
            "an unpainted loop releases the clock"
        );
        cx.update(|_, cx| assert!(!running(cx)));
    }

    #[gpui::test]
    fn a_background_window_keeps_its_pace_and_a_hidden_one_stops(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_reduce_motion(false));
        let renders = Rc::new(Cell::new(0));
        let (_view, cx) = cx.add_window_view(|_, _| Spinner {
            spinning: true,
            renders: renders.clone(),
        });
        cx.run_until_parked();
        // A test window is visible but never active, like one behind another app.
        let start = renders.get();
        advance(cx, SAMPLE_TICKS);
        cx.run_until_parked();
        assert_eq!(renders.get() - start, SAMPLE_TICKS as usize);

        cx.simulate_visibility_change(gpui::WindowVisibility::Hidden);
        cx.run_until_parked();
        let hidden = renders.get();
        advance(cx, SAMPLE_TICKS * 2);
        cx.run_until_parked();
        assert_eq!(renders.get(), hidden);
        cx.update(|_, cx| assert!(!running(cx)));
        cx.simulate_visibility_change(gpui::WindowVisibility::Visible);
        cx.run_until_parked();
        let resumed = renders.get();
        advance(cx, 2);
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
        advance(cx, SAMPLE_TICKS * 3);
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
                            request_frame(window, cx, move |cx| {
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
        cx.update(|window, cx| {
            window.simulate_next_frame(cx);
        });
        cx.run_until_parked();
        assert_eq!(ticks.get(), 1);
        view.update(cx, |stream, cx| {
            stream.active = false;
            cx.notify();
        });
        cx.run_until_parked();
        advance(cx, SAMPLE_TICKS * 3);
        cx.run_until_parked();
        assert_eq!(ticks.get(), 1);
        cx.update(|_, cx| assert!(!running(cx)));
    }
}
