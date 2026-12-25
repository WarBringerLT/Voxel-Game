## 139 - Multiplayer chunk syncing behind the scenes
2026-12-25
The session server and the in-game host can now store and serve world chunk data, so joining players will eventually download only the chunks they are missing. Nothing visible changes in-game yet.

### What has changed?
- The multiplayer server and the in-game host now exchange world chunk tables and chunk data behind the scenes; downloading only missing chunks when joining arrives in the next updates.

## 138 - Production mode, portable game folder and multiplayer groundwork
2026-12-25
The game now ships as a clean production build that keeps everything it writes in one portable game_data folder next to the executable, and the multiplayer protocol moves to version 2 with a chunk cache that will let joining players download only the chunks they are missing.

### What's New?
- Production mode: a packaged game starts in production mode automatically - the F8 developer menu and every debug/test switch stay off, and a PRODUCTION.mode marker ships next to the executable.
- Portable installs: saves, settings, profile, world cache and the new multiplayer cache all live in the game_data folder next to the game. Copy or move the folder and everything comes with it (moving your old saves from %APPDATA% is a documented one-time step).
- A release packaging script builds the production game and zips it ready to share.

### What has changed?
- Multiplayer protocol v2 (behind the scenes): a joining player now announces its chunk-cache state, and new chunk-sync messages (table, request, data, progress) lay the groundwork for downloading only missing chunks. Host and guest syncing arrives in the next updates - nothing visible changes in-game yet.
- Intentional break: a v1 client can no longer connect to a v2 server and vice versa. Mixed-version play is refused by design; keep all players on the same build.

## 137 - View distance overhaul: the big presets finally work
2026-12-24
The open world now streams smoothly at every view distance: distant chunks are dropped and brought back silently instead of spamming the log, Far / Very far / Extreme no longer hang on the loading screen over dense maps, and the two old distance settings are now one.

### What's New?
- A new Mid distance preset — six in total: Near, Mid, Normal, Far, Very far and Extreme.
- One distance control: the View distance slider (50–200 %) and the Distance presets sit together in Settings → Video, and picking a preset resets the slider to 100 %.
- Far views keep a coarse summary of distant terrain in system memory (about 0.7 GB at Extreme), so the horizon stays solid without flooding the graphics card.
- Rays that can prove only sky lies ahead stop early instead of marching the full distance, so the big view distances cost far less per frame.

### What has changed?
- The old Render distance row is gone; existing saves carry their value over to the new View distance slider automatically.
- No more "atlas full; dropped" spam: when graphics memory fills, the most distant chunks are quietly dropped and streamed back in as you move.
- Fixed: loading a dense world at Far, Very far or Extreme could sit on the loading screen forever.
- Fixed: rare worst-case frames (hundreds of ray steps in one pixel) are now bounded, so the 1 % low-FPS row no longer craters at the big presets.
- Auto-detection still never picks below Normal on a 6 GB graphics card.

## 135 — Farms, shared economy and full multiplayer sync
2026-12-18
Play together like in Farming Simulator: create or join farms with ranks, share money, land and machines, and see each other drive and work the fields live.

### What's New?
- Farms panel (pause menu or K): create a farm with your own name, rename it any time, set it open to everyone or invite only, send and answer invites, promote, demote, kick, hand over leadership, leave or disband.
- Ranks: the Leader can do everything; Supervisors buy and sell machines and land and invite players; Members can lease (Members 5, Supervisors 20, Leader 100 leases each) and buy supplies. A new farm starts with £10,000.
- Land: select a field on the map to buy or sell it. You can only work fields your farm owns; the homestead fields can never be sold.
- Machines belong to a farm: only its members can drive them, one driver per vehicle, and everyone sees vehicles, implements and field work live.
- Name tags above players and grandpa: bold cyan with the farm name, e.g. [Hollowbrook Farm] Marta.
- Other players show on the map, minimap and compass with their name.
- The host can allow other players to use the F8 developer menu (off by default).

### What has changed?
- Joining with an invite code no longer shows the host's IP; recent servers show the code. A refused connection tells you to forward port 43933.
- Quests, weather, snow and the time of day are shared: everyone sees the same sky and can help progress the same quests.
- Joining players can walk around as visitors until they join or create a farm.
- In single player too, open-world fields must be bought before you can work them.

## 133 — New main menu, save slots and multiplayer
2026-12-17
A redesigned main menu, separate save slots you can load or delete, and multiplayer: host your world or join a friend with a game invite code.

### What's New?
- Load Save: every world has its own save slot showing when it was created, how long you played it and when you last played. Double-click a slot to load it, or select it and use Load or Delete.
- Deleting a world asks for confirmation first. Load Save and Continue are greyed out when you have no saves.
- Multiplayer: Host a game (new world, continue, or load a save) or Join a game with an invite code or a server IP and port.
- Invite a player from the pause menu: a short game invite code with a copy button. Friends outside your network need TCP port 43933 forwarded to your PC.
- Other players are visible in your world, with their chosen farmer. Joiners pick a farmer once per world.

### What has changed?
- The main menu has a new look with an animated wheat title and a wheat field along the bottom.
- The Changelog window is redesigned: a list of updates on the left with LATEST and NEW badges, and the chosen update on the right with colour-coded sections.
- Your existing farm moves into Save slot 1 automatically.
- Under the pause menu the world keeps running while other players are connected.

## 132 — Changelog panel: clipped list, smooth scroll, accordion, latest-release glow
2026-12-16
The Changelog panel no longer lets text escape its box, scrolls smoothly, keeps one update open at a time, and highlights the newest release.

### What has changed?
- Scrolling list text is clipped to the panel: it can no longer draw over the title, the Okay button or the panel edges.
- Wheel scrolling is smoothed: the list glides instead of jumping.
- Only one update stays expanded at a time — opening one collapses the others.
- The newest release is highlighted with a lime glowing border, and the other entries get a thin border so they stand out from the panel.
- The panel is taller, with roomier spacing around the entry headers and the Okay button.

## 131 — Tractor HUD: fuel line shows L/km like the harvester
2026-12-16
The tractor fuel line now shows fuel use in litres per kilometre, matching the harvester's readout.

### What has changed?
- The tractor status box shows fuel use in litres per kilometre at the current engine speed and load, like the harvester.

