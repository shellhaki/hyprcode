//! The Lanes layout. Open agents stand side by side: the active one is wide,
//! the others are live strips. The dock below holds the agents that have no lane
//! and draws a line from an agent to each one it started.
use super::{
    layout::{CARD_RADIUS, card_corner_mask},
    *,
};
use crate::conversation::{Request, subagents::Subagent};
use crate::pane_motion::PaneSlide;
use crate::pulse::looping;
use crate::transcript::tasks::{step_mark, task_steps};
use monocode_core::tool::{
    ToolState,
    tasks::{TaskList, TaskStatus},
};
use std::time::{Duration, Instant};

const STRIP_MIN: f32 = 216.;
const STRIP_MAX: f32 = 288.;
/// The open lane's header and each strip's, so their titles share a line.
const HEADER: f32 = 44.;
/// How many of an agent's last actions a strip lists.
const LOG_MAX: usize = 6;
const GAP: f32 = 6.;
/// The open lane keeps at least this much before another strip is shown.
const OPEN_MIN: f32 = 640.;
const STRIPS_MAX: usize = 3;

const TILE_WIDTH: f32 = 208.;
const TILE_HEIGHT: f32 = 28.;
const ROW: f32 = 34.;
const LINK: f32 = 44.;
const DOCK_PAD: f32 = 8.;
/// A team beyond this folds into one "more" tile.
const ROWS_MAX: usize = 3;

const AMBER: u32 = 0xfbbf24;
const EMERALD: u32 = 0x34d399;
const RED: u32 = 0xf87171;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Status {
    Waiting,
    Working,
    Done,
    Failed,
    Queued,
    Idle,
}

/// What a strip shows. A chat that changes without changing this does not
/// redraw the window.
#[derive(Clone, Debug, PartialEq)]
struct Look {
    title: String,
    status: Status,
    doing: Option<String>,
    request: Option<Request>,
    steps: Option<TaskList>,
    /// The subagents it started itself in this turn.
    subagents: Vec<Subagent>,
    /// The last answer, once the agent has finished.
    said: Option<String>,
}
impl Look {
    fn quiet(title: String) -> Self {
        Self {
            title,
            status: Status::Idle,
            doing: None,
            request: None,
            steps: None,
            subagents: Vec::new(),
            said: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Lane {
    Tab(TitleTab),
    Offer(Kind),
    Add,
}

struct Starters {
    project: String,
    order: Vec<Lane>,
    selected: Kind,
    draft: Entity<Conversation>,
    checking: bool,
    input: Entity<input::Input>,
    sending: bool,
    focus: HashMap<Kind, FocusHandle>,
}

pub(super) struct Submission {
    pub(super) draft: Entity<Conversation>,
    input: Entity<input::Input>,
}

impl Submission {
    pub(super) fn unlock(&self, shell: &mut Shell, cx: &mut Context<Shell>) {
        if let Some(s) = &mut shell.lanes.starters
            && s.input == self.input
        {
            s.sending = false;
        }
        self.input.update(cx, |input, cx| {
            input.set_read_only(false);
            cx.notify();
        });
    }
}

const IDEAS: [&str; 3] = [
    "Explain how this project works",
    "Find and fix a failing test",
    "Review my latest changes",
];

impl Starters {
    fn can_fill(&self, cx: &App) -> bool {
        let input = self.input.read(cx);
        !self.sending && input.content.is_empty() && !input.is_composing()
    }

    fn offers(&self) -> impl Iterator<Item = Kind> + '_ {
        self.order.iter().filter_map(|lane| match lane {
            Lane::Offer(kind) => Some(*kind),
            _ => None,
        })
    }

    fn detect(&mut self, installed: Vec<Kind>, cx: &mut Context<Shell>) {
        self.checking = false;
        self.order.retain(|l| match l {
            Lane::Tab(_) => true,
            Lane::Offer(k) => installed.contains(k),
            Lane::Add => false,
        });
        let preferred = installed.contains(&self.selected).then_some(self.selected);
        for kind in preferred.into_iter().chain(installed.iter().copied()) {
            if self.order.len() < 3 && !self.order.contains(&Lane::Offer(kind)) {
                self.order.push(Lane::Offer(kind));
            }
        }
        if self.order.len() < 3 {
            self.order.push(Lane::Add);
        }
        self.draft
            .update(cx, |draft, _| draft.starter_agents = Some(installed));
        let next = preferred.or_else(|| self.offers().next());
        if let Some(kind) = next {
            self.select(kind, cx);
        }
        cx.notify();
    }

    fn select(&mut self, kind: Kind, cx: &mut Context<Shell>) {
        self.selected = kind;
        self.draft.update(cx, |draft, cx| {
            if draft.summary.provider != kind.id() {
                let model = cx
                    .try_global::<crate::settings::Preferences>()
                    .and_then(|p| {
                        new_chat_choice::NewChatChoice::explicit(p, &self.project, kind).model
                    });
                draft.apply_model_pick(&crate::pickers::ModelPicked(kind, model), cx);
            }
        });
        self.input
            .update(cx, |input, cx| input.mono_composer(kind.label(), cx));
    }
}

impl Shell {
    pub(super) fn offer_lanes(&mut self, cx: &mut Context<Self>) -> bool {
        if self.starters().is_some() {
            return true;
        }
        if !self.workspace.lanes_layout
            || self
                .session_summaries
                .values()
                .any(|s| s.cwd == self.workspace.project)
        {
            return false;
        }
        let project = self.workspace.project.clone();
        if let Some(s) = &mut self.lanes.starters
            && s.project.is_empty()
        {
            s.draft
                .update(cx, |draft, _| draft.summary.cwd = project.clone());
            s.project = project;
            return true;
        }
        let choice = self.default_choice();
        let default = choice.kind;
        let summary = Session {
            id: 0,
            title: String::new(),
            provider: default.id().into(),
            cwd: project.clone(),
            provider_id: None,
            has_messages: false,
            updated_at: 0,
            archived: false,
            pinned: false,
            work_item: None,
        };
        let draft =
            cx.new(|cx| Conversation::starter(summary, choice.model, self.store.clone(), cx));
        let input = draft.read(cx).input.clone();
        cx.subscribe(
            &draft,
            |this, draft, _: &crate::conversation::StarterSend, cx| {
                if this.starters().is_some_and(|s| s.draft == draft) {
                    this.send_starter(cx)
                }
            },
        )
        .detach();
        cx.subscribe(&draft, |this, draft, _: &SessionChanged, cx| {
            if let Some(s) = &mut this.lanes.starters
                && s.draft == draft
            {
                let kind = Kind::from_id(&draft.read(cx).summary.provider);
                if kind != s.selected
                    && let Some(at) = s.order.iter().position(|l| *l == Lane::Offer(s.selected))
                {
                    if let Some(other) = s.order.iter().position(|l| *l == Lane::Offer(kind)) {
                        s.order.swap(at, other);
                    } else {
                        s.order[at] = Lane::Offer(kind);
                    }
                    s.select(kind, cx);
                    cx.notify();
                }
            }
        })
        .detach();
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        let mut starters = Starters {
            project,
            order: vec![],
            selected: default,
            checking: true,
            draft,
            input: input.clone(),
            sending: false,
            focus: Kind::ALL
                .into_iter()
                .map(|k| (k, cx.focus_handle()))
                .collect(),
        };
        starters.select(default, cx);
        self.lanes.starters = Some(starters);
        self.probe_starters(cx);
        true
    }

    pub(super) fn probe_starters(&self, cx: &mut Context<Self>) {
        if !cfg!(test)
            && let Some(s) = self.starters()
        {
            let input = s.input.clone();
            let probe = cx.background_executor().spawn(async {
                Kind::ALL
                    .into_iter()
                    .filter(|kind| {
                        monocode_core::provider::resolve(*kind).is_some_and(|path| path.is_file())
                    })
                    .collect()
            });
            cx.spawn(async move |this, cx| {
                let installed = probe.await;
                let _ = this.update(cx, |this, cx| {
                    if let Some(s) = &mut this.lanes.starters
                        && s.input == input
                    {
                        s.detect(installed, cx);
                    }
                });
            })
            .detach();
        }
    }

    fn starters(&self) -> Option<&Starters> {
        self.lanes
            .starters
            .as_ref()
            .filter(|s| self.lanes_shown() && s.project == self.workspace.project)
    }

    pub(super) fn starter_input(&self, cx: &App) -> Option<Entity<input::Input>> {
        let s = self.starters()?;
        self.active_title_tab(cx).is_none().then(|| s.input.clone())
    }

    fn send_starter(&mut self, cx: &mut Context<Self>) {
        let Some(input) = self.starter_input(cx) else {
            return;
        };
        let s = self.lanes.starters.as_mut().unwrap();
        let kind = s.selected;
        if self.workspace.project.is_empty()
            || s.sending
            || !s.order.contains(&Lane::Offer(kind))
            || !s.draft.read(cx).starter_ready(cx)
        {
            return;
        }
        s.sending = true;
        input.update(cx, |input, _| input.set_read_only(true));
        let draft = s.draft.clone();
        self.create_session_target(
            self.explicit_choice(kind),
            false,
            None,
            Some(Submission { input, draft }),
            cx,
        );
    }

    pub(super) fn start_lane(
        &mut self,
        submission: Submission,
        id: i64,
        settings: monocode_core::agent::Settings,
        cx: &mut Context<Self>,
    ) {
        submission.draft.update(cx, |draft, cx| {
            draft.submit_starter(&self.sessions[&id], settings, cx);
        });
        submission.unlock(self, cx);
        submission
            .input
            .update(cx, |input, cx| input.set_text(String::new(), cx));
        if let Some(s) = &self.lanes.starters
            && s.input == submission.input
        {
            // From the first chat on, the project has the normal lanes.
            self.lanes.starters = None;
        }
    }

    fn step_starter(
        &self,
        kind: Kind,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(s) = self.starters() else { return };
        let offers: Vec<_> = s.offers().collect();
        let Some(i) = offers.iter().position(|k| *k == kind) else {
            return;
        };
        let next = match event.keystroke.key.as_str() {
            "left" | "up" => (i + offers.len() - 1) % offers.len(),
            "right" | "down" => (i + 1) % offers.len(),
            _ => return,
        };
        window.focus(&s.focus[&offers[next]], cx);
        cx.stop_propagation();
    }

    pub(super) fn new_starter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.starter_input(cx).is_some() {
            if self.workspace.project.is_empty() {
                self.open_project(cx);
            } else {
                self.focus_active(window, cx);
            }
        } else {
            self.new_chat(cx);
        }
    }

    fn choose_starter(&mut self, kind: Kind, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(s) = &mut self.lanes.starters
            && !s.sending
        {
            s.select(kind, cx);
            self.workspace.active = None;
            self.focus_active(window, cx);
            cx.notify();
        }
    }

    pub(super) fn activate_starter_slot(
        &mut self,
        slot: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(s) = self.starters() else {
            return false;
        };
        let Some(lane) = s.order.get(slot as usize).cloned() else {
            return false;
        };
        match lane {
            Lane::Offer(kind) => self.choose_starter(kind, window, cx),
            Lane::Add => self.open_settings(crate::settings::Section::Providers, window, cx),
            Lane::Tab(tab) => self.open_title_tab(&tab, window, cx),
        }
        true
    }
}

#[derive(Default)]
pub(super) struct Lanes {
    starters: Option<Starters>,
    row: Vec<Lane>,
    shown: Vec<TitleTab>,
    open: Option<Lane>,
    /// Lane widths on the last frame, and when the current move began.
    drawn: HashMap<Lane, f32>,
    from: HashMap<Lane, f32>,
    slide: Option<PaneSlide>,
    looks: HashMap<i64, Look>,
    /// What each working agent did last, oldest first.
    logs: HashMap<i64, Vec<String>>,
    dock_scroll: gpui::ScrollHandle,
    /// The open tile's place when the dock last scrolled to it.
    dock_at: Option<f32>,
}

/// One dock tile and where it goes.
#[derive(Clone, Debug, PartialEq)]
struct Tile {
    kind: TileKind,
    x: f32,
    y: f32,
}
#[derive(Clone, Debug, PartialEq)]
enum TileKind {
    Tab(TitleTab),
    /// An agent of the team that this tab leads.
    Agent(i64, Agent),
    /// The rest of that tab's team, in words.
    More(i64, String),
}
/// An agent that another one started, as an orchestrated chat of its own or
/// as a subagent inside the lead's turn.
#[derive(Clone, Debug, PartialEq)]
struct Agent {
    chat: Option<i64>,
    title: String,
    status: Status,
    /// How far a subagent is. It has no chat to read this from.
    steps: Option<usize>,
}
impl Agent {
    fn subagent(agent: Subagent) -> Self {
        Self {
            chat: None,
            title: agent.title,
            status: match agent.state {
                ToolState::Running => Status::Working,
                ToolState::Completed => Status::Done,
                ToolState::Failed | ToolState::Cancelled => Status::Failed,
            },
            steps: Some(agent.steps),
        }
    }
    fn orchestrated(task: &monocode_core::orchestration::SummaryTask) -> Self {
        Self {
            chat: task.session,
            title: task.title.clone(),
            status: match task.status.as_str() {
                "running" => Status::Working,
                "completed" => Status::Done,
                "failed" | "blocked" => Status::Failed,
                "queued" => Status::Queued,
                _ => Status::Idle,
            },
            steps: None,
        }
    }
}
/// "5 more: 2 working, 3 done", so a folded team still shows its progress.
fn folded(team: &[Agent]) -> String {
    let count = |status| team.iter().filter(|a| a.status == status).count();
    let parts: Vec<_> = [
        (count(Status::Waiting), "waiting"),
        (count(Status::Working), "working"),
        (count(Status::Failed), "failed"),
        (count(Status::Done), "done"),
        (count(Status::Queued), "queued"),
    ]
    .into_iter()
    .filter(|(n, _)| *n > 0)
    .map(|(n, word)| format!("{n} {word}"))
    .collect();
    format!("{} more: {}", team.len(), parts.join(", "))
}
/// A line from an agent to one it started.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Link {
    from: (f32, f32),
    to: (f32, f32),
    tile: usize,
}
#[derive(Debug, Default, PartialEq)]
struct DockPlan {
    tiles: Vec<Tile>,
    links: Vec<Link>,
    width: f32,
    height: f32,
}

