# Issue 1 — Change access during a turn

Keep the next message's choice and show what the running agent has confirmed.
Keep special sessions and existing questions independent.

## How it works today

Conversation::menu_choice saves Settings. The turn clones them and run_turn
passes the snapshot to Server::start_turn and provider::run_with_controls.
Protocol::respond handles outstanding approvals.

## Design

Share only this turn's host policy with the toolbox. Send mode changes on Control
and match acknowledgements independently of prompt IDs. Keep the last confirmed
mode through errors, cancellation and timeouts. Save only the normal Settings
choice so old chats load unchanged and concurrent turns stay independent.

## Steps

1. hypr-core — In agent.rs add transient access state and test isolation and serialization.
2. hypr-provider — In provider.rs, provider/acp.rs and provider/lifecycle.rs route changes and check fake permission frames and replies.
3. hypr-provider — In provider/opencode.rs and provider/opencode/events.rs check session rules and deferred changes.
4. hypr-core — Connect visual_bridge.rs and runtime.rs and check queued permissions.
5. hypr-gpui — In conversation.rs, conversation/mono.rs and runtime/remote.rs show confirmed access and test the next choice even if the agent disappears.
6. hypr-verify — Check docs/providers.md and the changelog against the tested modes.