## 130 — Perf/render world round2
2026-12-16
A rendering and world round: new View distance and Upscaling settings, sharper temporal upscaling, and a RAM chunk cache that keeps the open world loading smoothly.

### What's New?
- A View distance setting with Auto, Near, Normal, Far, Very far and Extreme presets, applied live.
- An Upscaling setting: temporal upscaling, the new default, for a sharper image at speed, or spatial upscaling.
- A World cache (RAM) setting: built terrain is cached in memory and pre-fetched ahead of you, so the open world loads faster.

### What has changed?
- The renderer traces far fewer rays per pixel for the same image, improving frame rate.

## 129 — Tractor HUD: fuel line shows km/L at the present RPM/load
2026-12-16
The tractor status box now shows live fuel efficiency next to the fuel level.

### What has changed?
- The Fuel row in the vehicle status box appends the live fuel efficiency at the current engine speed and load, for example 123 / 200 L (12.3 km/L).

## 128 — Vehicle impacts: bank rule and speed-scaled terrain tests, contact-frame hull, impact kinds, no damage at the world edge
2026-12-16
Vehicle collisions are fairer: raised tracks and field edges are banks you can climb, and nothing at the world edge damages you.

### What has changed?
- Raised tracks and field edges now count as banks rather than walls, and the climb test keeps up with your speed.
- A fast climb onto a raised track no longer points the hull into it.
- Damage now comes only from real obstacles and hard landings; a kerb too tall to climb stops you with half a bounce.
- Hits at the world edge no longer damage the vehicle.

## 127 — Add Raw Input/HID fallback backend for Bluetooth PS pads
2026-12-16
Bluetooth PlayStation pads now work.

### What's New?
- DualShock 4 and DualSense pads connect over Bluetooth and are recognised, where Windows previously reported them as unknown.

## 126 — Vehicle terrain physics: per-wheel ground search, terrain-aware obstacles, gravity/landing, buried rescue, climb traction, implements on hills
2026-12-16
Vehicles handle hills and rough ground properly: they climb slopes, fall off ledges and land, and are rescued when buried.

### What has changed?
- Vehicles climb slopes of up to about 48 degrees instead of reading hills as walls.
- Rising ground under the bumper is now terrain, so hills no longer bump or wear vehicles.
- Vehicles fall with gravity off ledges and land, with wear only on drops past about 3 m.
- A vehicle buried in ground or fallen below the world is lifted back out, with a notice in the HUD.
- Low-gear climb traction cancels slope pull up to about 32 degrees, at a lower top speed.
- Towed implements follow the hitch up and down hills and hold over unbuilt land.

## 125 — Frontier: wider insert/drop slices, per-brick-column height ops, off-thread brick freeing, land-ahead metric
2026-12-16
Open-world streaming keeps up at driving speed.

### What has changed?
- Terrain chunks load and unload faster around the player, so the open world keeps up at 40-50 km/h without hitches.

## 124 — Streaming throughput: newest-first add queue, off-thread record builder, GPU scatter for small writes, fast hashing
2026-12-16
World streaming lands the terrain ahead of you first and uploads it more cheaply.

### What has changed?
- New terrain loads ahead of the player first, instead of waiting behind older queued strips.
- Upload work moved off the main thread, keeping the frame rate steady while streaming.

## 123 — Fix snapshot hitches from residue cache rebuilds; direction-weighted frontier streaming; longer GPU window lead
2026-12-16
Driving hitches are fixed, and terrain now loads ahead in the direction of travel.

### What has changed?
- The brief freezes while driving, caused by residue caches rebuilding, are fixed.
- While moving, terrain builds and loads ahead of the direction of travel, and drops behind you sooner.
- The GPU window now leads the driven vehicle by 3 seconds of travel.

## 122 — Sim tick: incremental crop-growth check for streamed tiles; time-sliced window batches; F3 frontier row
2026-12-16
Crop growth no longer slows the game while new field tiles stream in.

### What has changed?
- Newly streamed field tiles are checked for crop growth individually, so driving no longer crawls when new terrain loads.
- The F3 overlay gains a row for open-world chunk loading.

## 121 — FPS cap: precise deadline pacer; F3 names the active Max FPS cap
2026-12-16
The frame-rate cap now holds precisely, and F3 names the active cap.

### What has changed?
- The Max FPS cap is paced precisely, so a 60 cap no longer drops to about 30 fps.
- F3 names the active Max FPS cap when the cap is what limits the frame rate.

## 120 — Perf/open world streaming
2026-12-16
Open-world streaming is rebuilt so driving no longer hitches as new terrain loads.

### What has changed?
- The GPU column grid and residue plane are now fixed-size wrap-around windows that re-centre on the camera, so moving never re-uploads whole buffers.
- Terrain chunks insert and drop in small time slices, keeping the frame rate steady while the open world streams.

## 119 — Changelog panel and version display
2026-12-16
A Changelog panel opens once after each game update, and the main menu shows the game version in the bottom-right corner.

### What's New?
- A Changelog panel in the main menu listing every update, newest first.
- The panel opens automatically once after each game update.
- The game version is shown in the bottom-right of the main menu, for example ALPHA V1.0.119.

## 118 — Add gamepad + steering wheel support: analog input, FFB, rebinding, calibration
2026-12-16
Windows gamepads and steering wheels can now drive your machines and on-foot controls, with rebinding, calibration and force feedback.

### What's New?
- Gamepad support for Xbox, Bluetooth and DualShock controllers: analog throttle, brake and steering, plus on-foot stick control.
- Steering-wheel support for Logitech, Moza, Thrustmaster, Fanatec and generic wheels, with a pedal calibration wizard.
- Force feedback: engine idle vibration scaled by RPM, plough and harvest shake, and collision impact kicks.
- New Controller and Steering Wheel tabs in Settings for rebinding, calibration and force-feedback options.

### What has changed?
- Keyboard and controller work together automatically — no mode switch needed.

## 117 — Grass collector redesign + unload, per-vehicle status HUD, machine condition and garage repair
2026-12-16
Machines now wear out and need repair at the garage, and the grass collector has been redesigned with trailer unloading.

### What's New?
- Machine condition from 0–100 % for every vehicle, implement and header; crop yield scales with condition.
- Repair at the mechanic's garage for a fee scaled to the missing condition.
- A per-vehicle status HUD showing condition, yield and the keys usable right now.

