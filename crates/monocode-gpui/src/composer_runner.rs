//! ComposerRunner's original physics, using the shared project pixel art.
use crate::{popover::AnchorSlot, transcript::TranscriptView};
use gpui::{Context, Entity, Render, Window, canvas, div, point, prelude::*, px, size};
use serde::Deserialize;
use std::{rc::Rc, sync::LazyLock, time::Duration};
const STEP: Duration = Duration::from_millis(40);

type Runs = Vec<(u8, u8, u8)>;
fn runs(rows: &[impl AsRef<str>]) -> Runs {
    let mut runs = Vec::new();
    for (y, row) in rows.iter().enumerate() {
        for (start, _) in row.as_ref().match_indices('#') {
            if start > 0 && row.as_ref().as_bytes()[start - 1] == b'#' {
                continue;
            }
            let end = start
                + row.as_ref()[start..]
                    .bytes()
                    .take_while(|b| *b == b'#')
                    .count();
            runs.push((start as u8, end as u8, y as u8));
        }
    }
    runs
}
static COIN: LazyLock<Runs> = LazyLock::new(|| {
    runs(&[
        "........", "..####..", ".######.", "########", "########", ".######.", "..####..",
        "........",
    ])
});
static STAR: LazyLock<Runs> = LazyLock::new(|| {
    runs(&[
        "...##...", "...##...", "..####..", "########", "########", "..####..", "...##...",
        "...##...",
    ])
});

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[derive(Clone, Default, Deserialize)]
struct Frame {
    active: bool,
    #[serde(skip)]
    width: f32,
    x: f32,
    y: f32,
    facing: i32,
    rows: Vec<String>,
    coins: Vec<Coin>,
    stars: Vec<Star>,
}
#[derive(Clone, Deserialize)]
struct Coin {
    x: f32,
    y: f32,
    alpha: f32,
}
#[derive(Clone, Deserialize)]
struct Star {
    dx: f32,
    dy: f32,
    opacity: f32,
}
pub(crate) struct Runner {
    context: rquickjs::Context,
    _runtime: rquickjs::Runtime,
    anchor: AnchorSlot,
    previous: Rc<Frame>,
    art: std::collections::HashMap<Vec<String>, Rc<Runs>>,
    busy: bool,
    name: &'static str,
    color: u32,
    transcript: Entity<TranscriptView>,
    frame: Rc<Frame>,
    /// The physics tick `frame` was stepped at.
    stepped: Option<u64>,
}
impl Frame {
    fn position(&self, previous: &Self, width: f32, t: f32) -> (f32, f32) {
        let scaled = |frame: &Self| {
            10. + (frame.x - 10.) * (width - 20.).max(0.) / (frame.width - 20.).max(1.)
        };
        (
            mix(scaled(previous), scaled(self), t),
            mix(previous.y, self.y, t),
        )
    }
}