/// Tabs run left to right. A lead's agents stack in the column after
/// it, so the lines between them branch.
fn plan_dock(tabs: &[TitleTab], agents: &HashMap<i64, Vec<Agent>>) -> DockPlan {
    let leads: Vec<i64> = tabs
        .iter()
        .filter_map(TitleTab::session)
        .filter(|id| agents.get(id).is_some_and(|a| !a.is_empty()))
        .collect();
    let started: HashSet<i64> = leads
        .iter()
        .flat_map(|lead| &agents[lead])
        .filter_map(|agent| agent.chat)
        .filter(|id| !leads.contains(id))
        .collect();
    let rows = leads
        .iter()
        .map(|lead| agents[lead].len().min(ROWS_MAX))
        .max()
        .unwrap_or(1);
    let height = rows as f32 * ROW - (ROW - TILE_HEIGHT) + 2. * DOCK_PAD;
    let middle = (height - TILE_HEIGHT) / 2.;
    let mut plan = DockPlan {
        height,
        ..Default::default()
    };
    let mut x = 0.;
    for tab in tabs {
        if tab.session().is_some_and(|id| started.contains(&id)) {
            continue;
        }
        plan.tiles.push(Tile {
            kind: TileKind::Tab(tab.clone()),
            x,
            y: middle,
        });
        let right = x + TILE_WIDTH;
        x = right + GAP;
        let Some(lead) = tab.session().filter(|id| leads.contains(id)) else {
            continue;
        };
        let team = &agents[&lead];
        let mut team = team.clone();
        let mut rest = Vec::new();
        if team.len() > ROWS_MAX {
            // Finished agents fold away first.
            team.sort_by_key(|agent| agent.status);
            rest = team.split_off(ROWS_MAX - 1);
        }
        let mut kinds: Vec<_> = team
            .into_iter()
            .map(|agent| TileKind::Agent(lead, agent))
            .collect();
        if !rest.is_empty() {
            kinds.push(TileKind::More(lead, folded(&rest)));
        }
        let left = right + LINK;
        let top = (height - (kinds.len() as f32 * ROW - (ROW - TILE_HEIGHT))) / 2.;
        for (row, kind) in kinds.into_iter().enumerate() {
            let y = top + row as f32 * ROW;
            plan.links.push(Link {
                from: (right, middle + TILE_HEIGHT / 2.),
                to: (left, y + TILE_HEIGHT / 2.),
                tile: plan.tiles.len(),
            });
            plan.tiles.push(Tile { kind, x: left, y });
        }
        x = left + TILE_WIDTH + GAP * 2.;
    }
    plan.width = (x - GAP).max(0.);
    plan
}

/// The start of an answer without its Markdown marks.
fn plain(text: &str) -> String {
    let text: String = text
        .chars()
        .filter(|c| !matches!(c, '*' | '`' | '#'))
        .take(400)
        .collect();
    text.trim().to_owned()
}

/// The strips to show beside the open lane, in tab order. Agents that need an
/// answer come first, then working ones; a strip already on screen stays.
fn pick_strips(
    tabs: &[(TitleTab, Status)],
    open: Option<&TitleTab>,
    shown: &[TitleTab],
    room: usize,
) -> Vec<TitleTab> {
    let mut others: Vec<_> = tabs
        .iter()
        .enumerate()
        .filter(|(_, (tab, _))| Some(tab) != open)
        .collect();
    others.sort_by_key(|(at, (tab, status))| (*status, !shown.contains(tab), *at));
    others.truncate(room);
    others.sort_by_key(|(at, _)| *at);
    others
        .into_iter()
        .map(|(_, (tab, _))| tab.clone())
        .collect()
}

fn strips_that_fit(width: f32) -> usize {
    (((width - OPEN_MIN) / (STRIP_MIN + GAP)).floor().max(0.) as usize).min(STRIPS_MAX)
}

/// Strips use a wide window's room, but never at the open lane's cost.
fn strip_width(width: f32, strips: usize) -> f32 {
    let room = (width - OPEN_MIN) / strips.max(1) as f32 - GAP;
    (width * 0.16).min(room).clamp(STRIP_MIN, STRIP_MAX)
}

/// Adds an action to an agent's log. An action's text can still grow while the
/// agent writes it; then it replaces its first version.
fn log_action(log: &mut Vec<String>, action: &str) {
    match log.last_mut() {
        Some(last) if last == action => return,
        Some(last) if action.starts_with(last.as_str()) => *last = action.to_owned(),
        _ => log.push(action.to_owned()),
    }
    if log.len() > LOG_MAX {
        log.remove(0);
    }
}

impl Look {
    /// The status in words, so it never depends on colour or an icon alone.
    fn state(&self) -> String {
        match self.status {
            Status::Waiting => "Needs your answer".into(),
            Status::Working => {
                let mut state = "Working".to_owned();
                if let Some(list) = &self.steps {
                    state += &format!(", {}", list.progress());
                }
                match self.subagents_at_work() {
                    0 => {}
                    1 => state += ", 1 subagent",
                    n => state += &format!(", {n} subagents"),
                }
                state
            }
            Status::Done => "Finished".into(),
            Status::Failed => "Failed".into(),
            Status::Queued => "Waiting to start".into(),
            Status::Idle => "Idle".into(),
        }
    }
    fn subagents_at_work(&self) -> usize {
        self.subagents
            .iter()
            .filter(|agent| agent.state == ToolState::Running)
            .count()
    }
    fn tone(&self) -> gpui::Hsla {
        match self.status {
            Status::Waiting => crate::theme::signal(AMBER),
            Status::Done => crate::theme::signal(EMERALD),
            Status::Failed => crate::theme::signal(RED),
            _ => content(0.62),
        }
    }
}

fn strip_surface(id: (&'static str, usize)) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .role(Role::Group)
        .cursor_pointer()
        .relative()
        .size_full()
        .overflow_hidden()
        .rounded(px(CARD_RADIUS))
        .border_1()
        .border_color(content(0.08))
        .bg(inset_pane_fill())
        .hover(|s| s.border_color(content(0.24)))
}

fn strip_frame(width: f32, strip: gpui::Stateful<gpui::Div>) -> AnyElement {
    div()
        .relative()
        .flex_shrink_0()
        .w(px(width))
        .h_full()
        .overflow_hidden()
        .child(card_corner_mask(true))
        .child(strip)
        .child(card_corner_mask(false))
        .into_any_element()
}

/// Makes a control reachable with Tab and shows where the focus is.
fn focusable(control: gpui::Stateful<gpui::Div>) -> gpui::Stateful<gpui::Div> {
    control
        .tab_index(0)
        .border_1()
        .border_color(gpui::transparent_black())
        .focus_visible(|s| s.border_color(accent_color()))
}

/// The key that opens the tab at `at`, as `activate_tab` counts them.
fn tab_key(at: usize) -> Option<String> {
    let modifier = if cfg!(target_os = "macos") {
        "⌘"
    } else {
        "Ctrl+"
    };
    (at < 8).then(|| format!("{modifier}{}", at + 1))
}

pub(super) fn keycap(key: String) -> gpui::Div {
    div()
        .flex_shrink_0()
        .px(px(5.))
        .rounded(px(5.))
        .bg(content(0.07))
        .text_size(px(11.))
        .line_height(px(17.))
        .text_color(content(0.62))
        .child(key)
}

/// The point at `t` on the S-curve a link follows.
fn along(link: Link, t: f32) -> (f32, f32) {
    let middle = (link.from.0 + link.to.0) / 2.;
    let u = 1. - t;
    let mix = |a: f32, b: f32, c: f32, d: f32| {
        u * u * u * a + 3. * u * u * t * b + 3. * u * t * t * c + t * t * t * d
    };
    (
        mix(link.from.0, middle, middle, link.to.0),
        mix(link.from.1, link.from.1, link.to.1, link.to.1),
    )
}

/// An agent at work sends dots down its line; a finished one fills it.
fn link_line(link: Link, status: Status, index: usize) -> AnyElement {
    let color = match status {
        Status::Done => crate::theme::signal(EMERALD),
        Status::Waiting => crate::theme::signal(AMBER),
        Status::Failed => crate::theme::signal(RED),
        Status::Working => accent_color(),
        Status::Queued | Status::Idle => content(0.2),
    };
    let draw = move |phase: Option<f32>| {
        gpui::canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let at = |(x, y): (f32, f32)| bounds.origin + gpui::point(px(x), px(y));
                let middle = (link.from.0 + link.to.0) / 2.;
                let mut line = gpui::PathBuilder::stroke(px(1.5));
                line.move_to(at(link.from));
                line.cubic_bezier_to(
                    at(link.to),
                    at((middle, link.from.1)),
                    at((middle, link.to.1)),
                );
                if let Ok(line) = line.build() {
                    let faint = if phase.is_some() { 0.35 } else { 1. };
                    window.paint_path(line, color.opacity(faint));
                }
                for dot in phase.iter().flat_map(|p| [*p, (p + 0.5).fract()]) {
                    let (x, y) = along(link, dot);
                    // Dots fade in and out, so they never pop at the ends.
                    let shade = (dot * std::f32::consts::PI).sin();
                    window.paint_quad(
                        gpui::fill(
                            gpui::Bounds::new(at((x - 2., y - 2.)), gpui::size(px(4.), px(4.))),
                            color.opacity(shade),
                        )
                        .corner_radii(px(2.)),
                    );
                }
            },
        )
        .absolute()
        .size_full()
    };
    if status == Status::Working {
        looping(
            ("lane-link", index),
            Duration::from_millis(1400),
            move |phase| draw(Some(phase)),
        )
        .into_any_element()
    } else {
        draw(None).into_any_element()
    }
}