### What has changed?
- The grass collector has been rebuilt with a rear discharge elevator and trailer unloading.

## 116 — Open world, vehicle hull collisions + bounce, mower power, petrol stations, MP world sync
2026-12-16
The world opens up beyond the farm, with vehicle collisions, petrol stations and multiplayer world sync.

### What's New?
- Open-world driving with vehicle hull collisions and bounce.
- Petrol stations to refuel your machines.
- Multiplayer world sync shares the world state between players.

### What has changed?
- Mower power has been rebalanced.
- The world now extends beyond the farm into open frontier terrain.

## 115 — Leaf blocks have no collision; machinery drives through canopies
2026-12-15
Tree and crop leaves no longer block vehicles — tractors and harvesters can drive straight through canopies.

### What has changed?
- Leaves on trees, bushes, carrots, potatoes and sugarcane no longer have collision.
- Tractors, attached implements and harvesters can now drive through canopies.

## 114 — Join the fences, wall the map edge, finer border trees, quest card animation, mowing progress and field borders
2026-12-15
The map edge is now walled in, fences join up properly, and quests and mowing get polish.

### What's New?
- Quest cards now animate.
- Mowing progress is shown while you mow.

### What has changed?
- Fences now join up at their ends.
- The map edge is walled in.
- Border trees are finer in detail.
- Field borders have been added.

## 113 — Restore the homestead and forest (undo the revert from PR #111)
2026-12-15
The rebuilt homestead quarter and the forest ring are back, undoing the previous revert.

### What has changed?
- The rebuilt homestead quarter and forest ring from build 110 are restored.
- This undoes the revert from build 111.

## 112 — Restore the forest fields in FrameUniforms lost in a merge
2026-12-15
A small fix that restores forest field data lost in a merge, so the forest ring renders correctly again.

### What has changed?
- Forest field data lost in a merge has been restored.

## 111 — Revert "Rebuild the homestead quarter and ring the map with forest"
2026-12-15
The homestead rebuild and forest ring from build 110 have been reverted.

### What has been removed?
- The rebuilt homestead quarter and forest ring from build 110 are reverted (restored again in build 113).

## 110 — Rebuild the homestead quarter and ring the map with forest
2026-12-15
The homestead quarter has been rebuilt, and the map is now ringed by forest.

### What's New?
- A farmhouse, drive-in red barn, woodshed, storehouse, workshop, garden and fences on the north-west quarter.
- Three fields and two dirt lanes on the rest of the property.
- A backdrop forest beyond the map edge.

### What has changed?
- New blocks added for the homestead buildings and forest.

## 109 — Warm post effects, sun rays, cloud shadows, Effects settings tab
2026-12-15
A final visual pass with warm post effects, sun rays and cloud shadows, plus a new Effects settings tab.

### What's New?
- Warm post effects: anti-aliasing, sharpening, bloom, colour grade and vignette.
- Sun rays and world-space clouds that cast matching shadows on the ground.
- A new Effects settings tab, with render scale up to 150 % for supersampling.

### What has changed?
- Rain clouds are now darker.

## 108 — Offset first-person body back so the camera frames the chest
2026-12-15
The first-person body is now drawn slightly behind the camera, so looking down frames your chest correctly.

### What has changed?
- The first-person body is offset back along its facing, so a downward look frames the chest instead of the top of the head.

## 107 — Rebuild sugarcane and sunflowers; full stalks round a walking player
2026-12-15
Sugarcane and sunflowers have been rebuilt, and full stalks now render around a walking player.

### What has changed?
- Sugarcane and sunflowers have been rebuilt.
- Full stalks now render around a walking player.

## 106 — Fill any trailer under the auger at 25 L/s, trailer HUD box, rename to Trailer (20 000 L)
2026-12-15
The harvester auger now fills any trailer beneath it, with a trailer HUD box to show the fill level.

### What's New?
- The auger fills any trailer under it at 25 litres per second.
- A trailer HUD box shows the fill level while unloading.

### What has changed?
- The trailer has been renamed to "Trailer (20 000 L)".

## 105 — Crops grow in steps, ripen into a distinct form, restamp nearest first
2026-12-15
Crops now grow in visible steps and ripen into a distinct form, and fields update nearest-player-first after a time skip.

### What has changed?
- Crops grow in steps and ripen into a distinct form.
- Ripe crops show "Stage: Ready to harvest".
- After a time skip, field updates start with the tiles nearest the player, so a ripe field no longer looks unchanged for minutes.

## 104 — Harvester: lower before switching on, state-aware HUD, fuel L/km by RPM, analog pedal/wheel inputs
2026-12-15
The harvester must now be lowered before it can be switched on, and its HUD and fuel use are more realistic.

### What has changed?
- The header must be lowered before the harvester can be switched on.
- The harvester HUD is now state-aware.
- Fuel use is shown in litres per kilometre, scaled by engine RPM.
- Analog pedal and wheel inputs are supported.

## 103 — Combine harvester with modular headers
2026-12-15
The combine harvester now has detailed modular headers with power limits, and can harvest sunflowers.

### What's New?
- The combine harvester has detailed modular headers with kilowatt limits.
- Sunflowers can now be harvested.

### What has changed?
- The combine and its headers are wired into the controls, HUD, saves, shop and selling.

## 102 — Story progression
2026-12-15
A story and progression system arrives: quests, an economy with selling and leasing, a combine harvester, and a restyled user interface.

### What's New?
- A quest chain guides you from your first mow to a thriving farm, with a quest log.
- An economy with selling crops per litre, machine leasing, fuel costs and a first-delivery bonus.
- A combine harvester for harvesting wheat.
- Sleep and time-skip, a farm panel, and a grandpa NPC who hands over your first fields.
- Restyled user interface: shared theme, icons, animated money and toasts.

### What has changed?
- Starter fields are larger, and grass now regrows.

## 101 — Gate F3 timing collection on overlay visibility
2026-12-14
Performance timing is only collected while the F3 overlay is visible, removing per-frame work that nobody reads.

### What has changed?
- F3 timing collection pauses while the F3 overlay is hidden and resumes when it is shown.
- The lag-spike log is only written while F3 is visible.

