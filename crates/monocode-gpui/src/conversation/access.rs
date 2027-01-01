use super::*;
use monocode_core::agent::{AccessResult, TurnAccess};

pub(super) struct Running {
    mode: AccessMode,
    host: Option<TurnAccess>,
    requested: u64,
    confirmed: u64,
    waiting: bool,
}

impl Running {
    pub(super) fn new(settings: &mut Settings, remote: bool) -> Self {
        let local = !remote
            && !settings.plan
            && !settings.orchestrator
            && settings.mono.is_none()
            && !settings.text_only;
        Self {
            mode: settings.access,
            host: local.then(|| settings.begin_access()),
            requested: 0,
            confirmed: 0,
            waiting: false,
        }
    }

    pub(super) fn notice(&self, choice: AccessMode) -> Option<String> {
        if self.waiting {
            return Some(format!("Requesting {}…", choice.label()));
        }
        if choice == self.mode {
            return None;
        }
        let next = format!("{} from the next message", choice.label());
        Some(if self.mode == AccessMode::FullAccess {
            format!("This agent still has Full access until you stop it or it finishes. {next}")
        } else {
            next
        })
    }
}

impl Conversation {
    pub(super) fn display_access(&self) -> AccessMode {
        self.running_access
            .as_ref()
            .map_or(self.settings.access, |turn| turn.mode)
    }

    pub(super) fn change_access(&mut self, cx: &mut Context<Self>) {
        let Some(turn) = &mut self.running_access else {
            return;
        };
        let Some(host) = &turn.host else { return };
        let mode = self.settings.access;
        host.set(mode);
        self.app_read_only = mode == AccessMode::ReadOnly;
        turn.requested += 1;
        let number = turn.requested;
        let generation = self.submission_generation;
        let (reply, rx) = async_channel::bounded(1);
        let control = Control {
            id: String::new(),
            decision: Decision::Access(mode, reply),
        };
        turn.waiting = self
            .controls
            .as_ref()
            .is_some_and(|tx| tx.send(control).is_ok());
        if !turn.waiting {
            return;
        }
        let timeout = rx.clone();
        cx.spawn(async move |_, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(4))
                .await;
            timeout.close();
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let result = rx.recv().await.unwrap_or(AccessResult::NextTurn);
            let _ = this.update(cx, |this, cx| {
                if this.submission_generation != generation {
                    return;
                }
                let Some(turn) = &mut this.running_access else {
                    return;
                };
                if result == AccessResult::Applied && number > turn.confirmed {
                    turn.mode = mode;
                    turn.confirmed = number;
                }
                if number == turn.requested {
                    turn.waiting = false;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn access_notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let turn = self.running_access.as_ref()?;
        let text = turn.notice(self.settings.access)?;
        Some(
            div()
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .pb_2()
                .text_size(px(12.))
                .text_color(content(0.85))
                .child(div().flex_1().min_w_0().child(text))
                .when(turn.mode == AccessMode::FullAccess, |d| {
                    d.child(
                        tool_pill("stop-full-access", "Stop")
                            .tab_index(0)
                            .child("Stop")
                            .on_click(cx.listener(|this, _, _, cx| this.stop(cx))),
                    )
                })
                .into_any(),
        )
    }
}
