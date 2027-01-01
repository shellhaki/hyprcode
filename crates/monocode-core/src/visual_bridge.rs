//! Carries tool calls from an agent to the app, and serves the chart tools. No
//! user MCP settings are changed. An agent can call only during a live turn.
#[cfg(test)]
use crate::agent::AccessMode;
use crate::agent::{Approval, Decision, TurnAccess};
use crate::browser;
use crate::toolbox::{self, Tool, SERVER};
use crate::visual::{self, VisualDocument};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc, Arc, Mutex,
    },
    time::{Duration, Instant},
};

const MAX_WIRE_BYTES: usize = 1_048_576;
/// Calls of one tool that one turn accepts.
const MAX_CALLS: usize = 64;
const MAX_SOURCE_BYTES: usize = visual::MAX_SOURCE_BYTES;
const ENV_ENDPOINT: &str = "MONOCODE_VISUAL_ENDPOINT";
const ENV_TOKEN: &str = "MONOCODE_VISUAL_TOKEN";
const ENV_SESSION: &str = "MONOCODE_VISUAL_SESSION";
const ENV_EXECUTABLE: &str = "MONOCODE_VISUAL_EXECUTABLE";

/// Loaded through visual_docs or the CLI only when authoring a visual. Keep the
/// SDK out of ordinary prompts, server instructions and tool descriptions; only
/// the short USAGE trigger is part of the system prompt.
const DOCUMENTATION: &str = r#"Native session visuals
Use visual_check to validate a visual, then visual_show to publish it into this
conversation. They accept {source}; visual_show also accepts {title?,id?}.
The source is a JavaScript function body with a `visual` SDK. Always return a render function. Use closure state for interactions. Example:
const state = visual.state({count: 0});
return () => visual.column([
  visual.text('Counter', {size: 'title'}),
  visual.stat('Count', String(state.count)),
  visual.button('Add', () => { state.count += 1; })
], {gap: 12});

Answers that tell a story: publish one small visual per idea (a single chart,
a stat row, a gauge) rather than one dashboard holding everything. Each
visual_show returns an embed line such as ![Deploys per week](visual:deploys).
Write your final reply as prose and put each embed line on its own line
directly after the sentence it supports, so text and visuals alternate. The
title becomes the caption; do not restate what the visual already shows.
Visuals you never place appear above your reply. Choose short, readable ids.

Native components:
visual.column(children,{gap?}), row(children,{gap?}), grid(children,{columns?,gap?})
visual.card(children,{gap?}) groups a chart or stats on a raised panel.
visual.text(text,{size?,color?})
visual.stat(label,value,{detail?,delta?,trend?,better?,color?}): delta is a signed
change such as '+12.4%'; trend is an array of numbers drawn as a sparkline;
better:'lower' colors a falling delta as good (latency, errors, cost).
visual.table(columns,rows)
visual.chart('bar'|'line'|'area',[{label,values,color?}],{labels?,height?})
A single-series bar chart labels its latest bar; give each series its own color.
visual.gauge(label,value,{min?,max?,unit?,color?}) for a reading against a range.
visual.donut([{label,value,color?}],{label?,value?}) for parts of a whole;
label and value are written in the middle (default: the total).
visual.heatmap(rows,{rows?,columns?,color?}): rows is an array of equal-length
number arrays, such as weekdays by weeks; labels are optional.
visual.progress(label,value,{max?,detail?,color?})
visual.button(label,onClick,{disabled?}), toggle(label,value,onChange)
visual.slider(label,value,min,max,onChange,{step?}), tabs(labels,selected,onChange)
visual.input(label,value,onChange,{placeholder?}), select(label,options,selectedIndex,onChange)
Input handlers receive a string (up to 4096 bytes); select handlers receive an index.
Select and input labels are not shown: make options and placeholders self-explanatory.
visual.canvas(shapes,{width?,height?})
Canvas shapes: visual.rect(x,y,w,h,{color?}), circle(x,y,r,{color?}),
line(x1,y1,x2,y2,{color?,width?}), polyline([[x,y],...],{color?,width?}),
label(x,y,text,{color?}): x is the left edge of the text and y is its baseline.
visual.scene(objects,{width?,height?,camera?})
Scene objects: visual.object({kind:'box'|'sphere'|'cylinder'|'cone'|'plane'},
{position:[x,y,z],rotation:[x,y,z],scale:[x,y,z],color:'accent'}).
Custom geometry: {kind:'mesh',vertices:[[x,y,z],...],indices:[[a,b,c],...]}
or {kind:'line',points:[[x,y,z],...],width:1}. Rotations are radians.
Camera: {eye:[5,4,6],target:[0,0,0],fov:45}. Use controls and state to change
geometry or camera; every handler rerenders. State is local to this visual.

Style is inherited from the app. Use semantic colors only: ink, muted, faint,
accent, positive, negative, warning, series1 through series6. Text sizes are
caption, small, body, subtitle, title, hero. Choose clear labels and restrained
headings, use row/column/grid layouts, and allow the host width to determine
layout. Use gaps around 8–16 and chart/canvas/scene heights around 220–360.
Do not draw custom buttons, simulate a whole webpage, add a page background, or
hardcode font families or CSS. Native controls and the app theme own those styles.
Include units, chart legends, readable labels, and useful empty states. Keep
supporting prose in the conversation.
The sandbox has no DOM, network, files, timers, imports, or external libraries.
No HTML, SVG markup, or shader code. Source is limited to 64 KiB; keep
scripts compact. Check validates execution, the initial component tree, and representative controls;
it does not capture a screenshot. Fix errors before publishing. Set a concise
title for the published visual. Never expose capability environment variables.
"#;

/// The system-prompt rule for when to reach for a visual. Only the trigger
/// lives here; the SDK stays behind visual_docs.
const USAGE: &str = "### Native visuals\n\nAnswer data with a trend, comparison or breakdown with an inline visual, and show any chart, diagram or visualizer the user asks for the same way: read `visual_docs` once, then `visual_check` and `visual_show`. Never start a server, open a browser or write an HTML file to show it. Ordinary coding answers need no visual. When you build a web page and the `browse_page` tool is listed, open the page there and look before you say it works. These tools are plumbing: never name them, or the embed line, in an answer.";

/// Usage guidance for a provider that received the visual MCP server. Claude
/// Code may defer MCP tools behind ToolSearch, so it is told how to load them.
pub fn instructions(environment: &HashMap<String, String>, deferred: bool) -> Option<String> {
    configured(environment).then(|| {
        if deferred {
            format!("{USAGE} The {SERVER} tools may be deferred: load them with ToolSearch before you call them.")
        } else {
            USAGE.to_owned()
        }
    })
}

/// The explicit composer command requires a publication even when the ordinary
/// automatic trigger would leave the answer in prose. Keep the SDK on demand.
pub fn requested_prompt(request: &str) -> String {
    let request = if request.trim().is_empty() {
        "Visualize the current topic using the conversation so far."
    } else {
        request
    };
    format!(
        "Create and publish at least one native inline visual in this conversation during this turn. The user invoked the visualization command, so a visual is required even if you would normally answer only in prose.\n\n\
         Read `visual_docs`, build the visual, run `visual_check`, fix any errors, and call `visual_show` before finishing. The {SERVER} MCP tools may be deferred; load them with ToolSearch if needed. If these tools are unavailable, use the executable in MONOCODE_VISUAL_EXECUTABLE: run `\"$MONOCODE_VISUAL_EXECUTABLE\" visual docs`, write the JavaScript source to a file, then run `\"$MONOCODE_VISUAL_EXECUTABLE\" visual check --input FILE` and `\"$MONOCODE_VISUAL_EXECUTABLE\" visual show --input FILE --title TITLE`.\n\n\
         Use the native visual SDK, never a server, browser or HTML file. Include the embed line returned by visual_show in your reply, alongside concise supporting prose. If publication fails, explain the failure; do not claim a visual was shown. Never print capability environment variables.\n\n\
         User request:\n{request}"
    )
}

/// Claude permission rule that pre-approves every visual tool. Publishing
/// only affects this conversation, so read-only and plan turns may use it.
pub const CLAUDE_ALLOWED_TOOLS: &str = "mcp__hyprcode";

#[derive(Serialize, Deserialize)]
struct Wire {
    session: i64,
    token: String,
    request_id: String,
    tool: String,
    input: Value,
}

/// A checked call, waiting for the turn to run it and answer.
#[derive(Clone)]
pub struct Call {
    pub tool: &'static Tool,
    /// Prepared input. The turn checks local paths in the chat folder.
    pub input: Value,
    pub reply: mpsc::Sender<Result<Value, String>>,
    generation: u64,
}

const MAX_WAITING: usize = 8;
const RETRY: &str = "The user has not answered yet. Call again with the same requestId.";

