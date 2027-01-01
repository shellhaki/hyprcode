//! AgentMarkdown's file-link actions, with browser actions for web links.
use super::*;
use crate::popover::{Menu, MenuAction, MenuEvent, MenuItem, menu_popover};
use gpui::{AnyElement, Entity, Point, Subscription};
use monocode_core::{files, transcript::attachments as manifest};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
pub(super) struct State {
    pub(super) open: Option<OpenMenu>,
    error: Option<String>,
    cancel: Arc<AtomicBool>,
}
pub(super) struct OpenMenu {
    position: Point<Pixels>,
    menu: Entity<Menu>,
    _events: Subscription,
}
enum Target {
    File {
        path: String,
        raw: String,
        base: Option<String>,
    },
    Web(String),
}
impl Target {
    fn resolve(url: &str, base: Option<&str>) -> Option<Self> {
        let lower = url.to_ascii_lowercase();
        if lower.starts_with("https://")
            || lower.starts_with("http://")
            || lower.starts_with("mailto:")
        {
            return Some(Self::Web(url.into()));
        }
        if url.is_empty()
            || url.starts_with(['#', '?'])
            || (url.contains("://") && !url.starts_with("file://"))
        {
            return None;
        }
        let (path, _) = crate::file_editor::file_location(url, base.unwrap_or(""));
        if !Path::new(&path).is_absolute() && !files::remote::is_remote(Path::new(&path)) {
            return None;
        }
        Some(Self::File {
            path,
            raw: url.to_owned(),
            base: base.map(str::to_owned),
        })
    }
    fn items(&self) -> Vec<MenuItem> {
        match self {
            Self::Web(_) => vec![
                MenuAction::new("open-web", "Open Link").into(),
                MenuAction::new("copy-link", "Copy Link Address").into(),
            ],
            Self::File { base, .. } => {
                let reveal = if cfg!(target_os = "macos") {
                    "Reveal in Finder"
                } else if cfg!(target_os = "windows") {
                    "Reveal in File Explorer"
                } else {
                    "Open Containing Folder"
                };
                let mut items = vec![
                    MenuAction::new("open-monocode", "Open in HyprCode").into(),
                    MenuAction::new("open-default", "Open in Default App").into(),
                    MenuAction::new("reveal", reveal).into(),
                    MenuItem::Separator,
                    MenuAction::new("copy-path", "Copy Path").into(),
                ];
                if base.is_some() {
                    items.push(MenuAction::new("copy-relative-path", "Copy Relative Path").into());
                }
                items
            }
        }
    }
}
type Location = Option<(usize, usize)>;

fn chat_target(raw: &str) -> (String, Location) {
    let trim = |c: char| matches!(c, '"' | '\'' | '`' | '“' | '”' | '‘' | '’');
    let raw = raw.trim().trim_end_matches('.').trim_matches(trim);
    let (path, location) = crate::file_editor::split_file_location(raw);
    (
        path.trim_matches(trim).trim_end_matches('.').to_owned(),
        location,
    )
}

fn dispatch_file(path: &str, location: Location, window: &mut Window, cx: &mut gpui::App) {
    let mut literal = path
        .replace('%', "%25")
        .replace('#', "%23")
        .replace(':', "%3A");
    if let Some((line, column)) = location {
        literal.push_str(&format!(":{line}:{column}"));
    }
    window.dispatch_action(Box::new(crate::file_editor::OpenPath(literal)), cx);
}

