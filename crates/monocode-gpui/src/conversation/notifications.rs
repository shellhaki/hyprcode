//! Read-only notification snapshots and request-specific approval actions.

use super::*;
use crate::notifications::approvals::{InputKind, PendingInput};

impl Conversation {
    pub(crate) fn notification_was_cancelled(&self) -> bool {
        self.notification_cancelled
    }
    pub(crate) fn pending_notification_inputs(&self, cx: &gpui::App) -> Vec<PendingInput> {
        self.approvals
            .iter()
            .map(|approval| PendingInput {
                request_id: approval.id.clone(),
                kind: InputKind::Approval,
                label: approval.title.clone(),
                detail: Some(request_detail(&approval.detail).0),
            })
            .chain(self.questions.iter().map(|(card, _)| {
                let question = card.read(cx);
                PendingInput {
                    request_id: question.id().to_owned(),
                    kind: InputKind::Question,
                    detail: None,
                    label: question.notification_label().to_owned(),
                }
            }))
            .collect()
    }

    /// The host also checks the active tab and pane before suppressing a notice.
    pub(crate) fn composer_focused(&self, window: &Window, cx: &gpui::App) -> bool {
        self.input.focus_handle(cx).is_focused(window)
    }

    pub(crate) fn notification_reply_body(&self, cx: &gpui::App) -> String {
        self.transcript.read(cx).notification_reply_body()
    }

    /// Resolve the exact approval represented by the card, even if a newer
    /// request arrived or an older one was resolved while the card was visible.
    /// Questions must open their answer form; they cannot be approved generically.
    pub(crate) fn decide_notification_request(
        &mut self,
        request_id: &str,
        decision: Decision,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(index) = self
            .approvals
            .iter()
            .position(|approval| approval.id == request_id)
        else {
            return false;
        };
        if !matches!(
            decision,
            Decision::Allow | Decision::Session | Decision::Deny
        ) || (matches!(decision, Decision::Session) && !self.approvals[index].can_remember)
        {
            return false;
        }
        if !route_approval(
            request_id,
            decision,
            self.controls.as_ref(),
            |id, decision| monocode_core::visual_bridge::answer(self.summary.id, id, decision),
        ) {
            self.status = "The provider is no longer waiting for this approval".into();
            cx.notify();
            return false;
        }
        self.approvals.remove(index);
        self.status = if !self.approvals.is_empty() {
            "Waiting for approval"
        } else if !self.questions.is_empty() {
            "Waiting for your answer"
        } else {
            "Working…"
        }
        .into();
        // Request-level observers need an update even if another request remains.
        cx.emit(SessionChanged);
        cx.notify();
        true
    }
}

fn route_approval(
    id: &str,
    decision: Decision,
    controls: Option<&std::sync::mpsc::Sender<Control>>,
    tool: impl FnOnce(&str, Decision) -> bool,
) -> bool {
    if id.starts_with("tool:") {
        return tool(id, decision);
    }
    controls.is_some_and(|sender| {
        sender
            .send(Control {
                id: id.strip_prefix("agent:").unwrap_or(id).into(),
                decision,
            })
            .is_ok()
    })
}

#[test]
fn tool_and_agent_approvals_never_cross_channels() {
    let (send, receive) = std::sync::mpsc::channel();
    for raw in ["normal", "tool:one", "agent:tool:one"] {
        let id = crate::runtime::agent_approval_id(raw.into());
        assert!(route_approval(
            &id,
            Decision::Allow,
            Some(&send),
            |_, _| panic!()
        ));
        let control = receive.try_recv().unwrap();
        assert_eq!(control.id, raw);
        assert!(matches!(control.decision, Decision::Allow));
    }
    for accepted in [true, false] {
        assert_eq!(
            route_approval("tool:one", Decision::Deny, Some(&send), |id, decision| {
                assert_eq!(id, "tool:one");
                assert!(matches!(decision, Decision::Deny));
                accepted
            }),
            accepted
        );
        assert!(receive.try_recv().is_err());
    }
}