## 100 — Story & progression contract + reconcile locked docs
2026-12-14
The story, progression and economy design is written down as the official contract, and locked design documents are reconciled with it.

### What has changed?
- The story, progression and economy design is documented, and locked design documents are updated to match.

## 99 — Player characters, first-person body and character select
2026-12-14
You can now choose your character, and your body is visible in first person.

### What's New?
- A character select screen with eight designs (four male, four female) and a rotating 3D preview.
- A first-person body drawn in front of the camera, posed by your movement.
- Your chosen character is saved with your profile.

## 98 — Add AGENTS.md: agent working rules (memory, docs/AI research, CI checks)
2026-12-13
Working rules for AI agents were added to the repository, covering working memory, research sources and pre-push checks.

### What has changed?
- The repository now documents the working rules AI agents follow, so changes stay consistent with the project's contracts and checks.

## 97 — Lens post-processing (Lens FX, vignette, god rays)
2026-12-13
Three new toggleable lens effects are available in Settings > Video, all off by default.

### What's New?
- Lens FX: a contrast, saturation and sharpening boost.
- Vignette: darkened screen corners.
- God rays: radial light rays from the sun's position, fading out at night.

## 96 — Internal repository fixes
2026-12-13
Two small internal fixes: the engine component list was brought up to date, and a test that failed on Windows checkouts was made tolerant of line endings.

### What has changed?
- Internal repository fixes: the engine component list is complete, and a rendering test now passes on Windows checkouts.

## 95 — Cut brick streaming hitches: batched GPU writes and row-wise LOD area picking
2026-12-13
Streaming hitches are cut by batching GPU writes and picking LOD areas row-wise.

### What has changed?
- GPU brick uploads are batched, cutting the hitches while streaming.
- LOD area picking is now row-wise, reducing frame-time spikes.

## 94 — Add F3 timing table: CPU, GPU and sim timers with lag-spike log
2026-12-13
The F3 overlay now shows a timing table with CPU, GPU and simulation timers, plus a lag-spike log.

### What's New?
- The F3 overlay shows a timing table with CPU, GPU and simulation timers.
- Lag spikes are logged so they can be inspected later.

## 93 — Keep mowing playable and show plough dirt clods
2026-12-13
Mowing no longer drops the frame rate, and ploughing now throws visible dirt clods.

### What has changed?
- Mowing keeps its frame rate: cut residue is patched in place instead of rebuilding the whole field.
- Ploughing now throws dirt clods from the driving camera; they fly in a short arc and break into smaller bits when they land.

## 92 — Stop the 40 fps lock from collision scans and the residue plane
2026-12-13
The frame-rate lock near 40 fps is fixed, so jump and sprint feel responsive again.

### What has changed?
- Implement collision boxes are cached, so the simulation no longer drops time and jump and sprint feel less late.
- The residue plane is only rebuilt when it changes, removing per-frame work.

## 91 — Skip residue slab tests on empty columns
2026-12-13
An internal rendering optimisation: extra residue checks are skipped on empty field columns.

### What has changed?
- Rendering skips extra residue checks on empty field columns, improving frame rate.

## 90 — Allow non-solid field residue in the solid-table test
2026-12-13
An internal test fix so the build accepts non-solid field residue; no gameplay change.

### What has changed?
- A build test was updated to allow non-solid field residue; no gameplay change.

## 89 — Crop residue slabs and field-work particles
2026-12-13
Harvested fields now keep crop residue, and field work throws particles.

### What's New?
- Mowing leaves grass residue on the field; later tillage tools clear or reduce it.
- Field-work particles appear while you work the field.

### What has changed?
- The F8 developer menu can toggle particles and residue, and paint or clear a radius.

## 88 — Keep the plough rear fork still while the tyre rolls
2026-12-13
The plough's rear fork no longer spins with the wheel.

### What has changed?
- Only the tyre, rim and hub of the plough's rear wheel roll; the castor fork, crown and king-pin post stay still.

## 87 — Spread GPU window streaming so driving keeps its frame rate
2026-12-13
GPU streaming is spread out so driving keeps its frame rate.

### What has changed?
- GPU window streaming is spread across ticks instead of arriving all at once, so driving keeps its frame rate.
- Brick records are built on up to 8 threads.
- The streaming window now leads the tractor by 1.5 seconds.

## 86 — Crop LOD keeps real stem width; decouple Render Distance from LOD rings
2026-12-13
Distant crops keep their real stem width, and Render Distance is decoupled from the LOD rings.

### What has changed?
- Distant crop cells use the tight stem box, so stems look the same at every distance — no fat blocks or green carpet ring around the chase camera.
- LOD Distance alone scales the LOD rings; Render Distance is now the far clip.

## 85 — Crop LOD canopy, +30% crop height, drivable tractor catalog
2026-12-13
Crops are 30 % taller with a proper distant canopy, and the tractor catalog is expanded.

### What's New?
- A drivable tractor catalog: Mid Compact 95, Mid Pro 180, Classic 65 Open and Titan 4WD 320.
- Any parked tractor can be driven — press F to swap it in.

### What has changed?
- Crops are 30 % taller, with spread heights and leaf and joint nodes.
- Growing fields no longer turn into soil with specks at distance; sparse crop layers stand in for the canopy.
- Shop stock comes from the tractor catalog.

## 84 — Seasons, weather and the game clock
2026-12-13
A game clock with day and night, seasons, a crop calendar and weather all arrive.

### What's New?
- A game clock with a 36-day calendar, 40-minute game days, and a HUD date and time display.
- Day/night lighting driven by the sun's position, with moonlit nights.
- Seasons, and weather with rain, storms, snow, wet ground and snow cover.
- A crop calendar: per-crop sowing windows, growth on game time, and withering.
- An F8 developer menu with time skips, vehicle spawn and recover, teleport and weather controls.

### What has changed?
- Field edges no longer show the hollow crop interior where roads cross them.

## 83 — Tilt sunflower heads and thicken the seed center
2026-12-13
Sunflower heads now tilt toward the sunrise and have thicker seed centres.

### What has changed?
- Grown sunflower heads tilt 45 degrees toward the sunrise, with the seed face looking east and up.
- The brown seed centre is three cubes thick and the yellow petal ring two cubes thick.
- Mature and ripe heads are slightly smaller than before.