fn recent_paths(history: Vec<Row>, cancel: &AtomicBool) -> Vec<String> {
    let mut paths = Vec::new();
    for entry in history {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        match entry.role.as_str() {
            manifest::ROLE | "user" => {
                let files = if entry.role == "user" {
                    manifest::legacy_tail(&entry.text).1
                } else {
                    manifest::paths(&entry).unwrap_or_default()
                };
                paths.extend(
                    files
                        .into_iter()
                        .rev()
                        .map(|p| p.to_string_lossy().into_owned()),
                );
            }
            "agent-file" => {
                if let Some(file) = monocode_core::toolbox::SentFile::parse(&entry.text) {
                    paths.push(file.path);
                }
            }
            "tool" => {
                let Ok(call) = serde_json::from_str::<ToolCall>(&entry.text) else {
                    continue;
                };
                if matches!(call.state, ToolState::Failed | ToolState::Cancelled) {
                    continue;
                }
                let shown = call.presentation();
                let input =
                    serde_json::from_str::<serde_json::Value>(&call.input).unwrap_or_default();
                let cwd = ["cwd", "workingDirectory", "working_directory"]
                    .iter()
                    .find_map(|key| {
                        input[key]
                            .as_str()
                            .or_else(|| call.display.as_ref()?[key].as_str())
                    });
                let mut record = |action: &str, path: Option<String>| {
                    if matches!(action, "Read" | "Write" | "Edit")
                        && let Some(path) = path
                    {
                        let path = if let Some(cwd) = cwd
                            && !Path::new(&path).is_absolute()
                            && !path.contains(":/")
                        {
                            files::join_path(cwd, &path)
                        } else {
                            path
                        };
                        paths.push(path);
                    }
                };
                for step in shown.steps.into_iter().rev() {
                    record(step.action, step.file_path);
                }
                record(&shown.action, shown.file_path);
            }
            _ => {}
        }
    }
    paths
}

impl Drop for State {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl TranscriptView {
    fn link_history(&self) -> Vec<Row> {
        self.history_rows()
            .chunk_by(|_, next| !next.first)
            .rev()
            .filter(|rows| match rows[0].role.as_str() {
                "tool" | "agent-file" | manifest::ROLE => true,
                "user" => rows.iter().any(|row| row.text.contains("](<")),
                _ => false,
            })
            .map(|rows| Row {
                text: rows.iter().map(|r| r.text.as_str()).collect(),
                role: rows[0].role.clone(),
                first: true,
                sent_at: None,
            })
            .collect()
    }

    pub(crate) fn open_chat_file(
        &mut self,
        raw: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (name, location) = chat_target(raw);
        self.resolve_chat_file(name, location, window, cx);
    }

