use super::*;
use std::os::unix::fs::PermissionsExt;

fn fixture(mode: &str) -> (tempfile::TempDir, Request) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("provider");
    let script = format!(
        r#"#!/usr/bin/env python3
import json, os, sys, time
mode = {mode:?}
def send(value):
    print(json.dumps(value), flush=True)
for line in sys.stdin:
    value = json.loads(line)
    if value.get('id') == 1:
        send({{'id':1,'result':{{}}}})
    elif value.get('id') == 2:
        assert value['method'] == 'thread/start'
        assert value['params']['ephemeral'] is True
        assert value['params']['sandbox'] == 'read-only'
        assert value['params']['approvalPolicy'] == 'never'
        assert 'Do not call tools' in value['params']['developerInstructions']
        assert os.getenv('MONOCODE_TEST_CAPABILITY') is None
        send({{'id':2,'result':{{'thread':{{'id':'fresh-text-thread'}}}}}})
    elif value.get('id') == 3:
        assert value['params']['threadId'] == 'fresh-text-thread'
        assert len(value['params']['input']) == 1
        if mode == 'cancel':
            time.sleep(10)
        elif mode == 'tool':
            send({{'method':'item/started','params':{{'item':{{'type':'commandExecution','id':'tool','command':'never execute'}}}}}})
        else:
            send({{'method':'item/agentMessage/delta','params':{{'itemId':'answer','delta':'{{"title":"Improve session filters","workItem":null}}'}}}})
            send({{'method':'turn/completed','params':{{'turn':{{'status':'completed'}}}}}})
"#
    );
    let mut file = std::fs::File::create(&path).unwrap();
    std::io::Write::write_all(&mut file, script.as_bytes()).unwrap();
    let _ = file.sync_all();
    drop(file);
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
    let request = Request {
        kind: Kind::Codex,
        binary: path,
        cwd: dir.path().into(),
        prompt: "Generate a session title".into(),
        provider_id: Some("user-thread-must-not-be-used".into()),
        model: None,
        settings: Settings {
            access: AccessMode::FullAccess,
            environment: [("MONOCODE_TEST_CAPABILITY".into(), "private".into())].into(),
            attachments: vec![dir.path().join("private-file")],
            ..Default::default()
        },
    };
    (dir, request)
}

#[test]
fn background_title_uses_an_isolated_read_only_thread_and_strips_capabilities() {
    let (_dir, request) = fixture("title");
    let output = run_text(request, Arc::new(AtomicBool::new(false))).unwrap();
    assert_eq!(
        crate::session_title::parse(&output, "").unwrap().title,
        "Improve session filters"
    );
}

#[test]
fn background_titles_reject_tools_and_reap_on_cancellation() {
    let (_dir, request) = fixture("tool");
    assert!(run_text(request, Arc::new(AtomicBool::new(false)))
        .unwrap_err()
        .contains("attempted to use tools"));
    let (_dir, request) = fixture("cancel");
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    let task = thread::spawn(move || run_text(request, flag));
    thread::sleep(Duration::from_millis(150));
    cancel.store(true, Ordering::Relaxed);
    assert!(task.join().unwrap().unwrap_err().contains("Stopped"));
}

/// Claude Code leaves its task tools out when nobody names them.
#[test]
fn claude_is_started_with_its_task_tools() {
    for (access, flag) in [
        (AccessMode::Supervised, "--allowedTools"),
        (AccessMode::ReadOnly, "--tools"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("claude");
        std::fs::write(&path, "#!/bin/sh\nprintf '%s\\n' \"$@\" > arguments\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        let request = Request {
            kind: Kind::Claude,
            binary: path,
            cwd: dir.path().into(),
            prompt: "Hello".into(),
            provider_id: None,
            model: None,
            settings: Settings {
                access,
                hstack_dir: (access == AccessMode::Supervised)
                    .then(|| dir.path().join("my guides")),
                ..Default::default()
            },
        };
        let _ = run_with_controls(request, Arc::new(AtomicBool::new(false)), None, |_| Ok(()));
        let arguments = std::fs::read_to_string(dir.path().join("arguments")).unwrap();
        let mut args = arguments.lines();
        if access == AccessMode::Supervised {
            assert!(args.any(|arg| arg == "--add-dir"));
            assert_eq!(args.next(), dir.path().join("my guides").to_str());
        } else {
            assert!(!args.any(|arg| arg == "--add-dir"));
        }
        let mut arguments = arguments.lines().skip_while(|line| *line != flag);
        assert!(arguments.nth(1).unwrap().contains(tasks::CLAUDE_TASK_TOOLS));
    }
}

#[test]
fn claude_and_codex_are_started_with_the_hyprcode_tools() {
    let server = crate::visual_bridge::Server::start(90_517).unwrap();
    for (kind, setting, allowed) in [
        (Kind::Claude, "{\"mcpServers\":{\"hyprcode\":", true),
        (Kind::Codex, "mcp_servers.hyprcode.command=", false),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("agent");
        std::fs::write(&path, "#!/bin/sh\nprintf '%s\\n' \"$@\" > arguments\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        let request = Request {
            kind,
            binary: path,
            cwd: dir.path().into(),
            prompt: "Hello".into(),
            provider_id: None,
            model: None,
            settings: Settings {
                environment: server.environment(std::path::Path::new("/test/app")),
                ..Default::default()
            },
        };
        let _ = run_with_controls(request, Arc::new(AtomicBool::new(false)), None, |_| Ok(()));
        let arguments = std::fs::read_to_string(dir.path().join("arguments")).unwrap();
        assert!(arguments.contains(setting), "{arguments}");
        assert_eq!(arguments.contains("mcp__hyprcode"), allowed);
        assert!(!arguments.contains(crate::toolbox::OLD_SERVER));
    }
}