struct Pending {
    id: String,
    request: String,
    signature: String,
    tool: &'static Tool,
    /// What "Allow for this session" remembers.
    grant: String,
    title: String,
    detail: Option<String>,
    expires: Instant,
    answer: Option<Result<(), String>>,
}

struct Wait {
    started: Instant,
    slot: Option<Arc<()>>,
}

impl Wait {
    fn new(started: Instant) -> Self {
        Self {
            started,
            slot: None,
        }
    }
}

struct ActiveTurn {
    cancel: Arc<AtomicBool>,
    pending: Vec<Pending>,
    resolved: Vec<String>,
    waiters: Arc<()>,
    access: TurnAccess,
    plan: bool,
    generation: u64,
    send: mpsc::SyncSender<Call>,
    /// Calls accepted in this turn, by tool.
    accepted: HashMap<&'static str, usize>,
}

impl ActiveTurn {
    fn expire(&mut self, now: Instant) {
        for card in &mut self.pending {
            if card.answer.is_none() && now >= card.expires {
                card.answer = Some(Err("Tool approval expired".into()));
                card.detail = None;
                self.resolved.push(card.id.clone());
            }
        }
    }

    fn updates(&mut self, now: Instant) -> (Vec<Approval>, Vec<String>) {
        self.expire(now);
        let cards = self
            .pending
            .iter_mut()
            .filter_map(|card| {
                let detail = card.detail.take()?;
                Some(Approval {
                    id: card.id.clone(),
                    title: card.title.clone(),
                    detail,
                    can_remember: true,
                })
            })
            .collect();
        (cards, std::mem::take(&mut self.resolved))
    }
}

struct SessionCapability {
    remembered: HashSet<String>,
    token: String,
    generation: u64,
    active: Option<ActiveTurn>,
    receipts: HashMap<String, (String, Option<Value>)>,
}

fn approval_detail(input: &Value) -> String {
    use std::fmt::Write;
    let json = input.to_string();
    let mut out = String::with_capacity(json.len());
    let mut chars = json.chars();
    while let Some(c) = chars.next() {
        // Expand JSON's short control escapes, keeping literal backslashes paired.
        if c == '\\' {
            let Some(next) = chars.next() else { break };
            out.push_str(match next {
                'n' => r"\u000A",
                'r' => r"\u000D",
                't' => r"\u0009",
                'b' => r"\u0008",
                'f' => r"\u000C",
                _ => {
                    out.extend([c, next]);
                    continue;
                }
            });
        } else if toolbox::hidden_char(c) {
            let _ = write!(out, "\\u{:04X}", c as u32);
        } else {
            out.push(c);
        }
    }
    out
}

/// What one answer covers, and whether the call needs one. Every tool has one
/// answer, except the browser: it has one for each site. A site outside this
/// computer asks even when the tool is set to Always. Calls on the page that
/// is already open need no answer of their own.
fn question(call: &Call, ask: bool) -> (String, bool) {
    if call.tool.name != browser::TOOL {
        return (call.tool.name.into(), ask);
    }
    match browser::opens(&call.input) {
        Some(site) => (
            format!("{} {site}", browser::TOOL),
            ask || !browser::local(&site),
        ),
        None => (browser::TOOL.into(), false),
    }
}

fn card_title(call: &Call) -> String {
    match browser::opens(&call.input) {
        Some(site) if call.tool.name == browser::TOOL => {
            format!("Open {site} in the browser beside this chat?")
        }
        _ => call.tool.title.into(),
    }
}

fn card_detail(call: &Call, input: &Value) -> String {
    match call.input["url"].as_str() {
        Some(url) if call.tool.name == browser::TOOL => url.into(),
        _ => approval_detail(input),
    }
}

impl SessionCapability {
    fn answer(
        &mut self,
        permissions: &toolbox::Permissions,
        id: &str,
        decision: Decision,
        now: Instant,
    ) -> bool {
        let Some(turn) = self
            .active
            .as_mut()
            .filter(|t| !t.cancel.load(Ordering::Relaxed))
        else {
            return false;
        };
        turn.expire(now);
        let Some(card) = turn
            .pending
            .iter_mut()
            .find(|c| c.id == id && c.answer.is_none())
        else {
            return false;
        };
        let result = match decision {
            Decision::Deny => Err("The user denied this tool call".into()),
            Decision::Allow | Decision::Session => permissions
                .check(card.tool, turn.access.get(), turn.plan)
                .map(|_| {
                    if matches!(decision, Decision::Session) {
                        self.remembered.insert(card.grant.clone());
                    }
                }),
            _ => return false,
        };
        card.answer = Some(result);
        card.detail = None;
        turn.resolved.push(card.id.clone());
        true
    }

    fn queue(
        &mut self,
        permissions: &toolbox::Permissions,
        wire: &Wire,
        signature: &str,
        call: &Call,
        wait: &mut Wait,
        now: Instant,
    ) -> Result<bool, String> {
        let request_id = wire.request_id.as_str();
        let active = self
            .active
            .as_mut()
            .filter(|active| {
                active.generation == call.generation && !active.cancel.load(Ordering::Relaxed)
            })
            .ok_or("The session turn has ended")?;
        // A concurrent retry may have reserved this request during validation.
        if self.receipts.contains_key(request_id) {
            return Err("The call is in progress; retry the same request id".into());
        }
        let tool = call.tool;
        active.expire(now);
        let existing = active.pending.iter().position(|c| c.request == request_id);
        if wait.slot.is_some() && now.duration_since(wait.started) >= Duration::from_secs(45) {
            return Err(RETRY.into());
        }
        if let Some(index) = existing {
            let card = &active.pending[index];
            if card.signature != signature {
                return Err("Request id already used for another call".into());
            }
            if let Some(answer) = &card.answer {
                answer.clone()?;
            }
        } else if active.accepted.get(tool.name).copied().unwrap_or(0) >= MAX_CALLS {
            return Err(format!("This turn has reached its limit for {}", tool.name));
        }
        // A pending card still needs an explicit answer, even after a mode change.
        let ask = if existing.is_none_or(|i| active.pending[i].answer.is_some()) {
            permissions.check(tool, active.access.get(), active.plan)? == toolbox::Verdict::Ask
        } else {
            true
        };
        let (grant, ask) = question(call, ask);
        let needs_answer = existing.map_or(ask && !self.remembered.contains(&grant), |i| {
            active.pending[i].answer.is_none()
        });
        if needs_answer {
            // One strong reference belongs to the turn, one to each waiting connection.
            if wait.slot.is_none() {
                if Arc::strong_count(&active.waiters) > MAX_WAITING {
                    return Err("Too many calls are waiting".into());
                }
                wait.slot = Some(active.waiters.clone());
            }
            if existing.is_none() {
                if active.pending.iter().filter(|c| c.answer.is_none()).count() >= MAX_WAITING {
                    return Err("Too many calls are waiting".into());
                }
                active.pending.push(Pending {
                    id: format!("tool:{:032x}", rand::random::<u128>()),
                    request: request_id.into(),
                    signature: signature.into(),
                    tool,
                    title: card_title(call),
                    detail: Some(card_detail(call, &wire.input)),
                    grant,
                    expires: now + Duration::from_secs(600),
                    answer: None,
                });
                *active.accepted.entry(tool.name).or_default() += 1;
            }
            return Ok(false);
        }
        if tool.helps.is_some() {
            *active.accepted.entry(tool.name).or_default() += 1;
            return Ok(true);
        }
        // Bound remembered receipts across a long-lived session. Pending
        // requests are never evicted; older settled receipt ids may expire.
        if self.receipts.len() >= 512 {
            let expired = self
                .receipts
                .iter()
                .find(|(_, (_, receipt))| receipt.is_some())
                .map(|(key, _)| key.clone());
            if let Some(expired) = expired {
                self.receipts.remove(&expired);
            } else {
                return Err("Too many calls are waiting".into());
            }
        }
        active
            .send
            .try_send(call.clone())
            .map_err(|_| "Too many calls are waiting")?;
        if let Some(index) = existing {
            active.pending.remove(index);
        } else {
            *active.accepted.entry(tool.name).or_default() += 1;
        }
        self.receipts
            .insert(request_id.to_owned(), (signature.into(), None));
        Ok(true)
    }
}

struct Hub {
    endpoint: String,
    sessions: Mutex<HashMap<i64, SessionCapability>>,
}

struct Connection(Arc<AtomicUsize>);

