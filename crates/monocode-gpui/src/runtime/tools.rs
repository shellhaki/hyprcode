//! Runs a tool call from the agent. Each tool adds what it shows to the chat.
use monocode_core::{transcript::Transcript, visual_bridge::Call};
use serde_json::{Value, json};

/// The first chat row the call added or changed, and the answer for the agent.
/// The agent gets the answer only after the row is saved.
pub(super) fn run(
    call: &Call,
    transcript: &mut Transcript,
    cwd: &str,
) -> Result<(usize, Value), String> {
    match call.tool.name {
        "visual_show" => {
            let at = transcript.begin("visual");
            transcript.append(&call.input.to_string());
            Ok((
                at,
                json!({"id": call.input["id"], "title": call.input["title"], "saved": true}),
            ))
        }
        "send_file" => send_file(&call.input, transcript, cwd),
        name => Err(format!("HyprCode cannot run {name}")),
    }
}

fn send_file(
    input: &Value,
    transcript: &mut Transcript,
    cwd: &str,
) -> Result<(usize, Value), String> {
    let path = input["path"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("Provide a file path")?;
    let path = std::path::Path::new(cwd).join(path);
    let path = path.to_str().ok_or("Invalid file path")?;
    use monocode_core::toolbox::unsafe_file_char;
    if path.len() > 4096 || path.contains(unsafe_file_char) {
        return Err("Use a path of at most 4096 bytes without control characters".into());
    }
    let mut file = json!({"path":path});
    if let Some(title) = input.get("title") {
        let title = title.as_str().ok_or("Title must be text")?;
        if title.chars().count() > 160 || title.contains(unsafe_file_char) {
            return Err("Use a title of at most 160 characters without control characters".into());
        }
        file["title"] = json!(title);
    }
    // Follow links without opening the target, which could be a pipe.
    let metadata =
        std::fs::metadata(path).map_err(|e| format!("Cannot find or access file: {e}"))?;
    if !metadata.is_file() {
        return Err("Choose a regular file, not a folder or special file".into());
    }
    let at = transcript.begin("agent-file");
    transcript.append(&file.to_string());
    Ok((at, json!({"message":"File card shown in the chat."})))
}

#[cfg(all(test, unix))]
#[test]
fn send_file_checks_metadata_and_keeps_the_requested_name() {
    use std::{fs, os::unix::fs::symlink, process::Command};
    let dir = std::env::temp_dir().join(format!("send-file-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("my file"), "private").unwrap();
    symlink("my file", dir.join("alias")).unwrap();
    symlink(".", dir.join("folder")).unwrap();
    assert!(
        Command::new("mkfifo")
            .arg(dir.join("pipe"))
            .status()
            .unwrap()
            .success()
    );
    let mut chat = Transcript::default();
    let cwd = dir.to_str().unwrap();
    for name in ["my file", "alias"] {
        let (at, reply) =
            send_file(&json!({"path": name, "title":"Report"}), &mut chat, cwd).unwrap();
        assert_eq!(reply["message"], "File card shown in the chat.");
        assert_eq!(chat.rows[at].role, "agent-file");
        assert_eq!(
            chat.rows[at].text,
            json!({"path":dir.join(name),"title":"Report"}).to_string()
        );
    }
    for name in ["", "missing", ".", "folder", "pipe", "/dev/null"] {
        assert!(send_file(&json!({"path":name}), &mut chat, cwd).is_err());
    }
    for bad in [
        "a\nb",
        "a\u{202e}b",
        "\u{200b}",
        "\u{200f}",
        "\u{061c}",
        "\u{2060}",
        "\u{feff}",
        &"a".repeat(4097),
    ] {
        assert!(
            send_file(&json!({"path":bad}), &mut chat, cwd)
                .unwrap_err()
                .contains("4096")
        );
        assert!(send_file(&json!({"path":"alias","title":bad}), &mut chat, cwd).is_err());
    }
    assert_eq!(chat.rows.len(), 2);
    send_file(
        &json!({"path":"alias","title":"گزارش\u{200c}ها 👩‍💻"}),
        &mut chat,
        cwd,
    )
    .unwrap();
    fs::remove_dir_all(dir).unwrap();
}