## 82 — Widen grown sunflower heads and keep field stalks solid
2026-12-13
Grown sunflower heads are about four times wider, and field stalks stay solid.

### What has changed?
- Mature sunflower heads are radius 10 and ripe heads radius 14, about four times the old disk width.
- Field plants keep their full stalks; spaced fields no longer look see-through.

## 81 — Scatter field crop plants off the pitch grid
2026-12-13
Field crops are now scattered naturally inside each plot instead of sitting on a grid.

### What has changed?
- Crop plants are scattered inside each plot with stable, seed-based offsets instead of a fixed pitch grid.

## 80 — Raise mature sunflower stalks above the standing eye
2026-12-13
Mature and ripe sunflowers now stand just above the player's standing eye.

### What has changed?
- Mature sunflower stalks stand at 1.68 m and ripe stalks at 1.83 m, just above the 1.6 m standing eye.

## 79 — Fix jump feel and add compass ticks
2026-12-13
Jumping feels more natural, and the compass gains heading ticks.

### What has changed?
- One Space press gives one grounded jump; holding Space no longer keeps jumping after landing.
- Falls use a full gravity step, so drops are a real gravity fall rather than a glide.
- The top compass panel has rounded corners and small heading ticks.

## 78 — Space field crops so plants read as real crops
2026-12-12
Field crops are now planted as individual plants with soil showing between them, and every crop has its own look at each growth stage.

### What has changed?
- Crops are planted as individual plants instead of a near-solid stick carpet, with soil visible between them.
- Every crop has four growth stages: seedling, growing, mature and ripe.
- Sunflowers have thicker stalks, broad drooping leaves and yellow heads that face east toward the sunrise.
- Potatoes have bent haulms and a brown tuber at the soil.
- Wheat and hay have varied stalk heights; carrots have forked tops and an orange crown; sugarcane has jointed stalks and side leaves.

## 77 — Add buy screens at the three roadside shops
2026-12-12
You can now buy seeds, tractors and attachments at the three roadside shops.

### What's New?
- Walk up to the seeds and fertilizer shop, the tractor shop, or the attachment shop and press F to browse its catalog.
- Purchases ask for Confirm before money is spent, and the money HUD follows the new balance.
- Bought tractors park on the shop's apron with the attachments you bought.

### What has changed?
- Prices are placeholders until a balance pass.

## 76 — Enlarge the walkable farm about 30% and add roadside shops
2026-12-12
The farm is about 30 % larger, and three roadside shop shells appear.

### What's New?
- The walkable farm is about 30 % larger (about 304 x 203 m).
- Three roadside shop shells: seeds and fertilizer, tractors, and vehicle attachments.

### What has changed?
- Road curves and the starter yard stay in world coordinates.

## 75 — Retry headless march GPU readbacks past the 30s poll timeout
2026-12-12
A build-test fix: GPU readbacks now keep retrying past the 30-second poll timeout, so the Linux build no longer fails spuriously.

### What has changed?
- A build test fix: GPU readbacks retry past the 30-second poll timeout, so Linux CI no longer fails spuriously.

## 74 — Add tutorial mower, grass collector, and trailer
2026-12-12
A front mower, an 800 L grass collector and a 3500 L grass trailer join the game.

### What's New?
- A front mower that turns growing hay into residue.
- An 800 L grass collector that picks up residue and fills its hopper.
- A 3500 L grass trailer that chains behind the collector and takes the load.
- The three machines park inside the open barn.

## 73 — Add utility, mower, and field tractors in the current look
2026-12-12
Three new tractors — utility, mower and field — join the catalog in the current look.

### What's New?
- Three new tractors: utility, mower and field, in the same voxel language as the current mid tractor.
- The mower tractor is the grass-tutorial carrier, with a front three-point hitch.

### What has changed?
- Every catalog tractor now publishes a front and rear hitch point for attachments.

## 72 — Deepen the spawn barn and add tutorial grass fields
2026-12-12
The spawn barn is deeper with open west gates, and two grown hay-grass fields sit north of the house.

### What's New?
- Two grown hay-grass fields north of the house.

### What has changed?
- The spawn barn is deeper and its west gates are open, with tutorial attachments parked inside.

## 71 — Far LOD: ring 3 brick boxes + field canopy proxy, LOD settings tab, test launch args
2026-12-12
Distant terrain gains a third LOD ring and a field canopy proxy, plus a new LOD settings tab.

### What's New?
- A third LOD ring of 8x brick boxes and a field canopy proxy, so distant fields and terrain render more cheaply.
- A new Settings > LOD tab, with Render Distance up to 200 %.

## 70 — Flowers, field HUD, compass, and current README
2026-12-12
Wildflowers, a field HUD and a compass arrive, and the README is updated.

### What's New?
- Wildflowers with yellow and white blooms join the red and blue ones.
- The play HUD shows the field crop, growing stage, fertilized state, and an estimated time until grown.
- A top compass shows your heading plus marks for the tractor and implements ahead; it can be turned off in Settings.

### What has changed?
- The README matches the current game.

## 69 — One crop per field, crop hollow fill, plough collision + castor wheel, seed choice
2026-12-12
Each stock field grows one crop, hollow crop stalks are filled, and the plough gains collision and a castor wheel.

### What has changed?
- Each stock field grows a single crop.
- Hollow crop stalks are filled next to worked ground.
- The plough has collision, and its rear wheel is fixed.
- Press G to select the seed on the drill.

## 68 — Half-size farm, map + minimap, drivable tractor, towed implements
2026-12-12
A half-size farm with a map and minimap, a drivable tractor, and towed implements.

### What's New?
- A half-size farm with a world cache and a stutter fix.
- Press M to open the map, plus a minimap.
- A drivable tractor.
- Plough, seed drill and fertilizer sprayer: H to hitch, X to fold, towing, weight speed limits and field work by hand.

## 67 — Extend shadow reach and merge barn inner walls
2026-12-12
Shadows reach farther, and the barn's inner walls read as merged planks.

### What's New?
- Video settings add Shadow Distance (50–200 %) and HQ close shadow render distance (0–16).

### What has changed?
- Cascade shadows reach farther by default.
- Barn plank faces average grain across neighbouring boards, so the inner rear wall reads as merged planks instead of a noisy pixel grid.

## 66 — Enlarge the walkable farm four times
2026-12-12
The walkable farm is four times larger in each direction.