impl Drop for Connection {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

static HUB: Mutex<Option<Arc<Hub>>> = Mutex::new(None);

/// One process-owned listener serves stable session capabilities. Only the
/// currently attached turn receiver can accept a call.
fn hub() -> Result<Arc<Hub>, String> {
    let mut slot = HUB.lock().map_err(|_| "HyprCode tools unavailable")?;
    if let Some(hub) = &*slot {
        return Ok(hub.clone());
    }
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let endpoint = listener
        .local_addr()
        .map_err(|e| e.to_string())?
        .to_string();
    let hub = Arc::new(Hub {
        endpoint,
        sessions: Mutex::new(HashMap::new()),
    });
    let owner = hub.clone();
    let connections = Arc::new(AtomicUsize::new(0));
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else {
                break;
            };
            if connections.fetch_add(1, Ordering::Relaxed) >= 16 {
                connections.fetch_sub(1, Ordering::Relaxed);
                continue;
            }
            let owner = owner.clone();
            let connection = Connection(connections.clone());
            std::thread::spawn(move || {
                let _ = serve(stream, &owner, Some(connection));
            });
        }
    });
    *slot = Some(hub.clone());
    Ok(hub)
}

pub struct Server {
    hub: Arc<Hub>,
    token: String,
    session: i64,
    generation: u64,
    calls: mpsc::Receiver<Call>,
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Ok(mut sessions) = self.hub.sessions.lock() {
            if let Some(session) = sessions.get_mut(&self.session) {
                if session.generation == self.generation {
                    session.active = None;
                }
            }
        }
    }
}

impl Server {
    #[cfg(test)]
    pub fn start(session: i64) -> Result<Self, String> {
        Self::start_turn(
            session,
            TurnAccess::new(AccessMode::ReadOnly),
            false,
            Arc::default(),
        )
    }

    pub fn start_turn(
        session: i64,
        access: TurnAccess,
        plan: bool,
        cancel: Arc<AtomicBool>,
    ) -> Result<Self, String> {
        let hub = hub()?;
        let (send, calls) = mpsc::sync_channel(16);
        let (token, generation) = {
            let mut sessions = hub
                .sessions
                .lock()
                .map_err(|_| "HyprCode session unavailable")?;
            let capability = sessions
                .entry(session)
                .or_insert_with(|| SessionCapability {
                    remembered: HashSet::new(),
                    token: format!(
                        "{:032x}{:032x}",
                        rand::random::<u128>(),
                        rand::random::<u128>()
                    ),
                    generation: 0,
                    active: None,
                    receipts: HashMap::new(),
                });
            if capability.active.is_some() {
                return Err("A turn is already active in this session".into());
            }
            capability.generation = capability.generation.wrapping_add(1);
            capability.active = Some(ActiveTurn {
                cancel,
                pending: Vec::new(),
                resolved: Vec::new(),
                waiters: Arc::new(()),
                access,
                plan,
                generation: capability.generation,
                send,
                accepted: HashMap::new(),
            });
            (capability.token.clone(), capability.generation)
        };
        Ok(Self {
            hub,
            token,
            session,
            generation,
            calls,
        })
    }

    pub fn environment(&self, executable: &std::path::Path) -> HashMap<String, String> {
        HashMap::from([
            (ENV_ENDPOINT.into(), self.hub.endpoint.clone()),
            (ENV_TOKEN.into(), self.token.clone()),
            (ENV_SESSION.into(), self.session.to_string()),
            (
                ENV_EXECUTABLE.into(),
                executable.to_string_lossy().into_owned(),
            ),
        ])
    }

    pub fn approvals(&self) -> (Vec<Approval>, Vec<String>) {
        let Ok(mut sessions) = self.hub.sessions.lock() else {
            return Default::default();
        };
        sessions
            .get_mut(&self.session)
            .and_then(|s| s.active.as_mut())
            .filter(|turn| turn.generation == self.generation)
            .map(|turn| turn.updates(Instant::now()))
            .unwrap_or_default()
    }

    pub fn drain(&self) -> Vec<Call> {
        self.calls
            .try_iter()
            .filter_map(|call| {
                if call.generation == self.generation
                    && active_generation(&self.hub, self.session) == Some(self.generation)
                {
                    Some(call)
                } else {
                    let _ = call.reply.send(Err("The session turn has ended".into()));
                    None
                }
            })
            .collect()
    }
}

fn valid_document(document: &VisualDocument) -> Result<(), String> {
    if document.source.len() > MAX_SOURCE_BYTES {
        return Err("Visual source exceeds 64 KiB".into());
    }
    if document.id.is_empty()
        || document.id.len() > 96
        || !document
            .id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
    {
        return Err(
            "Visual id must be 1–96 ASCII letters, numbers, underscores, or hyphens".into(),
        );
    }
    if document.title.chars().count() > 160 {
        return Err("Visual title exceeds 160 characters".into());
    }
    document.validate()?;
    visual::check(&document.source)?;
    Ok(())
}

pub fn answer(session: i64, id: &str, decision: Decision) -> bool {
    let Some(owner) = HUB.lock().ok().and_then(|hub| hub.clone()) else {
        return false;
    };
    let Ok(mut sessions) = owner.sessions.lock() else {
        return false;
    };
    sessions
        .get_mut(&session)
        .is_some_and(|s| s.answer(&toolbox::PERMISSIONS, id, decision, Instant::now()))
}

fn active_generation(hub: &Hub, session: i64) -> Option<u64> {
    hub.sessions
        .lock()
        .ok()?
        .get(&session)?
        .active
        .as_ref()
        .filter(|turn| !turn.cancel.load(Ordering::Relaxed))
        .map(|active| active.generation)
}

fn serve(
    mut stream: TcpStream,
    hub: &Hub,
    mut connection: Option<Connection>,
) -> Result<(), String> {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .map_err(|e| e.to_string())?;
    let mut line = String::new();
    BufReader::new((&stream).take((MAX_WIRE_BYTES + 1) as u64))
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    if line.len() > MAX_WIRE_BYTES || !line.ends_with('\n') {
        return Err("Invalid tool request".into());
    }
    let wire: Wire = serde_json::from_str(&line).map_err(|_| "Invalid tool request")?;
    // Authenticate and capture the active generation before reading the input.
    let generation = {
        let sessions = hub
            .sessions
            .lock()
            .map_err(|_| "HyprCode session unavailable")?;
        let capability = sessions
            .get(&wire.session)
            .ok_or("Invalid tool capability")?;
        let secret = &capability.token;
        let equal = wire.token.len() == secret.len()
            && wire
                .token
                .bytes()
                .zip(secret.bytes())
                .fold(0u8, |diff, (a, b)| diff | a ^ b)
                == 0;
        if !equal {
            return Err("Invalid tool capability".into());
        }
        capability.active.as_ref().map(|active| active.generation)
    };
    let response = (|| -> Result<Value, String> {
        if wire.request_id.is_empty() || wire.request_id.len() > 128 {
            return Err("Invalid request id".into());
        }
        if wire.tool == LIST {
            let sessions = hub
                .sessions
                .lock()
                .map_err(|_| "HyprCode session unavailable")?;
            let turn = sessions
                .get(&wire.session)
                .and_then(|s| s.active.as_ref())
                .filter(|t| Some(t.generation) == generation && !t.cancel.load(Ordering::Relaxed))
                .ok_or("HyprCode tools need a running turn")?;
            return Ok(catalog(turn, &toolbox::PERMISSIONS));
        }
        let signature = Sha256::digest(
            serde_json::to_vec(&(&wire.tool, &wire.input)).map_err(|e| e.to_string())?,
        )
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
        {
            let sessions = hub
                .sessions
                .lock()
                .map_err(|_| "HyprCode session unavailable")?;
            let capability = sessions
                .get(&wire.session)
                .ok_or("Invalid tool capability")?;
            if let Some((previous, result)) = capability.receipts.get(&wire.request_id) {
                if previous != &signature {
                    return Err("Request id already used for another call".into());
                }
                return result.clone().ok_or_else(|| {
                    "The call is still in progress; retry the same request id".into()
                });
            }
        }
        let generation = generation.ok_or("HyprCode tools need a running turn")?;
        let (tool, input) = prepare(&wire.tool, &wire.request_id, &wire.input)?;
        let (reply, result) = mpsc::channel();
        let call = Call {
            tool,
            input,
            reply,
            generation,
        };
        let mut wait = Wait::new(Instant::now());
        loop {
            let queued = hub
                .sessions
                .lock()
                .map_err(|_| "HyprCode session unavailable")?
                .get_mut(&wire.session)
                .ok_or("Invalid tool capability")?
                .queue(
                    &toolbox::PERMISSIONS,
                    &wire,
                    &signature,
                    &call,
                    &mut wait,
                    Instant::now(),
                )?;
            if queued {
                break;
            }
            connection.take();
            std::thread::sleep(Duration::from_millis(25));
        }
        if tool.helps.is_some() {
            return Ok(json!({"ok":true}));
        }
        drop(call);
        let started = Instant::now();
        let result = loop {
            if active_generation(hub, wire.session) != Some(generation) {
                break Err("The session turn has ended".into());
            }
            match result.recv_timeout(Duration::from_millis(25)) {
                Ok(result) => {
                    if active_generation(hub, wire.session) != Some(generation) {
                        break Err("The session turn has ended".into());
                    }
                    break result;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    break Err("The call was not finished".into());
                }
                Err(mpsc::RecvTimeoutError::Timeout)
                    if started.elapsed() < Duration::from_secs(30) => {}
                Err(_) => break Err("The call timed out".into()),
            }
        };
        let value = match result {
            Ok(value) => json!({"ok":true,"result":value,"requestId":wire.request_id}),
            Err(error) => json!({"ok":false,"error":error,"requestId":wire.request_id}),
        };
        if let Ok(mut sessions) = hub.sessions.lock() {
            if let Some(capability) = sessions.get_mut(&wire.session) {
                if let Some((_, receipt)) = capability.receipts.get_mut(&wire.request_id) {
                    // Pictures are large. Keep the fact that it ran, not the bytes.
                    *receipt = Some(if value["result"].get("image").is_some() {
                        json!({"ok":false,"error":"This picture was already sent. Take a new one without the old requestId.","requestId":wire.request_id})
                    } else {
                        value.clone()
                    });
                }
            }
        }
        Ok(value)
    })()
    .unwrap_or_else(|error| json!({"ok":false,"error":error,"requestId":wire.request_id}));
    writeln!(stream, "{response}").map_err(|e| e.to_string())
}

