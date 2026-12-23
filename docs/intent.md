# Intent

The north star and the decisions the owner has locked. Only the owner's own words lock a line here; an agent's restatement does not. The `intent-check` skill writes this file. Changing it is always a hard stop.

## North star

Roost is an open source, display-only viewer that sits beside Pidgin on an edge node, so one soldier at one node can build and change their own live map and track list by answering plain questions, with no field rep and no internet. Good looks like a first-time user on a Raspberry Pi getting a useful view in under five minutes, then changing it without help.

Line: ship. State: active.

## How we get there

Guided questions come first, built against recorded Pidgin files. The live feed of Pidgin's full record follows from Pidgin, and a small model on the node only after it is tested on a real Pi.

## Locked decisions

| Date | Decision | Owner's words |
|---|---|---|
| 2026-12-23 | Guided questions before any model | "Guided questions first. Add the small model only after we test it on a real Pi. Both should write the same settings file, checked by the same rules." |
| 2026-12-23 | First user and screen | "one soldier, one node, a live map and track list" |
| 2026-12-23 | Where the data comes from | "Pidgin can get a live feed of the full record, as its own PR through Pidgin's gate. Until then, build Roost against recorded Pidgin files." |
| 2026-12-23 | Line and state | "Line: ship, active." |
| 2026-12-23 | Hard stops: new dependencies, anything that sends or controls, any network use off the node, how Roost reads Pidgin, the gate itself | Picked "All five" |
| 2026-12-23 | Roost is written in Rust and reuses Pidgin's own record checks | Picked "Rust, same as Pidgin" |
| 2026-12-23 | The look is screens, styles, assets, on-screen wording and the built-in display parts | Picked "Everything a user sees" |

## Taste

Looks and flows the owner has picked, with the reason in a line. Agents build toward these.

| Date | Pick | Why |
|---|---|---|
| 2026-12-23 | When Pidgin stops sending a feed, a bar says so and that feed's tracks fade at once, over the bar alone or a line in the header | Picked from three pictures |
| 2026-12-23 | Roost asks with one sentence whose parts can be tapped ("Finish the sentence"), over one question at a time or a view to fix | Picked from three pictures; changing the view later means tapping the same sentence |
| 2026-12-23 | The map and the list side by side, over map first or list first | Picked from three pictures; both are always visible, and tapping a row rings it on the map |

## Rejected

| Date | What was rejected | Why |
|---|---|---|