### What's New?
- The farm is four times larger in each direction (about 468 x 312 m), with more asphalt and dirt roads, fields, barns, a silo dump grate, sparse bushes, and a mechanic garage shutter.
- New worlds assign each plot a random crop and growth stage among carrots, wheat, potatoes, hay grass, sugarcane and sunflowers.

### What has changed?
- Play streams the nearest 2 million bricks so the GPU atlas stays within budget.

## 65 — Field dirt, harvest stubs, and tillage overlay
2026-12-12
Fields now show field dirt, harvest stubs and tillage.

### What's New?
- After harvest, fields keep sparse crop stubs.
- Driven plough, harrow and cultivator convert the columns under the attached tool: ploughed soil is raised, darker and uneven; harrowed soil is smoother and lower.
- Mud and fresh plough sink tyres and kick up dirt.

## 64 — Center rebind prompt and polish Controls
2026-12-12
The rebind prompt is centred, and the Controls screen is polished.

### What has changed?
- The rebind overlay centres its prompt at every window size.
- Controls is now a two-column bind panel with centred key chips, a hover hint, and a sensitivity slider on its own row.

## 63 — Main menu, pause, and live settings
2026-12-12
A main menu, pause screen and live settings arrive.

### What's New?
- A main menu with a notice-board style and hover/press text.
- Escape opens pause and frees the mouse; a second Escape resumes.
- Settings for Video, Audio and Controls apply live, with no confirm button.
- Controls lists every action and bound key; click a key to rebind it.

### What has changed?
- The F3 overlay stays on by default with a smaller warm panel.

## 62 — Handoff: mark #61 birch redesign merged
2026-12-11
Internal project bookkeeping was updated after the birch redesign merged.

### What has changed?
- Internal project bookkeeping was updated; no gameplay change.

## 61 — Redesign birch: skeleton forks + cut-in leaf clumps
2026-12-11
Birch trees are redesigned with leaning segmented trunks, upward forks and solid leaf clumps.

### What has changed?
- Birch trees now have a leaning segmented white trunk with upward primary and secondary forks.
- Tip foliage is solid leaf clumps with random surface cut-ins.

## 60 — Marcher skip wins: grass-column shadows + off-map jumps
2026-12-11
Rendering optimisations cut shadow and off-map cost, improving frame rate by around 20 % in testing.

### What has changed?
- Grass-column shadows and off-map jumps cut rendering cost, improving frame rate by around 20 % in testing.

## 59 — Restore original birch/oak puffs (lightly compacted) + rustfmt
2026-12-11
Birch and oak crowns return to the original puff-scatter look, lightly compacted.

### What has changed?
- Birch and oak crowns are back to the original puff-scatter look, lightly compacted so tips stay closer.

## 58 — Tighten tree canopies and hollow wheat interiors
2026-12-11
A rendering optimisation tightens tree canopies and hollows wheat interiors, cutting resident bricks by around 14 %.

### What has changed?
- Tree leaves hug the solid crown core more tightly, and conifer needles sit on the tier rims.
- Tall wheat interiors are hollow under the head, cutting resident bricks by around 14 %.
- Far up-facing shadow rays start on a coarser LOD ring.

## 57 — Less grass clutter, cheaper shadows, map-edge respawn
2026-12-11
Less grass clutter, cheaper shadows, and respawn when you leave the map.

### What has changed?
- Grass tufts are about 60 % fewer.
- Ground shadow rays skip the grass layer, making shadows cheaper.
- You now respawn when leaving the map.

## 56 — Solid tree crowns: rays stop at the crown edge
2026-12-11
Tree crowns get a solid leaf core, and light rays stop at the crown edge.

### What has changed?
- Birch and oak crowns get a solid leaf core with puffs on the shell; conifer tiers get solid cores.
- Primary and shadow rays stop at the crown surface instead of stepping through leaf gaps.

## 55 — Level roads: no height steps on asphalt
2026-12-11
Roads and the driveway now sit at one level, with no height steps.

### What has changed?
- Roads and the driveway sit at one level; the land eases back into its swells beyond the verge.
- The 1-cube risers and the shadow lines they cast are removed.

## 54 — Smooth road grades, fewer flowers, avenue trees on verge
2026-12-11
Road grades are smoothed, flowers are cut by around 80 %, and avenue trees move onto the verge.

### What has changed?
- 1-cube ground risers are shaded like the top they belong to, so slopes no longer look sliced into dark stripes.
- Flowers are about 80 % fewer.
- The avenue birches along the main road now stand on the grass strip beside the verge, not in the fields.

## 53 — Fix LOD walls, fewer flowers, loading screen
2026-12-11
LOD wall corruption is fixed, flowers are cut by 70 %, and a New Game loading screen arrives.

### What's New?
- A loading screen for New Game / Continue with a progress bar and a build checklist.

### What has changed?
- Coarse LOD hit boxes are tight on every side, so windows and trim no longer disappear or checkerboard at distance.
- Flowers are about 70 % fewer everywhere.
- The farm builds on a worker thread, and play starts once the world is resident on the GPU.

## 52 — Farm map v2: machinery-width roads, plots, bigger farmyard
2026-12-11
Farm map v2: machinery-width roads, crop plots, and a bigger farmyard.

### What's New?
- 5 m asphalt roads with smooth curves, a gravel verge and a dashed centre line, plus a 4 m driveway.
- 3.5 m dirt farm tracks with a grassy crown and two wheel ruts.
- Crop plots: wheat with wandering drill rows, stubble, pasture and meadow, all with wildflower margins.
- A bigger two-storey farmhouse, a big barn with tractor-width doors, an open machine shed, and a detailed red tractor.

### What has changed?
- Auto-step goes from 1 cube to 25 cm, so you can walk up slopes and terraces.
- The fine-cube LOD ring extends from 96 to 384 cubes, and the LOD ring edge is no longer visible.
- Crops, flowers, long grass and leaves are walk-through.

## 51 — Fix flat rendering: tracer bugs, golden-hour lighting, farm test pad
2026-12-11
The flat, washed-out look is fixed: tracer bugs are repaired, golden-hour lighting arrives, and the test pad gains hills, trees and buildings.

