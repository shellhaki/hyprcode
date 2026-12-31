//! The agent's task list, kept in view above the message box while it works.
//! When the work ends the list goes back to its place in the chat.
use super::*;
use crate::transcript::tasks::{MAX_STEPS, step_mark, task_steps};
use gpui::ScrollHandle;
use monocode_core::tool::tasks::{TaskList, TaskStatus};

/// About seven steps. A longer list scrolls, with the current step in view.
const MAX_HEIGHT: f32 = 200.;

#[derive(Default)]
pub(super) struct TaskSteps {
    list: Option<TaskList>,
    folded: bool,
    scroll: ScrollHandle,
}

impl Conversation {
    /// Puts the chat mid-turn with a request waiting. The answer arrives on the
    /// returned channel.
    #[cfg(test)]
    pub(crate) fn wait_for_approval(
        &mut self,
        approval: monocode_core::agent::Approval,
        cx: &mut Context<Self>,
    ) -> std::sync::mpsc::Receiver<monocode_core::agent::Control> {
        let (send, answers) = std::sync::mpsc::channel();
        self.busy = true;
        self.controls = Some(send);
        self.approvals.push_back(approval);
        cx.notify();
        answers
    }

    pub(crate) fn task_list(&self) -> Option<&TaskList> {
        self.task_steps.list.as_ref()
    }

    pub(super) fn set_task_steps(&mut self, list: TaskList, cx: &mut Context<Self>) {
        if let Some(at) = current(&list) {
            self.task_steps.scroll.scroll_to_item(at);
        }
        self.task_steps.list = (!list.items.is_empty()).then_some(list);
        let shown = self.task_steps.list.is_some();
        self.transcript
            .update(cx, |view, _| view.set_steps_on_shelf(shown));
        cx.notify();
    }

    /// Call before the transcript settles, so it draws the list again.
    pub(super) fn clear_task_steps(&mut self, cx: &mut Context<Self>) {
        self.task_steps.list = None;
        self.transcript
            .update(cx, |view, _| view.set_steps_on_shelf(false));
    }

    pub(super) fn task_steps_shelf(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(list) = &self.task_steps.list else {
            return div().into_any_element();
        };
        let folded = self.task_steps.folded;
        let now = current(list).map(|at| &list.items[at]);
        let title = match now.filter(|_| folded) {
            Some(task) => task.text.clone(),
            None if list.explanation.is_empty() => "Tasks".into(),
            None => list.explanation.clone(),
        };
        let header = div()
            .id("task-steps-header")
            .debug_selector(|| "task-steps-header".into())
            .role(Role::Button)
            .tab_index(0)
            .aria_label(format!("Tasks, {}", list.progress()))
            .aria_expanded(!folded)
            .cursor_pointer()
            .flex()
            .items_start()
            .gap(px(10.))
            .line_height(px(20.))
            .on_click(cx.listener(|this, _, _, cx| {
                this.task_steps.folded = !this.task_steps.folded;
                cx.notify();
            }))
            .when_some(now.filter(|_| folded), |d, task| {
                d.child(div().h(px(20.)).flex().items_center().child(step_mark(
                    task.status,
                    MAX_STEPS,
                    !self.needs_approval(),
                )))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(14.))
                    .text_color(content(0.9))
                    .when(folded, |d| d.truncate())
                    .child(title),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_color(content(0.45))
                    .child(list.progress()),
            )
            .child(div().h(px(20.)).flex().items_center().child(icon(
                if folded {
                    "chevron-up"
                } else {
                    "chevron-down-2"
                },
                12.,
            )));
        let steps = div()
            .id("task-steps")
            .debug_selector(|| "task-steps".into())
            .mt(px(6.))
            .max_h(px(MAX_HEIGHT))
            .overflow_y_scroll()
            .track_scroll(&self.task_steps.scroll)
            .children(task_steps(list, !self.needs_approval()));
        composer_shelf::shelf("task-steps-shelf")
            .child(
                composer_shelf::frame(self.classic_layout)
                    .px(px(14.))
                    .py(px(10.))
                    .child(header)
                    .when(!folded, |d| d.child(steps)),
            )
            .into_any_element()
    }
}

/// The step being worked on, or the next one waiting.
fn current(list: &TaskList) -> Option<usize> {
    [TaskStatus::InProgress, TaskStatus::Pending]
        .iter()
        .find_map(|status| list.items.iter().position(|task| task.status == *status))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, VisualTestContext};
    use monocode_core::{store::Store, tool::ToolCall, transcript::Row};
    use std::sync::Mutex;

    fn list() -> TaskList {
        TaskList::from_value(
            &serde_json::json!({"explanation":"Checking both agents.","plan":[
                {"step":"Read","status":"completed"},
                {"step":"Write","status":"in_progress"},
                {"step":"Test","status":"pending"}
            ]}),
        )
        .unwrap()
    }

    #[gpui::test]
    fn steps_stay_above_the_message_box_and_return_to_the_chat_on_stop(cx: &mut TestAppContext) {
        let store = Store::open(Path::new(":memory:")).unwrap();
        let summary = store.create("claude", "/tmp").unwrap();
        let window = cx.update(|cx| {
            input::bind(cx);
            cx.set_reduce_motion(true);
            cx.open_window(Default::default(), |_, cx| {
                cx.new(|cx| {
                    let mut view = Conversation::new(summary, Arc::new(Mutex::new(store)), cx);
                    view.loaded = true;
                    view.summary.has_messages = true;
                    view.busy = true;
                    view.set_task_steps(list(), cx);
                    let mut call = ToolCall::new("tasks:1", "TaskList");
                    call.panel = Some(monocode_core::tool::tasks::Panel::Tasks(list()));
                    let row = |role: &str, text: String| Row {
                        role: role.into(),
                        text,
                        first: true,
                        sent_at: None,
                    };
                    view.transcript.update(cx, |transcript, cx| {
                        transcript.streaming(true, cx);
                        transcript.patch(
                            0,
                            vec![
                                row("user", "Go".into()),
                                row("tool", serde_json::to_string(&call).unwrap()),
                            ],
                            cx,
                        );
                    });
                    view
                })
            })
            .unwrap()
        });
        let visual = &mut VisualTestContext::from_window(window.into(), cx);
        visual.refresh().unwrap();
        assert!(visual.debug_bounds("task-steps").is_some());
        assert!(
            visual.debug_bounds("task-progress-1").is_none(),
            "the list must not show twice"
        );

        let header = visual.debug_bounds("task-steps-header").unwrap();
        visual.simulate_click(header.center(), Default::default());
        visual.refresh().unwrap();
        assert!(visual.debug_bounds("task-steps").is_none());
        assert!(visual.debug_bounds("task-steps-header").is_some());

        window.update(visual, |view, _, cx| view.stop(cx)).unwrap();
        visual.refresh().unwrap();
        assert!(visual.debug_bounds("task-steps-header").is_none());
        assert!(visual.debug_bounds("task-progress-1").is_some());
    }

    #[test]
    fn the_current_step_is_the_active_one_then_the_next_waiting() {
        let mut list = list();
        assert_eq!(current(&list), Some(1));
        list.items[1].status = TaskStatus::Completed;
        assert_eq!(current(&list), Some(2));
        list.items[2].status = TaskStatus::Completed;
        assert_eq!(current(&list), None);
    }
}
