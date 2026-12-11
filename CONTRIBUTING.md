# Contributing

This repo is **docs-first**. Until Stage 0 is accepted, contributions should be markdown, folder scaffolding, and placeholder READMEs — not game/engine source.

## Docs conventions

- Prefer clear, decision-ready prose over fluff.
- One topic per file; link sideways instead of duplicating.
- When a design choice is still open, mark it with **Open question:** and a short list of options.
- Use stable anchors and package IDs from [docs/WORK_PACKAGES.md](docs/WORK_PACKAGES.md) when referring to work.
- Do not invent third-party asset licenses; say `placeholder — license TBD` until a real asset lands.
- Do not commit secrets, personal saves, or large binaries.

## Claiming a work package (later agents)

1. Pick the next unblocked package from [docs/WORK_PACKAGES.md](docs/WORK_PACKAGES.md) (respect `Depends on`).
2. Open a branch named `cursor/<package-id-short-slug>-XXXX` (or the project's current branch template).
3. In the PR description: state the package ID, link the package section, list exit criteria checked.
4. Stay inside the package **scope** and **outputs**. If you discover a missing dependency, stop and update docs / ask — do not silently expand into a neighbour package.
5. Mark **Done when** criteria in the PR body when complete; leave parallel-safe notes for siblings.

## Code (future)

When implementation packages start:

- Put engine code only under `engine/`.
- Put game/sim code only under `game/`.
- Put content definitions and authored data under paths described in [docs/architecture/REPO_LAYOUT.md](docs/architecture/REPO_LAYOUT.md).
- Keep tools under `tools/`; do not bury one-off scripts in `engine/`.

## Review bar for docs PRs

- Another agent could implement from the doc without re-deciding core contracts.
- Roadmap stages have goals, exit criteria, and dependencies.
- Work packages stay bite-sized and stacked.
