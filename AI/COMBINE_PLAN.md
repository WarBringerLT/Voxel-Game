# Combine + modular headers (branch feat/story-progression)

## Spec
- Detailed voxel combine, same art style as the tractors. Engine power rating in kW (starter: 150 kW).
- Headers are data rows (id, name, width, required kW, crops, price), easy to extend:
  grain 3 m (80 kW), grain 5 m (130), grain 7 m (200, too big for starter), sunflower 4 m (110).
- A header fits only if required kW <= combine kW. Detached headers stay in the world.
- Buttons: attach/detach (hitch key), lower/raise, header on/off (R), auger extend/retract (T), dump (separate).
- Reel spins when on. Cuts only when on + lowered + ripe crop the header supports.
- Tank holds one crop at a time; grain dumps into the trailer only with auger out and over it.
- F8 dev menu spawns combine and headers. Shop buy/lease lists both. Starter combine comes with the 5 m grain header.

## Steps (commit after each; tick when done)
- [x] 1 Engine: voxel-vehicle model + header system; voxel-field crop-filtered harvest; unit tests
- [x] 2 Game: controls, HUD, saves, shop/lease, F8, selling the new produce, quests
- [ ] 3 Verify: fmt, clippy -D warnings, tests, release build, model preview image
- [ ] 4 Patch delivered
