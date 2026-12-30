# zombieSimulator collaboration

Use [the product roadmap](docs/product-roadmap.md) for scope and [engineering priorities](docs/rust-migration-priorities.md) for correctness and replay. Preston chooses the milestone, player experience and release decisions. Claude coordinates implementation. Astra independently reviews and writes the next bounded task.

## Milestone pull requests

- Work on one branch and one PR targeting `simulation-mobile` per approved milestone. Use separate commits for meaningful iterations. Keep unfinished work in draft. Describe the approved scope, acceptance criteria and remaining steps in the PR.
- Claude can implement, test and fix routine issues within that scope. When a checkpoint is ready, push first, check CI and share relevant evidence. For visual changes include comparable captures or clips, the seed and speed, and label staged material. Identify missing device measurements.
- Send one new top-level PR conversation comment using Preston's connected GitHub account. Put one of the following on the first line, replacing `<sha>` with the current full 40-character PR head. Use the PR head even when testing a merge commit. Do not edit an old comment. Put the summary, tests, evidence and open questions below it.

| First line | When to use |
| --- | --- |
| `ASTRA_REVIEW_READY <sha>` | First review or next substantial iteration |
| `ASTRA_REREVIEW_READY <sha>` | Verify fixes against previous findings |
| `MILESTONE_COMPLETE <sha>` | Request cumulative review of the full PR, including CI and acceptance criteria |
| `PRESTON_DECISION_REQUIRED <sha>` | Give options, a recommendation and the decision needed |
| `BLOCKED <sha>` | Explain what prevents progress and what would unblock it |

## Checks

A pull request's GitHub checks finish in 15 minutes, 20 at most (Preston, 2026-12-30), counted from the push to the last job. Look at the time whenever you add a test, a scenario or a job. If they go over, trim: share a run between tests, use fewer seeds, move a file to a shorter part (`.github/rust-tests.sh`), or drop what repeats another check. Keep deterministic replay, save and resume, and integrity tests. Ask Preston only if there is no way to stay under 20 minutes without losing something that matters. Films, sweeps and exact Python comparisons (`ZSIM_PARITY=1`, `tests/parity.py`) are not part of the checks.

## Responding to review

Astra posts one PR conversation comment per checkpoint with the reviewed SHA, evidence, findings and next step. Check the current head before acting. If Claude's session does not receive GitHub comments automatically, read the latest matching comment when resumed. Ignore stale instructions, quoted markers and duplicate deliveries.

- `ASTRA_FIX <sha>` — address significant defects, add focused coverage, then request verification on the new head.
- `ASTRA_CONTINUE <sha>` — proceed with the specified next iteration on the same PR. Keep minor polish and unlikely edge cases in the backlog.
- `ASTRA_HOLD <sha>` — pause for Preston's decision or missing evidence. If only evidence changes, send a fresh handoff with the new evidence after resolving the hold.
- `ASTRA_FINAL <sha>` — give Preston the milestone summary and wait for explicit merge authorization.

Astra checks the changes since the last verified review and the full PR at completion. Favor coherent stories, deterministic Rust outcomes, reliable saves and device performance. Escalate repeated unresolved defects, significant architecture or scope changes, and player-facing tradeoffs. A backend change that alters what the player sees or how the outbreak behaves can require a product decision.

Preston selects the close-up treatment before substantial combat art begins and evaluates combat footage before the final performance audit. Keep those choices reversible. No marker, review, green build or silence authorizes approval, merge, auto-merge or the next milestone. Only Preston can authorize a merge for the reviewed head.