/// Local validation never requires an active session capability.
pub fn check(source: &str) -> Result<Value, String> {
    if source.len() > MAX_SOURCE_BYTES {
        return Err("Visual source exceeds 64 KiB".into());
    }
    let tree = visual::check(source)?;
    Ok(json!({"ok":true,"tree":tree}))
}

/// The document `visual_show` publishes. Without an id, a retry of the same
/// request gets the same one.
fn visual_document(request_id: &str, input: &Value) -> Result<VisualDocument, String> {
    for field in ["title", "id"] {
        if input.get(field).is_some_and(|value| !value.is_string()) {
            return Err(format!("{field} must be a string"));
        }
    }
    let source = input["source"]
        .as_str()
        .ok_or("source must be a JavaScript string")?;
    let document_id = Sha256::digest(request_id.as_bytes())
        .iter()
        .take(16)
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let document = VisualDocument {
        id: input["id"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| format!("visual-{document_id}")),
        title: input["title"].as_str().unwrap_or("Visual").to_owned(),
        source: source.to_owned(),
    };
    valid_document(&document)?;
    Ok(document)
}

const LIST: &str = "tools/list";

fn catalog(turn: &ActiveTurn, permissions: &toolbox::Permissions) -> Value {
    let tools: Vec<_> = toolbox::definitions()
        .into_iter()
        .zip(toolbox::TOOLS)
        .filter_map(|(definition, tool)| {
            permissions
                .check(tool, turn.access.get(), turn.plan)
                .ok()
                .map(|_| definition)
        })
        .collect();
    json!({"ok":true,"tools":tools})
}

fn prepare(name: &str, request_id: &str, input: &Value) -> Result<(&'static Tool, Value), String> {
    if let Some(helper) = name.strip_prefix("local/") {
        let tool = toolbox::find(helper)
            .filter(|t| t.helps.is_some())
            .ok_or("Unknown local tool")?;
        return Ok((tool, input.clone()));
    }
    let tool = toolbox::find(name).ok_or_else(|| format!("Unknown tool: {name}"))?;
    let input = match tool.name {
        "visual_show" => {
            serde_json::to_value(visual_document(request_id, input)?).map_err(|e| e.to_string())?
        }
        browser::TOOL => browser::prepare(input)?,
        _ if tool.helps.is_none() => input.clone(),
        _ => return Err(format!("{name} does not run in the app")),
    };
    Ok((tool, input))
}

fn tool_wire(
    name: &str,
    mut input: Value,
    environment: &HashMap<String, String>,
) -> Result<(Wire, Value), String> {
    let request_id = match input
        .as_object_mut()
        .ok_or("Tool input must be an object")?
        .remove("requestId")
    {
        Some(Value::String(id)) => id,
        Some(_) => return Err("requestId must be a string".into()),
        None => format!("{:032x}", rand::random::<u128>()),
    };
    if request_id.is_empty() || request_id.len() > 128 {
        return Err("Request id must contain 1–128 bytes".into());
    }
    // The app checks again. A bad input fails here without a session.
    let prepared = if name == LIST {
        Value::Null
    } else {
        prepare(name, &request_id, &input)?.1
    };
    let get = |key| {
        environment
            .get(key)
            .ok_or("This tool needs a running HyprCode session")
    };
    let wire = Wire {
        session: get(ENV_SESSION)?
            .parse()
            .map_err(|_| "Invalid tool session")?,
        token: get(ENV_TOKEN)?.clone(),
        request_id,
        tool: name.to_owned(),
        input,
    };
    Ok((wire, prepared))
}

/// Sends a call to the app and waits until the turn has run it.
fn call_tool(
    name: &str,
    input: Value,
    environment: &HashMap<String, String>,
) -> Result<Value, String> {
    let (wire, prepared) = tool_wire(name, input, environment)?;
    let endpoint: SocketAddr = environment
        .get(ENV_ENDPOINT)
        .ok_or("This tool needs a running HyprCode session")?
        .parse()
        .map_err(|_| "Invalid tool endpoint")?;
    if !endpoint.ip().is_loopback() {
        return Err("Tool endpoint must be loopback".into());
    }
    let message = serde_json::to_string(&wire).map_err(|e| e.to_string())?;
    if message.len() >= MAX_WIRE_BYTES {
        return Err("Tool request exceeds 1 MiB".into());
    }
    let mut stream =
        TcpStream::connect_timeout(&endpoint, Duration::from_secs(3)).map_err(|e| e.to_string())?;
    stream
        .set_read_timeout(Some(Duration::from_secs(80)))
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .map_err(|e| e.to_string())?;
    writeln!(stream, "{message}").map_err(|e| e.to_string())?;
    let mut response = String::new();
    BufReader::new(stream.take(MAX_WIRE_BYTES as u64))
        .read_line(&mut response)
        .map_err(|e| e.to_string())?;
    let response: Value = serde_json::from_str(&response)
        .map_err(|_| "HyprCode closed the call without a response")?;
    if response["ok"] != true {
        if response["error"] == RETRY {
            return Err(format!("{RETRY} requestId: {}", wire.request_id));
        }
        return Err(response["error"]
            .as_str()
            .unwrap_or("The call failed")
            .into());
    }
    let mut response = response;
    if name == "visual_show" {
        response["embed"] = json!(embed(&prepared));
        response["placement"] = json!(
            "Put the embed line on its own line in your final reply, where this visual belongs. Do not describe or restate the visual around it."
        );
    }
    Ok(response)
}

/// The Markdown line that places a published visual in an answer's prose.
fn embed(document: &Value) -> String {
    let caption: String = document["title"]
        .as_str()
        .unwrap_or_default()
        .chars()
        .map(|c| {
            if matches!(c, '[' | ']' | '\n' | '\r') {
                ' '
            } else {
                c
            }
        })
        .collect();
    format!(
        "![{}](visual:{})",
        caption.trim(),
        document["id"].as_str().unwrap_or_default()
    )
}

fn current_environment() -> HashMap<String, String> {
    [ENV_ENDPOINT, ENV_TOKEN, ENV_SESSION, ENV_EXECUTABLE]
        .into_iter()
        .filter_map(|key| std::env::var(key).ok().map(|value| (key.to_owned(), value)))
        .collect()
}

pub fn tool_client(args: &[String]) -> Result<Value, String> {
    let (name, input) = tool_args(args, std::io::stdin())?;
    let mut value = invoke(name, input, &current_environment())?;
    // A terminal cannot show a picture, so the agent gets a file to look at.
    if name == browser::TOOL {
        if let Some(image) = take_picture(&mut value) {
            use base64::Engine;
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(image)
                .map_err(|_| "The picture is damaged")?;
            let folder = pictures();
            std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
            let path = folder.join(format!("page-{:032x}.jpg", rand::random::<u128>()));
            std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
            value["result"]["picture"] = json!(path);
        }
    }
    Ok(value)
}

/// Where screenshots go for agents that use the terminal. Nothing else is here.
pub(crate) fn pictures() -> std::path::PathBuf {
    std::env::temp_dir().join("hyprcode-pages")
}

fn take_picture(value: &mut Value) -> Option<String> {
    match value["result"].as_object_mut()?.remove("image")? {
        Value::String(image) => Some(image),
        _ => None,
    }
}

