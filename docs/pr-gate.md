# PR gate

Every pull request passes the same gate. Whatever a machine can check runs from `gate.toml` and is meant to block the merge. The rest is review rules, applied in the same order every time.

No CI runs the gate here yet. Until it does, run `kitchen/gate.py` from `kuma-djt/agent-skills` before pushing.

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
