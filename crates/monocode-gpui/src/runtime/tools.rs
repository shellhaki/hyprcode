//! Runs a tool call from the agent. Each tool adds what it shows to the chat.
use monocode_core::{transcript::Transcript, visual_bridge::Call};
use serde_json::{Value, json};

/// The first chat row the call added or changed, and the answer for the agent.
/// The agent gets the answer only after the row is saved.
pub(super) fn run(call: &Call, transcript: &mut Transcript) -> Result<(usize, Value), String> {
    match call.tool.name {
        "visual_show" => {
            let at = transcript.begin("visual");
            transcript.append(&call.input.to_string());
            Ok((
                at,
                json!({"id": call.input["id"], "title": call.input["title"], "saved": true}),
            ))
        }
        name => Err(format!("HyprCode cannot run {name}")),
    }
}
