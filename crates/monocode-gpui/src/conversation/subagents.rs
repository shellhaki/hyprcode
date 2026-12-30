//! The subagents an agent started in its current turn, for the Lanes branches.
use super::*;
use monocode_core::tool::{ToolState, tasks::AgentRun};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Subagent {
    id: String,
    /// The provider's own description, which also names a background task.
    brief: String,
    pub title: String,
    pub state: ToolState,
    /// Tools it has used so far.
    pub steps: usize,
    pub doing: Option<String>,
}
impl Subagent {
    pub(crate) fn new(id: &str, run: &AgentRun, state: &ToolState) -> Self {
        let tools = || run.steps.iter().filter(|step| step.kind == "tool");
        Self {
            id: id.into(),
            brief: run.brief.clone(),
            title: run.display_name(),
            state: state.clone(),
            steps: tools().count(),
            doing: tools().next_back().map(|step| step.text.clone()),
        }
    }
}

/// Updates the subagents already listed and adds the new ones at the end.
fn merge(list: &mut Vec<Subagent>, changed: Vec<Subagent>) {
    for agent in changed {
        match list.iter_mut().find(|old| old.id == agent.id) {
            Some(old) => *old = agent,
            None => list.push(agent),
        }
    }
}

impl Conversation {
    pub(super) fn merge_subagents(&mut self, changed: Vec<Subagent>) {
        merge(&mut self.subagents, changed);
    }

    pub(crate) fn subagents(&self) -> Vec<Subagent> {
        let mut list = self.subagents.clone();
        // A subagent sent to the background answers its call at once, but works on.
        for task in self.background.tasks.iter().filter(|task| task.agent) {
            match list.iter_mut().find(|a| a.brief == task.description) {
                Some(agent) => agent.state = ToolState::Running,
                None => list.push(Subagent {
                    id: task.id.clone(),
                    brief: task.description.clone(),
                    title: task.description.clone(),
                    state: ToolState::Running,
                    steps: 0,
                    doing: None,
                }),
            }
        }
        list
    }

    /// Puts the chat mid-turn with these subagents.
    #[cfg(test)]
    pub(crate) fn work_with_subagents(
        &mut self,
        agents: &[(&str, ToolState, usize)],
        cx: &mut Context<Self>,
    ) {
        self.busy = true;
        self.merge_subagents(
            agents
                .iter()
                .map(|(title, state, steps)| Subagent {
                    id: (*title).into(),
                    brief: (*title).into(),
                    title: (*title).into(),
                    state: state.clone(),
                    steps: *steps,
                    doing: None,
                })
                .collect(),
        );
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use monocode_core::tool::tasks::AgentStep;

    #[test]
    fn a_later_event_updates_the_same_subagent() {
        let mut run = AgentRun {
            brief: "Explore auth".into(),
            ..Default::default()
        };
        let mut list = Vec::new();
        merge(
            &mut list,
            vec![Subagent::new("1", &run, &ToolState::Running)],
        );
        run.steps = ["prose", "tool", "tool"]
            .map(|kind| AgentStep {
                kind: kind.into(),
                text: format!("a {kind}"),
                ..Default::default()
            })
            .to_vec();
        merge(
            &mut list,
            vec![Subagent::new("1", &run, &ToolState::Completed)],
        );
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].title, "Explore auth");
        assert_eq!((list[0].steps, &list[0].state), (2, &ToolState::Completed));
        assert_eq!(list[0].doing.as_deref(), Some("a tool"));
    }
}