/// Only working lanes animate.
fn status_mark(status: Status, provider: &str, key: usize) -> AnyElement {
    match status {
        Status::Working => step_mark(TaskStatus::InProgress, key, true),
        Status::Queued => step_mark(TaskStatus::Pending, key, false),
        Status::Done => icon("check-circle", 16.)
            .text_color(crate::theme::signal(EMERALD))
            .into_any_element(),
        Status::Failed => icon("alert-circle", 16.)
            .text_color(crate::theme::signal(RED))
            .into_any_element(),
        Status::Waiting => icon("alert-circle", 16.)
            .text_color(crate::theme::signal(AMBER))
            .into_any_element(),
        Status::Idle => provider_icon(provider, 16.).into_any_element(),
    }
}

/// A light sweeping along the top edge of a lane whose agent works.
fn working_edge(key: usize) -> AnyElement {
    div()
        .absolute()
        .top_0()
        .left_0()
        .w_full()
        .h(px(2.))
        .overflow_hidden()
        .child(looping(
            ("lane-edge", key),
            Duration::from_millis(2600),
            |phase| {
                let half = |angle: f32| {
                    div().flex_1().h_full().bg(gpui::linear_gradient(
                        angle,
                        gpui::linear_color_stop(accent_color().opacity(0.), 0.),
                        gpui::linear_color_stop(accent_color(), 1.),
                    ))
                };
                div()
                    .absolute()
                    .top_0()
                    .h_full()
                    .w(gpui::relative(0.5))
                    .left(gpui::relative(phase * 1.5 - 0.5))
                    .flex()
                    .child(half(90.))
                    .child(half(270.))
            },
        ))
        .into_any_element()
}

/// The last actions, newest at the bottom where the next one will appear.
fn lane_log(log: &[String]) -> gpui::Div {
    let last = log.len() - 1;
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .text_size(px(12.))
        .line_height(px(17.))
        .children(log.iter().enumerate().map(|(at, action)| {
            let newest = at == last;
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .text_color(content(if newest { 0.9 } else { 0.62 }))
                .child(
                    div()
                        .flex_shrink_0()
                        .size(px(4.))
                        .rounded_full()
                        .bg(if newest {
                            accent_color()
                        } else {
                            content(0.25)
                        }),
                )
                .child(div().flex_1().min_w_0().truncate().child(action.clone()))
        }))
}

impl Shell {
    /// Settings and the search page keep their own full-window layout.
    pub(super) fn lanes_shown(&self) -> bool {
        self.workspace.lanes_layout && self.settings.is_none() && !self.search_page()
    }

    pub(super) fn set_lanes_layout(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.workspace.lanes_layout == on {
            return;
        }
        self.workspace.lanes_layout = on;
        let empty = self.lanes.starters.is_some() && self.workspace.active.is_none();
        self.lanes = Lanes::default();
        if empty && !on {
            self.create_session(self.default_choice(), true, cx);
        }
        if on {
            self.workspace.classic_layout = false;
        }
        // The dock takes over from the sidebar, which stays one click away.
        self.set_sidebar_visible(!on, cx);
        self.layout_changed(cx);
        self.sync_settings(cx);
    }

    fn lane_look(&self, id: i64, cx: &App) -> Look {
        let title = self.session_metadata(id, cx).display_title();
        let Some(view) = self.sessions.get(&id) else {
            return Look::quiet(title);
        };
        let view = view.read(cx);
        let status = if view.needs_approval() {
            Status::Waiting
        } else if view.responding() {
            Status::Working
        } else if self.unseen_finished.contains(&id) {
            Status::Done
        } else {
            Status::Idle
        };
        Look {
            title,
            status,
            doing: (status == Status::Working)
                .then(|| view.transcript.read(cx).live_turn(&view.summary.cwd).0)
                .flatten(),
            request: view.first_request(),
            steps: view.task_list().cloned(),
            subagents: view.subagents(),
            said: matches!(status, Status::Done | Status::Idle)
                .then(|| plain(&view.notification_reply_body(cx)))
                .filter(|said| !said.is_empty()),
        }
    }

    /// Whether this chat's lane is on screen, open or as a strip.
    pub(super) fn lane_visible(&self, id: i64) -> bool {
        self.lanes_shown()
            && self.lanes.shown.iter().any(|tab| {
                tab.session().is_some_and(|tab| {
                    self.workspace
                        .session_for_pane(self.workspace.tab_focus(tab))
                        == id
                })
            })
    }

    /// Redraws the lanes only when a strip would look different.
    pub(super) fn lane_changed(&mut self, id: i64, cx: &mut Context<Self>) {
        if !self.lanes_shown() {
            return;
        }
        let look = self.lane_look(id, cx);
        let before = self.lanes.looks.get(&id);
        if before != Some(&look) {
            let log = self.lanes.logs.entry(id).or_default();
            let was_on = before.is_some_and(|l| l.status <= Status::Working);
            if look.status == Status::Working && !was_on {
                log.clear();
            }
            if let Some(action) = &look.doing {
                log_action(log, action);
            }
            self.lanes.looks.insert(id, look);
            cx.notify();
        }
    }

    fn tab_look(&self, tab: &TitleTab, cx: &App) -> (Look, String) {
        if let TitleTab::Session(tab) = tab {
            let id = self
                .workspace
                .session_for_pane(self.workspace.tab_focus(*tab));
            if self.session_summaries.contains_key(&id) {
                let provider = self.session_metadata(id, cx).summary.provider.clone();
                return (self.lane_look(id, cx), provider);
            }
        }
        let title = match tab {
            TitleTab::App(view) => view.label().to_owned(),
            TitleTab::Search => "Search".into(),
            TitleTab::Mono { id, .. } => self
                .monos
                .as_ref()
                .and_then(|m| m.read(cx).roster.get(id).map(|m| m.label()))
                .unwrap_or_else(|| "Cot".into()),
            TitleTab::Session(_) => "Session".into(),
        };
        (Look::quiet(title), String::new())
    }

