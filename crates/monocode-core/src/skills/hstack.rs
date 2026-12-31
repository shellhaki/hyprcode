use std::{
    fs, io,
    path::{Path, PathBuf},
};

const VERSION: &str = "0.3.0";
const FILES: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/hstack.rs"));

pub struct Guides {
    pub start: PathBuf,
    pub directory: PathBuf,
}

pub fn resolve(cwd: &str, provider: &str) -> Result<Guides, String> {
    let home = crate::scm::shell::dirs_home().map(PathBuf::from);
    if let Some(root) = installed(&super::expand_home(cwd), home.as_deref(), provider) {
        return Ok(Guides {
            start: root.join("hstack/SKILL.md"),
            directory: root.join("hstack"),
        });
    }
    let parent = crate::app_data::directory().join("hstack");
    crate::app_data::refuse_monocode(&parent)?;
    let directory = unpack(&parent, FILES).map_err(|e| {
        format!("Cannot prepare hstack. Check the HyprCode data folder or turn hstack off in Skills. {e}")
    })?;
    Ok(Guides {
        start: directory.join("hstack/SKILL.md"),
        directory,
    })
}

fn installed(project: &Path, home: Option<&Path>, provider: &str) -> Option<PathBuf> {
    let mut roots = Vec::new();
    super::skill_roots(project, home, |root, _, source| {
        if source == "agents" || source == provider {
            roots.push(root);
        }
    });
    let has_start = |root: &PathBuf| root.join("hstack/SKILL.md").is_file();
    if let Some(root) = roots.into_iter().find(has_start) {
        return Some(root);
    }
    let mut roots = Vec::new();
    if provider == "codex" {
        if let Some(dir) = std::env::var_os("CODEX_HOME")
            .map(PathBuf::from)
            .or_else(|| home.map(|p| p.join(".codex")))
        {
            roots.extend([dir.join("skills"), dir.join("skills/.system")]);
        }
    } else if let ("claude", Some(home)) = (provider, home) {
        roots.extend(
            super::claude_plugin_skill_roots(home, project)
                .into_iter()
                .map(|(root, _, _)| root),
        );
    }
    roots.into_iter().find(has_start)
}

fn unpack(parent: &Path, files: &[(&str, &str)]) -> io::Result<PathBuf> {
    let dest = parent.join(VERSION);
    if parent.is_symlink() || dest.is_symlink() {
        return Err(io::Error::other("The hstack folder is a symbolic link."));
    }
    let complete = || dest.join(".complete").is_file() && dest.join("hstack/SKILL.md").is_file();
    if complete() {
        return Ok(dest);
    }
    fs::create_dir_all(parent)?;
    let staging = tempfile::tempdir_in(parent)?;
    for (name, body) in files {
        let path = staging.path().join(name);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(&path, body)?;
        #[cfg(unix)]
        if name.ends_with(".sh") || name.ends_with(".py") {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
        }
    }
    fs::write(staging.path().join(".complete"), VERSION)?;
    // Another chat may publish its complete copy first.
    match fs::rename(staging.path(), &dest) {
        Err(error) if !complete() => return Err(error),
        _ => {}
    }
    Ok(dest)
}

