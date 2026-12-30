---
name: hypr-plan
description: Split a large HyprCode task into small steps a small model can build one by one. Use when a roadmap task says Plan first, or needs more than 5 files.
---

# Plan a big task

Write the plan to `docs/plans/<task-id>-<short-name>.md`. Do not write product code in this step.

## Before planning

1. Use `hypr-map` to find the code that does the nearest existing thing.
2. Read it end to end, from the click or command to the stored data.
3. List what already exists. Reuse it.

## Plan template

```markdown
# <id> <name>

Goal: <one sentence, from the user's side>
Not doing: <what is left out>

## How it works today
<short path through the code, with file and function names you opened>

## Design
<data added, where it lives, who reads it, what happens on failure>
<how old saved data without the new fields still loads>

## Steps
### Step 1: <verb and thing>
Skill: hypr-core
Files: <paths>
Change: <exact types, functions and behaviour>
Test: <test name, input, expected result>
Done when: <something a person can check>
```

## Rules for steps

- One step changes 1 to 3 files and can be finished in one sitting.
- The app compiles and tests pass after every step.
- Order: data and logic in `monocode-core` first, then wiring, then the screen.
- Each step makes sense to someone who reads only that step and the Design section.
- Include failure: offline, cancelled, CLI missing, old data, two at once.

## Check the plan

- Does every file and function named under "How it works today" exist? Run `rg` for each.
- Does every part of the goal have a step, and every step a test?
- Is there a choice only the owner can make? Put it at the top and ask.
