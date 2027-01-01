//! Explicit provider rollback. This never starts a prompt or edits local history.
//! The methods and message shapes mirror the checked-in Codex and Pi adapters.
use super::*;

#[derive(Debug)]
pub struct RewindError {
    pub message: String,
    /// A destructive request may have reached the provider without its reply.
    pub provider_may_have_changed: bool,
}
impl From<String> for RewindError {
    fn from(message: String) -> Self {
        Self {
            message,
            provider_may_have_changed: false,
        }
    }
}
impl From<&str> for RewindError {
    fn from(message: &str) -> Self {
        message.to_owned().into()
    }
}
impl std::fmt::Display for RewindError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for RewindError {}
fn transport_error(message: String, mutating: bool) -> RewindError {
    RewindError {
        message,
        provider_may_have_changed: mutating,
    }
}

pub fn supports_rewind(kind: Kind) -> bool {
    matches!(kind, Kind::Codex | Kind::Pi | Kind::Omp | Kind::OpenCode)
}

/// Every message the user sent, oldest first, and which one to go back to.
#[derive(Clone, Debug)]
pub struct Prompts {
    pub texts: Vec<String>,
    pub target: usize,
}

const NOT_FOUND: &str =
    "The agent no longer has this message, so it can't go back to it. Nothing was changed";

/// Whether the agent's message carries the user's `text`. HyprCode puts its
/// own context before it and files after it, always on lines of their own.
fn carries(message: &str, text: &str) -> bool {
    let (message, text) = (message.replace("\r\n", "\n"), text.replace("\r\n", "\n"));
    let text = text.trim();
    !text.is_empty() && format!("\n{}\n", message.trim()).contains(&format!("\n{text}\n"))
}

/// Finds the agent's id for the target among its own user messages, `(id,
/// text)` oldest first. The two histories can differ: agents add messages of
/// their own, and drop old ones. So match each later message from the end and
/// refuse when the order doesn't add up, rather than remove the wrong turn.
pub(super) fn locate(messages: &[(String, String)], prompts: &Prompts) -> Result<String, String> {
    let known = |message: &str| prompts.texts.iter().any(|text| carries(message, text));
    let mut rest = messages.iter().rev();
    for text in prompts.texts.iter().skip(prompts.target).rev() {
        loop {
            match rest.next() {
                Some((id, message)) if carries(message, text) => {
                    if std::ptr::eq(text, &prompts.texts[prompts.target]) {
                        return Ok(id.clone());
                    }
                    break;
                }
                Some((_, message)) if !known(message) => {}
                _ => {
                    // A skill or command can rewrite the last message's words.
                    let last = prompts.target + 1 == prompts.texts.len();
                    return messages
                        .last()
                        .filter(|(_, message)| last && !known(message))
                        .map(|(id, _)| id.clone())
                        .ok_or_else(|| NOT_FOUND.into());
                }
            }
        }
    }
    Err(NOT_FOUND.into())
}