fn tool_args(args: &[String], stdin: impl Read) -> Result<(&str, Value), String> {
    const USAGE: &str = "Usage: tool list | tool call NAME --json JSON|- [--request-id ID]";
    if matches!(args, [action] if action == "list") {
        return Ok((LIST, json!({})));
    }
    let [action, name, flag, json, rest @ ..] = args else {
        return Err(USAGE.into());
    };
    if action != "call" || flag != "--json" {
        return Err(USAGE.into());
    }
    if toolbox::find(name).is_none() {
        return Err(format!("Unknown tool: {name}"));
    }
    let mut buffer = String::new();
    let data = if json == "-" {
        stdin
            .take((MAX_WIRE_BYTES + 1) as u64)
            .read_to_string(&mut buffer)
            .map_err(|e| e.to_string())?;
        &buffer
    } else {
        json
    };
    if data.len() > MAX_WIRE_BYTES {
        return Err("Tool input exceeds 1 MiB".into());
    }
    let mut input: Value = serde_json::from_str(data).map_err(|e| format!("Invalid JSON: {e}"))?;
    let args = input
        .as_object_mut()
        .ok_or("Tool input must be an object")?;
    match rest {
        [] => (),
        [flag, id] if flag == "--request-id" => {
            if args.insert("requestId".into(), json!(id)).is_some() {
                return Err("Provide requestId only once".into());
            }
        }
        _ => return Err(USAGE.into()),
    }
    Ok((name, input))
}

fn invoke(
    name: &str,
    input: Value,
    environment: &HashMap<String, String>,
) -> Result<Value, String> {
    match name {
        "visual_docs" | "visual_check" => {
            // The helper runs locally only after the app admits the call.
            call_tool(&format!("local/{name}"), input.clone(), environment)?;
            local_tool(name, &input)
        }
        _ => call_tool(name, input, environment),
    }
}

fn local_tool(name: &str, input: &Value) -> Result<Value, String> {
    match name {
        "visual_docs" => Ok(documentation()),
        "visual_check" => check(
            input["source"]
                .as_str()
                .ok_or("source must be a JavaScript string")?,
        ),
        _ => Err("Unknown local tool".into()),
    }
}

pub fn client(args: &[String]) -> Result<Value, String> {
    let Some(action) = args
        .first()
        .filter(|a| !matches!(a.as_str(), "help" | "--help" | "-h"))
    else {
        return Ok(
            json!({"help":format!("Usage: monocode-gpui visual docs\n       monocode-gpui visual check|show --input FILE [--title TITLE] [--id ID]\nFILE is JavaScript source, or JSON with source/title/id/requestId. Use - for stdin.\n{DOCUMENTATION}")}),
        );
    };
    if action == "docs" {
        if args.len() != 1 {
            return Err("Usage: monocode-gpui visual docs".into());
        }
        return Ok(documentation());
    }
    if !matches!(action.as_str(), "check" | "show") {
        return Err("Expected visual docs, visual check or visual show".into());
    }
    let mut input = None;
    let mut title = None;
    let mut id = None;
    let mut request_id = None;
    let mut args = args[1..].iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--input" => {
                let path = args.next().ok_or("--input needs a path")?;
                let reader: Box<dyn Read> = if path == "-" {
                    Box::new(std::io::stdin())
                } else {
                    Box::new(std::fs::File::open(path).map_err(|e| e.to_string())?)
                };
                let mut text = String::new();
                reader
                    .take((MAX_WIRE_BYTES + 1) as u64)
                    .read_to_string(&mut text)
                    .map_err(|e| e.to_string())?;
                if text.len() > MAX_WIRE_BYTES {
                    return Err("Visual input exceeds 1 MiB".into());
                }
                input = Some(
                    serde_json::from_str::<Value>(&text)
                        .ok()
                        .filter(Value::is_object)
                        .unwrap_or_else(|| json!({"source":text})),
                );
            }
            "--json" => {
                input = Some(
                    serde_json::from_str(args.next().ok_or("--json needs JSON")?)
                        .map_err(|e| e.to_string())?,
                )
            }
            "--title" => title = Some(args.next().ok_or("--title needs a value")?.clone()),
            "--id" => id = Some(args.next().ok_or("--id needs a value")?.clone()),
            "--request-id" => {
                request_id = Some(args.next().ok_or("--request-id needs a value")?.clone())
            }
            _ => return Err(format!("Unknown visual argument: {arg}")),
        }
    }
    let mut input = input.ok_or("Pass --input FILE or --json JSON")?;
    if !input.is_object() {
        return Err("Visual input must be an object".into());
    }
    if let Some(title) = title {
        input["title"] = title.into();
    }
    if let Some(id) = id {
        input["id"] = id.into();
    }
    if let Some(request_id) = request_id {
        input["requestId"] = request_id.into();
    }
    if action == "check" {
        check(
            input["source"]
                .as_str()
                .ok_or("source must be a JavaScript string")?,
        )
    } else {
        call_tool("visual_show", input, &current_environment())
    }
}

fn documentation() -> Value {
    json!({
        "documentation": DOCUMENTATION,
        "cli": {
            "check": "monocode-gpui visual check --input FILE",
            "show": "monocode-gpui visual show --input FILE --title TITLE"
        }
    })
}

pub fn configured(environment: &HashMap<String, String>) -> bool {
    [ENV_ENDPOINT, ENV_TOKEN, ENV_SESSION, ENV_EXECUTABLE]
        .iter()
        .all(|key| environment.contains_key(*key))
}

/// Provider-specific adapters use this ephemeral stdio server definition.
pub fn mcp_server(environment: &HashMap<String, String>) -> Option<Value> {
    configured(environment).then(|| {
        json!({
            "type":"stdio", "command":environment[ENV_EXECUTABLE], "args":["visual-mcp"]
        })
    })
}

pub fn acp_servers(environment: &HashMap<String, String>) -> Value {
    let Some(mut server) = mcp_server(environment) else {
        return json!([]);
    };
    // ACP's stdio server shape omits the transport discriminator.
    server.as_object_mut().unwrap().remove("type");
    server["name"] = SERVER.into();
    server["env"] = [ENV_ENDPOINT, ENV_TOKEN, ENV_SESSION, ENV_EXECUTABLE]
        .into_iter()
        .map(|key| json!({"name":key,"value":environment[key]}))
        .collect::<Vec<_>>()
        .into();
    json!([server])
}

pub fn configure_codex(command: &mut std::process::Command, environment: &HashMap<String, String>) {
    if !configured(environment) {
        return;
    }
    for (key, value) in [
        ("command", json!(environment[ENV_EXECUTABLE])),
        ("args", json!(["visual-mcp"])),
        (
            "env_vars",
            json!([ENV_ENDPOINT, ENV_TOKEN, ENV_SESSION, ENV_EXECUTABLE]),
        ),
        // The app decides whether a tool may run, so Codex must not ask too.
        ("default_tools_approval_mode", json!("approve")),
        // Codex stops waiting after 60 seconds unless told otherwise.
        ("tool_timeout_sec", json!(120)),
    ] {
        // JSON's strings and arrays are valid TOML literals for these values.
        command.args(["-c", &format!("mcp_servers.{SERVER}.{key}={value}")]);
    }
}

fn mcp_response(request: Value, environment: &HashMap<String, String>) -> Option<Value> {
    let id = request.get("id")?.clone();
    let result = match request["method"].as_str().unwrap_or("") {
        "initialize" => Ok(
            json!({"protocolVersion":request["params"]["protocolVersion"].as_str().unwrap_or("2024-11-05"),"capabilities":{"tools":{"listChanged":false}},"serverInfo":{"name":SERVER,"version":env!("CARGO_PKG_VERSION")}}),
        ),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(call_tool(LIST, json!({}), environment)
            .unwrap_or_else(|_| json!({"tools":toolbox::definitions()}))),
        "tools/call" => {
            let input = request["params"]["arguments"].clone();
            let name = request["params"]["name"].as_str().unwrap_or("");
            let result = if environment.is_empty() && matches!(name, "visual_docs" | "visual_check")
            {
                local_tool(name, &input)
            } else if toolbox::find(name).is_some() {
                invoke(name, input, environment)
            } else {
                Err(format!("Unknown tool: {name}"))
            };
            Ok(match result {
                Ok(mut value) => {
                    let mut content = Vec::new();
                    // Only the browser's own screenshot can be a picture. Page
                    // text that looks like one stays text.
                    if name == browser::TOOL {
                        if let Some(image) = take_picture(&mut value) {
                            content
                                .push(json!({"type":"image","data":image,"mimeType":"image/jpeg"}));
                        }
                    }
                    content.push(json!({"type":"text","text":value.to_string()}));
                    json!({"content":content,"isError":false})
                }
                Err(error) => json!({"content":[{"type":"text","text":error}],"isError":true}),
            })
        }
        _ => Err(json!({"code":-32601,"message":"Method not found"})),
    };
    Some(match result {
        Ok(result) => json!({"jsonrpc":"2.0","id":id,"result":result}),
        Err(error) => json!({"jsonrpc":"2.0","id":id,"error":error}),
    })
}

