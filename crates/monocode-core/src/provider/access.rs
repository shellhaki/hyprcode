use super::*;

static SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

impl Protocol {
    pub(super) fn change_access(
        &mut self,
        mode: AccessMode,
        reply: async_channel::Sender<AccessResult>,
        stdin: &mut impl Write,
    ) {
        let settings = &self.request.settings;
        if reply.is_closed()
            || settings.plan
            || settings.orchestrator
            || settings.mono.is_some()
            || settings.text_only
            || self.done
        {
            let _ = reply.try_send(AccessResult::NextTurn);
            return;
        }
        let launch = settings.access;
        if let Some(access) = &settings.turn_access {
            // The picker may already have made a newer choice while we were reading output.
            if access.get() != mode {
                let _ = reply.try_send(AccessResult::NextTurn);
                return;
            }
        } else {
            self.request.settings.access = mode;
        }
        let id = format!("native-access-{}", SEQUENCE.fetch_add(1, Ordering::Relaxed));
        let request = match self.request.kind {
            Kind::Claude if self.claude_prompt_sent && launch != AccessMode::ReadOnly => Some(
                json!({"type":"control_request","request_id":id,"request":{"subtype":"set_permission_mode","mode":mode.claude()}}),
            ),
            kind if kind.is_acp() => self.acp_access_request(&id, mode),
            _ => None,
        };
        if let Some(request) = request {
            self.access_sent = true;
            if write_json(stdin, request).is_ok() {
                self.access_replies.retain(|_, (_, tx)| !tx.is_closed());
                self.access_replies.insert(id, (mode, reply));
                return;
            }
        }
        let _ = reply.try_send(AccessResult::NextTurn);
    }

    pub(super) fn access_response(&mut self, frame: &Value) -> bool {
        let (id, success) =
            if self.request.kind == Kind::Claude && frame["type"] == "control_response" {
                let response = &frame["response"];
                (
                    response["request_id"].as_str(),
                    response["subtype"] == "success",
                )
            } else if self.request.kind.is_acp() && frame.get("method").is_none() {
                (
                    frame["id"].as_str(),
                    frame["result"].is_object() && frame["error"].is_null(),
                )
            } else {
                return false;
            };
        let Some(id) = id.filter(|id| id.starts_with("native-access-")) else {
            return false;
        };
        if let Some((mode, reply)) = self.access_replies.remove(id) {
            let payload = &frame["response"]["response"];
            let success = success
                && (self.request.kind != Kind::Claude
                    || payload.is_null()
                    || payload.as_object().is_some_and(|v| v.is_empty())
                    || payload["mode"] == mode.claude());
            let _ = reply.try_send(if success {
                AccessResult::Applied
            } else {
                AccessResult::NextTurn
            });
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::tests::protocol;
    use AccessMode::*;

    #[test]
    fn live_access_changes_new_permissions_and_preserves_waiting_requests() {
        for kind in [Kind::Claude, Kind::Codex, Kind::Pi, Kind::Omp] {
            let mut p = protocol(kind);
            p.claude_prompt_sent = kind == Kind::Claude;
            p.request.settings.access = FullAccess;
            let host = p.request.settings.begin_access();
            for (i, mode) in [FullAccess, Supervised, ReadOnly, FullAccess]
                .into_iter()
                .enumerate()
            {
                let mut out = Vec::new();
                if i != 0 {
                    host.set(mode);
                    let (tx, rx) = async_channel::bounded(1);
                    p.respond(
                        Control {
                            id: String::new(),
                            decision: Decision::Access(mode, tx),
                        },
                        &mut out,
                    )
                    .unwrap();
                    if kind == Kind::Claude {
                        let frame: Value = serde_json::from_slice(&out).unwrap();
                        assert_eq!(
                            frame["request"],
                            json!({"subtype":"set_permission_mode","mode":mode.claude()})
                        );
                        assert!(rx.is_empty());
                        out.clear();
                        p.frame(json!({"type":"control_response","response":{"request_id":frame["request_id"],"subtype":"success","response":{"mode":mode.claude()}}}), &mut out).unwrap();
                        assert_eq!(rx.try_recv(), Ok(AccessResult::Applied));
                    } else {
                        assert_eq!(rx.try_recv(), Ok(AccessResult::NextTurn));
                    }
                    assert!(out.is_empty());
                }
                let frame = match kind {
                    Kind::Claude => {
                        json!({"type":"control_request","request_id":i,"request":{"subtype":"can_use_tool","tool_name":"Write","input":{}}})
                    }
                    Kind::Codex => {
                        json!({"id":i+10,"method":"item/commandExecution/requestApproval","params":{"command":"cargo build"}})
                    }
                    _ => {
                        json!({"type":"extension_ui_request","id":i,"method":"confirm","title":"Continue?"})
                    }
                };
                let events = p.frame(frame, &mut out).unwrap();
                if kind.is_pi() || mode == Supervised {
                    assert!(events.iter().any(|e| matches!(e, Event::Approval(_))));
                    assert!(out.is_empty());
                } else {
                    let response: Value = serde_json::from_slice(&out).unwrap();
                    if kind == Kind::Claude {
                        assert_eq!(
                            response["response"]["response"]["behavior"],
                            if mode == ReadOnly { "deny" } else { "allow" }
                        );
                    } else {
                        assert_eq!(
                            response["result"]["decision"],
                            if mode == ReadOnly {
                                "decline"
                            } else {
                                "accept"
                            }
                        );
                    }
                }
                assert!(!p.done);
            }
            assert_eq!(p.approvals.len(), if kind.is_pi() { 4 } else { 1 });
        }
    }

    #[test]
    fn live_access_rejection_and_different_effective_mode_are_not_success() {
        let mut p = protocol(Kind::Claude);
        p.claude_prompt_sent = true;
        p.request.settings.access = FullAccess;
        let host = p.request.settings.begin_access();
        host.set(Supervised);
        for subtype in ["error", "success"] {
            let mut out = Vec::new();
            let (tx, rx) = async_channel::bounded(1);
            p.change_access(Supervised, tx, &mut out);
            let request: Value = serde_json::from_slice(&out).unwrap();
            p.frame(json!({"type":"control_response","response":{"request_id":request["request_id"],"subtype":subtype,"response":{"mode":"bypassPermissions"}}}), &mut out).unwrap();
            assert_eq!(rx.try_recv(), Ok(AccessResult::NextTurn));
            assert!(!p.done);
        }
    }
}
