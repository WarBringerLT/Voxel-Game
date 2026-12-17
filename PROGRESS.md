# PROGRESS

## Goal
Upgrade the in-game changelog panel (owner feedback) on `feat/changelog-panel-upgrade` (off `origin/main` `ba6cd05`; base feature merged as PR #119): scissor-clip the list so text never escapes the panel, smooth scrolling, accordion (one expanded entry), lime 2px glow border on the latest release, 1px borders on other rows, more header→body padding, taller panel, bottom padding clear of the Okay button.

## Decisions
- Real scissor clipping: `UiDraw::begin_clip(rect)` routes draws into a dedicated clip vertex buffer; `encode()` draws it in its own render pass with `set_scissor_rect` (wgpu 31) after the normal pass. Header/Okay button stay unclipped.
- Smooth scroll: wheel feeds `target`; `scroll` eases toward it per tick (`SCROLL_EASE` 12/s exponential, snap < 0.05).
- Accordion via `ChangelogUi::toggle(i)` (mouse header click + Enter/Space).
- `theme::LIME` + `theme::rounded_border`; glow = layered translucent strokes inset 6px so it stays inside the clip.
- No `builder.rs` fix needed here: `origin/main` already carries `#[allow(deprecated)]` on `fetch_update`.

## Key code
- `game/src/ui_draw.rs`: `begin_clip`/`clear_clip`/`target()`/`scissor_for()`, clip pass in `encode`/`draw_verts`.
- `game/src/changelog_ui.rs`: `target` field, `toggle()`, consts `HEADER_GAP`/`PAD_TOP`/`PAD_BOTTOM`/`ROW_BORDER`/`GLOW_INSET`/`SCROLL_EASE`, `panel_rect` h = 0.88 clamp(460,880), `FOOTER` 66, clip around list draw, borders in `draw_release_row`.
- `game/src/theme.rs`: `LIME`, `rounded_border`.

## Done
- Gate on new base: fmt + clippy `-D warnings` green; `cargo test --workspace` green except pre-existing `voxel-vehicle` `drives_up_a_hill_instead_of_hitting_it` (fails on clean origin/main too; known from PR #128; owner chose to open the PR anyway and note it).
- Visual check via `--ui-screen changelog --capture` 1280×800: bottom row clipped at viewport, lime glow on newest entry, accordion, 1px borders, Okay button and title clear.
- Tests: accordion assertions in the Enter-toggle test, wheel test ticks to convergence, new `expanding_a_row_collapses_the_others`.

## Failed
- (none)

## Next
- PR #132 opened (commit `fac6fab`); awaiting owner review/merge. Pre-existing vehicle failure noted in the PR body.
- Changelog data updated per `docs/ux/INGAME_CHANGELOG.md` workflow: subagent compiled rows for merged PRs 120–131; coordinator added the #132 row, bumped `BUILD` to 132, updated the contract doc's panel description. Parser test 21/21, gate green (except pre-existing vehicle hill test), capture shows V1.0.132 glowing at top. Commit + push to PR #132.