### What has changed?
- Tracer bugs are fixed: rays no longer go underground, tunnel through hills, or show striped flats.
- Golden-hour lighting with sun shadows, ambient occlusion and haze.
- The test pad gains walkable hills, a dirt double-track, a wheat field with a wildflower margin, birches and conifers, a house, a barn and a red tractor.

## 50 — Metre-scale hills and dial back pancake shade
2026-12-11
Hills are now metre-scale, and the flat "pancake" shading is dialled back.

### What has changed?
- Hills are metre-scale soft mounds (about 0.9–1.4 m), with a stone wall and overhang.
- The flat pancake shade is dialled back: milder ambient occlusion, a warmer sun, and less fog banding.

## 49 — 4x farm pad, soft hills, continuous tops
2026-12-11
The walkable farm pad is four times larger, with soft hills and continuous flat tops.

### What has changed?
- The walkable farm pad is about four times larger.
- Soft hills with a dirt track, and a flat spawn pad.
- Cube tops are flattened for continuous surfaces, with a lower golden-hour sun and haze.

## 48 — Height-map XZ sky skips + LOD ring 2
2026-12-11
Looking at open sky no longer crawls — sky rays resolve in a single step, and far grass coarsens.

### What has changed?
- Sky and level rays above the grass resolve in a single step instead of crawling through empty bricks, fixing the lag when looking up.
- A second LOD ring coarsens far grass.

## 47 — Menu to walkable in one EventLoop
2026-12-11
The "EventLoop can't be recreated" crash when continuing from the main menu is fixed.

### What has changed?
- The main menu, New Game and Continue now switch into the walkable world inside a single event loop, fixing the crash on Windows.

## 46 — Horizon-level first-person rays via camera basis
2026-12-11
The horizon-level first-person view is fixed, so the upper frame shows sky and the lower frame shows grass.

### What has changed?
- First-person rays are built from the camera basis, so a level view shows sky above and grass below instead of full-frame grass.

## 45 — Standing first-person framing and far-grass haze
2026-12-11
Standing first-person framing is fixed, and far grass is softened with warm haze.

### What has changed?
- Standing first-person view frames the horizon correctly, with sky above and grass below.
- A warm haze softens far grass instead of a sparkling grid.

## 44 — Internal project bookkeeping
2026-12-11
Internal project bookkeeping was updated; no gameplay change.

### What has changed?
- Internal project bookkeeping was updated; no gameplay change.

## 43 — Internal project bookkeeping
2026-12-11
Internal project bookkeeping was updated; no gameplay change.

### What has changed?
- Internal project bookkeeping was updated; no gameplay change.

## 42 — Internal project bookkeeping
2026-12-11
Internal project bookkeeping was updated; no gameplay change.

### What has changed?
- Internal project bookkeeping was updated; no gameplay change.

## 41 — Internal project bookkeeping
2026-12-11
Internal project bookkeeping was updated; no gameplay change.

### What has changed?
- Internal project bookkeeping was updated; no gameplay change.

## 40 — Fix player: stop falling through solid ground
2026-12-11
The player no longer falls through solid ground.

### What has changed?
- Falling through the walkable map's ground is fixed; the player now lands on solid ground and stays grounded.
- The spawn point snaps to solid ground.

## 39 — Leave-world debris entity cubes
2026-12-11
Cut solids now leave the world and fly as airborne debris cubes, without a frame-rate cost.

### What's New?
- Cut solids fly off as debris cubes instead of staying in the world map, so thousands of airborne cubes cause no frame-rate cost.

## 38 — Internal project bookkeeping
2026-12-11
Internal project bookkeeping was updated; no gameplay change.

### What has changed?
- Internal project bookkeeping was updated; no gameplay change.

## 37 — NDC Y flip inverted first-person orientation
2026-12-11
The upside-down first-person view, with ground in the upper half of the frame, is fixed.

### What has changed?
- First-person orientation is fixed: ground now renders in the lower half of the frame and sky in the upper half.

## 36 — LOD ring 1 (2x far / 1x near + hysteresis)
2026-12-11
The first LOD ring renders far terrain at half resolution, with hysteresis to stop flicker.

### What has changed?
- Terrain beyond 256 cubes renders at 2x coarse cubes while near terrain stays full resolution, with hysteresis to stop flicker.

## 35 — Cascade shadow default + technique stubs
2026-12-11
Cascade shadows are now the default, and F5 cycles the shadow technique.

### What's New?
- Cascade shadows are now the default.
- Press F5 to cycle the shadow technique (cascades, ray taps, off).

## 34 — Demo camera off-map caused sky-only captures
2026-12-11
The demo camera no longer walks off the map, so captures show terrain instead of only sky.

### What has changed?
- The demo camera stays on the map, so automated captures show terrain instead of only sky.

## 33 — Internal project bookkeeping
2026-12-11
Internal project bookkeeping was updated; no gameplay change.

### What has changed?
- Internal project bookkeeping was updated; no gameplay change.

## 32 — Full budgeted GPU brick upload
2026-12-11
GPU brick uploads are now budgeted, so video memory no longer grows without bound.

### What has changed?
- GPU brick uploads are budgeted per frame, so video memory no longer grows without bound when you make edits.

## 30 — Page-table hash + far-plane fog (blank walkable)
2026-12-11
The blank walkable world is fixed: the page-table hash mismatch and the far-plane fog bug are repaired.

### What has changed?
- The blank walkable world is fixed: the page-table hash now matches the shader, and far-plane fog no longer paints every pixel beige.

## 29 — Homestead stock map fixture
2026-12-11
A loadable stock homestead map fixture is added.

### What's New?
- A loadable stock homestead map with a house, barn, grass field, silo and dump apron, and lawnmower pad.

## 28 — Skips + ray-step heatmap
2026-12-11
Rendering skips empty bricks and canopies, and F4 toggles a ray-step heatmap.

### What's New?
- Press F4 to toggle the ray-step heatmap.

### What has changed?
- Rendering skips empty bricks, height gaps and canopies, cutting ray steps from 16 to 3 on flat ground.

## 27 — Internal project bookkeeping
2026-12-11
Internal project bookkeeping was updated; no gameplay change.

### What has changed?
- Internal project bookkeeping was updated; no gameplay change.

## 26 — Splash → Main Menu shell
2026-12-11
The game now boots to a splash screen and a main menu with New Game, Continue, Load Save, Multiplayer, Settings and Quit.

