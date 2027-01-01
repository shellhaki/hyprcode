# Issue 2 chat file links

Open a named file from chat without changing existing editor tabs or saved data.

## How it works today
RenderCache::get binds links with resolve_file_links before open_link dispatches OpenPath. TranscriptView already has the execution directory, tool rows, sent files and a link menu.

## Design
Keep chat targets intact. On click, check the literal path, recent chat paths and a bounded project walk in a background task. Cancel superseded work. Use remote stat and listing where available.

## Steps
1. hypr-core in files/chat_links.rs, files/index.rs and files.rs. Test ignored files, boundaries, cancellation and duplicate suffixes with temporary projects.
2. hypr-gpui in transcript/links.rs and file_editor.rs. Check the menu, missing notice and location through transcript tests.
3. hypr-gpui in markdown.rs, transcript.rs and transcript/tasks.rs. Route chips, links and tables through their own view. Verify offline and record the fix in the changelog.