    /// The agents on this computer, as one quiet row under the message box.
    fn agent_chips(&self, cx: &mut Context<Self>) -> gpui::Div {
        let s = self.starters().unwrap();
        let chips = s.offers().map(|kind| {
            let name = kind.label();
            let selected = s.selected == kind;
            focusable(div().id(("offer", kind as usize)))
                .debug_selector(move || format!("offer-{}", kind.id()))
                .track_focus(&s.focus[&kind])
                .role(Role::RadioButton)
                .aria_label(name)
                .aria_selected(selected)
                .cursor_pointer()
                .rounded_full()
                .h(px(28.))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.))
                .text_color(content(if selected { 1. } else { 0.6 }))
                .when(selected, |d| d.bg(content(0.1)))
                .hover(|d| d.bg(content(0.08)).text_color(content(1.)))
                .child(provider_icon(kind.id(), 14.))
                .child(name)
                .on_key_down(cx.listener(move |this, event, window, cx| {
                    this.step_starter(kind, event, window, cx)
                }))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.choose_starter(kind, window, cx);
                }))
                .into_any_element()
        });
        let chips: Vec<_> = chips.collect();
        div()
            .w_full()
            .max_w(px(640.))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(4.))
            .children(chips)
            .when(s.order.contains(&Lane::Add), |d| {
                d.child(self.add_agent(cx))
            })
    }

    fn ideas(&self, kind: Kind, cx: &mut Context<Self>) -> gpui::Div {
        let s = self.starters().unwrap();
        let enabled = s.can_fill(cx);
        div()
            .flex()
            .flex_col()
            .gap(px(5.))
            .w_full()
            .max_w(px(640.))
            .children(IDEAS.into_iter().enumerate().map(|(i, idea)| {
                div()
                    .id(("starter-idea", kind as usize * IDEAS.len() + i))
                    .debug_selector(move || format!("idea-{}-{i}", kind.id()))
                    .role(Role::Button)
                    .aria_label(format!("{}: {idea}", kind.label()))
                    .rounded_md()
                    .px(px(8.))
                    .py(px(6.))
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(content(if enabled { 0.85 } else { 0.48 }))
                    .bg(content(0.04))
                    .when(!enabled, |d| {
                        d.aria_description("Unavailable while editing a message")
                            .on_click(|_, _, cx| cx.stop_propagation())
                    })
                    .when(enabled, |d| {
                        focusable(d)
                            .cursor_pointer()
                            .hover(|d| d.bg(content(0.10)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                if let Some(s) = this.starters()
                                    && s.can_fill(cx)
                                {
                                    s.input
                                        .update(cx, |input, cx| input.set_text(idea.into(), cx));
                                    this.choose_starter(kind, window, cx);
                                }
                            }))
                    })
                    .child(idea)
            }))
    }

    fn add_agent(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        focusable(div().id("add-agent"))
            .debug_selector(|| "add-agent".into())
            .role(Role::Button)
            .aria_label("Add an agent")
            .cursor_pointer()
            .rounded_md()
            .p(px(10.))
            .text_size(px(13.))
            .text_color(content(1.))
            .hover(|d| d.bg(content(0.08)))
            .flex()
            .items_center()
            .gap(px(6.))
            .child(icon("plus", 14.))
            .child("Add an agent")
            .on_click(cx.listener(|this, _, window, cx| {
                this.open_settings(crate::settings::Section::Providers, window, cx)
            }))
    }

    pub(super) fn starter_body(
        &self,
        input: Entity<input::Input>,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let s = self.starters().unwrap();
        let kind = s.selected;
        let body = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .px(px(12.))
            .gap(px(14.));
        if s.checking {
            return body.child("Checking for agents…");
        }
        if s.offers().next().is_none() {
            return body
                .child("Install an agent in Settings to start a chat.")
                .child(self.add_agent(cx).track_focus(&input.focus_handle(cx)));
        }
        let project = &self.workspace.project;
        let title = if project.is_empty() {
            "Open a project to start".to_owned()
        } else {
            format!(
                "What should we work on in {}?",
                self.appearance(project).label(project)
            )
        };
        let body = body.child(
            div()
                .w_full()
                .max_w(px(640.))
                .child(icon("hare-small.svg", 40.).text_color(content(1.))),
        );
        let body = body.child(
            div()
                .id("starter-title")
                .debug_selector(|| "starter-title".into())
                .role(Role::Heading)
                .aria_label(title.clone())
                .w_full()
                .max_w(px(640.))
                .text_size(px(26.))
                .line_height(px(32.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(content(1.))
                .line_clamp(2)
                .text_ellipsis()
                .child(title),
        );
        if project.is_empty() {
            return body.child(
                div().w_full().max_w(px(640.)).flex().child(
                    focusable(crate::settings::widgets::primary_button(
                        "open-first-project",
                        "Open a project",
                        false,
                    ))
                    .track_focus(&input.focus_handle(cx))
                    .debug_selector(|| "open-first-project".into())
                    .child("Open a project")
                    .on_click(cx.listener(|this, _, _, cx| this.open_project(cx))),
                ),
            );
        }
        body.child(
            div()
                .id("starter-composer")
                .w_full()
                .max_w(px(640.))
                .capture_key_down(cx.listener(move |this, event, window, cx| {
                    if input.focus_handle(cx).is_focused(window)
                        && input.read(cx).content.is_empty()
                        && !input.read(cx).is_composing()
                    {
                        this.step_starter(kind, event, window, cx);
                    }
                }))
                .child(s.draft.clone()),
        )
        .child(self.agent_chips(cx))
        .child(self.ideas(kind, cx))
    }

    /// Puts the open lane, `body`, between the strips of the other agents.
    pub(super) fn lanes_row(
        &mut self,
        body: impl IntoElement,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let open = self.active_title_tab(cx);
        let tabs: Vec<_> = self
            .visible_tabs(cx)
            .into_iter()
            .map(|tab| {
                let status = self.tab_look(&tab, cx).0.status;
                (tab, status)
            })
            .collect();
        if let Some(s) = &mut self.lanes.starters
            && s.project == self.workspace.project
        {
            s.order.retain(|lane| match lane {
                Lane::Offer(_) | Lane::Add => true,
                Lane::Tab(tab) => tabs.iter().any(|(t, _)| t == tab),
            });
        }
        let starters = self.starters();
        let order = starters.map(|s| s.order.clone()).unwrap_or_default();
        let selected = starters.and_then(|s| {
            if s.checking {
                None
            } else if s.offers().next().is_none() {
                Some(Lane::Add)
            } else {
                Some(Lane::Offer(s.selected))
            }
        });
        // The other agents wait as chips on the first screen, not as empty lanes.
        let offers: Vec<_> = selected
            .iter()
            .filter(|_| open.is_none())
            .cloned()
            .collect();
        let room = if offers.is_empty() {
            strips_that_fit(width - self.right_drawn)
        } else {
            tabs.len()
                .saturating_sub(usize::from(open.is_some()))
                .min(3 - offers.len())
        };
        let mut strips = pick_strips(&tabs, open.as_ref(), &self.lanes.shown, room);
        let mut shown: Vec<_> = tabs
            .iter()
            .map(|(tab, _)| tab)
            .filter(|tab| Some(*tab) == open.as_ref() || strips.contains(tab))
            .cloned()
            .collect();
        // Free room goes to the last chats, so the way back is always in sight.
        let recent = self.recent_chats(&tabs, room - strips.len(), cx);
        strips.extend(recent.iter().cloned());
        shown.extend(recent);
        let open = open.map(Lane::Tab).or(selected);
        let mut row: Vec<_> = shown.iter().cloned().map(Lane::Tab).chain(offers).collect();
        if !order.is_empty() {
            row.sort_by_key(|lane| order.iter().position(|l| l == lane).unwrap_or(usize::MAX));
        }
        if row != self.lanes.row || open != self.lanes.open {
            let first = self.lanes.row.is_empty();
            self.lanes.row = row.clone();
            self.lanes.from = std::mem::take(&mut self.lanes.drawn);
            self.lanes.slide = (!first && !cx.reduce_motion())
                .then(|| PaneSlide::new(0., 1., (width - STRIP_MIN).max(STRIP_MIN)));
            self.lanes.shown = shown.clone();
            // A strip shows its chat's last answer, so the chat has to be read.
            for tab in strips.iter().filter_map(TitleTab::session) {
                let id = self
                    .workspace
                    .session_for_pane(self.workspace.tab_focus(tab));
                if let Some(view) = self.ensure_session(id, cx) {
                    view.update(cx, |view, cx| view.load(cx));
                }
            }
            self.lanes.open = open.clone();
        }
        let mut progress = 1.;
        if cx.reduce_motion() {
            self.lanes.slide = None;
        }
        if let Some(slide) = &self.lanes.slide {
            let (value, done) = slide.at(Instant::now());
            progress = value;
            if done {
                self.lanes.slide = None;
            } else {
                window.request_animation_frame();
            }
        }
        let count = row.len().saturating_sub(usize::from(open.is_some()));
        let strip = if order.is_empty() {
            strip_width(width - self.right_drawn, count)
        } else {
            (width * 0.26).min(STRIP_MAX)
        };
        let open_width = width - count as f32 * (strip + GAP);
        let moving = self.lanes.slide.is_some();
        let mut body = Some(body.into_any_element());
        let mut lanes = Vec::new();
        for tab in &row {
            if Some(tab) == open.as_ref() {
                // The chat keeps its final width while the lane grows, so its
                // text does not wrap again on every frame.
                lanes.extend(body.take().map(|body| {
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .overflow_hidden()
                        .child(div().flex().h_full().map(|d| {
                            if moving {
                                d.w(px(open_width))
                            } else {
                                d.w_full()
                            }
                            .child(body)
                        }))
                        .into_any_element()
                }));
                continue;
            }
            let from = self.lanes.from.get(tab).copied().unwrap_or(0.);
            let drawn = from + (strip - from) * progress;
            self.lanes.drawn.insert(tab.clone(), drawn);
            lanes.push(match tab {
                Lane::Add => strip_frame(
                    drawn,
                    strip_surface(("add-agent-lane", 0)).child(self.add_agent(cx)),
                ),
                // Only the chosen offer is a lane, and it is the open one.
                Lane::Offer(_) => continue,
                Lane::Tab(real) => {
                    let at = order
                        .iter()
                        .position(|l| l == tab)
                        .or_else(|| tabs.iter().position(|(t, _)| t == real));
                    self.lane_strip(real, at, drawn, strip, cx)
                }
            });
        }
        // A view without a tab, such as a chat that is still opening.
        lanes.extend(body.take().map(|body| {
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .child(body)
                .into_any_element()
        }));
        if let Some(open) = open {
            let strips: f32 = row
                .iter()
                .filter(|t| **t != open)
                .filter_map(|t| self.lanes.drawn.get(t))
                .sum();
            self.lanes.drawn.insert(open, (width - strips).max(0.));
        }
        div()
            .debug_selector(|| "lanes".into())
            .flex_1()
            .min_h_0()
            .flex()
            .children(lanes.into_iter().enumerate().flat_map(|(at, lane)| {
                let gutter = (at > 0).then(|| {
                    div()
                        .flex_shrink_0()
                        .w(px(GAP))
                        .h_full()
                        .bg(inset_chrome_wash())
                        .into_any_element()
                });
                gutter.into_iter().chain([lane])
            }))
    }

    /// The latest chats that are not open, busy ones first.
    fn recent_chats(
        &mut self,
        tabs: &[(TitleTab, Status)],
        room: usize,
        cx: &App,
    ) -> Vec<TitleTab> {
        if room == 0 {
            return Vec::new();
        }
        // The sidebar's search must not reorder the lanes.
        let query = std::mem::take(&mut self.query);
        let mut chats: Vec<_> = self
            .sidebar_session_ids(cx)
            .into_iter()
            .filter(|id| {
                let tab = TitleTab::Session(self.workspace.tab_of(*id).unwrap_or(*id));
                !self.session_metadata(*id, cx).summary.archived
                    && !tabs.iter().any(|(open, _)| *open == tab)
            })
            .collect();
        self.query = query;
        chats.sort_by_key(|id| self.lane_look(*id, cx).status);
        chats.truncate(room);
        chats.into_iter().map(TitleTab::Session).collect()
    }

    fn last_used(&self, id: i64, cx: &App) -> String {
        let at = self.session_metadata(id, cx).summary.updated_at;
        match monocode_core::time::relative(at, monocode_core::time::now_ms()).as_str() {
            "" => "Recent".into(),
            "now" => "Used just now".into(),
            ago => format!("Used {ago} ago"),
        }
    }

    fn lane_strip(
        &self,
        tab: &TitleTab,
        // Its place among the open tabs; a recent chat has none.
        at: Option<usize>,
        width: f32,
        full: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (look, provider) = self.tab_look(tab, cx);
        let key = tab.session().unwrap_or(0) as usize;
        let state = match (at, tab.session()) {
            (None, Some(id)) if look.status == Status::Idle => self.last_used(id, cx),
            _ => look.state(),
        };
        let tone = look.tone();
        let log = tab
            .session()
            .map(|tab| {
                self.workspace
                    .session_for_pane(self.workspace.tab_focus(tab))
            })
            .and_then(|id| self.lanes.logs.get(&id))
            .filter(|_| look.status == Status::Working)
            .cloned()
            .unwrap_or_default();
        let open = |tab: &TitleTab| {
            let tab = tab.clone();
            cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, window, cx| {
                cx.stop_propagation();
                this.open_title_tab(&tab, window, cx);
                cx.notify();
            })
        };
        // The title is the keyboard's way in; the mouse can use the whole strip.
        let (from_title, from_strip) = (open(tab), open(tab));
        let header = div()
            .flex_shrink_0()
            .h(px(HEADER))
            .pl(px(8.))
            .pr(px(8.))
            .flex()
            .items_center()
            .gap(px(2.))
            .child(
                focusable(div().id("open-lane"))
                    .debug_selector(move || format!("open-lane-{key}"))
                    .role(Role::Button)
                    .aria_label(format!("Open {}. {state}", look.title))
                    .flex_1()
                    .min_w_0()
                    .h(px(28.))
                    .px(px(5.))
                    .rounded(px(7.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(status_mark(look.status, &provider, key))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(look.title.clone()),
                    )
                    .on_click(from_title),
            )
            .when(at.is_some(), |d| {
                d.child(
                    self.close_lane_button("close-lane", tab.clone(), cx)
                        .opacity(0.)
                        .group_hover("lane", |s| s.opacity(1.))
                        .focus_visible(|s| s.opacity(1.).border_color(accent_color())),
                )
            });
        let body = div()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .px(px(14.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(tone)
                    .child(state.clone()),
            )
            .children(
                look.request
                    .map(|request| self.lane_request(tab.session(), request, cx)),
            )
            .children(
                look.steps
                    .filter(|_| look.status != Status::Idle)
                    .map(|list| div().children(task_steps(&list, true))),
            )
            .children(look.said.map(|said| {
                div()
                    .text_color(content(0.75))
                    .line_height(px(20.))
                    .line_clamp(16)
                    .child(said)
            }));
        let footer = div()
            .flex_shrink_0()
            .px(px(14.))
            .pt(px(10.))
            .pb(px(12.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .when(!log.is_empty(), |d| d.child(lane_log(&log)))
            .child(
                div()
                    .h(px(18.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(12.))
                    .text_color(content(0.62))
                    .when(!provider.is_empty(), |d| {
                        d.child(provider_icon(&provider, 14.)).child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(Kind::from_id(&provider).label()),
                        )
                    })
                    .children(at.and_then(tab_key).map(|key| keycap(key).ml_auto())),
            );
        let strip = strip_surface(("lane", key))
            .debug_selector(move || format!("lane-{key}"))
            .group("lane")
            .aria_label(format!("{}. {state}", look.title))
            .when(look.status == Status::Waiting, |s| {
                s.border_color(tone.opacity(0.6))
            })
            .on_click(from_strip)
            .when(look.status == Status::Working, |d| {
                d.child(working_edge(key))
            })
            .child(
                // Fixed, so the text holds still while the lane changes width.
                div()
                    .w(px(full - 2.))
                    .h_full()
                    .flex()
                    .flex_col()
                    .text_size(px(13.))
                    .line_height(px(19.))
                    .child(header)
                    .child(body)
                    .child(footer),
            );
        strip_frame(width, strip)
    }

    /// What the agent wants to do. It can be answered here only when all of it
    /// is on the strip; otherwise the lane has to be opened first.
    fn lane_request(
        &self,
        tab: Option<i64>,
        request: Request,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let short = request.detail.chars().count() <= 400 && request.detail.lines().count() <= 12;
        let answer = request
            .approval
            .filter(|_| request.complete && short)
            .zip(tab);
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(request.title)
            .when(!request.detail.is_empty(), |d| {
                d.child(
                    div()
                        .p(px(8.))
                        .rounded(px(8.))
                        .bg(content(0.06))
                        .font_family(crate::fonts::mono())
                        .text_size(px(12.))
                        .line_height(px(17.))
                        .when(answer.is_none(), |d| d.line_clamp(8))
                        .child(request.detail),
                )
            })
            .map(|d| {
                let Some((approval, tab)) = answer else {
                    return d.child(
                        div()
                            .text_size(px(12.))
                            .text_color(content(0.65))
                            .child("Open to see all of it and answer"),
                    );
                };
                let decide = |decision: monocode_core::agent::Decision| {
                    let approval = approval.clone();
                    cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, _, cx| {
                        cx.stop_propagation();
                        let id = this
                            .workspace
                            .session_for_pane(this.workspace.tab_focus(tab));
                        if let Some(view) = this.sessions.get(&id).cloned() {
                            view.update(cx, |view, cx| {
                                view.decide_notification_request(&approval, decision.clone(), cx)
                            });
                        }
                        cx.notify();
                    })
                };
                let allow = decide(monocode_core::agent::Decision::Allow);
                let deny = decide(monocode_core::agent::Decision::Deny);
                d.child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .child(
                            focusable(crate::modal::primary_button("lane-allow", "Allow"))
                                .debug_selector(|| "lane-allow".into())
                                .flex_1()
                                .cursor_pointer()
                                .on_click(allow),
                        )
                        .child(
                            focusable(crate::modal::ghost_button("lane-deny", "Deny"))
                                .flex_1()
                                .cursor_pointer()
                                .bg(content(0.1))
                                .on_click(deny),
                        ),
                )
            })
    }

    fn close_lane_button(
        &self,
        id: &'static str,
        tab: TitleTab,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        focusable(icon_button(id, "Close", "x")).on_click(cx.listener(
            move |this, _, window, cx| {
                cx.stop_propagation();
                this.close_title_tabs(std::slice::from_ref(&tab), None, window, cx);
            },
        ))
    }

    /// Names the open lane, now that no tab does.
    pub(super) fn lane_header(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.starters().is_some() && self.active_title_tab(cx).is_none() {
            return None;
        }
        let tab = self.active_title_tab(cx)?;
        let (mut look, mut provider) = self.tab_look(&tab, cx);
        // Each pane of a split names itself, so the lane only counts them.
        let panes = tab
            .session()
            .map_or(1, |tab| self.workspace.layout(tab).leaf_ids().len());
        if panes > 1 {
            look = Look::quiet(format!("{panes} panes"));
            provider = String::new();
        }
        let at = self
            .starters()
            .and_then(|s| s.order.iter().position(|l| *l == Lane::Tab(tab.clone())))
            .or_else(|| self.visible_tabs(cx).iter().position(|t| *t == tab));
        Some(
            div()
                .debug_selector(|| "lane-header".into())
                .relative()
                .flex_shrink_0()
                .h(px(HEADER))
                .pl(px(14.))
                .pr(px(8.))
                .border_b_1()
                .border_color(content(0.06))
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(13.))
                .when(look.status == Status::Working, |d| {
                    d.child(working_edge(usize::MAX))
                })
                .child(status_mark(look.status, &provider, usize::MAX))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .child(look.title.clone()),
                )
                .when(look.status != Status::Idle, |d| {
                    d.child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(12.))
                            .text_color(look.tone())
                            .child(look.state()),
                    )
                })
                .child(div().flex_1())
                .children(at.and_then(tab_key).map(keycap))
                .child(self.close_lane_button("close-open-lane", tab, cx))
                .into_any_element(),
        )
    }

    /// Agents waiting for an answer outside the open lane, in tab order.
    fn waiting_elsewhere(&self, cx: &App) -> Vec<TitleTab> {
        let open = self.active_title_tab(cx);
        self.dock_tabs(cx)
            .into_iter()
            .filter(|tab| Some(tab) != open.as_ref())
            .filter(|tab| self.tab_look(tab, cx).0.status == Status::Waiting)
            .collect()
    }

    /// Opens the next agent that needs an answer.
    pub(super) fn open_next_waiting(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.waiting_elsewhere(cx).first() {
            self.open_title_tab(tab, window, cx);
            cx.notify();
        }
    }

    /// The project's name, where the tabs are in the other layouts, then what
    /// has to be in reach whichever lane is open.
    pub(super) fn lanes_title(&self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let waiting = self.waiting_elsewhere(cx).len();
        let button = |id: &'static str| {
            focusable(div().id(id))
                .debug_selector(move || id.into())
                .role(Role::Button)
                .flex_shrink_0()
                .cursor_pointer()
                .h(px(26.))
                .px(px(9.))
                .rounded(px(8.))
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.))
        };
        div()
            .debug_selector(|| "lanes-title".into())
            .w(px(width))
            .h_full()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(
                titlebar_drag_area()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .pl(px(10.))
                    .text_size(px(13.))
                    .text_color(content(0.75))
                    .child(self.project_mark(&self.workspace.project, 8.))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .child(self.project_label(&self.workspace.project)),
                    ),
            )
            .when(waiting > 0, |d| {
                let amber = crate::theme::signal(AMBER);
                let text = if waiting == 1 {
                    "1 agent needs you".to_owned()
                } else {
                    format!("{waiting} agents need you")
                };
                d.child(
                    button("next-waiting")
                        .aria_label(format!("{text}. Open the next one"))
                        .bg(amber.opacity(0.14))
                        .text_color(amber)
                        .hover(move |s| s.bg(amber.opacity(0.22)))
                        .child(icon("alert-circle", 14.).text_color(amber))
                        .child(text)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_next_waiting(window, cx);
                        })),
                )
            })
            .child(
                button("new-lane")
                    .aria_label("New agent")
                    .text_color(content(0.75))
                    .hover(|s| s.bg(content(0.08)).text_color(content(1.)))
                    .child(icon("plus", 14.).text_color(content(0.75)))
                    .child("New")
                    .on_click(cx.listener(|this, _, window, cx| this.new_starter(window, cx))),
            )
            .into_any_element()
    }

    /// The open tabs, then agents busy in other projects.
    fn dock_tabs(&self, cx: &App) -> Vec<TitleTab> {
        let mut tabs = self.visible_tabs(cx);
        for id in &self.order {
            let tab = TitleTab::Session(self.workspace.tab_of(*id).unwrap_or(*id));
            if !tabs.contains(&tab)
                && self.sessions.contains_key(id)
                && !self.session_metadata(*id, cx).summary.archived
                && self.lane_look(*id, cx).status < Status::Queued
            {
                tabs.push(tab);
            }
        }
        tabs
    }

    /// The agents without a lane, and every team. Nothing when there are none.
    /// Call it after `lanes_row`, which picks the lanes.
    pub(super) fn lanes_dock(&mut self, width: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let mut tabs = self.dock_tabs(cx);
        let mut teams: HashMap<i64, Vec<Agent>> = self
            .orchestration_summaries
            .iter()
            .map(|(lead, summary)| {
                let team = summary.tasks.iter().map(Agent::orchestrated);
                (*lead, team.collect())
            })
            .collect();
        for tab in &tabs {
            if let Some(lead) = tab.session() {
                let subagents = self.tab_look(tab, cx).0.subagents;
                let subagents = subagents.into_iter().map(Agent::subagent);
                teams.entry(lead).or_default().extend(subagents);
            }
        }
        tabs.retain(|tab| {
            let leads = tab
                .session()
                .and_then(|id| teams.get(&id))
                .is_some_and(|team| !team.is_empty());
            leads || !self.lanes.shown.contains(tab)
        });
        let plan = plan_dock(&tabs, &teams);
        if plan.tiles.is_empty() {
            self.lanes.dock_at = None;
            return None;
        }
        let open = self.active_title_tab(cx);
        // Bring the open agent's tile into view, with room to its right.
        let open_at = plan.tiles.iter().find_map(|tile| {
            let tab = match &tile.kind {
                TileKind::Tab(tab) => tab.clone(),
                TileKind::Agent(_, Agent { chat: Some(id), .. }) => TitleTab::Session(*id),
                _ => return None,
            };
            (Some(&tab) == open.as_ref()).then_some(tile.x)
        });
        if let Some(x) = open_at.filter(|_| open_at != self.lanes.dock_at) {
            let hidden = (x + TILE_WIDTH * 1.5 - width).max(0.);
            let most = (plan.width - width + DOCK_PAD).max(0.);
            let offset = gpui::point(px(-hidden.min(most)), px(0.));
            self.lanes.dock_scroll.set_offset(offset);
        }
        self.lanes.dock_at = open_at;
        let mut states = Vec::new();
        let tiles: Vec<_> = plan
            .tiles
            .iter()
            .enumerate()
            .map(|(at, tile)| {
                let (state, element) = self.dock_tile(at, tile, open.as_ref(), cx);
                states.push(state);
                element
            })
            .collect();
        let links: Vec<_> = plan
            .links
            .iter()
            .enumerate()
            .map(|(at, link)| link_line(*link, states[link.tile], at))
            .collect();
        let dock = div()
            .id("lanes-dock")
            .debug_selector(|| "lanes-dock".into())
            .role(Role::TabList)
            .aria_label("Agents and the ones they started")
            .flex_shrink_0()
            .w_full()
            .h(px(plan.height))
            .px(px(4.))
            .bg(inset_chrome_wash())
            .overflow_x_scroll()
            .track_scroll(&self.lanes.dock_scroll)
            .child(
                div()
                    .relative()
                    .w(px(plan.width))
                    .h_full()
                    .children(links)
                    .children(tiles),
            )
            .into_any_element();
        Some(dock)
    }

    fn dock_tile(
        &self,
        at: usize,
        tile: &Tile,
        open: Option<&TitleTab>,
        cx: &mut Context<Self>,
    ) -> (Status, AnyElement) {
        let base = div()
            .id(("dock-tile", at))
            .debug_selector(move || format!("dock-tile-{at}"))
            .absolute()
            .left(px(tile.x))
            .top(px(tile.y))
            .h(px(TILE_HEIGHT))
            .px(px(9.))
            .flex()
            .items_center()
            .gap(px(7.))
            .rounded(px(8.))
            .border_1()
            .border_color(content(0.1))
            .text_size(px(12.))
            .role(Role::Tab)
            .focus_visible(|s| s.border_color(accent_color()).bg(content(0.08)));
        let label = |text: String| div().flex_1().min_w_0().truncate().child(text);
        let (tab, look, provider) = match &tile.kind {
            TileKind::More(lead, text) => {
                let lead = TitleTab::Session(*lead);
                let element = base
                    .w(px(TILE_WIDTH))
                    .aria_label(text.clone())
                    .tab_index(0)
                    .cursor_pointer()
                    .text_color(content(0.65))
                    .hover(|s| s.bg(content(0.08)))
                    .child(label(text.clone()))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_title_tab(&lead, window, cx);
                        cx.notify();
                    }));
                return (Status::Idle, element.into_any_element());
            }
            TileKind::Tab(tab) => {
                let (look, provider) = self.tab_look(tab, cx);
                (Some(tab.clone()), look, provider)
            }
            TileKind::Agent(lead, agent) => {
                let live = agent
                    .chat
                    .filter(|id| self.session_summaries.contains_key(id));
                let mut look = match live {
                    Some(id) => self.lane_look(id, cx),
                    None => Look::quiet(agent.title.clone()),
                };
                if look.status == Status::Idle {
                    look.status = agent.status;
                }
                let provider = live
                    .map(|id| self.session_metadata(id, cx).summary.provider.clone())
                    .unwrap_or_default();
                // A subagent's work is in the chat of the agent that started it.
                let tab = live
                    .map(|id| TitleTab::Session(self.workspace.tab_of(id).unwrap_or(id)))
                    .or_else(|| agent.steps.map(|_| TitleTab::Session(*lead)));
                (tab, look, provider)
            }
        };
        let steps = match &tile.kind {
            TileKind::Agent(_, agent) => agent.steps.filter(|n| *n > 0),
            _ => None,
        }
        .map(|n| format!("{n} step{}", if n == 1 { "" } else { "s" }));
        // A subagent has no lane of its own, so its tile is never the open one.
        let subagent = matches!(&tile.kind, TileKind::Agent(_, a) if a.steps.is_some());
        let selected = !subagent && tab.is_some() && tab.as_ref() == open;
        let key = tab
            .as_ref()
            .filter(|_| !subagent)
            .and_then(|tab| self.visible_tabs(cx).iter().position(|t| t == tab))
            .and_then(tab_key);
        let element = base
            .w(px(TILE_WIDTH))
            .aria_label(format!("{}. {}", look.title, look.state()))
            .aria_selected(selected)
            .when(tab.is_none(), |d| {
                d.border_dashed().text_color(content(0.62))
            })
            .when(selected, |d| {
                d.bg(content(0.1)).border_color(accent_color().opacity(0.7))
            })
            .child(status_mark(look.status, &provider, usize::MAX - 1 - at))
            .child(label(look.title))
            .children(steps.map(|steps| {
                div()
                    .flex_shrink_0()
                    .text_size(px(11.))
                    .text_color(content(0.62))
                    .child(steps)
            }))
            .children(key.map(keycap))
            .when_some(tab, |d, tab| {
                d.tab_index(0)
                    .cursor_pointer()
                    .hover(|s| s.bg(content(0.08)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_title_tab(&tab, window, cx);
                        cx.notify();
                    }))
            })
            .into_any_element();
        (look.status, element)
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(in crate::shell) fn fresh(
        cx: &mut gpui::TestAppContext,
        cwd: &str,
        installed: Vec<Kind>,
    ) -> gpui::WindowHandle<Shell> {
        let store = monocode_core::store::Store::open(std::path::Path::new(":memory:")).unwrap();
        let window = cx.update(|cx| {
            cx.set_reduce_motion(true);
            input::bind(cx);
            bind_keys(cx);
            cx.open_window(Default::default(), |_, cx| {
                cx.new(|cx| {
                    let mut shell =
                        Shell::new(Arc::new(Mutex::new(store)), vec![], cwd.into(), None, cx);
                    shell.lanes.starters.as_mut().unwrap().detect(installed, cx);
                    shell
                })
            })
            .unwrap()
        });
        cx.refresh().unwrap();
        cx.run_until_parked();
        window
    }

    #[gpui::test]
    fn the_first_screen_shows_the_terminal_and_the_changes(cx: &mut gpui::TestAppContext) {
        let dir = std::env::temp_dir().join(format!("hypr-first-screen-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let git = std::process::Command::new("git")
            .args(["init", "-q", "-b", "trunk"])
            .current_dir(&dir)
            .status();
        assert!(git.unwrap().success());
        let window = fresh(cx, &dir.to_string_lossy(), vec![Kind::Claude]);
        cx.update(crate::terminal::bind);
        let visual = &mut gpui::VisualTestContext::from_window(window.into(), cx);
        visual.simulate_resize(gpui::size(px(1400.), px(800.)));
        visual.run_until_parked();
        assert!(visual.debug_bounds("starter-title").is_some());
        assert!(visual.debug_bounds("footer-branch").is_some());
        for shown in [true, false] {
            visual.simulate_keystrokes("cmd-j");
            visual.run_until_parked();
            visual.refresh().unwrap();
            assert_eq!(visual.debug_bounds("terminal-dock").is_some(), shown);
        }
        for shown in [true, false] {
            visual.simulate_keystrokes("cmd-d");
            visual.run_until_parked();
            visual.refresh().unwrap();
            assert_eq!(visual.debug_bounds("right-panel-frame").is_some(), shown);
            let composer = visual.debug_bounds("composer-box").unwrap();
            assert!(composer.size.width > px(300.), "{composer:?}");
        }
        for shown in [true, false] {
            let counts = visual.debug_bounds("project-diff-stat").unwrap();
            visual.simulate_click(counts.center(), Default::default());
            visual.run_until_parked();
            visual.refresh().unwrap();
            assert_eq!(visual.debug_bounds("right-panel-frame").is_some(), shown);
        }
        assert!(visual.debug_bounds("starter-title").is_some());
        assert!(visual.debug_bounds("open-chats").is_none());
        visual.simulate_keystrokes("cmd-b");
        visual.run_until_parked();
        visual.refresh().unwrap();
        let chats = visual.debug_bounds("open-chats").unwrap();
        visual.simulate_click(chats.center(), Default::default());
        visual.run_until_parked();
        window
            .update(visual, |shell, _, _| {
                assert!(shell.workspace.sidebar_visible)
            })
            .unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[gpui::test]
    fn no_project_has_a_picker_and_no_saved_chat(cx: &mut gpui::TestAppContext) {
        let window = fresh(cx, "", vec![Kind::Claude]);
        let visual = &mut gpui::VisualTestContext::from_window(window.into(), cx);
        visual.simulate_resize(gpui::size(px(820.), px(520.)));
        visual.run_until_parked();
        let picker = visual.debug_bounds("open-first-project").unwrap();
        assert!(visual.debug_bounds("starter-title").unwrap().bottom() <= picker.top());
        assert!(visual.debug_bounds("composer-box").is_none());
        assert!(visual.debug_bounds("offer-codex").is_none());
        assert!(visual.debug_bounds("offer-cursor").is_none());
        assert!(visual.debug_bounds("offer-claude").is_none());
        window
            .update(visual, |shell, _, cx| {
                let s = shell.starters().unwrap();
                assert_eq!(s.selected, Kind::Claude);
                s.input.update(cx, |i, cx| i.set_text("hello".into(), cx));
                shell.send_starter(cx);
                assert!(shell.new_tab_task.is_none());
                assert!(locked(&shell.store).unwrap().sessions().unwrap().is_empty());
            })
            .unwrap();
        window
            .update(visual, |shell, w, cx| {
                shell.select_project("/missing/lanes".into(), w, cx);
                assert_eq!(
                    shell.starter_input(cx).unwrap().read(cx).content.as_ref(),
                    "hello"
                );
                assert!(shell.workspace.tabs.is_empty());
            })
            .unwrap();
        visual.run_until_parked();
        assert!(visual.debug_bounds("open-first-project").is_none());
    }

    #[gpui::test]
    fn missing_agents_cannot_send(cx: &mut gpui::TestAppContext) {
        let window = fresh(cx, "/missing/lanes", vec![]);
        window
            .update(cx, |shell, _, cx| {
                let s = shell.starters().unwrap();
                assert_eq!(s.offers().count(), 0);
                assert_eq!(shell.lanes.open, Some(Lane::Add));
                s.input.update(cx, |i, cx| i.set_text("test".into(), cx));
                shell.send_starter(cx);
                assert!(shell.new_tab_task.is_none());
            })
            .unwrap();
    }

    #[gpui::test]
    fn add_agent_opens_providers(cx: &mut gpui::TestAppContext) {
        let window = fresh(cx, "/missing/lanes", vec![]);
        let visual = &mut gpui::VisualTestContext::from_window(window.into(), cx);
        assert!(visual.debug_bounds("composer-box").is_none());
        let point = visual.debug_bounds("add-agent").unwrap().center();
        visual.simulate_click(point, Default::default());
        visual.run_until_parked();
        window
            .update(visual, |shell, _, cx| {
                assert_eq!(
                    shell.settings.as_ref().unwrap().read(cx).section,
                    crate::settings::Section::Providers
                );
            })
            .unwrap();
    }

    #[gpui::test]
    fn keyboard_picks_an_agent_and_an_idea_keeps_the_attachment(cx: &mut gpui::TestAppContext) {
        let window = fresh(cx, "/missing/lanes", vec![Kind::Codex, Kind::Claude]);
        let visual = &mut gpui::VisualTestContext::from_window(window.into(), cx);
        window
            .update(visual, |shell, w, cx| {
                let s = shell.starters().unwrap();
                s.draft.update(cx, |draft, cx| {
                    draft.quick_attach(
                        vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")],
                        cx,
                    )
                });
                w.focus(&s.focus[&Kind::Claude], cx);
            })
            .unwrap();
        visual.run_until_parked();
        visual.simulate_keystrokes("enter");
        visual.simulate_event(gpui::KeyUpEvent {
            keystroke: gpui::Keystroke::parse("enter").unwrap(),
        });
        visual.run_until_parked();
        let point = visual.debug_bounds("idea-claude-0").unwrap().center();
        visual.simulate_click(point, Default::default());
        visual.run_until_parked();
        assert!(visual.debug_bounds("composer-attachments").is_some());
        window
            .update(visual, |shell, _, cx| {
                let s = shell.starters().unwrap();
                assert_eq!(s.selected, Kind::Claude);
                assert_eq!(s.input.read(cx).content.as_ref(), IDEAS[0]);
                assert!(locked(&shell.store).unwrap().sessions().unwrap().is_empty());
            })
            .unwrap();
    }

    #[gpui::test]
    fn hstack_fits_the_starter_toolbar_and_yields_to_send(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| cx.set_global(crate::settings::Preferences::default()));
        let window = fresh(
            cx,
            "/missing/lanes",
            vec![Kind::Codex, Kind::Claude, Kind::Omp],
        );
        let visual = &mut gpui::VisualTestContext::from_window(window.into(), cx);
        window
            .update(visual, |shell, _, cx| {
                shell.starter_input(cx).unwrap().update(cx, |input, cx| {
                    input.set_text("hello".into(), cx);
                });
            })
            .unwrap();
        for width in [820., 340., 820.] {
            visual.simulate_resize(gpui::size(px(width), px(520.)));
            visual.run_until_parked();
            let bar = visual.debug_bounds("composer-toolbar").unwrap();
            let send = visual.debug_bounds("send-or-stop").unwrap();
            let chip = visual.debug_bounds("composer-hstack");
            assert!(send.size.width > px(32.));
            assert!(visual.debug_bounds("composer-add").unwrap().right() <= send.left());
            assert!(send.right() <= bar.right() && send.left() >= bar.left());
            if width == 820. {
                let chip = chip.unwrap();
                assert!(chip.left() >= visual.debug_bounds("composer-add").unwrap().right());
                assert!(chip.right() <= visual.debug_bounds("composer-model").unwrap().left());
                assert!(chip.right() <= send.left());
                assert_eq!(chip.center().y, send.center().y);
            } else {
                assert!(chip.is_none());
            }
        }
    }

    #[gpui::test]
    fn ideas_fill_only_an_empty_draft_and_picker_changes_the_open_lane(
        cx: &mut gpui::TestAppContext,
    ) {
        let window = fresh(
            cx,
            "/missing/lanes",
            vec![Kind::Codex, Kind::Claude, Kind::Omp, Kind::Pi],
        );
        let visual = &mut gpui::VisualTestContext::from_window(window.into(), cx);
        visual.simulate_resize(gpui::size(px(820.), px(520.)));
        visual.run_until_parked();
        assert!(visual.debug_bounds("add-agent").is_none());
        assert!(visual.debug_bounds("offer-pi").is_none());
        let composer = visual.debug_bounds("composer-box").unwrap();
        assert!(visual.debug_bounds("starter-title").unwrap().bottom() <= composer.top());
        assert!(composer.size.width > px(150.));
        for id in ["offer-codex", "offer-claude", "offer-omp"] {
            let chip = visual.debug_bounds(id).unwrap();
            assert!(
                chip.top() >= composer.bottom() && chip.right() <= composer.right(),
                "{id}"
            );
        }
        for id in ["composer-add", "composer-model", "composer-access"] {
            let control = visual.debug_bounds(id).unwrap();
            assert!(
                control.left() >= composer.left() && control.right() <= composer.right(),
                "{id} {control:?} {composer:?}"
            );
        }
        // One set of ideas, for the chosen agent.
        for id in ["idea-codex-0", "idea-codex-1", "idea-codex-2"] {
            assert!(visual.debug_bounds(id).is_some(), "{id}");
        }
        assert!(visual.debug_bounds("idea-claude-0").is_none());
        let point = visual.debug_bounds("offer-claude").unwrap().center();
        visual.simulate_click(point, Default::default());
        visual.run_until_parked();
        let point = visual.debug_bounds("idea-claude-1").unwrap().center();
        visual.simulate_click(point, Default::default());
        visual.run_until_parked();
        window
            .update(visual, |shell, _, cx| {
                let s = shell.starters().unwrap();
                assert_eq!(s.selected, Kind::Claude);
                assert_eq!(s.input.read(cx).content.as_ref(), IDEAS[1]);
                s.input
                    .update(cx, |input, cx| input.set_text("mine".into(), cx));
            })
            .unwrap();
        visual.run_until_parked();
        let point = visual.debug_bounds("idea-claude-0").unwrap().center();
        visual.simulate_click(point, Default::default());
        window
            .update(visual, |shell, _, cx| {
                let s = shell.starters().unwrap();
                assert_eq!(s.input.read(cx).content.as_ref(), "mine");
                s.draft.update(cx, |draft, cx| {
                    assert!(draft.apply_model_pick(
                        &crate::pickers::ModelPicked(Kind::Pi, Some("chosen".into())),
                        cx
                    ));
                    draft.settings.access = monocode_core::agent::AccessMode::Auto;
                });
            })
            .unwrap();
        visual.run_until_parked();
        window
            .update(visual, |shell, w, cx| {
                let s = shell.starters().unwrap();
                w.focus(&s.input.focus_handle(cx), cx);
                assert_eq!(s.selected, Kind::Pi);
                assert_eq!(s.order[1], Lane::Offer(Kind::Pi));
                assert!(locked(&shell.store).unwrap().sessions().unwrap().is_empty());
            })
            .unwrap();
        visual.simulate_keystrokes("enter");
        visual.run_until_parked();
        window
            .update(visual, |shell, _, _| {
                let store = locked(&shell.store).unwrap();
                let id = shell.workspace.active.unwrap();
                let settings = store.agent_settings(id).unwrap().unwrap();
                assert_eq!(settings.model.as_deref(), Some("chosen"));
                assert_eq!(settings.access, monocode_core::agent::AccessMode::Auto);
                assert_eq!(store.sessions().unwrap()[0].provider, "pi");
            })
            .unwrap();
    }

    #[gpui::test]
    fn starter_pastes_an_image_without_creating_a_chat(cx: &mut gpui::TestAppContext) {
        let window = fresh(cx, "/missing/lanes", vec![Kind::Claude]);
        let visual = &mut gpui::VisualTestContext::from_window(window.into(), cx);
        window
            .update(visual, |shell, w, cx| {
                let image = gpui::Image::from_bytes(
                    gpui::ImageFormat::Png,
                    include_bytes!("../../assets/monocode.png").to_vec(),
                );
                cx.write_to_clipboard(gpui::ClipboardItem::new_image(&image));
                w.focus(&shell.starter_input(cx).unwrap().focus_handle(cx), cx);
            })
            .unwrap();
        visual.simulate_keystrokes(if cfg!(target_os = "macos") {
            "cmd-v"
        } else {
            "ctrl-v"
        });
        visual.run_until_parked();
        window
            .update(visual, |shell, _, cx| {
                let draft = shell.starters().unwrap().draft.read(cx);
                assert_eq!(draft.staged_images.len(), 1);
                assert_eq!(draft.staged_images, draft.attachments);
                assert!(draft.starter_ready(cx));
                assert!(locked(&shell.store).unwrap().sessions().unwrap().is_empty());
                std::fs::remove_file(&draft.staged_images[0]).unwrap();
            })
            .unwrap();
    }

    #[gpui::test]
    fn switching_moves_one_draft_and_sends_once(cx: &mut gpui::TestAppContext) {
        let window = fresh(cx, "/missing/lanes", vec![Kind::Codex, Kind::Omp]);
        let visual = &mut gpui::VisualTestContext::from_window(window.into(), cx);
        assert!(visual.debug_bounds("open-first-project").is_none());
        window
            .update(visual, |shell, _, cx| {
                let input = shell.starter_input(cx).unwrap();
                input.update(cx, |i, cx| i.set_text("review this".into(), cx));
            })
            .unwrap();
        visual.run_until_parked();
        assert!(visual.debug_bounds("add-agent").is_some());
        let strip = visual.debug_bounds("offer-omp").unwrap();
        visual.simulate_click(strip.center(), Default::default());
        visual.run_until_parked();
        window
            .update(visual, |shell, _, _| {
                assert_eq!(shell.starters().unwrap().selected, Kind::Omp)
            })
            .unwrap();
        visual.simulate_keystrokes(if cfg!(target_os = "macos") {
            "cmd-1"
        } else {
            "ctrl-1"
        });
        visual.run_until_parked();
        window
            .update(visual, |shell, window, cx| {
                let s = shell.starters().unwrap();
                assert_eq!(s.selected, Kind::Codex);
                window.focus(&s.focus[&Kind::Codex], cx);
            })
            .unwrap();
        visual.simulate_keystrokes("right enter");
        visual.simulate_event(gpui::KeyUpEvent {
            keystroke: gpui::Keystroke::parse("enter").unwrap(),
        });
        visual.run_until_parked();
        window
            .update(visual, |shell, _, cx| {
                let s = shell.starters().unwrap();
                assert_eq!(s.selected, Kind::Omp);
                assert_eq!(s.input.read(cx).content.as_ref(), "review this");
                assert!(shell.lanes.slide.is_none());
                assert!(shell.workspace.tabs.is_empty());
                assert!(locked(&shell.store).unwrap().sessions().unwrap().is_empty());
                shell.send_starter(cx);
                shell.send_starter(cx);
            })
            .unwrap();
        visual.run_until_parked();
        window
            .update(visual, |shell, _, _| {
                let id = shell.workspace.active.unwrap();
                let store = locked(&shell.store).unwrap();
                let sessions = store.sessions().unwrap();
                assert_eq!(sessions.len(), 1);
                assert_eq!(sessions[0].provider, "omp");
                assert_eq!(
                    store
                        .load(id)
                        .unwrap()
                        .rows
                        .iter()
                        .filter(|r| r.is_prompt() && r.text == "review this")
                        .count(),
                    1
                );
                drop(store);
                assert!(shell.starters().is_none());
            })
            .unwrap();
        visual.run_until_parked();
        assert!(visual.debug_bounds("composer-box").is_some());
    }

    #[gpui::test]
    fn existing_project_keeps_the_normal_lanes(cx: &mut gpui::TestAppContext) {
        let (window, _, _) = crate::shell::tests::window(cx);
        window
            .update(cx, |shell, _, cx| {
                shell.set_lanes_layout(true, cx);
                assert!(!shell.offer_lanes(cx));
                assert!(shell.starter_input(cx).is_none());
            })
            .unwrap();
    }

    fn tabs(ids: &[i64]) -> Vec<TitleTab> {
        ids.iter().map(|id| TitleTab::Session(*id)).collect()
    }

    #[gpui::test]
    fn working_chat_animation_frames(cx: &mut gpui::TestAppContext) {
        use crate::{composer_runner::Runner, transcript::TranscriptView};
        struct Chat(Entity<TranscriptView>, Entity<Runner>);
        impl gpui::Render for Chat {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div()
                    .size_full()
                    .child(
                        self.0
                            .clone()
                            .cached(gpui::StyleRefinement::default().size_full()),
                    )
                    .child(working_edge(1))
                    .child(status_mark(Status::Working, "claude", 1))
                    .child(self.1.clone().cached(Runner::placement()))
            }
        }
        cx.update(|cx| cx.set_reduce_motion(false));
        let (_, cx) = cx.add_window_view(|_, cx| {
            let transcript = cx.new(|_| TranscriptView::new());
            let runner = cx.new(|cx| {
                let mut runner = Runner::new(transcript.clone(), cx);
                runner.configure(true, "invader", 0, cx);
                runner
            });
            Chat(transcript, runner)
        });
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        gpui::frame_stats::enable();
        gpui::frame_stats::take();
        for _ in 0..60 {
            cx.executor()
                .advance_clock(Duration::from_nanos(16_666_667));
            cx.update(|window, cx| {
                window.simulate_next_frame(cx);
            });
            cx.run_until_parked();
        }
        let stats = gpui::frame_stats::take();
        eprintln!("{stats:?}");
        assert_eq!(stats.layout_frames + stats.refresh_frames, 0);
        assert!(stats.frames > 0);
    }

    #[gpui::test]
    fn lane_redraws_while_working_waiting_and_idle(cx: &mut gpui::TestAppContext) {
        struct Mark(Status, usize);
        impl gpui::Render for Mark {
            fn render(
                &mut self,
                _: &mut gpui::Window,
                _: &mut gpui::Context<Self>,
            ) -> impl IntoElement {
                self.1 += 1;
                status_mark(self.0, "claude", 1)
            }
        }
        cx.update(|cx| cx.set_reduce_motion(false));
        let (view, cx) = cx.add_window_view(|_, _| Mark(Status::Idle, 0));
        for state in [Status::Working, Status::Waiting, Status::Idle] {
            view.update(cx, |v, cx| {
                v.0 = state;
                cx.notify()
            });
            cx.run_until_parked();
            // Drain a final tick requested before changing state.
            cx.executor().advance_clock(Duration::from_millis(67));
            cx.update(|w, cx| {
                w.simulate_next_frame(cx);
            });
            cx.run_until_parked();
            let before = view.read_with(cx, |v, _| v.1);
            for _ in 0..120 {
                cx.executor()
                    .advance_clock(Duration::from_nanos(16_666_667));
                cx.update(|w, cx| {
                    w.simulate_next_frame(cx);
                });
                cx.run_until_parked();
            }
            let count = view.read_with(cx, |v, _| v.1) - before;
            if state == Status::Working {
                assert_eq!(count, 30);
            } else {
                assert_eq!(count, 0);
            }
        }
    }
    #[test]
    fn strips_put_waiting_agents_first_but_keep_tab_order() {
        let all: Vec<_> = tabs(&[1, 2, 3, 4, 5])
            .into_iter()
            .zip([
                Status::Idle,
                Status::Idle,
                Status::Working,
                Status::Idle,
                Status::Waiting,
            ])
            .collect();
        let open = TitleTab::Session(1);
        let pick = |shown: &[i64], room| pick_strips(&all, Some(&open), &tabs(shown), room);
        assert_eq!(pick(&[], 2), tabs(&[3, 5]));
        assert_eq!(pick(&[], 1), tabs(&[5]));
        // Among equals, a strip that is already on screen stays.
        assert_eq!(pick(&[4], 3), tabs(&[3, 4, 5]));
        assert_eq!(pick(&[], 3), tabs(&[2, 3, 5]));
        assert_eq!(pick(&[], 0), tabs(&[]));
    }

    #[test]
    fn small_windows_show_only_the_open_lane() {
        assert_eq!(strips_that_fit(600.), 0);
        assert_eq!(strips_that_fit(880.), 1);
        assert_eq!(strips_that_fit(4000.), STRIPS_MAX);
    }

    #[test]
    fn unrelated_tabs_have_no_lines() {
        let plan = plan_dock(&tabs(&[1, 2]), &HashMap::new());
        assert_eq!(plan.tiles.len(), 2);
        assert!(plan.links.is_empty());
        assert!(plan.tiles.iter().all(|t| t.y == plan.tiles[0].y));
    }

    #[test]
    fn an_orchestrators_agents_branch_from_it_once() {
        let agent = |id| Agent {
            chat: Some(id),
            title: format!("Task {id}"),
            status: if id < 5 {
                Status::Done
            } else {
                Status::Working
            },
            steps: None,
        };
        let teams = HashMap::from([(1, vec![agent(2), agent(3)])]);
        // 2 also has a tab of its own; the dock still shows it once.
        let plan = plan_dock(&tabs(&[1, 2, 9]), &teams);
        assert_eq!(plan.tiles.len(), 4);
        assert_eq!(plan.links.len(), 2);
        assert!(plan.links[0].to.1 < plan.links[0].from.1);
        assert!(plan.links[1].to.1 > plan.links[1].from.1);
        for (at, tile) in plan.tiles.iter().enumerate() {
            for other in &plan.tiles[at + 1..] {
                let apart = (tile.x - other.x).abs() >= TILE_WIDTH
                    || (tile.y - other.y).abs() >= TILE_HEIGHT;
                assert!(apart, "{tile:?} covers {other:?}");
            }
        }
        let teams = HashMap::from([(1, (2..9).map(agent).collect::<Vec<_>>())]);
        let plan = plan_dock(&tabs(&[1]), &teams);
        // Those at work stay in view; the rest fold with their progress.
        assert_eq!(plan.tiles[1].kind, TileKind::Agent(1, agent(5)));
        let more = "5 more: 2 working, 3 done".to_owned();
        assert_eq!(plan.tiles.last().unwrap().kind, TileKind::More(1, more));
    }

    #[gpui::test]
    fn free_room_shows_recent_chats_and_subagents_branch_from_their_agent(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|cx| cx.set_reduce_motion(true));
        let (window, first, second) = crate::shell::tests::window(cx);
        window
            .update(cx, |shell, window, cx| {
                for id in [first, second] {
                    shell.sessions[&id].clone().update(cx, |view, _| {
                        view.summary.cwd = shell.workspace.project.clone();
                        view.summary.has_messages = true;
                    });
                }
                shell.close(first, window, cx);
                shell.set_lanes_layout(true, cx);
            })
            .unwrap();
        let visual = &mut gpui::VisualTestContext::from_window(window.into(), cx);
        visual.simulate_resize(gpui::size(px(1400.), px(800.)));
        visual.run_until_parked();
        window
            .update(visual, |shell, _, _| {
                assert!(shell.workspace.tab_of(first).is_none());
                assert_eq!(shell.workspace.active, Some(second));
            })
            .unwrap();
        let strip = Box::leak(format!("lane-{first}").into_boxed_str());
        let strip = visual.debug_bounds(strip).expect("the closed chat");
        assert!(visual.debug_bounds("lanes-dock").is_none());

        window
            .update(visual, |shell, _, cx| {
                shell.sessions[&second].clone().update(cx, |view, cx| {
                    let agents = [
                        ("Explore auth", ToolState::Running, 3),
                        ("Read docs", ToolState::Completed, 1),
                    ];
                    view.work_with_subagents(&agents, cx)
                })
            })
            .unwrap();
        visual.run_until_parked();
        assert!(visual.debug_bounds("lanes-dock").is_some());
        assert!(visual.debug_bounds("dock-tile-2").is_some());
        assert!(visual.debug_bounds("dock-tile-3").is_none());

        visual.simulate_click(strip.center(), Default::default());
        visual.run_until_parked();
        window
            .update(visual, |shell, _, _| {
                assert_eq!(shell.workspace.active, Some(first));
                assert!(shell.workspace.tab_of(first).is_some());
            })
            .unwrap();
    }

    #[gpui::test]
    fn a_strip_opens_its_agent_and_the_shortcut_leaves_lanes(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| cx.set_reduce_motion(true));
        let (window, _, first) = crate::shell::tests::window(cx);
        let second = window
            .update(cx, |shell, _, cx| shell.create(Kind::Claude, cx))
            .and_then(|_| {
                cx.run_until_parked();
                window.update(cx, |shell, _, cx| {
                    shell.set_lanes_layout(true, cx);
                    shell.workspace.active.unwrap()
                })
            })
            .unwrap();
        assert_ne!(first, second);
        let visual = &mut gpui::VisualTestContext::from_window(window.into(), cx);
        visual.simulate_resize(gpui::size(px(1400.), px(800.)));
        visual.run_until_parked();
        // Both agents have a lane, so a dock would only repeat them.
        assert!(visual.debug_bounds("lanes-dock").is_none());
        visual.simulate_resize(gpui::size(px(600.), px(800.)));
        visual.run_until_parked();
        assert!(visual.debug_bounds("lanes-dock").is_some());
        visual.simulate_resize(gpui::size(px(1400.), px(800.)));
        visual.run_until_parked();
        let selector = Box::leak(format!("lane-{first}").into_boxed_str());
        let strip = visual
            .debug_bounds(selector)
            .expect("a strip for the other");
        visual.simulate_click(strip.center(), Default::default());
        visual.run_until_parked();
        window
            .update(visual, |shell, _, cx| {
                assert_eq!(shell.workspace.active, Some(first));
                assert!(shell.lane_visible(second));
                shell.toggle_layout(cx);
                assert!(!shell.workspace.lanes_layout && !shell.workspace.classic_layout);
                assert!(shell.workspace.sidebar_visible);
            })
            .unwrap();
        visual.run_until_parked();
        assert!(visual.debug_bounds("lanes-dock").is_none());
    }

    #[gpui::test]
    fn a_strip_allows_a_short_request_and_hides_the_buttons_for_a_long_one(
        cx: &mut gpui::TestAppContext,
    ) {
        use monocode_core::agent::{Approval, Decision};
        cx.update(|cx| cx.set_reduce_motion(true));
        let (window, _, first) = crate::shell::tests::window(cx);
        window
            .update(cx, |shell, _, cx| shell.create(Kind::Claude, cx))
            .unwrap();
        cx.run_until_parked();
        window
            .update(cx, |shell, _, cx| shell.set_lanes_layout(true, cx))
            .unwrap();
        let visual = &mut gpui::VisualTestContext::from_window(window.into(), cx);
        visual.simulate_resize(gpui::size(px(1400.), px(800.)));
        let view = window
            .update(visual, |shell, _, _| shell.sessions[&first].clone())
            .unwrap();
        let ask = |id: &str, detail: String| Approval {
            id: id.into(),
            title: "Run a command".into(),
            detail,
            can_remember: false,
        };

        let answers = view.update(visual, |view, cx| {
            view.wait_for_approval(ask("short", "git status".into()), cx)
        });
        visual.run_until_parked();
        let allow = visual.debug_bounds("lane-allow").expect("Allow");
        visual.simulate_click(allow.center(), Default::default());
        visual.run_until_parked();
        let answer = answers.try_recv().expect("the answer reaches the agent");
        assert_eq!(answer.id, "short");
        assert!(matches!(answer.decision, Decision::Allow));
        // The click answered; it did not also open the lane.
        window
            .update(visual, |shell, _, _| {
                assert_ne!(shell.workspace.active, Some(first))
            })
            .unwrap();

        let answers = view.update(visual, |view, cx| {
            view.wait_for_approval(ask("long", "echo a; ".repeat(100)), cx)
        });
        visual.run_until_parked();
        assert!(visual.debug_bounds("lane-allow").is_none());
        assert!(answers.try_recv().is_err());
    }

    #[gpui::test]
    fn a_chat_beside_a_file_is_named_once(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| cx.set_reduce_motion(true));
        let (window, _, _) = crate::shell::tests::window(cx);
        let chat = window
            .update(cx, |shell, window, cx| {
                let file = crate::review::ReviewTab::File {
                    cwd: "/work/monocode".into(),
                    path: "/tmp/named-once.rs".into(),
                };
                shell.open_review(file, window, cx);
                shell.workspace.active.unwrap()
            })
            .unwrap();
        let header = Box::leak(format!("split-header-{chat}").into_boxed_str());
        let visual = &mut gpui::VisualTestContext::from_window(window.into(), cx);
        visual.run_until_parked();
        assert!(visual.debug_bounds(header).is_some());
        window
            .update(visual, |shell, _, cx| shell.set_lanes_layout(true, cx))
            .unwrap();
        visual.run_until_parked();
        assert!(visual.debug_bounds("lane-header").is_some());
        assert!(visual.debug_bounds(header).is_none());
    }

    #[test]
    fn strips_grow_with_the_window_and_spare_the_open_lane() {
        assert_eq!(strip_width(800., 1), STRIP_MIN);
        assert_eq!(strip_width(1440., 1), 1440. * 0.16);
        assert_eq!(strip_width(3000., 3), STRIP_MAX);
        for width in [800., 1100., 1300., 1600., 2400.] {
            let strips = strips_that_fit(width);
            let taken = strips as f32 * (strip_width(width, strips) + GAP);
            assert!(width - taken >= OPEN_MIN - 0.1, "{width}");
        }
    }

    #[test]
    fn a_log_grows_an_action_in_place_and_keeps_the_latest() {
        let mut log = Vec::new();
        for action in ["Read", "Read src/a.rs", "Read src/a.rs", "Edit src/a.rs"] {
            log_action(&mut log, action);
        }
        assert_eq!(log, ["Read src/a.rs", "Edit src/a.rs"]);
        for at in 0..10 {
            log_action(&mut log, &format!("Run test {at}"));
        }
        assert_eq!(log.len(), LOG_MAX);
        assert_eq!(log.last().unwrap(), "Run test 9");
    }

    #[gpui::test]
    fn the_keyboard_reaches_a_strip_and_the_agent_that_waits(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| cx.set_reduce_motion(true));
        let (window, _, first) = crate::shell::tests::window(cx);
        cx.update(crate::shell::bind_keys);
        window
            .update(cx, |shell, _, cx| shell.create(Kind::Claude, cx))
            .unwrap();
        cx.run_until_parked();
        let second = window
            .update(cx, |shell, _, cx| {
                shell.set_lanes_layout(true, cx);
                shell.workspace.active.unwrap()
            })
            .unwrap();
        let visual = &mut gpui::VisualTestContext::from_window(window.into(), cx);
        visual.simulate_resize(gpui::size(px(1400.), px(800.)));
        visual.run_until_parked();
        assert!(visual.debug_bounds("next-waiting").is_none());

        let active = |visual: &mut gpui::VisualTestContext| {
            window
                .update(visual, |shell, _, _| shell.workspace.active)
                .unwrap()
        };
        // Tab walks the window's controls; Enter on the strip's title opens it.
        let mut opened = false;
        for stops in 1..8 {
            window
                .update(visual, |_, window, cx| window.blur(cx))
                .unwrap();
            for _ in 0..stops {
                visual.simulate_keystrokes("tab");
            }
            // A control reacts when the key comes up, as a native one does.
            visual.simulate_keystrokes("enter");
            visual.simulate_event(gpui::KeyUpEvent {
                keystroke: gpui::Keystroke::parse("enter").unwrap(),
            });
            visual.run_until_parked();
            if active(visual) == Some(first) {
                opened = true;
                break;
            }
        }
        assert!(opened, "a strip opens without the mouse");

        window
            .update(visual, |shell, _, cx| {
                let view = shell.sessions[&second].clone();
                view.update(cx, |view, cx| {
                    let _ = view.wait_for_approval(
                        monocode_core::agent::Approval {
                            id: "a".into(),
                            title: "Run a command".into(),
                            detail: "ls".into(),
                            can_remember: false,
                        },
                        cx,
                    );
                });
            })
            .unwrap();
        visual.run_until_parked();
        assert!(visual.debug_bounds("next-waiting").is_some());
        window
            .update(visual, |shell, window, cx| {
                shell.open_next_waiting(window, cx)
            })
            .unwrap();
        visual.run_until_parked();
        assert_eq!(active(visual), Some(second));
        assert!(visual.debug_bounds("next-waiting").is_none());
    }
}
