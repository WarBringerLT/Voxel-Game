# PROGRESS

## Goal
NEXT: Windows Raw Input/HID fallback backend so PS5 DualShock/DualSense work over Bluetooth (gilrs/WGI does not enumerate BT PS pads). New `engine/crates/voxel-input/src/rawinput_backend.rs` + wire into `InputManager::primary()` as fallback when gilrs sees no pad. Then controller menu navigation. (Changelog task below is DONE — PR #119.)

## Decisions
- BUILD = 119 (const in `game/src/version.rs`, bumped per PR). Version string from `version::version_line()`.
- Ack mechanism = `version.txt` in config dir (APPDATA/Voxel-Game): stores BUILD; missing/corrupt/!= BUILD → show changelog; written on close (gated by NO_SAVE so test runs don't clobber). Replaces the earlier settings.json-field idea (owner's call — simpler, harmless).
- Data file newest-first; lazy parser (`ChangelogDoc`) loads 20 releases, `load_more()` on scroll near end. Strict parse (line-numbered errors) so bad agent edits fail tests.
- Two subagents: A compiles changelog text (owns the data file), B writes display code (owns game/src/*). Coordinator (me) writes docs + runs the final gate.
- Panel: Phase::Changelog overlay on main menu; Entry::Changelog between Settings and Quit (7 entries → board min height 420→464); Icon::Scroll; category colours GOOD/INFO/BAD; latest expanded by default.

## Key code
- `game/src/version.rs` (new): BUILD, version_label/line, versionfile read/write/needs_changelog/write_acknowledged.
- `game/src/changelog.rs` (new): Category, Release, ChangelogDoc lazy parser + inline-fixture tests.
- `game/src/changelog_ui.rs` (new): ChangelogUi state machine + panel draw.
- `game/src/menu.rs`: Phase::Changelog, Entry::Changelog, auto-popup, version string, MenuShot::Changelog.
- `game/src/theme.rs`: Icon::Scroll. `game/src/main.rs`: UiScreen::Changelog + --ui-screen changelog. `game/src/settings.rs`: config_dir pub(crate).
- `assets/changelog/ingame_changelog.md`: data (skeleton now, A replaces). `docs/ux/INGAME_CHANGELOG.md`: agent instructions.

## Done
- Branch created; skeleton data file written; subagents A + B launched.
- Subagent A DONE: `assets/changelog/ingame_changelog.md` = 117 rows (#119 top, #1 bottom; #3/#31 never existed — verified via gh). Independent format check (temp script): 0 errors — strictly descending, all dates, no empty categories, correct order.
- Docs done: INGAME_CHANGELOG.md, MENUS_AND_FLOW.md, ux/README.md, docs/README.md, game/README.md, AI/HANDOFF.md claim.

## Failed
- (none yet)

## Next
- Start Raw Input backend task on a fresh branch off `main`: create `rawinput_backend.rs`, add windows features to `voxel-input/Cargo.toml`, wire fallback into `lib.rs` `InputManager::primary()`. Full report-layout + windows-rs API research is in the conversation summary (DS4/DualSense layouts, sign conventions, windows-0.62 signatures all confirmed).
- After the backend: controller menu navigation (`menu.rs`, `settings_ui.rs`, `pause.rs`, `shop.rs`, `character_select.rs`).