/// Runs on a worker, after the caller has reserved its conversation. Returns the
/// provider binding to persist with the confirmed local truncation. Pi forks to
/// a new session; Codex keeps the current thread. No prompt is sent here.
pub fn rewind(
    request: Request,
    before_turn: Option<&str>,
    prompts: &Prompts,
) -> Result<String, RewindError> {
    if !supports_rewind(request.kind) || request.settings.text_only {
        return Err("This provider does not support editing sent messages".into());
    }
    if request.kind == Kind::OpenCode {
        return super::opencode::rewind(&request, prompts);
    }
    let session = request
        .provider_id
        .as_deref()
        .filter(|id| !id.trim().is_empty())
        .ok_or("The conversation has no saved provider session to rewind")?;
    // Remove the previous warm process before reverting its underlying session.
    // It must not later resume with a pre-revert in-memory context.
    parked::discard_session(&request);
    let mut command = Command::new(&request.binary);
    crate::scm::shell::apply_gui_env(&mut command);
    command.envs(&request.settings.environment);
    request.settings.account.apply(request.kind, &mut command)?;
    if request.kind == Kind::Codex {
        command.arg("app-server");
        apply_cot_codex_home(&mut command, &request.settings)?;
    } else {
        pi::configure(&mut command, &request, false);
    }
    command
        .current_dir(&request.cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    process::isolate(&mut command);
    let mut wire = parked::Wire::spawn(&mut command, &request)?;
    let mut rpc = Rpc {
        wire: &mut wire,
        serial: 100,
        pi: request.kind.is_pi(),
    };
    if rpc.pi {
        let state = rpc.call("get_state", json!({}))?;
        if pi_binding(&state).as_deref() != Some(session) {
            return Err("Pi resumed a different session; history was preserved".into());
        }
        if state["isStreaming"] == true || state["isCompacting"] == true {
            return Err("Stop the current turn before editing a sent message".into());
        }
        let messages = rpc.call("get_fork_messages", json!({}))?;
        let entry = fork_entry(&messages, prompts)?;
        let fork = rpc.call("fork", json!({"entryId":entry}))?;
        if fork["cancelled"] == true {
            return Err("Edit cancelled".into());
        }
        let state = rpc.call("get_state", json!({}))?;
        return pi_binding(&state).ok_or_else(|| "Pi did not expose the forked session".into());
    }
    rpc.call("initialize", json!({"clientInfo":{"name":"hyprcode","title":"HyprCode","version":env!("CARGO_PKG_VERSION")},"capabilities":{"experimentalApi":true}}))?;
    write_json(&mut rpc.wire.stdin, json!({"method":"initialized"}))?;
    // The process this chat used until now can take a moment to let go of it.
    let mut tries = 0;
    let resumed = loop {
        match rpc.call(
            "thread/resume",
            json!({"threadId":session,"cwd":request.cwd}),
        ) {
            Err(error) if tries < 20 && error.message.contains("already has an active writer") => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(250));
            }
            result => break result?,
        }
    };
    if resumed["thread"]["id"].as_str() != Some(session) {
        return Err("Codex resumed a different thread; history was preserved".into());
    }
    if resumed["thread"]["turns"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|turn| matches!(turn["status"].as_str(), Some("inProgress" | "running")))
    {
        return Err("Stop the current turn before editing a sent message".into());
    }
    let before_turn = if let Some(id) = before_turn.filter(|id| !id.trim().is_empty()) {
        id.to_owned()
    } else if prompts.target + 1 < prompts.texts.len() {
        return Err(NOT_FOUND.into());
    } else {
        let page = rpc.call(
            "thread/turns/list",
            json!({"threadId":session,"limit":100,"sortDirection":"desc","itemsView":"summary"}),
        )?;
        page["data"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|turn| {
                turn["items"]
                    .as_array()
                    .is_some_and(|items| items.iter().any(|item| item["type"] == "userMessage"))
            })
            .and_then(|turn| turn["id"].as_str())
            .ok_or("Codex did not expose a user turn id to edit")?
            .to_owned()
    };
    rpc.call(
        "thread/revert",
        json!({"threadId":session,"beforeTurnId":before_turn}),
    )?;
    Ok(session.into())
}

