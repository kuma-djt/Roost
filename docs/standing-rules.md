# Standing rules

Every contributor, human or agent, reads this file before changing anything in this repo. If a change would break a rule here, stop and ask before making it. Changing a rule takes its own reviewed commit that says why.

## What this project is

Roost is an open source, display-only viewer that sits beside Pidgin on an edge node, for a user with no field rep and no internet. The north star and locked decisions are in `docs/intent.md`. Out of scope for now: a model on the node, until one is tested on a real Pi.

## Rules

1. **Work lands by pull request with green checks.** The checks are listed in `gate.toml`.
2. **Never force-push** to `main` or any shared branch.
3. **Stage named paths only.** Never `git add -A` or `git add .`.
4. **Commit in steps.** One logical change per commit, each one building and passing the checks.
5. **Prefer code over a rule.** A miss is fixed at its cause, with a test or a check, and recorded in the ledger in `docs/pr-gate.md`. A new rule here is the fallback for what code cannot hold.
6. **The look is the owner's.** A change to a path under `[look]` in `gate.toml` waits for the owner and shows before-and-after screenshots.
7. **Running out of room:** commit and push what is green, write `docs/handoff.md` with what is done, what is left and what is broken, then stop.
