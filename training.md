# Training

Self-refinement log for this project. Read it before starting non-trivial
work; append a dated lesson whenever something surprising, wasteful, or
wrong happens (a failed approach, a tool quirk, a user correction). Keep
lessons short and actionable — one rule per bullet. When a lesson stops
being true, delete it instead of letting it rot.

## Context7 (library documentation index)

Verified 2026-12-13 by live demo against this repo's deps (wgpu 31, winit 0.30).

- Flow is strictly two steps: `resolve-library-id` first, then
  `query-docs` with the returned `/org/project` ID. Never guess an ID.
- Version pinning is unreliable: passing `version: "31"` returned
  "no indexed documentation for version 31; current documentation is
  served instead". Always assume docs are for the LATEST version and
  diff-check against the repo's actual API usage before trusting them.
- Hard budget: max 3 calls per tool per question. Spend them on distinct
  single-concept queries, not retries of the same query.
- Query phrasing matters: "How do I create a render pipeline with a depth
  texture attachment" worked; vague or multi-topic queries ("routing and
  auth") return junk.
- Index choice matters. For wgpu: `/websites/rs_wgpu` (docs.rs mirror)
  gives exact API signatures but sometimes internal wgpu-core source;
  `/gfx-rs/wgpu` (GitHub) tends to have user-facing examples. If results
  are internal source or wrong level, try the other index.
- Prefer the result with High source reputation + highest benchmark score
  + most snippets, but spot-check: benchmark score and snippet count are
  not the same as answer quality.

## Workflow lessons

- PROGRESS.md is the session memory; update it after each meaningful step,
  not just at the end. When a new unrelated task starts, clear the old one.
- Check git state before assuming a previous task is unfinished: the
  crates-readme/shader-test task was already committed AND pushed even
  though PROGRESS.md still said "Next: push, PR". Trust `git status -sb`
  and `git ls-remote` over stale notes.
- Repo gates before push (AGENTS.md): cargo fmt/clippy/test, voxelize
  unittest, server unittest. If CI fails twice on the same problem, stop
  and ask.

## User preferences

- Commit style: imperative, no conventional-commit prefix.
- User works with `core.autocrlf=true` and no `.gitattributes` — expect
  CRLF checkouts; make tests/tools EOL-tolerant.
- Don't touch the user's untracked files or unrelated working-tree changes
  (e.g. their `.gitignore` edit) when staging.