fn guide_name(path: &str) -> Option<String> {
    let mut parts = Vec::new();
    for part in path.split(['/', '\\']) {
        match part {
            "" | "." => continue,
            ".." => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    let file = parts.pop()?;
    let folder = *parts.last()?;
    let is_skill = |s: &str| s == "hstack" || s.starts_with("hstack-");
    let relative = file == "SKILL.md"
        && !path.starts_with(['/', '\\'])
        && !path.split(['/', '\\']).any(|part| part == "..")
        && is_skill(parts.first()?);
    let installed = parts.iter().enumerate().any(|(i, part)| {
        is_skill(part)
            && (parts[..i].contains(&"skills") || parts[..i].ends_with(&["hstack", VERSION]))
    });
    if !relative && !installed {
        return None;
    }
    let name = match file {
        "SKILL.md" => folder.strip_prefix("hstack-").unwrap_or(folder),
        "NOTICE.md" | "LICENSE.md" => return None,
        _ => file.strip_suffix(".md")?,
    };
    display_name(name)
}

fn display_name(name: &str) -> Option<String> {
    let name = name.to_lowercase().replace(['-', '_'], " ");
    match name.as_str() {
        "" => None,
        "a11y" => Some("accessibility".into()),
        "testing" => Some("tests".into()),
        _ => Some(name),
    }
}

fn router_guides(command: &str, output: &str) -> Option<Vec<String>> {
    // Only inspect the invocation line, never the summary in a here-document.
    let line = command.lines().next()?;
    if line.len() > 4000 {
        return None;
    }
    let (prefix, stage) = match line.rsplit_once(['|', ';', '&']) {
        Some((prefix, stage)) => (shlex::split(prefix.trim_end_matches('&'))?, stage),
        None => (Vec::new(), line),
    };
    let args = shlex::split(stage.split("<<").next()?)?;
    let [python, script, options @ ..] = args.as_slice() else {
        return None;
    };
    let local = matches!(prefix.as_slice(), [cd, dir] if cd == "cd" && Path::new(dir).ends_with("hstack"))
        && matches!(script.as_str(), "route.py" | "./route.py");
    if python.rsplit('/').next()? != "python3"
        || !(local || Path::new(script).ends_with("hstack/route.py"))
    {
        return None;
    }
    let mut names = Vec::new();
    let mut read = false;
    let mut options = options.iter();
    while let Some(arg) = options.next() {
        let key = match arg.as_str() {
            "--compact" | "--why" => continue,
            "--read" => {
                read = true;
                continue;
            }
            "--guide" => options.next()?.as_str(),
            arg => arg.strip_prefix("--guide=")?,
        };
        let key = key.trim_start_matches(['/', '$']);
        if !key
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return None;
        }
        let name = display_name(key.strip_prefix("hstack-").unwrap_or(key))?;
        if !names.contains(&name) {
            names.push(name);
        }
    }
    if read && names.is_empty() {
        names.extend(
            output
                .lines()
                .filter(|line| {
                    (line.starts_with('/') || line.get(1..3) == Some(":\\"))
                        && (line.ends_with("/SKILL.md") || line.ends_with(r"\SKILL.md"))
                })
                .filter_map(guide_name),
        );
    }
    Some(names)
}

pub fn guide_names(call: &crate::tool::ToolCall) -> Vec<String> {
    use crate::tool::ToolState;
    if matches!(call.state, ToolState::Failed | ToolState::Cancelled)
        || !call.input.contains("hstack") && call.display.is_none()
    {
        return vec![];
    }
    let shown = call.presentation();
    if matches!(shown.action.as_str(), "Read" | "read_file" | "readFile") {
        if let Some(name) = shown.file_path.as_deref().and_then(guide_name) {
            return vec![name];
        }
    } else if shown.action != "Run" {
        return vec![];
    }
    if let Some(names) = shown
        .command
        .as_deref()
        .filter(|command| command.contains("route.py"))
        .and_then(|command| router_guides(command, &call.output))
    {
        return names;
    }
    if !shown.steps.is_empty() {
        return shown
            .steps
            .iter()
            .filter(|step| step.action == "Read")
            .filter_map(|step| guide_name(step.file_path.as_deref()?))
            .collect();
    }
    let Some(command) = shown.command else {
        return vec![];
    };
    if command.len() > 4000 || command.contains([';', '|', '&', '>', '<', '\n', '`', '$']) {
        return vec![];
    }
    let command = if command.contains(":\\") {
        command.replace('\\', "/")
    } else {
        command
    };
    let Some(args) = shlex::split(&command) else {
        return vec![];
    };
    match args.first().map(String::as_str) {
        Some("cat" | "bat" | "Get-Content" | "gc" | "type") => {
            args.iter().skip(1).filter_map(|p| guide_name(p)).collect()
        }
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn router_reads_only_selected_guides() {
        let mut call = crate::tool::ToolCall::new("1", "Bash");
        for (command, expected) in [
            ("cd '/some dir'; python3 'my skills/hstack/route.py' --guide /hstack-testing --guide=a11y", vec!["tests", "accessibility"]),
            ("printf 'rust' | python3 /skills/hstack/route.py --compact --read", vec!["security", "tests"]),
            ("python3 /skills/hstack/route.py --read <<'EOF'\nrust\nEOF", vec!["security", "tests"]),
            ("cat <<EOF | python3 /skills/hstack/route.py --compact --read\nrust\nEOF", vec!["security", "tests"]),
            ("cd '/my skills/hstack'; python3 ./route.py --guide '$hstack-a11y'", vec!["accessibility"]),
            ("echo 'python3 /skills/hstack/route.py --guide testing'", vec![]),
            ("python3 /skills/hstack/route.py --compact", vec![]),
            ("python3 /skills/hstack/route.py --read", vec!["security", "tests"]),
        ] {
            call.input = serde_json::json!({"command":command}).to_string();
            call.output = "Revisit by phase: rust\n/skills/hstack/engineering/security/SKILL.md\nSee /skills/hstack-ui/SKILL.md\n/skills/hstack/engineering/testing/SKILL.md\n".into();
            assert_eq!(guide_names(&call), expected, "{command}");
        }
        call.state = crate::tool::ToolState::Failed;
        assert!(guide_names(&call).is_empty());
        call.input = r#"{"command":"python3 /skills/hstack/route.py --guide testing"}"#.into();
        assert!(guide_names(&call).is_empty());
    }

    #[test]
    fn project_files_are_not_guides() {
        for path in [
            "hstack-hq/README.md",
            "hstack/docs/x.md",
            "/project/hstack-testing/SKILL.md",
            "/project/hstack/docs/x.md",
            "/skills-other/hstack/ui.md",
        ] {
            assert_eq!(guide_name(path), None, "{path}");
        }
        assert_eq!(
            guide_name("hstack-testing/SKILL.md").as_deref(),
            Some("tests")
        );
    }

    #[test]
    fn guide_paths_and_real_reads_only() {
        assert_eq!(
            guide_name("/data/hstack/0.3.0/hstack/engineering/security/SKILL.md").as_deref(),
            Some("security")
        );
        assert_eq!(
            guide_name(r"C:\me\.agents\skills\hstack-a11y\SKILL.md").as_deref(),
            Some("accessibility")
        );
        assert_eq!(
            guide_name("/home/.claude/skills/hstack/ROUTES.md").as_deref(),
            Some("routes")
        );
        assert_eq!(guide_name("/project/other/SKILL.md"), None);
        assert_eq!(guide_name("/project/hstack/../other/SKILL.md"), None);
        let mut call = crate::tool::ToolCall::new("1", "Bash");
        call.input = r#"{"command":"cat '/some dir/hstack-testing/SKILL.md'"}"#.into();
        assert!(guide_names(&call).is_empty());
        call.input = r#"{"command":"cat '/some dir/skills/hstack-testing/SKILL.md'"}"#.into();
        assert_eq!(guide_names(&call), ["tests"]);
        call.input = serde_json::json!({"command":r"Get-Content C:\skills\hstack-a11y\SKILL.md"})
            .to_string();
        assert_eq!(guide_names(&call), ["accessibility"]);
        call.input = r#"{"command":"echo hstack-testing/SKILL.md"}"#.into();
        assert!(guide_names(&call).is_empty());
        call.name = "Write".into();
        call.input = r#"{"file_path":"hstack-testing/SKILL.md"}"#.into();
        assert!(guide_names(&call).is_empty());
    }
    #[test]
    fn whole_or_absent_and_repeatable() {
        let dir = tempfile::tempdir().unwrap();
        let parent = dir.path();
        assert!(unpack(
            parent,
            &[("hstack/SKILL.md", "start"), ("hstack", "conflict")]
        )
        .is_err());
        assert_eq!(fs::read_dir(parent).unwrap().count(), 0);
        let root = std::thread::scope(|s| {
            let other = s.spawn(|| unpack(parent, FILES).unwrap());
            let root = unpack(parent, FILES).unwrap();
            assert_eq!(root, other.join().unwrap());
            root
        });
        assert_eq!(unpack(parent, FILES).unwrap(), root);
        for (path, body) in FILES {
            assert_eq!(fs::read_to_string(root.join(path)).unwrap(), *body);
        }
        assert!(root.join("hstack/route.py").is_file());
        assert!(root.join("hstack/engineering/security/SKILL.md").is_file());
    }
    #[test]
    fn installed_copy_wins_for_its_agent() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let project = home.join("project");
        let root = home.join(".pi/agent/skills");
        fs::create_dir_all(root.join("hstack")).unwrap();
        fs::write(root.join("hstack/SKILL.md"), "mine").unwrap();
        assert_eq!(installed(&project, Some(home), "pi"), Some(root));
        assert_eq!(installed(&project, Some(home), "cursor"), None);
    }
}
