use super::{Request, Store};
use monocode_core::skills::hstack::Guides;

pub(super) fn introduce(
    store: &Store,
    chat: i64,
    request: &mut Request,
    guides: Guides,
) -> Result<Option<String>, String> {
    if !request.settings.hstack_enabled {
        return Ok(None);
    }
    let start = guides.start;
    let key = format!(
        "hstack:{chat}:{}:{}",
        request.kind.id(),
        request.settings.account.id
    );
    request.settings.hstack_dir = Some(guides.directory);
    request.settings.hstack_hint = Some(format!(
        "hstack is on. Before software work, read {} and follow the routes it names. Skip it for plain questions.\n\n",
        start.display()
    ));
    if request.provider_id.is_none() || request.provider_id != store.setting(&key)? {
        request.introduce_hstack();
    }
    Ok(Some(key))
}

#[cfg(test)]
mod tests {
    use super::*;
    use monocode_core::{provider::Kind, transcript::Transcript};
    #[test]
    fn hidden_once_per_agent_session_only_when_enabled() {
        let mut store = Store::open_monocode(std::path::Path::new(":memory:")).unwrap();
        let chat = store.create("codex", "/project").unwrap().id;
        let raw = "  fix this\n";
        let mut transcript = Transcript::default();
        transcript.begin("user");
        transcript.append(raw);
        store.write_rows(chat, 0, &transcript.rows).unwrap();
        let send = |on, id: Option<&str>| {
            let mut request = Request {
                kind: Kind::Codex,
                binary: "codex".into(),
                cwd: "/project".into(),
                prompt: raw.into(),
                provider_id: id.map(str::to_owned),
                model: None,
                settings: super::super::Settings {
                    hstack_enabled: on,
                    ..Default::default()
                },
            };
            let key = introduce(
                &store,
                chat,
                &mut request,
                Guides {
                    start: "/my skills/hstack/SKILL.md".into(),
                    directory: "/my skills/hstack".into(),
                },
            )
            .unwrap();
            (key, request.prompt)
        };
        assert_eq!(send(false, None), (None, raw.into()));
        let (key, prompt) = send(true, None);
        assert!(prompt.contains("/my skills/hstack/SKILL.md"));
        assert!(prompt.ends_with(raw));
        store.save_setting(&key.unwrap(), "one").unwrap();
        assert_eq!(send(true, Some("one")).1, raw);
        assert_eq!(send(true, None).1, prompt);
        assert_eq!(send(true, Some("two")).1, prompt);
        assert_eq!(store.load(chat).unwrap().rows[0].text, raw);
    }

    #[cfg(unix)]
    #[test]
    fn provider_gets_the_hint_but_saved_rows_do_not() {
        use super::super::{Settings, TurnInput, run_turn_using};
        use std::{
            fs,
            os::unix::fs::PermissionsExt,
            sync::{Arc, Mutex, atomic::AtomicBool},
        };
        let dir = std::env::temp_dir().join(format!("hypr-hstack-turn-{}", std::process::id()));
        let root = dir.join(".agents/skills/hstack");
        fs::create_dir(&dir).unwrap();
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("SKILL.md"), "local instructions").unwrap();
        let binary = dir.join("mock-agent");
        fs::write(&binary,r#"#!/usr/bin/env python3
import json,sys
for line in sys.stdin:
    message=json.loads(line)
    i=message.get("id")
    if i==1:
        print(json.dumps({"id":1,"result":{}}),flush=True)
    elif i==2:
        print(json.dumps({"id":2,"result":{"thread":{"id":"context"}}}),flush=True)
    elif i==3:
        prompt=message["params"]["input"][0]["text"]
        with open("received","w") as output:
            output.write(prompt)
        print(json.dumps({"method":"item/agentMessage/delta","params":{"itemId":"answer","delta":"OK"}}),flush=True)
        print(json.dumps({"method":"turn/completed","params":{"turn":{"status":"completed"}}}),flush=True)
"#).unwrap();
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o700)).unwrap();
        let store = Store::open_monocode(std::path::Path::new(":memory:")).unwrap();
        let chat = store.create("codex", dir.to_str().unwrap()).unwrap().id;
        let store = Arc::new(Mutex::new(store));
        for (on, expected) in [(false, 0), (true, 1), (true, 0)] {
            let summary = store
                .lock()
                .unwrap()
                .sessions()
                .unwrap()
                .into_iter()
                .find(|s| s.id == chat)
                .unwrap();
            let (tx, rx) = async_channel::unbounded();
            let (_control, controls) = std::sync::mpsc::channel();
            run_turn_using(
                TurnInput {
                    summary,
                    prompt: "Fix this".into(),
                    settings: Settings {
                        hstack_enabled: on,
                        text_only: true,
                        ..Default::default()
                    },
                },
                controls,
                store.clone(),
                Arc::new(AtomicBool::new(false)),
                tx,
                |_| Some(binary.clone()),
            );
            let status = std::iter::from_fn(|| rx.try_recv().ok())
                .last()
                .unwrap()
                .status;
            assert_eq!(status, "Ready");
            let received = fs::read_to_string(dir.join("received")).unwrap();
            assert_eq!(received.matches("hstack is on").count(), expected);
            if expected == 1 {
                assert!(received.contains(".agents/skills/hstack/SKILL.md"));
            }
            let saved = store.lock().unwrap().load(chat).unwrap();
            assert_eq!(
                saved
                    .rows
                    .iter()
                    .rev()
                    .find(|r| r.role == "user")
                    .unwrap()
                    .text,
                "Fix this"
            );
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
