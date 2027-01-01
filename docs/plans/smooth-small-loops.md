# Smooth small loops

Keep working indicators and the composer runner moving evenly without extra chat layout.

## Current behavior

pulse::request_inner starts an 84 ms timer. elapsed rounds down to its ticks.
Runner::render calls runnerFrame once per tick and copies the resulting sprite.

## Steps

1. Use hypr-gpui in shell/lanes.rs to measure a working strip with a cached transcript and runner using GPUI frame counters.
2. Use hypr-gpui in pulse.rs to batch paint notifications on display callbacks. Test elapsed time, window limits, stream pacing and release. Remove obsolete rate arguments at callers.
3. Use hypr-gpui in composer_runner.rs to sample fixed physics steps and interpolate cached art. Test turns, resizing and exit.
4. Use hypr-verify to compare the same one-second sample, run focused tests and check formatting and lints. Record the user-visible change in CHANGELOG.md.