    fn resolve_chat_file(
        &mut self,
        name: String,
        location: Location,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(base) = self.file_link_base.clone() else {
            return;
        };
        let label = files::leaf_name(&name);
        let position = window.mouse_position();
        let history =
            if Path::new(&name).is_absolute() || files::remote::is_remote(Path::new(&name)) {
                Vec::new()
            } else {
                self.link_history()
            };
        self.links.cancel.store(true, Ordering::Relaxed);
        self.links.cancel = Arc::default();
        let cancel = self.links.cancel.clone();
        self.links.open = None;
        self.links.error = None;
        cx.notify();
        let token = cancel.clone();
        let root = base.clone();
        let work = cx.background_executor().spawn(async move {
            files::chat_file_matches(&root, &name, || recent_paths(history, &token), &token)
        });
        cx.spawn_in(window, async move |view, cx| {
            let result = work.await;
            let _ = view.update_in(cx, |this, window, cx| {
                if cancel.load(Ordering::Relaxed) || this.file_link_base.as_ref() != Some(&base) {
                    return;
                }
                match result {
                    Err(error) => this.links.error = Some(format!("{label}: {error}")),
                    Ok(paths) if paths.is_empty() => {
                        this.links.error = Some(format!("{label} was moved or deleted"))
                    }
                    Ok(paths) if paths.len() == 1 => dispatch_file(&paths[0], location, window, cx),
                    Ok(paths) => {
                        let items = paths
                            .iter()
                            .map(|path| {
                                let relative = files::display_path(path, Some(&base));
                                MenuAction::new(relative.clone(), relative).into()
                            })
                            .collect();
                        let menu =
                            cx.new(|cx| Menu::new("Choose a file", items, window, cx).width(384.));
                        let events = cx.subscribe_in(
                            &menu,
                            window,
                            move |this, _, event: &MenuEvent, window, cx| {
                                this.links.open = None;
                                if let MenuEvent::Picked(path, _) = event {
                                    let path = files::join_path(&base, path);
                                    this.resolve_chat_file(path, location, window, cx);
                                }
                                cx.notify();
                            },
                        );
                        this.links.open = Some(OpenMenu {
                            position,
                            menu,
                            _events: events,
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn open_link_menu(
        &mut self,
        request: &markdown::LinkMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(target) = Target::resolve(&request.url, self.file_link_base.as_deref()) else {
            return;
        };
        self.links.cancel.store(true, Ordering::Relaxed);
        self.selection.hide_menu();
        self.links.error = None;
        self.links.open = None;
        // Replacing an open menu must restore to the transcript, rather than
        // retaining a focus handle owned by the menu that is being discarded.
        if let Some(focus) = &self.selection_focus {
            window.focus(focus, cx);
        }
        let label = if matches!(&target, Target::File { .. }) {
            "File link actions"
        } else {
            "Link actions"
        };
        let menu = cx.new(|cx| Menu::new(label, target.items(), window, cx));
        let events = cx.subscribe_in(
            &menu,
            window,
            move |this, _, event: &MenuEvent, window, cx| {
                this.links.open = None;
                if let MenuEvent::Picked(id, _) = event {
                    this.run_link_action(id, &target, window, cx);
                }
                cx.notify();
            },
        );
        self.links.open = Some(OpenMenu {
            position: request.position,
            menu,
            _events: events,
        });
        cx.stop_propagation();
        cx.notify();
    }
    fn run_link_action(
        &mut self,
        action: &str,
        target: &Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match (action, target) {
            ("open-web", Target::Web(url)) => cx.open_url(url),
            ("copy-link", Target::Web(url)) => {
                cx.write_to_clipboard(ClipboardItem::new_string(url.clone()))
            }
            ("open-monocode", Target::File { raw, .. }) => {
                self.open_chat_file(raw, window, cx);
            }
            ("copy-path", Target::File { path, .. }) => {
                cx.write_to_clipboard(ClipboardItem::new_string(path.clone()))
            }
            ("copy-relative-path", Target::File { path, base, .. }) => cx.write_to_clipboard(
                ClipboardItem::new_string(files::display_path(path, base.as_deref())),
            ),
            ("open-default" | "reveal", Target::File { path, .. }) => {
                let path = path.clone();
                let external = action == "open-default";
                let work = cx.background_executor().spawn(async move {
                    if external {
                        files::open_path_with_default_app(Path::new(&path))
                    } else {
                        files::reveal_path(Path::new(&path))
                    }
                });
                cx.spawn(async move |this, cx| {
                    if let Err(error) = work.await {
                        let _ = this.update(cx, |this, cx| {
                            let action = if external {
                                "open the file in its default app"
                            } else {
                                "complete the file action"
                            };
                            this.links.error = Some(format!("Could not {action}: {error}"));
                            cx.notify();
                        });
                    }
                })
                .detach();
            }
            _ => {}
        }
    }
    pub(super) fn link_overlays(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .absolute()
            .inset_0()
            .when_some(self.links.open.as_ref(), |d, open| {
                d.child(
                    menu_popover(&open.menu, Anchor::Point(open.position), cx)
                        .allow_outside_press(),
                )
            })
            .when_some(self.links.error.as_ref(), |d, error| {
                d.child(
                    div()
                        .id("transcript-link-error")
                        .role(Role::Alert)
                        .absolute()
                        .bottom(px(16.))
                        .right(px(16.))
                        .max_w(px(384.))
                        .flex()
                        .items_start()
                        .gap_3()
                        .px_3()
                        .py_2()
                        .rounded(px(12.))
                        .border_1()
                        .border_color(content(0.15))
                        .bg(crate::theme::floating_fill())
                        .text_size(px(11.))
                        .text_color(content(0.7))
                        .child(error.clone())
                        .child(
                            div()
                                .id("dismiss-link-error")
                                .role(Role::Button)
                                .aria_label("Dismiss file action error")
                                .flex_shrink_0()
                                .cursor_pointer()
                                .child("Dismiss")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.links.error = None;
                                    cx.notify();
                                })),
                        ),
                )
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[test]
    fn quoted_links_keep_drive_letters_lines_and_columns() {
        for raw in [
            r#""src/file.rs:12"."#,
            "'src/file.rs':12",
            "“src/file.rs”#L12",
        ] {
            assert_eq!(chat_target(raw), ("src/file.rs".into(), Some((12, 1))));
        }
        assert_eq!(
            chat_target(r"C:\repo\src\app.rs:12:4."),
            (r"C:\repo\src\app.rs".into(), Some((12, 4)))
        );
        assert_eq!(
            chat_target("file:///tmp/my%20file.rs#L3"),
            ("/tmp/my file.rs".into(), Some((3, 1)))
        );
    }

    fn row(role: &str, text: String) -> Row {
        Row {
            role: role.into(),
            text,
            first: true,
            sent_at: None,
        }
    }

    #[gpui::test]
    fn collapsed_tools_and_sent_files_keep_chat_order(cx: &mut TestAppContext) {
        let view = cx.new(|_| TranscriptView::new());
        view.update(cx, |view, cx| {
            let tool = |name: &str, dir: &str| {
                let mut call = ToolCall::new(name, name);
                call.state = ToolState::Completed;
                call.input = serde_json::json!({"file_path":"app.rs","cwd":dir}).to_string();
                row("tool", serde_json::to_string(&call).unwrap())
            };
            let sent = std::env::temp_dir().join("sent/app.rs");
            view.fold_work = true;
            view.patch(
                0,
                vec![
                    row("user", "review".into()),
                    row(manifest::ROLE, r#"[{"path":"old/app.rs"}]"#.into()),
                    tool("Read", "src"),
                    tool("Write", "lib"),
                    row("agent-file", serde_json::json!({"path":sent}).to_string()),
                    row("assistant", "Ready".into()),
                ],
                cx,
            );
            let paths = recent_paths(view.link_history(), &AtomicBool::default());
            assert_eq!(
                paths,
                [
                    sent.to_str().unwrap(),
                    "lib/app.rs",
                    "src/app.rs",
                    "old/app.rs"
                ]
            );
        });
    }

    #[gpui::test]
    fn clicks_use_fresh_files_and_never_dispatch_missing_or_ambiguous_paths(
        cx: &mut TestAppContext,
    ) {
        use std::{cell::RefCell, fs, rc::Rc};
        let root = std::env::temp_dir().join(format!("chat-link-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let opened = Rc::new(RefCell::new(Vec::new()));
        let calls = opened.clone();
        cx.update(|cx| {
            cx.set_reduce_motion(true);
            cx.on_action(move |action: &crate::file_editor::OpenPath, _| {
                calls
                    .borrow_mut()
                    .push(crate::file_editor::file_location(&action.0, "/"));
            });
        });
        let (view, cx) = cx.add_window_view(|_, cx| {
            let mut view = TranscriptView::new();
            view.file_link_base = Some(root.to_string_lossy().into_owned());
            view.patch(
                0,
                vec![row(
                    "assistant",
                    "[Open report](report.txt:8)\n\n| File |\n| --- |\n| `report.txt:12:4` |"
                        .into(),
                )],
                cx,
            );
            view
        });
        cx.run_until_parked();
        let click = |cx: &mut gpui::VisualTestContext| {
            let bounds = cx.debug_bounds("markdown-code-chip").unwrap();
            cx.simulate_click(bounds.center(), Default::default());
            cx.run_until_parked();
        };
        click(cx);
        view.update(cx, |view, _| {
            assert_eq!(
                view.links.error.as_deref(),
                Some("report.txt was moved or deleted")
            );
        });
        assert!(opened.borrow().is_empty());
        let file = root.join("notes/report.txt");
        fs::create_dir(root.join("notes")).unwrap();
        fs::write(&file, "fresh").unwrap();
        click(cx);
        let path = file.to_string_lossy().into_owned();
        assert_eq!(*opened.borrow(), [(path.clone(), Some((12, 4)))]);
        let label = cx.debug_bounds("markdown-inline-link").unwrap();
        cx.simulate_click(
            gpui::point(label.left() + px(5.), label.center().y),
            Default::default(),
        );
        cx.run_until_parked();
        assert_eq!(opened.borrow().last(), Some(&(path.clone(), Some((8, 1)))));
        fs::create_dir(root.join("copies")).unwrap();
        fs::write(root.join("copies/report.txt"), "other").unwrap();
        click(cx);
        assert_eq!(opened.borrow().len(), 2);
        let choice = cx.debug_bounds("menu-action-notes/report.txt").unwrap();
        cx.simulate_click(choice.center(), Default::default());
        cx.run_until_parked();
        assert_eq!(opened.borrow().last(), Some(&(path, Some((12, 4)))));
        assert_eq!(opened.borrow().len(), 3);
        fs::remove_dir_all(root).unwrap();
    }
}
