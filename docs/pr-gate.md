# PR gate

Every pull request passes the same gate. Whatever a machine can check runs from `gate.toml` and shows red on the PR when it fails. The rest is review rules, applied in the same order every time.

The gate is `kitchen/gate.py` in `kuma-djt/agent-skills`, run at the commit `ci/kitchen.sh` pins, by the `pr-gate` job on every pull request.

## Hard stops

However green the checks, these wait for Dugan to merge by hand.

| Hard stop | Found by |
|---|---|
| A dependency | `gate.toml`, by manifest and lock file |
| Anything that sends or controls (Roost is display only) | `gate.toml`: `src/serve.rs`, and any line that starts a program or opens a serial port; the rest by review |
| Any network use off the node | `gate.toml`: `src/serve.rs`, and any line in `src/` or `ui/` that names a socket, an address or a request |
| How Roost reads Pidgin | `gate.toml`: `src/read.rs` and `tests/pidgin/` |
| The gate itself | `gate.toml`: `gate.toml`, `ci/kitchen.sh` and the workflows |
| The rules or the intent | Always, by the gate |
| The look: everything a user sees | `gate.toml` `[look]`: everything in `ui/`, and the usual file types elsewhere |

## Writing the PR body

```markdown
## Claims
- What the change does. Anchor: `a_test_name` or `a CI job` or `a/committed/file`

## Not anchored yet
- A claim with no check yet.
```

An anchor counts only if it checks against something outside the code: a published schema, a spec's own test vectors, a real server, values worked out by hand. A golden the code wrote for itself proves stability, not correctness.

## Review rules (what CI cannot see)

1. Read every PR comment and review, bot findings first, before reading the diff.
2. Code is written simple from the start: no duplicate helper, no path nothing reaches, no layer with one caller.
3. When a change was promised for review, post the diff and wait for a go before pushing.

## Ledger of misses

When a review misses something, add a row and close it with a check. Prefer a test or a CI step.

| Date | Miss | Now held by |
|---|---|---|
| 2026-12-23 | Show my view saved the old map middle while a half-typed node position was on screen (found by Codex, PR 2) | Not held yet: the fix was checked by hand in a browser, and nothing in CI drives the page |
| 2026-12-23 | Every map tile ever shown stayed in memory (found by Codex, PR 4) | `tests/map.test.mjs`: "a map that keeps moving holds a bounded number of tiles" |
| 2026-12-23 | Rivers were filled in as if they were lakes, leaving wedges of water inland; the pictures were all of Oahu, which hardly has any (found while building the page that cuts map files) | `tests/map.test.mjs`: "a river's line is not filled in as if it were a lake" |
| 2026-12-23 | When one part of a map file could not be fetched, the other parts carried on and wrote their progress over the error (found by Codex, PR 8) | `tests/cut.test.mjs`: "once part of a cut fails, no more is asked for and no progress is shown" |
| 2026-12-23 | Stop did nothing once the last part of a map file had come, and the file was saved anyway (found by Codex, PR 8) | `ci/get_map_check.py`: "Stop works even once every part of the map has come" |
| 2026-12-23 | A direction or distance was drawn from where its sensor is now, not from where it was when it reported (found by Codex, PR 10) | `tests/view.rs`: "a_detection_stays_where_its_sensor_was_when_the_sensor_moves" |
| 2026-12-23 | "How far out" offered only distances too short to show what a sensor had detected (found by Codex, PR 10) | `tests/view.rs`: "a_view_says_how_far_its_detections_go_even_past_its_reach"; the choices themselves were checked by hand in a browser |
| 2026-12-23 | A frozen Roost left the page showing every track as just heard (found by freezing it) | `ci/page_check.py`: "when Roost freezes the page says so, and shows nothing as live" |
| 2026-12-23 | The notice that there is no street map covered a track on the Pi's screen (found by using it at that size) | `ci/page_check.py`: "the page says there is no street map, and hides no track with it" |
| 2026-12-23 | Tracks silent for hours kept the map zoomed out until the live ones ran together (found by a made-up long watch) | `tests/view.rs`: "a_map_that_fits_everything_is_not_stretched_by_a_faded_track" |
| 2026-12-23 | A sensor that had gone silent kept the map from holding the faded tracks once nothing was heard (found by Codex, PR 12) | `tests/view.rs`: "a_silent_sensor_does_not_keep_the_map_from_holding_faded_tracks" |
| 2026-12-23 | The download held instructions for a map page it did not include (found by Codex, PR 13) | `.github/workflows/release.yml`: "Its page makes a street map file, as docs/maps.md says" |
| 2026-12-26 | A mouse press on the map or the sentence was lost while a feed was busy: 0 of 10 landed (found by going through every screen) | `ci/page_check.py`: "a press on a track lands while its feed is busy" |
| 2026-12-26 | With nothing in the middle of the map, every distance offered said it held every track (found by going through every screen) | `ci/page_check.py`: "with nothing in the middle of the map, how many tracks are within a distance is not made up" |
| 2026-12-26 | On the Pi's screen the reasons for rejected messages opened past their title, and the boxes to type a position opened behind a bar (found by going through every screen) | `ci/page_check.py`: "the reasons for what was rejected open at the top, with their title and Close in view" and "choosing to type a position shows both boxes and how to fill them in" |