impl Runner {
    pub fn new(transcript: Entity<TranscriptView>, cx: &mut Context<Self>) -> Self {
        let runtime = rquickjs::Runtime::new().expect("runner runtime");
        runtime.set_memory_limit(8 * 1024 * 1024);
        let context = rquickjs::Context::full(&runtime).expect("runner context");
        context
            .with(|cx| cx.eval::<(), _>(include_str!("../assets/settings-arcade.js")))
            .expect("runner physics");
        let _ = cx;
        Self {
            context,
            _runtime: runtime,
            anchor: Default::default(),
            previous: Default::default(),
            art: Default::default(),
            busy: false,
            name: "invader",
            color: 0x459cf7,
            transcript,
            frame: Default::default(),
            stepped: None,
        }
    }
    pub fn configure(
        &mut self,
        busy: bool,
        name: &'static str,
        color: u32,
        cx: &mut Context<Self>,
    ) {
        if (self.busy, self.name, self.color) != (busy, name, color) {
            self.busy = busy;
            self.name = name;
            self.color = color;
            cx.notify();
        }
    }
}
impl Runner {
    /// The strip above the composer the runner plays in. Mounted cached, so
    /// the conversation's own re-renders don't step the physics again.
    pub fn placement() -> gpui::StyleRefinement {
        gpui::StyleRefinement::default()
            .absolute()
            .left_0()
            .right_0()
            .top(px(-64.))
            .h(px(80.))
    }
}
impl Render for Runner {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bounds = self.anchor.get().unwrap_or_default();
        let width = bounds.size.width.as_f32();
        let elapsed = crate::pulse::elapsed(cx);
        let tick = (elapsed.as_nanos() / STEP.as_nanos()) as u64;
        let reduced = cx.reduce_motion();
        if width > 0. && window.is_visible() && (self.stepped != Some(tick) || reduced) {
            let top = bounds.top().as_f32() + 64.;
            let obstacle = self
                .transcript
                .read(cx)
                .jump_bounds()
                .filter(|b| {
                    b.right() > bounds.left()
                        && b.left() < bounds.right()
                        && b.bottom().as_f32() >= top - 48.
                        && b.top().as_f32() <= top + 12.
                })
                .map(|b| {
                    serde_json::json!({
                        "left":(b.left()-bounds.left()).as_f32(),
                        "right":(b.right()-bounds.left()).as_f32(),
                        "height":(top-b.top().as_f32()+10.).max(28.)
                    })
                    .to_string()
                })
                .unwrap_or_else(|| "null".into());
            // Skip time spent asleep instead of replaying an unbounded backlog.
            let first = self
                .stepped
                .filter(|_| self.frame.active && !reduced)
                .map_or(tick, |last| (last + 1).max(tick.saturating_sub(7)));
            for step in first..=tick {
                let result = self.context.with(|cx| {
                    let o: rquickjs::Object = cx.globals().get("NativeArcade")?;
                    let f: rquickjs::Function = o.get("runnerFrame")?;
                    f.call::<_, String>((
                        step as f64 * STEP.as_millis() as f64,
                        width,
                        self.busy,
                        obstacle.as_str(),
                        reduced,
                        self.name,
                    ))
                });
                if let Ok(json) = result
                    && let Ok(mut frame) = serde_json::from_str::<Frame>(&json)
                {
                    frame.width = width;
                    self.previous = std::mem::replace(&mut self.frame, Rc::new(frame));
                    if !self.previous.active || reduced {
                        self.previous = self.frame.clone();
                    }
                }
            }
            self.stepped = Some(tick);
        }
        if self.busy || self.frame.active || self.previous.active {
            crate::pulse::request(window, cx);
        }
        let t = (elapsed.as_nanos() % STEP.as_nanos()) as f32 / STEP.as_nanos() as f32;
        let previous = self.previous.clone();
        let frame = self.frame.clone();
        let art = self.art.get(&previous.rows).cloned().unwrap_or_else(|| {
            let art = Rc::new(runs(&previous.rows));
            self.art.insert(previous.rows.clone(), art.clone());
            art
        });
        let color: gpui::Hsla = gpui::rgb(self.color).into();
        // Conversation places the cached view; see `Runner::placement`.
        div().size_full().child(self.anchor.probe()).child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    if !previous.active {
                        return;
                    }
                    let width = bounds.size.width.as_f32();
                    let (x, y) = frame.position(&previous, width, t);
                    let scale = window.scale_factor();
                    let snap = |v: f32| px((v * scale).round() / scale);
                    let mut sprite =
                        |runs: &Runs, x: f32, y: f32, side: f32, facing: i32, alpha: f32| {
                            let unit = side / 8.;
                            let left = bounds.left().as_f32() + x - side / 2.;
                            let floor = bounds.top().as_f32() + 64.;
                            let top = floor - y - side;
                            let mut ink = color;
                            ink.a *= alpha;
                            for &(start, end, row) in runs {
                                let (a, b) = if facing < 0 {
                                    (8 - end, 8 - start)
                                } else {
                                    (start, end)
                                };
                                let py = top + row as f32 * unit;
                                if py >= floor {
                                    continue;
                                }
                                let origin = point(snap(left + a as f32 * unit), snap(py));
                                let extent = size(
                                    snap(left + b as f32 * unit) - origin.x,
                                    snap((py + unit).min(floor)) - origin.y,
                                );
                                window
                                    .paint_quad(gpui::fill(gpui::Bounds::new(origin, extent), ink));
                            }
                        };
                    sprite(&art, x, y, 16., previous.facing, 1.);
                    for (i, c) in previous.coins.iter().enumerate() {
                        let next = frame.coins.get(i);
                        sprite(
                            &COIN,
                            c.x * width / previous.width,
                            mix(c.y, next.map_or(c.y, |n| n.y), t) - 6.,
                            12.,
                            1,
                            mix(c.alpha, next.map_or(0., |n| n.alpha), t),
                        );
                    }
                    for (i, s) in previous.stars.iter().enumerate() {
                        let next = frame.stars.get(i);
                        sprite(
                            &STAR,
                            x - 4. + mix(s.dx, next.map_or(s.dx, |n| n.dx), t),
                            y + 8. - mix(s.dy, next.map_or(s.dy, |n| n.dy), t),
                            8.,
                            1,
                            mix(s.opacity, next.map_or(0., |n| n.opacity), t),
                        );
                    }
                },
            )
            .size_full(),
        )
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn interpolates_jump_and_turn_in_the_resized_lane() {
        let a = super::Frame {
            x: 84.,
            y: 4.,
            width: 100.,
            facing: 1,
            ..Default::default()
        };
        let b = super::Frame {
            x: 90.,
            y: 8.,
            width: 100.,
            facing: -1,
            ..Default::default()
        };
        let c = super::Frame {
            x: 158.,
            y: 4.,
            width: 180.,
            facing: -1,
            ..Default::default()
        };
        assert_eq!(b.position(&a, 100., 0.5), (87., 6.));
        assert_eq!(b.position(&a, 180., 1.), c.position(&b, 180., 0.));
        assert_eq!(c.position(&b, 180., 0.5), (164., 6.));
    }

    #[test]
    fn original_runner_physics_deserialize_and_exit() {
        let runtime = rquickjs::Runtime::new().unwrap();
        let context = rquickjs::Context::full(&runtime).unwrap();
        context.with(|cx| {
            cx.eval::<(), _>(include_str!("../assets/settings-arcade.js"))
                .unwrap();
            let o: rquickjs::Object = cx.globals().get("NativeArcade").unwrap();
            let f: rquickjs::Function = o.get("runnerFrame").unwrap();
            let json: String = f
                .call((1000f64, 600f32, true, "null", false, "invader"))
                .unwrap();
            let frame: super::Frame = serde_json::from_str(&json).unwrap();
            assert!(frame.active);
            assert_eq!(frame.rows.len(), 8);
            let _: String = f
                .call((1100f64, 600f32, false, "null", false, "invader"))
                .unwrap();
            let json: String = f
                .call((1800f64, 600f32, false, "null", false, "invader"))
                .unwrap();
            assert!(!serde_json::from_str::<super::Frame>(&json).unwrap().active);
        });
    }
}
