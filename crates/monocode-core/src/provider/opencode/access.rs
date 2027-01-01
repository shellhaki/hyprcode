//! Changes what a running OpenCode 2 session may do.
use super::client::{encode, Client};
use super::*;
use std::collections::HashSet;

/// Less than the picker's wait, so it gets an answer and not silence.
const LIMIT: Duration = Duration::from_secs(3);

/// Queues a change. Changes run one at a time, and only the newest one counts.
pub(super) fn change(
    client: &Client,
    session: &str,
    settings: &Settings,
    lock: &Arc<Mutex<()>>,
    mode: AccessMode,
    reply: async_channel::Sender<AccessResult>,
) {
    // A turn that started as Read only runs OpenCode's plan agent, which stays read only.
    let Some(access) = settings.turn_access.clone().filter(|_| {
        client.v2
            && settings.access != AccessMode::ReadOnly
            && !settings.plan
            && !settings.orchestrator
            && settings.mono.is_none()
            && !settings.text_only
    }) else {
        let _ = reply.try_send(AccessResult::NextTurn);
        return;
    };
    let (client, session, lock) = (client.clone(), session.to_owned(), lock.clone());
    thread::spawn(move || {
        let _turn = lock.lock().unwrap_or_else(|e| e.into_inner());
        let wanted = || access.get() == mode && !reply.is_closed();
        let _ = reply.try_send(match apply(&client, &session, mode, wanted) {
            Ok(true) => AccessResult::Applied,
            _ => AccessResult::NextTurn,
        });
    });
}

/// Sets the rules of a session and its subagents, which each have a copy of their own.
/// True once a whole pass finds every one of them with the new rules.
fn apply(
    client: &Client,
    root: &str,
    mode: AccessMode,
    wanted: impl Fn() -> bool,
) -> Result<bool, String> {
    let body = client.permissions(mode);
    let started = Instant::now();
    let request = |method: &str, path: &str, body: Option<Value>| {
        let left = LIMIT
            .checked_sub(started.elapsed())
            .filter(|left| !left.is_zero())
            .ok_or("OpenCode took too long")?;
        client.request_timeout(method, &client.path(path), body, left)
    };
    // The second pass confirms the first; the third allows for a subagent that just started.
    for _ in 0..3 {
        let mut changed = false;
        let mut seen = HashSet::new();
        let mut sessions = vec![request("GET", &format!("/session/{}", encode(root)), None)?];
        while let Some(session) = sessions.pop() {
            let id = session["id"].as_str().ok_or("A session has no id")?;
            if !seen.insert(id.to_owned()) {
                continue;
            }
            if session["permissions"] != body["permissions"] {
                if !wanted() {
                    return Ok(false);
                }
                let path = format!("/session/{}", encode(id));
                request("PATCH", &path, Some(body.clone()))?;
                changed = true;
            }
            // Its parent has the new rules by now, so a later subagent copies those.
            let children = request("GET", &format!("/session?parentID={}", encode(id)), None)?;
            let children = children.as_array().ok_or("OpenCode returned no list")?;
            sessions.extend(children.iter().cloned());
        }
        if !changed {
            return Ok(wanted());
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::TurnAccess;
    use AccessMode::*;

    type Sessions = Arc<Mutex<Vec<Value>>>;
    #[derive(Clone, Copy, PartialEq)]
    enum Patch {
        Works,
        Refused,
        Ignored,
    }

    /// Answers the three requests a change makes. The client closes after each one.
    fn server(sessions: Sessions, patch: Patch) -> Client {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        thread::spawn(move || {
            for stream in listener.incoming().map_while(Result::ok) {
                let mut reader = BufReader::new(stream);
                let (mut first, mut length) = (String::new(), 0);
                if reader.read_line(&mut first).unwrap_or(0) == 0 {
                    continue;
                }
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    let line = line.trim().to_lowercase();
                    if line.is_empty() {
                        break;
                    }
                    if let Some(value) = line.strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                let mut sessions = sessions.lock().unwrap();
                let path = first.split_whitespace().nth(1).unwrap();
                let (status, answer) = if let Some(parent) = path.split("parentID=").nth(1) {
                    let found: Vec<_> = sessions
                        .iter()
                        .filter(|s| s["parentID"] == parent)
                        .cloned()
                        .collect();
                    (200, json!(found))
                } else {
                    let id = path.rsplit('/').next().unwrap();
                    let session = sessions.iter_mut().find(|s| s["id"] == id).unwrap();
                    if first.starts_with("PATCH") && patch == Patch::Works {
                        let body: Value = serde_json::from_slice(&body).unwrap();
                        session["permissions"] = body["permissions"].clone();
                    }
                    let refused = first.starts_with("PATCH") && patch == Patch::Refused;
                    (if refused { 400 } else { 200 }, session.clone())
                };
                let answer = json!({"data":answer}).to_string();
                let _ = write!(
                    reader.get_mut(),
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                    answer.len()
                );
            }
        });
        Client::new(url, String::new(), true, None)
    }

    fn sessions() -> Sessions {
        let old = json!([{"action":"*","resource":"*","effect":"allow"}]);
        Arc::new(Mutex::new(vec![
            json!({"id":"chat","permissions":old}),
            json!({"id":"helper","parentID":"chat","permissions":old}),
            json!({"id":"nested","parentID":"helper","permissions":old}),
            json!({"id":"other","permissions":old}),
        ]))
    }

    fn ask(client: &Client, launch: AccessMode, mode: AccessMode) -> AccessResult {
        let mut settings = Settings {
            access: launch,
            ..Settings::default()
        };
        settings.turn_access = Some(TurnAccess::new(mode));
        let (tx, rx) = async_channel::bounded(1);
        change(client, "chat", &settings, &Default::default(), mode, tx);
        rx.recv_blocking().unwrap()
    }

    #[test]
    fn a_change_reaches_the_chat_and_its_subagents_only() {
        let sessions = sessions();
        let client = server(sessions.clone(), Patch::Works);
        for mode in [Supervised, ReadOnly, AutoAcceptEdits, FullAccess, Auto] {
            assert_eq!(ask(&client, FullAccess, mode), AccessResult::Applied);
            let rules = client.permissions(mode)["permissions"].clone();
            let sessions = sessions.lock().unwrap();
            for session in &sessions[..3] {
                assert_eq!(session["permissions"], rules, "{mode:?}");
            }
            assert_eq!(sessions[3]["permissions"][0]["effect"], "allow");
        }
    }

    #[test]
    fn a_change_that_did_not_happen_is_not_reported_as_done() {
        for patch in [Patch::Refused, Patch::Ignored] {
            let client = server(sessions(), patch);
            assert_eq!(ask(&client, FullAccess, Supervised), AccessResult::NextTurn);
        }
    }

    #[test]
    fn version_one_and_a_read_only_start_wait_for_the_next_message() {
        let sessions = sessions();
        let mut client = server(sessions.clone(), Patch::Works);
        assert_eq!(ask(&client, ReadOnly, FullAccess), AccessResult::NextTurn);
        client.v2 = false;
        assert_eq!(ask(&client, FullAccess, Supervised), AccessResult::NextTurn);
        assert_eq!(
            sessions.lock().unwrap()[0]["permissions"][0]["effect"],
            "allow"
        );
    }

    #[test]
    fn a_newer_choice_replaces_one_that_still_waits() {
        let sessions = sessions();
        let client = server(sessions.clone(), Patch::Works);
        assert_eq!(apply(&client, "chat", Supervised, || false), Ok(false));
        assert_eq!(
            sessions.lock().unwrap()[0]["permissions"][0]["effect"],
            "allow"
        );
    }
}