### What's New?
- A splash screen and main menu with New Game, Continue, Load Save, Multiplayer, Settings and Quit.
- Quit (and Escape or closing the window) exits cleanly.

### What has changed?
- Load, Multiplayer and Settings are still stubs with an on-screen status line.

## 25 — Per-column height map
2026-12-11
Internal engine work: the world now tracks the height of every column, which speeds up rendering and map generation.

### What has changed?
- Internal engine work: the world now tracks the height of every column, which speeds up rendering and map generation.

## 24 — Chunk residency rings + hysteresis
2026-12-11
Internal engine work: world chunks stream in residency rings around the player and vehicle, with hysteresis to stop flicker.

### What has changed?
- Internal engine work: world chunks stream in residency rings around the player and vehicle, with hysteresis to stop flicker.

## 23 — Default walkable test build
2026-12-11
The game now boots straight into a walkable test world with a first-person player.

### What's New?
- The game now boots straight into a walkable test world with a first-person player, gravity and voxel collision.
- The F3 performance overlay is on by default.

## 22 — Walkable player controller
2026-12-11
A first-person player controller with gravity, walk, sprint and jump.

### What's New?
- A first-person player controller with gravity, walk and sprint, a jump of about 1.2 m, and auto-step over one-cube ledges.

## 21 — GPU brick upload + primary ray marcher
2026-12-11
The world is now rendered on the GPU with a primary ray marcher.

### What's New?
- The world is now rendered on the GPU with a primary ray marcher, using block colours and distance fog.

## 20 — Procedural walkable test map
2026-12-11
A procedural walkable test map with hills, steps, a wall and an overhang.

### What's New?
- A procedural test map with flat grass and dirt ground, a terraced hill, twelve one-cube steps, a stone wall and a stone overhang.

## 19 — Restore winit, unlock locked build, wire F3 overlay
2026-12-11
The broken build is fixed, and the F3 performance overlay is wired into the game.

### What has changed?
- The build is fixed again: the window library is restored and the locked build works.
- F3 toggles the performance overlay, which is on by default.

## 18 — Restore Cargo.lock + UsernameTaken (7)
2026-12-11
The locked build is fixed, and the multiplayer client now names the username-taken rejection.

### What has changed?
- The locked build is fixed again after a merge dropped a package from the lockfile.
- The multiplayer client now reports a "username taken" rejection when you try to join with a name already in use.

## 17 — F3 performance overlay panel groundwork
2026-12-11
Internal groundwork for the F3 performance overlay.

### What has changed?
- Internal groundwork for the F3 performance overlay: frames per second, frame time, CPU, memory and GPU use.

## 16 — Window, surface present, threads, input, frame hooks
2026-12-11
Internal engine work: the first game window with input capture, a fixed-step simulation and render hooks.

### What has changed?
- Internal engine work: the first game window with input capture, a fixed-step simulation and render hooks.

## 15 — Sparse brick map with edits and solid queries
2026-12-11
Internal engine work: the world is stored as a sparse brick map with edits and solid queries.

### What has changed?
- Internal engine work: the world is stored as a sparse brick map with edits and solid queries.

## 14 — Multiplayer handshake client
2026-12-11
Internal groundwork for multiplayer: the game client can now complete the server handshake.

### What has changed?
- Internal groundwork for multiplayer: the game client can now complete the server handshake.

## 13 — Walkable milestone specs and world axes
2026-12-11
Internal documentation work: the walkable milestone work packages and the world axis convention are written down.

### What has changed?
- Internal documentation work: the walkable milestone work packages and the world axis convention are written down.

## 12 — Unique usernames per server
2026-12-11
Usernames are now unique per server, and joining with a taken name is refused.

### What has changed?
- A username already in use on a server is refused at join time, so two players cannot share a name.

## 11 — Serialise Vulkan bring-up
2026-12-11
The intermittent "no Vulkan adapter found" startup failure on hybrid-GPU laptops is fixed.

### What has changed?
- The intermittent "no Vulkan adapter found" startup failure on hybrid-GPU laptops is fixed.

## 10 — GitHub Actions for the Rust workspace and Python tests
2026-12-11
The project gains its first continuous integration, building and testing the game and the Python tools on every change.

### What has changed?
- The project gains its first continuous integration, building and testing the game and the Python tools on every change.

## 9 — Multiplayer session server
2026-12-11
The first multiplayer server arrives, accepting up to four players.

### What has changed?
- Internal groundwork for multiplayer: a session server accepts up to four players on the coop port.

## 8 — Cargo workspace and engine skeleton
2026-12-11
Internal engine work: the project becomes a Cargo workspace with an engine skeleton that selects an NVIDIA GPU first.

### What has changed?
- Internal engine work: the project becomes a Cargo workspace with an engine skeleton that selects an NVIDIA GPU first.

## 7 — Voxelize tool stub for 3D models
2026-12-11
Internal tooling work: a command-line tool that turns a 3D model into the game's voxel model format.

### What has changed?
- Internal tooling work: a command-line tool that turns a 3D model into the game's voxel model format.

## 6 — Block table
2026-12-11
Internal content work: the starter block palette becomes a machine-readable table.

### What has changed?
- Internal content work: the starter block palette becomes a machine-readable table.

## 5 — Stage 1 handoff pack
2026-12-11
Internal documentation work: the Stage 1 brief and its exit gate are written down.

### What has changed?
- Internal documentation work: the Stage 1 brief and its exit gate are written down.

## 4 — Plots, map UI, shops and the map-v1 layout
2026-12-11
Internal documentation work: specs for plots, the map UI and shops, and the homestead layout is locked.

### What has changed?
- Internal documentation work: specs for plots, the map UI and shops, and the homestead layout is locked.

## 2 — Durable user requirements and concept lead
2026-12-11
Internal documentation work: the owner's requirements and a concept analysis are recorded.

### What has changed?
- Internal documentation work: the owner's requirements and a concept analysis are recorded.

## 1 — Stage 0 design: locks, performance bible, streaming, delta saves
2026-12-11
Internal documentation work: the Stage 0 design is written down, including the art direction, performance targets and multiplayer design.

### What has changed?
- Internal documentation work: the Stage 0 design is written down, including the art direction, performance targets and multiplayer design.