fn fork_entry(data: &Value, prompts: &Prompts) -> Result<String, String> {
    let messages: Vec<_> = data["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let id = item["entryId"]
                .as_str()
                .filter(|id| !id.trim().is_empty())?;
            Some((
                id.to_owned(),
                item["text"].as_str().unwrap_or("").to_owned(),
            ))
        })
        .collect();
    locate(&messages, prompts)
}
fn pi_binding(state: &Value) -> Option<String> {
    let id = state["sessionId"]
        .as_str()
        .or_else(|| state["session_id"].as_str())?
        .trim();
    (!id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
    .then(|| id.to_owned())
}
struct Rpc<'a> {
    wire: &'a mut parked::Wire,
    serial: u64,
    pi: bool,
}
impl Rpc<'_> {
    fn call(&mut self, method: &str, params: Value) -> Result<Value, RewindError> {
        let mutating = method == "thread/revert";
        self.serial += 1;
        let id = if self.pi {
            json!(format!("native-edit-{}", self.serial))
        } else {
            json!(self.serial)
        };
        let message = if self.pi {
            let mut message = params;
            message["id"] = id.clone();
            message["type"] = method.into();
            message
        } else {
            json!({"id":id,"method":method,"params":params})
        };
        write_json(&mut self.wire.stdin, message)
            .map_err(|error| transport_error(error, mutating))?;
        let started = Instant::now();
        loop {
            let timeout = self
                .pi
                .then(|| Duration::from_secs(if method == "get_state" { 45 } else { 15 }));
            if timeout.is_some_and(|timeout| started.elapsed() > timeout) {
                return Err(transport_error(
                    format!("Provider did not confirm {method}; local history was preserved"),
                    mutating,
                ));
            }
            match self.wire.rx.recv_timeout(TICK) {
                Ok(Ok(line)) => {
                    let Ok(value) = serde_json::from_slice::<Value>(&line) else {
                        continue;
                    };
                    if !self.pi
                        && value["method"] == "currentTime/read"
                        && value.get("id").is_some()
                    {
                        write_json(
                            &mut self.wire.stdin,
                            json!({"id":value["id"],"result":{"currentTimeAt":crate::time::now_ms()/1000}}),
                        )?;
                        continue;
                    }
                    if value["id"] != id {
                        continue;
                    }
                    if let Some(error) = value
                        .get("error")
                        .filter(|error| !self.pi && !error.is_null())
                    {
                        return Err(codex_error(error, "Provider rejected rewind").into());
                    }
                    if self.pi {
                        if value["type"] != "response" {
                            continue;
                        }
                        if value["success"] != true {
                            return Err(value["error"]
                                .as_str()
                                .unwrap_or("Provider rejected rewind")
                                .into());
                        }
                        return Ok(value["data"].clone());
                    }
                    if let Some(result) = value.get("result") {
                        return Ok(result.clone());
                    }
                }
                Ok(Err(error)) => return Err(transport_error(error, mutating)),
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(transport_error(
                        format!(
                            "Provider exited before confirming {method}; local history was preserved"
                        ),
                        mutating,
                    ));
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lost_destructive_confirmation_requires_recovery_but_explicit_rejection_does_not() {
        assert!(transport_error("Lost reply".into(), true).provider_may_have_changed);
        assert!(!transport_error("Resume failed".into(), false).provider_may_have_changed);
        assert!(!RewindError::from("Provider rejected rewind").provider_may_have_changed);
    }
    #[test]
    fn only_native_transports_with_an_explicit_rewind_protocol_advertise_support() {
        for kind in Kind::ALL {
            assert_eq!(
                supports_rewind(kind),
                matches!(kind, Kind::Codex | Kind::Pi | Kind::Omp | Kind::OpenCode)
            );
        }
    }
    fn sent(texts: &[&str], target: usize) -> Prompts {
        Prompts {
            texts: texts.iter().map(|text| text.to_string()).collect(),
            target,
        }
    }
    fn held(texts: &[&str]) -> Vec<(String, String)> {
        let ids = (0..).map(|ix: usize| format!("m{ix}"));
        ids.zip(texts.iter().map(|text| text.to_string())).collect()
    }
    #[test]
    fn an_earlier_message_is_found_past_the_agents_own_messages() {
        let prompts = ["Plan it", "yes", "Build it", "yes"];
        let agent = held(&[
            "HyprCode tools: run\n\nPlan it",
            "yes",
            "A background task finished, oh yes",
            "Build it\n[notes.md](</tmp/notes.md>)",
            "<local_time>Friday</local_time>\r\nyes\n",
        ]);
        for (target, id) in [(0, "m0"), (1, "m1"), (2, "m3"), (3, "m4")] {
            assert_eq!(locate(&agent, &sent(&prompts, target)).unwrap(), id);
        }
    }
    #[test]
    fn a_message_the_agent_does_not_have_is_refused() {
        // The agent started over after "one", and never saw "four".
        let prompts = ["one", "two", "three"];
        assert!(locate(&held(&["two", "three"]), &sent(&prompts, 0)).is_err());
        let prompts = ["one", "two", "four"];
        let agent = held(&["one", "two"]);
        assert!(locate(&agent, &sent(&prompts, 1)).is_err());
        assert!(locate(&agent, &sent(&prompts, 2)).is_err());
        assert!(locate(&[], &sent(&prompts, 2)).is_err());
    }
    #[test]
    fn a_last_message_with_rewritten_words_is_still_found() {
        let agent = held(&["one", "Follow the review guide"]);
        assert_eq!(locate(&agent, &sent(&["one", "/review"], 1)).unwrap(), "m1");
        assert!(locate(&agent, &sent(&["one", "/review", "two"], 1)).is_err());
    }
    #[test]
    fn pi_forks_at_the_edited_message() {
        let data =
            json!({"messages":[{"entryId":"a","text":"one"},{"entryId":"b","text":"two"},{}]});
        assert_eq!(fork_entry(&data, &sent(&["one", "two"], 0)).unwrap(), "a");
        assert_eq!(fork_entry(&data, &sent(&["one", "two"], 1)).unwrap(), "b");
        assert!(fork_entry(&json!([]), &sent(&["one"], 0)).is_err());
    }
    #[test]
    fn pi_binding_never_persists_a_session_file_as_an_id() {
        assert_eq!(
            pi_binding(&json!({"sessionId":"fork-123"})),
            Some("fork-123".into())
        );
        assert_eq!(pi_binding(&json!({"sessionId":"/tmp/session.jsonl"})), None);
        assert_eq!(pi_binding(&json!({"sessionId":" "})), None);
    }
}