/// Runs before GUI initialization. stdout contains MCP JSON-RPC frames only.
pub fn mcp_stdio() -> Result<(), String> {
    let environment = current_environment();
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    loop {
        let mut line = String::new();
        (&mut input)
            .take((MAX_WIRE_BYTES + 1) as u64)
            .read_line(&mut line)
            .map_err(|e| e.to_string())?;
        if line.is_empty() {
            return Ok(());
        }
        if line.len() > MAX_WIRE_BYTES || !line.ends_with('\n') {
            return Err("Oversized or incomplete MCP frame".into());
        }
        let response = match serde_json::from_str(&line) {
            Ok(request) => mcp_response(request, &environment),
            Err(_) => Some(
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}),
            ),
        };
        if let Some(response) = response {
            writeln!(output, "{response}")
                .and_then(|_| output.flush())
                .map_err(|e| e.to_string())?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chat() -> (SessionCapability, mpsc::Receiver<Call>) {
        let (send, calls) = mpsc::sync_channel(2);
        let session = SessionCapability {
            remembered: HashSet::new(),
            token: String::new(),
            generation: 1,
            active: Some(ActiveTurn {
                cancel: Arc::default(),
                pending: Vec::new(),
                resolved: Vec::new(),
                waiters: Arc::new(()),
                access: TurnAccess::new(AccessMode::FullAccess),
                plan: false,
                generation: 1,
                send,
                accepted: HashMap::new(),
            }),
            receipts: HashMap::new(),
        };
        (session, calls)
    }

    fn asking() -> toolbox::Permissions {
        let permissions = toolbox::Permissions::default();
        permissions.replace(HashMap::from([("visual_show".into(), "ask".into())]));
        permissions
    }

    fn poll(
        session: &mut SessionCapability,
        permissions: &toolbox::Permissions,
        id: &str,
        wait: &mut Wait,
        now: Instant,
    ) -> Result<bool, String> {
        let wire = request(id);
        let (tool, input) = prepare(&wire.tool, id, &wire.input).unwrap();
        session.queue(
            permissions,
            &wire,
            "same input",
            &Call {
                tool,
                input,
                reply: mpsc::channel().0,
                generation: 1,
            },
            wait,
            now,
        )
    }

    #[test]
    fn tool_command_uses_the_turn_for_never_ask_and_retry() {
        let args = ["call", "send_file", "--json", "-", "--request-id", "same"].map(String::from);
        let (name, input) = tool_args(&args, &br#"{"path":"Sam's report.pdf"}"#[..]).unwrap();
        let env = HashMap::from([
            (ENV_SESSION.into(), "1".into()),
            (ENV_TOKEN.into(), "test-key".into()),
        ]);
        let (wire, input) = tool_wire(name, input, &env).unwrap();
        assert_eq!(wire.request_id, "same");
        assert_eq!(wire.input, json!({"path":"Sam's report.pdf"}));
        let call = Call {
            tool: toolbox::find(&wire.tool).unwrap(),
            input,
            generation: 1,
            reply: mpsc::channel().0,
        };
        let (mut session, calls) = chat();
        let permissions = toolbox::Permissions::default();
        let now = Instant::now();
        let mut wait = Wait::new(now);
        let poll = |session: &mut SessionCapability, wait: &mut Wait, at| {
            session.queue(&permissions, &wire, "file", &call, wait, at)
        };
        permissions.replace(HashMap::from([(name.into(), "never".into())]));
        let list = catalog(session.active.as_ref().unwrap(), &permissions);
        assert!(!list.to_string().contains(name));
        assert!(poll(&mut session, &mut wait, now)
            .unwrap_err()
            .contains("turned off"));
        permissions.replace(HashMap::from([(name.into(), "ask".into())]));
        assert_eq!(poll(&mut session, &mut wait, now), Ok(false));
        let later = now + Duration::from_secs(45);
        assert_eq!(poll(&mut session, &mut wait, later), Err(RETRY.into()));
        assert_eq!(poll(&mut session, &mut Wait::new(later), later), Ok(false));
        assert_eq!(session.active.as_ref().unwrap().pending.len(), 1);
        assert!(calls.try_recv().is_err());
        session.active = None;
        assert!(poll(&mut session, &mut wait, later)
            .unwrap_err()
            .contains("ended"));
    }

    #[test]
    fn tool_command_rejects_bad_input_and_missing_session() {
        let args = |name: &str, json: &str| ["call", name, "--json", json].map(String::from);
        for bad in [
            args("wrong", "{}"),
            args("send_file", "["),
            args("send_file", "[]"),
        ] {
            assert!(tool_args(&bad, std::io::empty()).is_err());
        }
        for args in [
            vec!["list".into()],
            args("send_file", r#"{"path":"file"}"#).to_vec(),
        ] {
            let (name, input) = tool_args(&args, std::io::empty()).unwrap();
            assert!(invoke(name, input, &HashMap::new())
                .unwrap_err()
                .contains("running"));
        }
    }

    #[test]
    fn turning_off_visual_show_keeps_the_next_chart_out_of_the_queue() {
        let permissions = toolbox::Permissions::default();
        let (mut session, calls) = chat();
        let now = Instant::now();
        let mut chart = |id: &str| poll(&mut session, &permissions, id, &mut Wait::new(now), now);
        assert_eq!(chart("first"), Ok(true));
        assert_eq!(calls.try_recv().unwrap().tool.name, "visual_show");
        permissions.replace(HashMap::from([("visual_show".into(), "never".into())]));
        assert!(chart("second").unwrap_err().contains("turned off"));
        assert!(calls.try_recv().is_err());
        assert!(!session.receipts.contains_key("second"));
    }

    #[test]
    fn approval_escapes_only_the_display_copy() {
        let (mut chat, _) = chat();
        let mut wire = request("a");
        wire.input = json!({"title":"日本語\n\u{061c}\u{200e}\u{202e}\u{2069}\u{feff}👩‍💻\\n"});
        let call = Call {
            tool: toolbox::find("visual_show").unwrap(),
            input: wire.input.clone(),
            reply: mpsc::channel().0,
            generation: 1,
        };
        let now = Instant::now();
        assert_eq!(
            chat.queue(&asking(), &wire, "a", &call, &mut Wait::new(now), now),
            Ok(false)
        );
        let (cards, _) = chat.active.as_mut().unwrap().updates(now);
        assert_eq!(
            cards[0].detail,
            r#"{"title":"日本語\u000A\u061C\u200E\u202E\u2069\uFEFF👩\u200D💻\\n"}"#
        );
        assert_eq!(
            serde_json::from_str::<Value>(&cards[0].detail).unwrap(),
            call.input
        );
    }

    #[test]
    fn two_cards_allow_once_and_deny_independently() {
        let (mut chat, calls) = chat();
        let permissions = asking();
        let now = Instant::now();
        let mut a = Wait::new(now);
        let mut b = Wait::new(now);
        assert_eq!(poll(&mut chat, &permissions, "a", &mut a, now), Ok(false));
        assert_eq!(poll(&mut chat, &permissions, "b", &mut b, now), Ok(false));
        let (cards, _) = chat.active.as_mut().unwrap().updates(now);
        assert_eq!(cards.len(), 2);
        assert!(cards[0].id.starts_with("tool:"));
        assert_ne!(cards[0].id, cards[1].id);
        assert_eq!(cards[0].title, toolbox::find("visual_show").unwrap().title);
        assert_eq!(cards[0].detail, input().to_string());
        let mut changed = request("a");
        changed.input["title"] = json!("Other");
        let call = Call {
            tool: toolbox::find("visual_show").unwrap(),
            input: changed.input.clone(),
            reply: mpsc::channel().0,
            generation: 1,
        };
        assert!(chat
            .queue(
                &permissions,
                &changed,
                "different",
                &call,
                &mut Wait::new(now),
                now
            )
            .unwrap_err()
            .contains("another call"));
        assert!(chat.answer(&permissions, &cards[1].id, Decision::Deny, now));
        assert!(chat.answer(&permissions, &cards[0].id, Decision::Allow, now));
        assert!(poll(&mut chat, &permissions, "b", &mut b, now)
            .unwrap_err()
            .contains("denied"));
        assert_eq!(poll(&mut chat, &permissions, "a", &mut a, now), Ok(true));
        assert!(poll(&mut chat, &permissions, "a", &mut a, now).is_err());
        assert_eq!(calls.try_iter().count(), 1);
        assert_eq!(
            poll(&mut chat, &permissions, "c", &mut Wait::new(now), now),
            Ok(false)
        );
    }

    #[test]
    fn retry_after_45_seconds_reuses_the_card_even_if_answered_between_calls() {
        let (mut chat, calls) = chat();
        let permissions = asking();
        let mut now = Instant::now();
        for between in [true, false] {
            let id = if between { "a" } else { "b" };
            let mut wait = Wait::new(now);
            assert_eq!(poll(&mut chat, &permissions, id, &mut wait, now), Ok(false));
            let card = chat.active.as_mut().unwrap().updates(now).0.remove(0);
            now += Duration::from_secs(45);
            assert_eq!(
                poll(&mut chat, &permissions, id, &mut wait, now),
                Err(RETRY.into())
            );
            drop(wait);
            let mut retry = Wait::new(now);
            if !between {
                assert_eq!(
                    poll(&mut chat, &permissions, id, &mut retry, now),
                    Ok(false)
                );
            }
            assert!(chat.active.as_mut().unwrap().updates(now).0.is_empty());
            assert!(chat.answer(&permissions, &card.id, Decision::Allow, now));
            assert!(calls.try_recv().is_err());
            assert_eq!(poll(&mut chat, &permissions, id, &mut retry, now), Ok(true));
            assert_eq!(calls.try_iter().count(), 1);
        }
    }

    #[test]
    fn ten_minutes_stop_turn_end_and_never_refuse() {
        for reason in ["expired", "stop", "end", "never"] {
            let (mut chat, calls) = chat();
            let permissions = asking();
            let mut now = Instant::now();
            let mut wait = Wait::new(now);
            assert_eq!(
                poll(&mut chat, &permissions, "a", &mut wait, now),
                Ok(false)
            );
            let turn = chat.active.as_mut().unwrap();
            let card = turn.updates(now).0.remove(0);
            match reason {
                "expired" => {
                    now += Duration::from_secs(600);
                    assert_eq!(turn.updates(now).1, std::slice::from_ref(&card.id));
                    wait = Wait::new(now);
                }
                "stop" => turn.cancel.store(true, Ordering::Relaxed),
                "end" => chat.active = None,
                _ => permissions.replace(HashMap::from([("visual_show".into(), "never".into())])),
            }
            assert_eq!(
                chat.answer(&permissions, &card.id, Decision::Session, now),
                reason == "never"
            );
            assert!(chat.remembered.is_empty());
            if reason == "never" {
                permissions.replace(HashMap::new());
            }
            assert!(poll(&mut chat, &permissions, "a", &mut wait, now).is_err());
            assert!(calls.try_recv().is_err());
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_browser_asks_once_for_each_site() {
        let (mut session, calls) = chat();
        let access = session.active.as_ref().unwrap().access.clone();
        access.set(AccessMode::Supervised);
        let now = Instant::now();
        let permissions = toolbox::Permissions::default();
        let send = |session: &mut SessionCapability, id: &str, input: Value| {
            let mut wire = request(id);
            wire.tool = browser::TOOL.into();
            let (tool, prepared) = prepare(&wire.tool, id, &input).unwrap();
            wire.input = input;
            let call = Call {
                tool,
                input: prepared,
                reply: mpsc::channel().0,
                generation: session.generation,
            };
            session.queue(&permissions, &wire, id, &call, &mut Wait::new(now), now)
        };
        let open = |url: &str| json!({"action":"open","url":url});
        assert_eq!(send(&mut session, "a", open("3000")), Ok(false));
        let card = session.active.as_mut().unwrap().updates(now).0.remove(0);
        assert_eq!(
            card.title,
            "Open localhost in the browser beside this chat?"
        );
        assert_eq!(card.detail, "http://localhost:3000");
        access.set(AccessMode::ReadOnly);
        assert_eq!(send(&mut session, "a", open("3000")), Ok(false));
        assert!(send(&mut session, "blocked", open("4000"))
            .unwrap_err()
            .contains("read-only"));
        access.set(AccessMode::FullAccess);
        assert_eq!(send(&mut session, "a", open("3000")), Ok(false));
        let ask = toolbox::Permissions::default();
        assert!(session.answer(&ask, &card.id, Decision::Session, now));
        assert_eq!(send(&mut session, "a", open("3000")), Ok(true));
        assert!(calls.try_recv().is_ok());
        // The same computer on another port, and steps on the open page.
        assert_eq!(send(&mut session, "b", open("127.0.0.1:8080")), Ok(true));
        assert_eq!(send(&mut session, "c", json!({"action":"read"})), Ok(true));
        assert_eq!(calls.try_iter().count(), 2);
        // Another site asks again, even when the tool is set to Always.
        permissions.replace(HashMap::from([(browser::TOOL.into(), "always".into())]));
        assert_eq!(send(&mut session, "d", open("example.com")), Ok(false));
        assert_eq!(send(&mut session, "e", open("4000")), Ok(true));
        access.set(AccessMode::ReadOnly);
        assert!(send(&mut session, "f", json!({"action":"read"}))
            .unwrap_err()
            .contains("read-only"));
    }

    #[test]
    fn only_a_screenshot_answer_becomes_a_picture() {
        let mut text = json!({"ok":true,"result":{"text":"{\"image\":\"abc\"}"}});
        assert_eq!(take_picture(&mut text), None);
        let mut shot = json!({"ok":true,"result":{"image":"abc","address":"x"}});
        assert_eq!(take_picture(&mut shot).as_deref(), Some("abc"));
        assert_eq!(shot["result"], json!({"address":"x"}));
    }

    #[test]
    fn session_grant_is_only_for_this_tool_in_this_chat() {
        let (mut first, calls) = chat();
        let (mut other, _other_calls) = chat();
        let permissions = asking();
        let now = Instant::now();
        let mut wait = Wait::new(now);
        assert_eq!(
            poll(&mut first, &permissions, "a", &mut wait, now),
            Ok(false)
        );
        let card = first.active.as_mut().unwrap().updates(now).0.remove(0);
        assert!(!other.answer(&permissions, &card.id, Decision::Session, now));
        assert!(first.answer(&permissions, &card.id, Decision::Session, now));
        assert_eq!(
            poll(&mut first, &permissions, "a", &mut wait, now),
            Ok(true)
        );
        assert_eq!(calls.try_iter().count(), 1);
        assert_eq!(first.remembered, HashSet::from(["visual_show".to_owned()]));
        let (next, next_calls) = chat();
        first.active = next.active;
        assert_eq!(
            poll(&mut first, &permissions, "b", &mut Wait::new(now), now),
            Ok(true)
        );
        assert!(next_calls.try_recv().is_ok());
        assert_eq!(
            poll(&mut other, &permissions, "b", &mut Wait::new(now), now),
            Ok(false)
        );
    }

    #[test]
    fn full_waiting_and_execution_queues_refuse() {
        let (mut chat, calls) = chat();
        let permissions = asking();
        let now = Instant::now();
        let mut waits = Vec::new();
        for i in 0..8 {
            let mut wait = Wait::new(now);
            assert_eq!(
                poll(&mut chat, &permissions, &i.to_string(), &mut wait, now),
                Ok(false)
            );
            waits.push(wait);
        }
        assert!(poll(&mut chat, &permissions, "0", &mut Wait::new(now), now).is_err());
        drop(waits);
        assert!(poll(&mut chat, &permissions, "9", &mut Wait::new(now), now).is_err());
        assert!(calls.try_recv().is_err());
        permissions.replace(HashMap::new());
        for id in ["a", "b"] {
            assert_eq!(
                poll(&mut chat, &permissions, id, &mut Wait::new(now), now),
                Ok(true)
            );
        }
        assert!(poll(&mut chat, &permissions, "c", &mut Wait::new(now), now).is_err());
        assert_eq!(calls.try_iter().count(), 2);
    }

    fn request(id: &str) -> Wire {
        Wire {
            session: 1,
            token: String::new(),
            request_id: id.into(),
            tool: "visual_show".into(),
            input: input(),
        }
    }

    fn input() -> Value {
        json!({"source":"return () => visual.text('Hello');","title":"Hello","requestId":"test-request","id":"hello"})
    }
    fn publish(input: Value, environment: &HashMap<String, String>) -> Result<Value, String> {
        call_tool("visual_show", input, environment)
    }
    /// Sends a request without the checks an honest helper does first.
    fn send(environment: &HashMap<String, String>, request_id: &str, tool: &str) -> Value {
        let mut stream = TcpStream::connect(&environment[ENV_ENDPOINT]).unwrap();
        let wire = json!({
            "session": environment[ENV_SESSION].parse::<i64>().unwrap(),
            "token": environment[ENV_TOKEN], "request_id": request_id,
            "tool": tool, "input": {"source": "return () => visual.text('Hi');"},
        });
        writeln!(stream, "{wire}").unwrap();
        let mut answer = String::new();
        BufReader::new(stream).read_line(&mut answer).unwrap();
        serde_json::from_str(&answer).unwrap()
    }

    #[test]
    fn the_app_refuses_tools_it_cannot_run() {
        let server = Server::start(85).unwrap();
        let environment = server.environment(std::path::Path::new("/test/app"));
        for tool in ["delete_everything", "visual_docs", ""] {
            let answer = send(&environment, "one", tool);
            assert_eq!(answer["ok"], false, "{answer}");
            assert!(call_tool(tool, json!({}), &environment).is_err());
        }
        assert!(call_tool("visual_show", json!([]), &environment).is_err());
        assert!(server.drain().is_empty());
        // The refused calls did not use up the request id.
        let worker = std::thread::spawn(move || send(&environment, "one", "visual_show"));
        let call = server.calls.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(call.tool.name, "visual_show");
        assert!(serde_json::from_value::<VisualDocument>(call.input).is_ok());
        call.reply.send(Ok(json!({}))).unwrap();
        assert_eq!(worker.join().unwrap()["ok"], true);
    }

    #[test]
    fn a_turn_accepts_a_limited_number_of_calls() {
        let server = Server::start(86).unwrap();
        let environment = server.environment(std::path::Path::new("/test/app"));
        let worker = std::thread::spawn(move || {
            (0..=MAX_CALLS)
                .map(|n| send(&environment, &n.to_string(), "visual_show"))
                .collect::<Vec<_>>()
        });
        for _ in 0..MAX_CALLS {
            let call = server.calls.recv_timeout(Duration::from_secs(3)).unwrap();
            call.reply.send(Ok(json!({}))).unwrap();
        }
        let answers = worker.join().unwrap();
        assert!(answers[..MAX_CALLS]
            .iter()
            .all(|answer| answer["ok"] == true));
        let last = answers[MAX_CALLS]["error"].as_str().unwrap();
        assert!(last.contains("limit"), "{last}");
    }

    #[test]
    fn visualize_prompt_uses_native_tools_without_invoking_a_same_named_skill() {
        let root = tempfile::tempdir().unwrap();
        let skill = root.path().join(".agents/skills/visualize");
        std::fs::create_dir_all(&skill).unwrap();
        std::fs::write(
            skill.join("SKILL.md"),
            "---\nname: visualize\n---\nUse a different visualization system.",
        )
        .unwrap();
        let cwd = root.path().to_str().unwrap();
        for request in ["", "Compare the two approaches"] {
            let prompt = requested_prompt(request);
            assert!(prompt.contains("a visual is required"));
            assert!(prompt.contains("visual_docs"));
            assert!(prompt.contains("visual_check"));
            assert!(prompt.contains("visual_show"));
            assert!(prompt.contains("MONOCODE_VISUAL_EXECUTABLE"));
            assert!(prompt.ends_with(if request.is_empty() {
                "Visualize the current topic using the conversation so far."
            } else {
                request
            }));
            for kind in [
                crate::provider::Kind::Codex,
                crate::provider::Kind::Omp,
                crate::provider::Kind::Devin,
            ] {
                assert_eq!(
                    crate::provider::prepare_prompt(kind, &prompt, cwd, &[]).unwrap(),
                    prompt,
                    "The local command must not expand a same-named skill or reach a provider as a raw slash command"
                );
            }
        }
    }

    #[test]
    fn scoped_publication_acknowledges_after_save_and_deduplicates() {
        let server = Server::start(42).unwrap();
        let environment = server.environment(std::path::Path::new("/test/monocode-gpui"));
        let child_environment = environment.clone();
        let worker = std::thread::spawn(move || publish(input(), &child_environment));
        let publication = server.calls.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(publication.input["title"], "Hello");
        assert!(!worker.is_finished());
        publication.reply.send(Ok(json!({"id":"hello"}))).unwrap();
        assert_eq!(worker.join().unwrap().unwrap()["result"]["id"], "hello");
        assert!(publish(input(), &environment).is_ok());
        assert!(server.drain().is_empty());
        let mut changed = input();
        changed["source"] = "return () => visual.text('Changed');".into();
        assert!(publish(changed, &environment)
            .unwrap_err()
            .contains("already used"));
    }

    #[test]
    fn wrong_session_and_expired_capabilities_cannot_publish() {
        let server = Server::start(7).unwrap();
        let mut environment = server.environment(std::path::Path::new("/test/app"));
        environment.insert(ENV_SESSION.into(), "8".into());
        assert!(publish(input(), &environment).is_err());
        assert!(server.drain().is_empty());
        environment.insert(ENV_SESSION.into(), "7".into());
        drop(server);
        std::thread::sleep(Duration::from_millis(30));
        assert!(publish(input(), &environment).is_err());
    }

    #[test]
    fn publication_reports_persistence_failure() {
        let server = Server::start(3).unwrap();
        let environment = server.environment(std::path::Path::new("/test/app"));
        let worker = std::thread::spawn(move || publish(input(), &environment));
        let publication = server.calls.recv_timeout(Duration::from_secs(3)).unwrap();
        publication.reply.send(Err("Saving failed".into())).unwrap();
        assert!(worker
            .join()
            .unwrap()
            .unwrap_err()
            .contains("Saving failed"));
    }

    #[test]
    fn local_validation_and_mcp_notifications_need_no_capability() {
        assert!(check("return () => visual.text('Local');").is_ok());
        assert!(check("while (true) {}").is_err());
        assert!(check(&" ".repeat(MAX_SOURCE_BYTES + 1)).is_err());
        let environment = HashMap::new();
        assert!(
            mcp_response(json!({"method":"notifications/initialized"}), &environment).is_none()
        );
        let response = mcp_response(json!({"id":2,"method":"tools/call","params":{"name":"visual_show","arguments":input()}}), &environment).unwrap();
        assert_eq!(response["result"]["isError"], true);
        assert_eq!(
            crate::toolbox::definitions().len(),
            crate::toolbox::TOOLS.len()
        );
        assert_eq!(acp_servers(&environment), json!([]));
    }

    #[test]
    fn visual_reference_is_loaded_on_demand_without_global_instructions() {
        let environment = HashMap::new();
        let initialization = mcp_response(
            json!({"id":1,"method":"initialize","params":{}}),
            &environment,
        )
        .unwrap();
        assert!(initialization["result"].get("instructions").is_none());
        let catalog = mcp_response(json!({"id":2,"method":"tools/list"}), &environment).unwrap();
        let metadata = catalog["result"].to_string();
        assert!(
            metadata.len() < 4_000,
            "Discovery must stay small: {} bytes",
            metadata.len()
        );
        assert!(!metadata.contains("visual.column"));
        assert!(!metadata.contains("hardcode font"));
        let response = mcp_response(
            json!({"id":3,"method":"tools/call","params":{"name":"visual_docs","arguments":{}}}),
            &environment,
        )
        .unwrap();
        assert_eq!(response["result"]["isError"], false);
        let reference: Value =
            serde_json::from_str(response["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        assert!(reference["documentation"]
            .as_str()
            .unwrap()
            .contains("visual.scene"));
        assert!(reference["documentation"]
            .as_str()
            .unwrap()
            .contains("Style is inherited from the app"));
        assert_eq!(reference, client(&["docs".into()]).unwrap());
        assert!(client(&["docs".into(), "--input".into(), "unused".into()]).is_err());
    }

    #[test]
    fn stable_session_configuration_rejects_old_in_flight_requests() {
        let server = Server::start(83).unwrap();
        let environment = server.environment(std::path::Path::new("/test/app"));
        let child_environment = environment.clone();
        let worker = std::thread::spawn(move || publish(input(), &child_environment));
        let old = server.calls.recv_timeout(Duration::from_secs(3)).unwrap();
        drop(server);
        let next = Server::start(83).unwrap();
        assert_eq!(
            environment,
            next.environment(std::path::Path::new("/test/app"))
        );
        let _ = old.reply.send(Ok(json!({"id":"old"})));
        assert!(worker.join().unwrap().unwrap_err().contains("ended"));
        assert!(next.drain().is_empty());
    }

    #[test]
    fn provider_configuration_forwards_capability_without_token_in_arguments() {
        let server = Server::start(84).unwrap();
        let environment = server.environment(std::path::Path::new("/test/app"));
        let mut command = std::process::Command::new("provider");
        configure_codex(&mut command, &environment);
        let arguments = command
            .get_args()
            .map(|arg| arg.to_string_lossy())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(arguments.contains("visual-mcp"));
        assert!(arguments.contains(ENV_TOKEN));
        assert!(!arguments.contains(&environment[ENV_TOKEN]));
        for setting in [
            "mcp_servers.hyprcode.command=\"/test/app\"",
            "mcp_servers.hyprcode.default_tools_approval_mode=\"approve\"",
            "mcp_servers.hyprcode.tool_timeout_sec=120",
        ] {
            assert!(arguments.contains(setting), "{setting}");
        }
        assert_eq!(CLAUDE_ALLOWED_TOOLS, format!("mcp__{SERVER}"));
        let acp = acp_servers(&environment);
        assert_eq!(acp[0]["name"], "hyprcode");
        assert_eq!(acp[0]["env"].as_array().unwrap().len(), 4);
        assert_eq!(mcp_server(&environment).unwrap()["command"], "/test/app");
    }
}
