//! Boot session: splash → Main Menu → walkable inside **one** `app::run`.

use std::collections::HashMap;
use std::net::SocketAddrV4;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::Sender;

use glam::Vec3;
use voxel_bricks::BrickMap;
use voxel_engine::app::{
    self, AppConfig, ExitReason, Frame, Renderer, Simulation, StepContext, SurfaceInfo,
};
use voxel_field::{FieldMap, StampBudget};
use voxel_march::{CameraSnapshot, MarchView, ShadowTechnique, UploadQueue, upload_channel};
use voxel_player::PlayerController;
use voxel_prof::{Gauge, Probe, gauge, scope};
use voxel_walkable_map::{apply_garage_door, spring_step};

use crate::character::CharacterBody;
use crate::character_select::{
    CharacterSelectRenderer, CharacterSelectSim, CharacterSelectSnapshot, SelectResult,
};
use crate::drive::{VehicleHud, lerp_state};
use crate::loading::{JoinPlan, Loading, LoadingSnapshot};
use crate::map_ui::{
    MapData, MapMarkers, MapRenderer, MapView, draw_full_map_overlay, draw_minimap_overlay,
    minimap_transform, world_to_map,
};
use crate::menu::{MenuAction, MenuRenderer, MenuShot, MenuSim, MenuSnapshot, draw_pause_overlay};
use crate::net::public_ip::{LookupState, PublicIpLookup};
use crate::net::{HostConfig, JoinError, NetEvent, NetHandle, NetRole, PeerId, Pose};
use crate::overlay::{
    MarchOverlayRenderer, handle_debug_toggles, new_overlay_flag, player_input_from_step,
};
use crate::pause::{InviteState, PauseNetRole, PauseOutcome, PauseState};
use crate::saves::SaveError;
use crate::settings::BindAction;
use crate::settings::GameSettings;
use crate::ui_draw::UiDraw;
use crate::vehicle_net;

/// While driving, the GPU window is centred this far ahead of the tractor
/// (seconds at its current speed), so bricks in front stream in first.
const STREAM_LEAD_SECONDS: f32 = 3.0;
/// Most the GPU window leads by (m): the GPU column grid holds the window
/// radius plus ~45 m of lead (`voxel_march::GPU_GRID_COLUMNS`).
pub(crate) const STREAM_LEAD_MAX_M: f32 = 40.0;
/// Window bricks may wait for the render thread (built, sent, not applied)
/// before the sim stops taking more: a few frames' worth, so a slow frame
/// holds streaming back instead of queueing ever older batches.
const STREAM_IN_FLIGHT_MAX: usize = 4 * crate::loading::STREAM_BRICKS_PER_TICK;

type ResidueTiles = voxel_field::ResidueTiles;

/// F8 developer menu. A child module so it can reach `WalkablePlay`.
#[path = "dev_menu.rs"]
pub(crate) mod dev_menu;
/// Multiplayer world glue (farms, economy, vehicles, clock, permissions).
#[path = "world_net.rs"]
pub(crate) mod world_net;

#[derive(Clone)]
enum SessionSnapshot {
    Menu(Box<MenuSnapshot>),
    CharacterSelect(CharacterSelectSnapshot),
    Loading(LoadingSnapshot),
    Walkable(Box<PlaySnapshot>),
}

#[derive(Clone)]
struct PlaySnapshot {
    camera: CameraSnapshot,
    pause: PauseState,
    settings: GameSettings,
    map_data: Arc<MapData>,
    map_view: MapView,
    markers: MapMarkers,
    tractor: voxel_vehicle::VehicleState,
    /// Model of the active tractor (mesh to draw for [`Self::tractor`]).
    tractor_kind: voxel_vehicle::TractorKind,
    extra_tractors: Vec<(voxel_vehicle::TractorKind, voxel_vehicle::VehicleState)>,
    implements: Vec<voxel_vehicle::ImplementState>,
    /// Vehicle + attachment status boxes while driving.
    status_hud: Option<crate::hud::StatusStack>,
    notice: Option<(String, f32)>,
    /// The player's character (CHARACTERS.md P3): the first-person body.
    character: CharacterBody,
    /// Where the player's feet are (world space) — the body's anchor.
    player_feet: Vec3,
    /// Camera yaw/pitch (radians) for the body pose.
    camera_look: (f32, f32),
    tractor_lamps: bool,
    beacon_phase: f32,
    /// Set while driving: gauges to draw.
    vehicle_hud: Option<VehicleHud>,
    prompt: Option<String>,
    /// Seconds in play (map pulse).
    time: f32,
    nickname: String,
    money_pence: i64,
    shop: crate::shop::ShopUi,
    story: crate::story::StoryHud,
    field: Option<crate::field_hud::FieldHud>,
    /// The harvester and its beacon phase.
    combine: Option<(voxel_vehicle::Harvester, f32)>,
    /// Headers standing in the world.
    headers: Vec<voxel_vehicle::DetachedHeader>,
    /// Grandpa's feet, facing and pose.
    npc: ([f32; 3], f32, voxel_character::CharacterPose),
    /// Set while the Farm panel is open.
    farm_panel: Option<([voxel_quest::FieldStatus; 2], [crate::story::FieldCrop; 2])>,
    compass: Vec<crate::field_hud::CompassMark>,
    /// The quest log is open.
    quest_menu: bool,
    /// Game clock this tick (lighting + HUD date / time).
    clock: voxel_time::GameClock,
    /// Weather this tick (light rig, sky, surfaces, precipitation, HUD).
    weather: voxel_weather::WeatherSample,
    /// F8 developer menu (drawn when open).
    dev: dev_menu::DevMenu,
    residue_tiles: ResidueTiles,
    residue_gen: u64,
    residue_visible: bool,
    work_particles: Vec<voxel_march::WorkParticle>,
    /// Other players: (character id, feet, yaw, pose). Drivers are left out.
    remote: Vec<(u8, [f32; 3], f32, voxel_character::CharacterPose)>,
    /// Name tags (remote players, NPCs) and their range in cubes.
    name_tags: Vec<crate::nametags::NameTag>,
    tag_range: f32,
    /// Other players on the map, minimap and compass.
    player_markers: Vec<crate::map_ui::PlayerMarker>,
    /// Land card of the selected field (full map open).
    land: Option<crate::map_ui::LandInfo>,
    /// Farms panel and its data while open.
    farms: Option<(crate::farms_ui::FarmsUi, crate::farms_ui::FarmsView)>,
}

impl MarchView for SessionSnapshot {
    fn march_camera(&self) -> CameraSnapshot {
        match self {
            SessionSnapshot::Walkable(play) => play.camera,
            SessionSnapshot::Menu(_)
            | SessionSnapshot::CharacterSelect(_)
            | SessionSnapshot::Loading(_) => CameraSnapshot::TEST_OVER_SLAB,
        }
    }
}

enum SessionMode {
    Menu(Box<MenuSim>),
    CharacterSelect(Box<CharacterSelectSim>),
    Loading(Box<Loading>),
    Walkable(Box<WalkablePlay>),
}

struct WalkablePlay {
    world: BrickMap,
    fields: FieldMap,
    player: PlayerController,
    /// The player's character (CHARACTERS.md P3): id + walk-cycle state.
    character: CharacterBody,
    upload_queue: UploadQueue,
    logged_motion: bool,
    spawn: ([f32; 3], f32),
    bounds: voxel_bricks::VoxelBox,
    pause: PauseState,
    entered: bool,
    streamer: voxel_march::BrickStreamer,
    /// Builds GPU records off the sim thread; every batch to the renderer
    /// (window and edits) goes through it, in order.
    upload_builder: voxel_march::UploadBuilder,
    /// Coarse macro word channel (T2.3): the frontier's dirty grid words
    /// go to the renderer over it; whole-buffer rewrites follow grid
    /// (re)configuration.
    macro_tx: Sender<voxel_march::MacroWordBatch>,
    garage_door: voxel_walkable_map::GarageDoorSpec,
    garage_open: f32,
    map_data: Arc<MapData>,
    map_view: MapView,
    machinery: crate::machinery::Machinery,
    prompt: Option<String>,
    time: f32,
    nickname: String,
    money_pence: i64,
    /// Farms, money and assets (`docs/gameplay/FARMS_AND_ECONOMY.md`).
    economy: crate::economy::Economy,
    shop: crate::shop::ShopUi,
    /// Quests, leases and selling (`STORY_AND_PROGRESSION.md`).
    story: crate::story::Story,
    grandpa: crate::farm::Grandpa,
    farm_panel: bool,
    quest_menu: bool,
    /// Days until wheat is ripe, re-read about once a second on the porch.
    ripe_wait: Option<f32>,
    ripe_scan_timer: f32,
    /// The save's game clock (`docs/architecture/GAME_TIME.md`). Advanced
    /// once per sim step with real dt while the pause menu is closed.
    /// Systems that need game time read it here each tick.
    clock: voxel_time::GameClock,
    /// Real seconds since `clock.json` was last written.
    clock_save_timer: f32,
    /// The save's weather (`docs/architecture/WEATHER.md`), advanced right
    /// after the clock from its elapsed game time; saved with it. The F8
    /// dev menu drives it through `voxel_weather::Weather`'s dev API.
    weather: voxel_weather::Weather,
    /// F8 developer menu (`docs/ux/DEV_MENU.md`).
    dev: dev_menu::DevMenu,
    particles: voxel_field::ParticlePool,
    particles_on: bool,
    residue_visible: bool,
    /// F8 paint: kind 1–3 and amount 1–3. Radius in cubes.
    residue_kind: u8,
    residue_amount: u8,
    residue_radius: i32,
    /// The save's world seed (open world). The multiplayer host sends it
    /// to joiners (`world_sync::world_info`) once the session lands.
    #[allow(dead_code)]
    seed: u64,
    /// Open-world chunks built and dropped round the player.
    frontier: crate::frontier::FrontierStream,
    /// View distance applied to the streamer and frontier (`None` until
    /// the first tick checks the settings).
    view: Option<crate::settings::Resolved>,
    /// Open-world layout (field numbers for the multiplayer field state).
    layout: Arc<voxel_walkable_map::FrontierLayout>,
    /// Multiplayer session (host or guest); `None` while single player.
    net: Option<NetSession>,
    /// Farms panel (K / pause menu).
    farms_ui: crate::farms_ui::FarmsUi,
    farms_pending: Option<crate::economy::RequestId>,
    land_pending: Option<crate::economy::RequestId>,
    /// Open the panel next tick (a visitor's first join).
    farms_open_request: bool,
    /// Registry revision + name the work rights were built for.
    rights_key: Option<(u32, String)>,
    /// Host applying a guest's F8 action: the guest's pose and name.
    dev_actor: Option<([f32; 3], f32)>,
    dev_actor_name: Option<String>,
}

impl Drop for WalkablePlay {
    /// Leaving play (Main Menu, quit) writes the clock, the fields and the weather.
    fn drop(&mut self) {
        let c = self.frontier.cache_stats();
        log::info!(
            "open-world cache: {} hits, {} misses, {} prefetched ({} used), {} chunks in {} MiB ({} KiB each), {} evicted",
            c.hits,
            c.misses,
            c.prefetched,
            c.prefetch_hits,
            c.entries,
            c.bytes >> 20,
            c.bytes_per_chunk() >> 10,
            c.evictions
        );
        let m = self.frontier.macro_stats();
        log::info!(
            "macro summaries: {} blocks ({} MiB), {} mounts, {} evicts, {} resyncs, {} aliases (grid side {})",
            m.blocks,
            m.bytes >> 20,
            m.mounts,
            m.evicts,
            m.resyncs,
            m.aliases,
            self.frontier.macro_grid_side()
        );
        // A guest's clock and weather are the host's: never saved.
        if self.net_role() != Some(NetRole::Guest) {
            crate::clock::save(&self.clock);
            crate::weather::save(&self.weather);
            vehicle_net::save_extras(&self.machinery);
            self.economy.save();
        }
        crate::crop_growth::save(&self.fields);
        self.story.save(&self.machinery);
        crate::saves::flush_meta();
    }
}

/// Applies the settings that shape the open world to a running session
/// (cheap when nothing changed: called every tick).
fn apply_world_settings(play: &mut WalkablePlay, settings: &GameSettings) {
    play.frontier
        .set_cache_capacity(settings.world_cache_bytes());
    // View distance: GPU budget and grid (the window difference streams
    // under the usual per-tick budget), frontier radii (farther chunks
    // queue nearest first; insert / drop keep their time slices, so the
    // tick budget holds at any radius and the outer ring fills in later).
    let view = crate::settings::resolve_distance(settings);
    if play.view != Some(view) {
        if let Some(old) = play.view {
            log::info!(
                "view distance: {} @ {:.0}% ({} → {} bricks, land {:.0} m)",
                settings.view_distance.label(),
                settings.view_distance_scale * 100.0,
                old.params.gpu_bricks,
                view.params.gpu_bricks,
                view.load_m()
            );
        }
        play.view = Some(view);
        play.streamer
            .set_limits(view.params.gpu_bricks, view.params.grid_half);
        play.frontier
            .set_radii(view.params.load_radius, view.params.drop_radius);
    }
}

struct BootSim {
    mode: SessionMode,
    play_intent: Arc<Mutex<Option<MenuAction>>>,
    upload_tx: Sender<voxel_march::BrickUploadBatch>,
    /// Coarse macro word channel (T2.3); cloned into [`WalkablePlay`].
    macro_tx: Sender<voxel_march::MacroWordBatch>,
    overlay_enabled: Arc<AtomicBool>,
    heatmap_enabled: Arc<AtomicBool>,
    shadow_technique: Arc<AtomicU32>,
    gpu_resident: Arc<AtomicU32>,
    settings: Arc<Mutex<GameSettings>>,
    allow_mouse_lock: bool,
    pause_shot: bool,
    surface_size: Arc<Mutex<(u32, u32)>>,
    shop_capture_requested: bool,
    dev_capture_requested: bool,
    /// A join in progress (menu → connecting → select → loading).
    join: Option<JoinFlow>,
    /// What the character select screen is for.
    select_ctx: SelectCtx,
    /// Start the embedded host as soon as the loaded world lands.
    host_on_load: bool,
}

/// What the character select screen decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SelectCtx {
    NewGame { host: bool },
    Join,
}

/// A join attempt before play: the handle, the host's world, and events
/// that arrived while the world was still loading.
struct JoinFlow {
    net: NetHandle,
    addr: SocketAddrV4,
    /// Joined with an invite code: the address is never shown.
    invite: bool,
    info: Option<voxel_net::WorldInfo>,
    queued: Vec<NetEvent>,
}

/// Player-facing text for a failed join. A refused connection gets the
/// port-forwarding hint; invite joins never reveal the address.
fn join_failure_message(error: &crate::net::JoinError, invite: bool) -> String {
    match error {
        crate::net::JoinError::Refused if invite => format!(
            "If you're guaranteed that this is a correct code the host needs to port forward port {} as connection was refused!",
            voxel_net::DEFAULT_PORT
        ),
        crate::net::JoinError::Refused => format!(
            "The connection was refused. Check the IP and port, and that the host has port {} forwarded.",
            voxel_net::DEFAULT_PORT
        ),
        other => other.message(),
    }
}

/// Which save slot a menu action touches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SlotPlan {
    /// Create the lowest free slot (new world).
    Create,
    /// Most recently played slot.
    Recent,
    Slot(u32),
    /// Nothing to activate (joins use the guest folder).
    None,
}

fn slot_plan(action: MenuAction) -> SlotPlan {
    match action {
        MenuAction::NewGame { .. } => SlotPlan::Create,
        MenuAction::Continue { .. } => SlotPlan::Recent,
        MenuAction::LoadSlot { slot, .. } => SlotPlan::Slot(slot),
        MenuAction::Join { .. } | MenuAction::Quit => SlotPlan::None,
    }
}

/// Activates the save slot for `action` (R7: a vanished slot is `NotFound`).
fn prepare_slot(action: MenuAction) -> Result<(), SaveError> {
    // Character persistence (CHARACTERS.md P4): a new world records the
    // chosen character in the save meta; Continue restores it.
    match slot_plan(action) {
        SlotPlan::Create => {
            crate::saves::create_slot()?;
            crate::story::reset_for_new_game();
            crate::profile::save_meta_character(crate::profile::character_id());
        }
        SlotPlan::Recent => {
            let slot = crate::saves::most_recent().ok_or(SaveError::NotFound)?;
            crate::saves::activate(slot.id)?;
            restore_character();
        }
        SlotPlan::Slot(id) => {
            crate::saves::activate(id)?;
            restore_character();
        }
        SlotPlan::None => {}
    }
    Ok(())
}

fn restore_character() {
    if let Some(id) = crate::profile::meta_character() {
        crate::profile::save_character_id(id);
    }
}

/// Text for the menu when a joined session ends.
fn session_end_message(error: &JoinError) -> String {
    match error {
        JoinError::Closed => "The host ended the game.".into(),
        other => other.message(),
    }
}

/// Invite popup state from the public-IP lookup.
fn invite_from_lookup(
    state: LookupState,
    port: u16,
    lan: impl FnOnce() -> Option<std::net::Ipv4Addr>,
) -> InviteState {
    match state {
        LookupState::Pending => InviteState::Looking,
        LookupState::Failed(e) => {
            InviteState::Failed(format!("Could not find your public IP: {e}"))
        }
        LookupState::Found(ip) => InviteState::Ready {
            code: voxel_net::encode_invite(SocketAddrV4::new(ip, port)),
            lan: lan().map(|l| format!("{l}:{port}")),
        },
    }
}

/// Smooths `shown` toward `target` (poses arrive at 20 Hz).
fn smooth_toward(shown: [f32; 3], target: [f32; 3], dt: f32) -> [f32; 3] {
    let far = (0..3).any(|i| (target[i] - shown[i]).abs() > 24.0);
    if far {
        return target;
    }
    let k = 1.0 - (-dt * 14.0).exp();
    [
        shown[0] + (target[0] - shown[0]) * k,
        shown[1] + (target[1] - shown[1]) * k,
        shown[2] + (target[2] - shown[2]) * k,
    ]
}

fn smooth_yaw(shown: f32, target: f32, dt: f32) -> f32 {
    let tau = std::f32::consts::TAU;
    let mut d = (target - shown) % tau;
    if d > tau / 2.0 {
        d -= tau;
    } else if d < -tau / 2.0 {
        d += tau;
    }
    shown + d * (1.0 - (-dt * 14.0).exp())
}

/// Another player as this client shows them.
struct RemotePeer {
    character: u8,
    body: CharacterBody,
    shown: [f32; 3],
    yaw: f32,
    driving: bool,
    has_pose: bool,
    target: Pose,
    /// Player name as joined (name tags, farms).
    name: String,
    /// Seconds since the last pose (markers go stale).
    pose_age: f32,
}

/// A running host or guest session inside play.
struct NetSession {
    handle: NetHandle,
    lookup: Option<PublicIpLookup>,
    peers: HashMap<PeerId, RemotePeer>,
    /// Events that arrived before the world existed.
    queued: Vec<NetEvent>,
    /// Host: the info sent to joiners (only the clock changes).
    info: Option<voxel_net::WorldInfo>,
    info_timer: f32,
    /// Farms, seats and clock traffic (`world_net`).
    world: world_net::WorldNet,
}

impl NetSession {
    fn new(handle: NetHandle, info: Option<voxel_net::WorldInfo>, lookup: bool) -> Self {
        Self {
            handle,
            lookup: lookup.then(PublicIpLookup::start),
            peers: HashMap::new(),
            queued: Vec::new(),
            info,
            info_timer: 0.0,
            world: world_net::WorldNet::default(),
        }
    }

    fn peer_joined(&mut self, id: PeerId, name: String, character: u8) {
        let character = voxel_character::CharacterCatalog::def(character).map_or(1, |d| d.id);
        self.peers.insert(
            id,
            RemotePeer {
                character,
                body: CharacterBody::new(character),
                shown: [0.0; 3],
                yaw: 0.0,
                driving: false,
                has_pose: false,
                target: Pose {
                    feet: [0.0; 3],
                    yaw: 0.0,
                    driving: false,
                },
                name,
                pose_age: 0.0,
            },
        );
    }
}

const WORLD_INFO_REFRESH_SECONDS: f32 = 5.0;

impl WalkablePlay {
    /// Opens the world to other players (embedded host on the default port).
    fn start_host(&mut self) -> Result<(), String> {
        let map = std::fs::read(crate::loading::world_map_path_for(self.seed)).unwrap_or_default();
        let info = crate::world_sync::world_info(self.seed, self.spawn.0, &map, &self.clock);
        let port = voxel_net::DEFAULT_PORT;
        let config = HostConfig {
            port,
            username: crate::profile::nickname(),
            character: crate::profile::character_id(),
            world_info: info.clone(),
        };
        match NetHandle::host(config) {
            Ok(handle) => {
                log::info!("hosting on port {port}");
                self.net = Some(NetSession::new(handle, Some(info), true));
                Ok(())
            }
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => Err(format!(
                "Port {port} is in use. Close the other game or server using it and try again."
            )),
            Err(e) => Err(format!("Could not start hosting: {e}")),
        }
    }

    /// "Invite a player" was clicked: host if still offline, then look up
    /// the public address (guests just show the code they joined with).
    fn request_invite(&mut self) {
        let was = self.pause.invite.clone();
        let mut fresh = false;
        match &self.net {
            None => {
                if let Err(msg) = self.start_host() {
                    self.pause.invite = InviteState::Failed(msg);
                    return;
                }
                fresh = true;
            }
            Some(net) if net.handle.role() == NetRole::Guest => {
                self.pause.invite = match net.handle.remote_addr() {
                    Some(addr) => InviteState::Ready {
                        code: voxel_net::encode_invite(addr),
                        lan: None,
                    },
                    None => InviteState::Failed("Not connected to a host.".into()),
                };
                return;
            }
            Some(_) => {}
        }
        if let Some(net) = self.net.as_mut()
            && (net.lookup.is_none()
                || (!fresh && matches!(was, InviteState::Failed(_) | InviteState::Unavailable)))
        {
            net.lookup = Some(PublicIpLookup::start());
        }
        self.pause.invite = InviteState::Looking;
    }

    /// Looking → Ready / Failed once the public address is known.
    fn update_invite(&mut self) {
        if self.pause.invite != InviteState::Looking {
            return;
        }
        let Some(net) = self.net.as_mut() else {
            return;
        };
        let port = net.handle.local_port().unwrap_or(voxel_net::DEFAULT_PORT);
        let Some(lookup) = net.lookup.as_mut() else {
            return;
        };
        self.pause.invite =
            invite_from_lookup(lookup.poll(), port, crate::net::public_ip::local_lan_ipv4);
    }

    /// One multiplayer tick: pose out, events in, host field state out.
    /// Returns a message when a joined session ended.
    fn net_tick(&mut self, dt: f32) -> Option<String> {
        self.update_invite();
        let Some(net) = self.net.as_mut() else {
            self.pause.net_role = PauseNetRole::Offline;
            return None;
        };
        let role = net.handle.role();
        self.pause.net_role = match role {
            NetRole::Host => PauseNetRole::Host,
            NetRole::Guest => PauseNetRole::Guest,
        };
        let pose = match self.machinery.driven_state() {
            Some(s) => Pose {
                feet: s.pos,
                yaw: s.yaw,
                driving: true,
            },
            None => Pose {
                feet: self.player.feet_position(),
                yaw: self.player.camera_pose().yaw,
                driving: false,
            },
        };
        net.handle.send_pose(pose);
        let mut events = std::mem::take(&mut net.queued);
        events.extend(net.handle.poll());
        let mut ended = None;
        let mut msgs: Vec<(PeerId, crate::net::GameMsg)> = Vec::new();
        let (mut joined, mut left) = (Vec::new(), Vec::new());
        for event in events {
            match event {
                NetEvent::PlayerJoined {
                    id,
                    name,
                    character,
                } => {
                    net.peer_joined(id, name, character);
                    joined.push(id);
                }
                NetEvent::PlayerLeft { id } => {
                    net.peers.remove(&id);
                    left.push(id);
                }
                NetEvent::SkinChanged { id, character } => {
                    if let Some(p) = net.peers.get_mut(&id) {
                        p.character =
                            voxel_character::CharacterCatalog::def(character).map_or(1, |d| d.id);
                        p.body = CharacterBody::new(p.character);
                    }
                }
                NetEvent::Poses(list) => {
                    for (id, pose) in list {
                        if !net.peers.contains_key(&id) {
                            let name = net
                                .handle
                                .names()
                                .into_iter()
                                .find(|(i, _)| *i == id)
                                .map_or_else(|| "Player".to_string(), |(_, n)| n);
                            net.peer_joined(id, name, 1);
                        }
                        if let Some(p) = net.peers.get_mut(&id) {
                            p.pose_age = 0.0;
                            if !p.has_pose {
                                p.shown = pose.feet;
                                p.yaw = pose.yaw;
                                p.has_pose = true;
                            }
                            p.target = pose;
                            p.driving = pose.driving;
                        }
                    }
                }
                NetEvent::WorldStatus(status) => {
                    match crate::world_sync::apply_world_status(&mut self.fields, &status) {
                        Ok(stats) => log::info!(
                            "world status: {} fields, layout applied: {stats:?}",
                            status.fields.len()
                        ),
                        Err(e) => log::warn!("world status layout rejected: {e}"),
                    }
                }
                NetEvent::Failed(e) if role == NetRole::Guest => {
                    ended = Some(session_end_message(&e));
                }
                NetEvent::Msg { from, msg } => msgs.push((from, msg)),
                NetEvent::Failed(_) | NetEvent::Connected { .. } | NetEvent::WorldInfo(_) => {}
            }
        }
        for p in net.peers.values_mut() {
            p.pose_age += dt;
            if !p.has_pose {
                continue;
            }
            let before = p.shown;
            p.shown = smooth_toward(p.shown, p.target.feet, dt);
            p.yaw = smooth_yaw(p.yaw, p.target.yaw, dt);
            let (dx, dz) = (p.shown[0] - before[0], p.shown[2] - before[2]);
            let speed = if dt > 0.0 {
                (dx * dx + dz * dz).sqrt() / dt
            } else {
                0.0
            };
            p.body.advance(speed, dt);
        }
        if role == NetRole::Host {
            if net.handle.wants_world_status() {
                let owned: Vec<u16> = self
                    .economy
                    .registry()
                    .farm(voxel_farms::HOMESTEAD_FARM)
                    .map(|f| f.fields.iter().copied().collect())
                    .unwrap_or_default();
                net.handle
                    .publish_world_status(crate::world_sync::world_status(
                        &self.fields,
                        &self.map_data.plots,
                        &self.layout,
                        &self.clock,
                        &owned,
                    ));
            }
            net.info_timer += dt;
            if net.info_timer >= WORLD_INFO_REFRESH_SECONDS
                && let Some(info) = net.info.as_mut()
            {
                net.info_timer = 0.0;
                info.game_seconds = self.clock.seconds_since_epoch();
                net.handle.update_world_info(info.clone());
            }
        }
        self.world_inbound(role, msgs, &joined, &left);
        ended
    }

    /// Other players to draw (drivers are inside their vehicle).
    fn remote_draw(&self) -> Vec<(u8, [f32; 3], f32, voxel_character::CharacterPose)> {
        let Some(net) = &self.net else {
            return Vec::new();
        };
        let mut ids: Vec<&PeerId> = net.peers.keys().collect();
        ids.sort_unstable();
        ids.into_iter()
            .filter_map(|id| net.peers.get(id))
            .filter(|p| p.has_pose && !p.driving)
            .map(|p| (p.character, p.shown, p.yaw, p.body.pose()))
            .collect()
    }
}

impl BootSim {
    /// Back to the main menu (optionally with an error popup). Dropping the
    /// old mode saves a running world; `deactivate` then releases the slot.
    fn back_to_menu(&mut self, step: &StepContext<'_>, error: Option<String>, deactivate: bool) {
        let mut menu = MenuSim::new(
            true,
            Arc::clone(&self.play_intent),
            Arc::clone(&self.surface_size),
            Arc::clone(&self.settings),
            MenuShot::Main,
        );
        if let Some(message) = error {
            menu.show_error(message);
        }
        self.mode = SessionMode::Menu(Box::new(menu));
        self.join = None;
        self.host_on_load = false;
        if deactivate {
            crate::saves::deactivate();
        }
        step.app.set_cursor_captured(false);
    }

    /// Menu → Connecting…: starts the join in the background.
    fn begin_join(&mut self, addr: SocketAddrV4, invite: bool) {
        if self.join.is_some() {
            return;
        }
        if invite {
            log::info!("joining a game by invite code");
        } else {
            log::info!("joining {addr}");
        }
        let net = NetHandle::join(addr, crate::profile::nickname(), 1);
        self.join = Some(JoinFlow {
            net,
            addr,
            invite,
            info: None,
            queued: Vec::new(),
        });
        if let SessionMode::Menu(menu) = &mut self.mode {
            menu.set_connecting(Some("Attempting to establish connection...".into()));
        }
    }

    /// Drives a join before play: failures, cancel, the host's world.
    fn poll_join(&mut self, step: &StepContext<'_>) {
        if matches!(self.mode, SessionMode::Walkable(_)) {
            return;
        }
        let Some(flow) = self.join.as_mut() else {
            return;
        };
        if let SessionMode::Menu(menu) = &mut self.mode
            && menu.take_cancel_join()
        {
            menu.set_connecting(None);
            self.join = None;
            return;
        }
        let mut failed = None;
        let mut info = None;
        for event in flow.net.poll() {
            match event {
                NetEvent::Failed(e) => {
                    failed = Some(join_failure_message(&e, flow.invite));
                    break;
                }
                NetEvent::WorldInfo(i) if flow.info.is_none() => info = Some(i),
                other => flow.queued.push(other),
            }
        }
        if let Some(message) = failed {
            let loading = matches!(self.mode, SessionMode::Loading(_));
            if let SessionMode::Menu(menu) = &mut self.mode {
                menu.set_connecting(None);
                menu.show_error(message);
                self.join = None;
            } else {
                self.back_to_menu(step, Some(message), loading);
            }
            return;
        }
        let Some(info) = info else {
            return;
        };
        flow.info = Some(info.clone());
        crate::profile::remember_server(flow.addr, flow.invite);
        match crate::profile::mp_skin(info.seed) {
            Some(id) => {
                flow.net.set_skin(id);
                self.start_join_loading(&info);
            }
            None => {
                self.select_ctx = SelectCtx::Join;
                self.mode = SessionMode::CharacterSelect(Box::new(CharacterSelectSim::new(
                    1,
                    Arc::clone(&self.surface_size),
                )));
                step.app.set_cursor_captured(false);
            }
        }
    }

    /// Loads the host's world (its seed and clock) into the guest folder.
    fn start_join_loading(&mut self, info: &voxel_net::WorldInfo) {
        let Some((addr, invite)) = self.join.as_ref().map(|j| (j.addr, j.invite)) else {
            return;
        };
        crate::saves::activate_guest();
        crate::world_seed::for_join(info.seed);
        self.host_on_load = false;
        let world = self
            .settings
            .lock()
            .map(|s| crate::loading::WorldStart::from_settings(&s))
            .unwrap_or_default();
        self.mode = SessionMode::Loading(Box::new(Loading::start(
            MenuAction::Join { addr, invite },
            self.upload_tx.clone(),
            Arc::clone(&self.gpu_resident),
            world,
            Some(JoinPlan {
                seed: info.seed,
                game_seconds: info.game_seconds,
            }),
        )));
    }

    fn enter_walkable(&mut self, action: MenuAction) -> Result<(), SaveError> {
        prepare_slot(action)?;
        self.host_on_load = action.hosts();
        log::info!("Boot session: {action:?} → loading screen (same EventLoop)");
        let world = self
            .settings
            .lock()
            .map(|s| crate::loading::WorldStart::from_settings(&s))
            .unwrap_or_default();
        self.mode = SessionMode::Loading(Box::new(Loading::start(
            action,
            self.upload_tx.clone(),
            Arc::clone(&self.gpu_resident),
            world,
            None,
        )));
        Ok(())
    }

    fn apply_live_settings(&self, step: &StepContext<'_>) {
        let Ok(settings) = self.settings.lock() else {
            return;
        };
        step.app.set_vsync(settings.vsync);
        step.app.set_fullscreen(settings.fullscreen);
        step.app.set_max_fps(settings.max_fps);
        self.shadow_technique
            .store(settings.shadow_technique().pack(), Ordering::Relaxed);
        self.overlay_enabled
            .store(settings.show_overlay, Ordering::Relaxed);
    }
}

impl Simulation for BootSim {
    type Snapshot = SessionSnapshot;

    fn fixed_update(&mut self, step: &StepContext<'_>) {
        let _tick = matches!(self.mode, SessionMode::Walkable(_)).then(|| scope(Probe::SimTick));
        self.apply_live_settings(step);
        self.poll_join(step);
        let mut enter_play = None;
        let mut leave_to_menu = false;
        let mut leave_error: Option<String> = None;
        let mut select_result = None;
        match &mut self.mode {
            SessionMode::Menu(menu) => {
                menu.fixed_update(step);
                enter_play = self
                    .play_intent
                    .lock()
                    .ok()
                    .and_then(|mut g| g.take())
                    .filter(|action| action.enters_play());
            }
            SessionMode::CharacterSelect(select) => {
                select.fixed_update(step);
                select_result = select.take_result();
            }
            SessionMode::Loading(loading) => {
                if let Some(loaded) = loading.poll() {
                    log::info!("Loading done → play");
                    let mut pause = PauseState::default();
                    if self.pause_shot {
                        pause.open_pause();
                    }
                    if let Ok(size) = self.surface_size.lock() {
                        pause.surface = *size;
                    }
                    let mut machinery = crate::machinery::Machinery::new(
                        loaded.tractor_spawn,
                        &loaded.implement_spawns,
                        &loaded.tutorial_attachment_spawns,
                    );
                    let yard = loaded.tractor_spawn.position_voxels;
                    let interactive = self.allow_mouse_lock
                        && crate::shots::PLAY_SHOTS.get().is_none()
                        && crate::tractor_shots::TRACTOR_SHOTS.get().is_none();
                    let mut story = crate::story::Story::load(
                        &mut machinery,
                        loaded.silo_grate,
                        [yard[0], yard[2]],
                        interactive,
                    );
                    let guest = self.join.is_some();
                    story.set_guest(guest);
                    if !guest {
                        vehicle_net::load_extras(&mut machinery);
                    }
                    let economy = if guest {
                        crate::economy::Economy::new_guest(&crate::profile::nickname())
                    } else {
                        let areas = world_net::field_areas(&loaded.map_data.plots, &loaded.layout);
                        crate::economy::Economy::load_or_new(
                            &crate::profile::nickname(),
                            &world_net::permanent_fields(&loaded.map_data.plots),
                            &areas,
                        )
                    };
                    if !guest {
                        crate::saves::set_meta_seed(loaded.seed);
                    }
                    let join_flow = self.join.take();
                    let host_on_load = std::mem::take(&mut self.host_on_load);
                    let radius = crate::frontier::LOAD_RADIUS as u32;
                    story.set_pumps(&loaded.refuel_spots);
                    story.garage = Some(loaded.garage_door);
                    let grandpa = crate::farm::Grandpa::new(&loaded.world);
                    self.mode = SessionMode::Walkable(Box::new(WalkablePlay {
                        grandpa,
                        farm_panel: false,
                        quest_menu: false,
                        ripe_wait: None,
                        ripe_scan_timer: 0.0,
                        world: loaded.world,
                        fields: loaded.fields,
                        player: loaded.player,
                        character: CharacterBody::new(crate::profile::character_id()),
                        upload_queue: UploadQueue::with_default_budget(),
                        logged_motion: false,
                        spawn: loaded.spawn,
                        bounds: loaded.bounds,
                        pause,
                        entered: false,
                        streamer: loaded.streamer,
                        upload_builder: voxel_march::UploadBuilder::new(self.upload_tx.clone()),
                        macro_tx: self.macro_tx.clone(),
                        garage_door: loaded.garage_door,
                        garage_open: 0.0,
                        map_data: loaded.map_data,
                        map_view: MapView::default(),
                        machinery,
                        prompt: None,
                        time: 0.0,
                        nickname: crate::profile::nickname(),
                        money_pence: economy.balance_pence(),
                        economy,
                        shop: crate::shop::ShopUi::default(),
                        story,
                        clock: loaded.clock,
                        clock_save_timer: 0.0,
                        weather: loaded.weather,
                        dev: dev_menu::DevMenu::default(),
                        particles: voxel_field::ParticlePool::new(),
                        particles_on: true,
                        residue_visible: true,
                        residue_kind: 1,
                        residue_amount: 2,
                        residue_radius: 8,
                        seed: loaded.seed,
                        frontier: loaded.frontier,
                        view: None,
                        layout: loaded.layout,
                        net: None,
                        farms_ui: crate::farms_ui::FarmsUi::new(),
                        farms_pending: None,
                        land_pending: None,
                        farms_open_request: false,
                        rights_key: None,
                        dev_actor: None,
                        dev_actor_name: None,
                    }));
                    if let SessionMode::Walkable(play) = &mut self.mode {
                        if let Some(flow) = join_flow {
                            flow.net.world_ready(radius);
                            let mut net = NetSession::new(flow.net, None, false);
                            net.queued = flow.queued;
                            play.net = Some(net);
                            play.pause.net_role = PauseNetRole::Guest;
                        } else if host_on_load && let Err(msg) = play.start_host() {
                            play.machinery.notice = Some((msg, 6.0));
                        }
                    }
                }
            }
            SessionMode::Walkable(play) => {
                if let Ok(size) = self.surface_size.lock() {
                    play.pause.surface = *size;
                }
                if !play.entered {
                    play.entered = true;
                    if let Some(kind) = crate::shop::SHOP_SHOT.get().copied() {
                        let stand = kind.stand();
                        play.player = PlayerController::with_default_config(stand.feet, stand.yaw);
                        play.player.snap_to_world(&play.world);
                        play.streamer.update(play.player.feet_position());
                        play.shop.open_shop(kind);
                        step.app.request_focus();
                        step.app.set_cursor_captured(false);
                        log::info!("Shop capture: {} at {:?}", kind.title(), stand.feet);
                    } else if let Some(tab) = dev_menu::DEV_MENU_START.get().copied() {
                        play.dev.tab = tab;
                        if let Ok(size) = self.surface_size.lock() {
                            play.dev.surface = *size;
                        }
                        let feet = play.player.feet_position();
                        play.dev.open_menu(&play.clock, feet);
                        step.app.request_focus();
                        step.app.set_cursor_captured(false);
                    } else if crate::loading::MOW_FIELD.load(std::sync::atomic::Ordering::Relaxed) {
                        mow_tutorial_field(play);
                        if std::env::var_os("VOXEL_HIDE_RESIDUE").is_some() {
                            play.residue_visible = false;
                            play.fields.set_residue_visible(false);
                            play.fields.stamp_all(&mut play.world);
                        }
                        if self.allow_mouse_lock && !play.pause.open {
                            step.app.request_focus();
                            step.app.set_cursor_captured(true);
                        }
                        log::info!("Mowed field ready for capture");
                    } else if self.allow_mouse_lock && !play.pause.open {
                        step.app.request_focus();
                        step.app.set_cursor_captured(true);
                        log::info!("Map loaded: focused window and locked mouse");
                    }
                }
                if crate::shop::SHOP_SHOT.get().is_some()
                    && play.time >= 1.2
                    && play.shop.open.is_some()
                    && !step.app.capture_pending()
                    && !self.shop_capture_requested
                {
                    if let Some(path) = crate::shop::SHOP_CAPTURE.get() {
                        self.shop_capture_requested = true;
                        step.app.capture_next_frame(path.clone());
                        log::info!("Shop buy screen capture → {path}");
                    }
                }
                if play.dev.open
                    && play.time >= 2.0
                    && !step.app.capture_pending()
                    && !self.dev_capture_requested
                    && let Some(path) = dev_menu::DEV_MENU_CAPTURE.get()
                {
                    self.dev_capture_requested = true;
                    step.app.capture_next_frame(path.clone());
                    log::info!("Developer menu capture ({}) → {path}", play.dev.tab.id());
                }
                let (binds, sensitivity, controller_sensitivity, pad_bindings) = self
                    .settings
                    .lock()
                    .map(|s| {
                        (
                            s.binds.clone(),
                            s.mouse_sensitivity,
                            s.controller_sensitivity,
                            s.pad_bindings.clone(),
                        )
                    })
                    .unwrap_or_else(|_| {
                        (
                            crate::settings::ControlBinds::default(),
                            1.0,
                            1.0,
                            voxel_input::bindings::default_pad_bindings(),
                        )
                    });
                step.app.set_pad_bindings(pad_bindings);
                step.app.set_wheel_profile(
                    self.settings
                        .lock()
                        .map(|s| s.wheel.profile())
                        .unwrap_or_default(),
                );
                play.time += step.dt;
                if play
                    .net
                    .as_ref()
                    .is_none_or(|n| n.handle.role() == NetRole::Host)
                {
                    crate::saves::record_play(step.dt);
                }
                let menus = scope(Probe::Menus);
                // The welcome modal takes all input until OK.
                let modal = play.story.modal && !play.pause.open;
                if modal {
                    let cursor = step.input.cursor_position();
                    play.story.ok_hover =
                        cursor.is_some_and(|(x, y)| crate::story::hit_ok(play.pause.surface, x, y));
                    let ok = step.input.key_pressed(binds.key(BindAction::Confirm))
                        || step.input.key_pressed(voxel_engine::input::KeyCode::Escape)
                        || (play.story.ok_hover
                            && step
                                .input
                                .mouse_button_pressed(voxel_engine::input::MouseButton::Left));
                    if ok {
                        play.story.accept_modal();
                    }
                    if self.allow_mouse_lock {
                        step.app.set_cursor_captured(ok);
                    }
                }
                // Farms panel (K, pause menu, a visitor's first join): a
                // window over play that frees the mouse.
                let farms_was_open = play.farms_ui.is_open();
                if !modal
                    && !play.pause.open
                    && play.shop.open.is_none()
                    && !play.dev.open
                    && !play.map_view.open
                    && !farms_was_open
                    && (play.farms_open_request
                        || step.input.key_pressed(voxel_engine::input::KeyCode::KeyK))
                {
                    play.farms_open_request = false;
                    play.farms_ui.open();
                    play.quest_menu = false;
                    play.farm_panel = false;
                    step.app.set_cursor_captured(false);
                }
                if play.farms_ui.is_open() && !play.pause.open {
                    let view = play.farms_view();
                    let surface = play.pause.surface;
                    match play.farms_ui.tick(step, surface, &view) {
                        crate::farms_ui::FarmsOutcome::Close => {
                            play.farms_ui.close();
                            if self.allow_mouse_lock {
                                step.app.set_cursor_captured(true);
                            }
                        }
                        out => play.farms_outcome(out),
                    }
                }
                let farms_open = play.farms_ui.is_open();
                // F8 developer menu (docs/ux/DEV_MENU.md): opens over play
                // and frees the mouse; the world and the clock keep running.
                let mut dev_consumed_esc = false;
                if let Ok(size) = self.surface_size.lock() {
                    play.dev.surface = *size;
                }
                if !modal && !play.pause.open && play.shop.open.is_none() && !farms_open {
                    let env = dev_menu::DevEnv {
                        overlay: &self.overlay_enabled,
                        settings: &self.settings,
                        sensitivity,
                    };
                    if step.input.key_pressed(binds.key(BindAction::DevMenu)) {
                        if play.dev.open {
                            play.dev.close();
                            if self.allow_mouse_lock {
                                step.app.set_cursor_captured(true);
                            }
                        } else if crate::build_mode::dev_menu_gate(
                            crate::build_mode::is_production(),
                        ) {
                            // R1.7 / D4: F8 is a no-op in production.
                            play.map_view.open = false;
                            let feet = play.player.feet_position();
                            play.dev.open_menu(&play.clock, feet);
                            step.app.set_cursor_captured(false);
                        }
                    } else if play.dev.open {
                        dev_menu::refresh(play, &env);
                        match play.dev.tick_input(step, &binds) {
                            dev_menu::DevInput::Close => {
                                dev_consumed_esc = true;
                                play.dev.close();
                                if self.allow_mouse_lock {
                                    step.app.set_cursor_captured(true);
                                }
                            }
                            dev_menu::DevInput::Action(action) => {
                                play.dev.status = match play.net_role() {
                                    Some(NetRole::Guest) => play.guest_dev_action(action, &env),
                                    _ => play.host_dev_action(action, &env),
                                };
                            }
                            dev_menu::DevInput::None => {}
                        }
                    }
                    if play.dev.open {
                        dev_menu::refresh(play, &env);
                    }
                }
                // Full map (M): opens over play, frees the mouse; M or Esc
                // closes it (Esc does not also open pause).
                let mut map_consumed_esc = false;
                if !modal
                    && !play.pause.open
                    && play.shop.open.is_none()
                    && !play.dev.open
                    && !farms_open
                {
                    let toggle = step.input.key_pressed(binds.key(BindAction::Map));
                    let esc = step.input.key_pressed(binds.key(BindAction::Pause));
                    if toggle || (esc && play.map_view.open) {
                        map_consumed_esc = esc;
                        let at = play
                            .machinery
                            .driven_state()
                            .map_or_else(|| play.player.feet_position(), |s| s.pos);
                        if play.map_view.open {
                            play.map_view.open = false;
                        } else {
                            play.map_view.toggle(world_to_map(at[0], at[2]));
                        }
                        log::info!(
                            "map {}",
                            if play.map_view.open {
                                "opened"
                            } else {
                                "closed"
                            }
                        );
                        if self.allow_mouse_lock {
                            step.app.set_cursor_captured(!play.map_view.open);
                        }
                    }
                    if play.map_view.open {
                        let screen = self.surface_size.lock().map(|g| *g).unwrap_or((1920, 1080));
                        play.map_view.handle_input(step, &play.map_data, screen);
                        let info = play.land_info();
                        match play.map_view.land_tick(step.input, screen, info.as_ref()) {
                            Some(crate::map_ui::LandAction::Buy(f)) => {
                                play.land_command(voxel_farms::Command::BuyLand(f));
                            }
                            Some(crate::map_ui::LandAction::Sell(f)) => {
                                play.land_command(voxel_farms::Command::SellLand(f));
                            }
                            None => {}
                        }
                    }
                }
                if !modal
                    && !play.pause.open
                    && play.shop.open.is_none()
                    && !play.dev.open
                    && !farms_open
                    && step.input.key_pressed(binds.key(BindAction::FarmPanel))
                {
                    play.farm_panel = !play.farm_panel;
                    play.quest_menu = false;
                }
                // Quest log: opens over play; its key or Esc closes it.
                let mut quest_consumed_esc = false;
                if play.map_view.open || play.shop.open.is_some() || play.dev.open || farms_open {
                    play.quest_menu = false;
                } else if !modal && !play.pause.open {
                    if step.input.key_pressed(binds.key(BindAction::QuestLog)) {
                        play.quest_menu = !play.quest_menu;
                        play.farm_panel = false;
                    } else if play.quest_menu
                        && step.input.key_pressed(binds.key(BindAction::Pause))
                    {
                        play.quest_menu = false;
                        quest_consumed_esc = true;
                    }
                }
                handle_debug_toggles(
                    step,
                    &self.overlay_enabled,
                    &self.heatmap_enabled,
                    &self.shadow_technique,
                    play.pause.open
                        || play.map_view.open
                        || play.shop.open.is_some()
                        || play.dev.open
                        || farms_open,
                    &binds,
                );
                play.player.set_mouse_sensitivity_scale(sensitivity);
                if let Ok(mut settings) = self.settings.lock() {
                    let before = settings.show_overlay;
                    settings.show_overlay = self.overlay_enabled.load(Ordering::Relaxed);
                    if settings.show_overlay != before {
                        settings.save();
                    }
                    if !modal
                        && !map_consumed_esc
                        && !dev_consumed_esc
                        && !quest_consumed_esc
                        && !play.dev.open
                        && !farms_open
                        && !farms_was_open
                        && play.shop.open.is_none()
                    {
                        match play.pause.tick(step, &mut settings, self.allow_mouse_lock) {
                            PauseOutcome::MainMenu => leave_to_menu = true,
                            PauseOutcome::Quit => step.app.request_exit(),
                            PauseOutcome::InviteRequested => play.request_invite(),
                            PauseOutcome::OpenFarms => play.farms_open_request = true,
                            PauseOutcome::None => {}
                        }
                    }
                }
                drop(menus);
                if let Some(message) = play.net_tick(step.dt) {
                    leave_to_menu = true;
                    leave_error = Some(message);
                }
                if play.net_role() == Some(NetRole::Host) {
                    let env = dev_menu::DevEnv {
                        overlay: &self.overlay_enabled,
                        settings: &self.settings,
                        sensitivity,
                    };
                    play.apply_guest_dev(&env);
                }
                // A multiplayer session keeps the world running under the
                // pause menu; only single player freezes.
                let paused = play.pause.open;
                if !paused || play.net.is_some() {
                    // Game time runs with the world (not under the pause
                    // menu). It only moves the calendar and the sun; no
                    // speed below depends on it.
                    let timer = scope(Probe::Clock);
                    play.clock.advance(step.dt as f64);
                    // Crops grow on elapsed game time (CROPS_AND_SEASONS.md).
                    // Full stalks follow a walking player; drivers see tops.
                    let detail = play.machinery.driven_state().is_none().then(|| {
                        let feet = play.player.feet_position();
                        [feet[0], feet[2]]
                    });
                    play.fields.set_detail_focus(detail);
                    let growth_focus = play
                        .machinery
                        .driven_state()
                        .map_or_else(|| play.player.feet_position(), |s| s.pos);
                    drop(timer);
                    let timer = scope(Probe::CropGrowth);
                    crate::crop_growth::tick(&mut play.fields, &play.clock, growth_focus);
                    drop(timer);
                    // Weather follows the clock's elapsed game time (time
                    // skips included); it changes no mechanics.
                    play.weather.update(&play.clock);
                    play.clock_save_timer += step.dt;
                    if play.clock_save_timer >= crate::clock::AUTOSAVE_REAL_SECONDS {
                        play.clock_save_timer = 0.0;
                        let _t = scope(Probe::Autosave);
                        if play.net_role() != Some(NetRole::Guest) {
                            crate::clock::save(&play.clock);
                            crate::weather::save(&play.weather);
                            vehicle_net::save_extras(&play.machinery);
                        }
                        crate::crop_growth::save(&play.fields);
                        play.story.save(&play.machinery);
                        crate::saves::flush_meta();
                    }
                    if let Ok(size) = self.surface_size.lock() {
                        play.shop.surface = *size;
                    }
                    if play.shop.open.is_some() {
                        if self.allow_mouse_lock {
                            step.app.set_cursor_captured(false);
                        }
                        let today = play.clock.game_days_elapsed().floor() as u64;
                        play.economy.set_today(today);
                        let tick =
                            play.shop
                                .tick(step, &binds, &mut play.economy, &mut play.machinery);
                        if matches!(
                            tick,
                            crate::shop::ShopTick::Bought | crate::shop::ShopTick::Leased
                        ) {
                            play.story.save(&play.machinery);
                        }
                        if matches!(tick, crate::shop::ShopTick::Closed) && self.allow_mouse_lock {
                            step.app.set_cursor_captured(true);
                        }
                    }
                    let mut input = player_input_from_step(step, &binds, controller_sensitivity);
                    if modal
                        || paused
                        || play.map_view.open
                        || play.shop.open.is_some()
                        || play.dev.open
                        || farms_open
                    {
                        input = voxel_player::PlayerInput::default();
                    }
                    let interact = !modal
                        && !paused
                        && !play.map_view.open
                        && play.shop.open.is_none()
                        && !play.dev.open
                        && !farms_open
                        && step.input.key_pressed(binds.key(BindAction::Interact));
                    play.prompt = None;
                    crate::lod_shots::tick(step, &self.settings);
                    crate::tractor_shots::tick(step, &mut play.machinery, &play.world);
                    let scripted = crate::shots::tick(
                        step,
                        play.time,
                        &mut play.player,
                        &mut play.machinery,
                        &play.world,
                        &mut play.fields,
                        &mut play.map_view,
                        &play.map_data,
                    );
                    if scripted {
                        // The tour drives the machinery itself this tick.
                    } else if play.machinery.driven_state().is_some() {
                        let controls = (!modal
                            && !paused
                            && !play.map_view.open
                            && !play.dev.open
                            && !farms_open)
                            .then_some((step, &binds, sensitivity));
                        play.prompt =
                            play.machinery
                                .tick(controls, &play.world, &mut play.fields, step.dt);
                        let (at, speed) = play
                            .machinery
                            .driven_state()
                            .map_or(([0.0; 3], 0.0), |s| (s.pos, s.speed));
                        let slow = speed.abs() < 1.5;
                        let action = play
                            .story
                            .action(&play.machinery, play.money_pence, true, at);
                        if let Some((action, text)) = action.filter(|_| slow) {
                            play.prompt = Some(text);
                            if interact {
                                play.story
                                    .perform(action, &mut play.machinery, &mut play.economy);
                            }
                        } else if interact && slow {
                            play.player = match &mut play.machinery.combine {
                                Some(c) if c.occupied => c.exit(&play.world, sensitivity),
                                _ => play.machinery.tractor.exit(&play.world, sensitivity),
                            };
                        } else if interact {
                            play.prompt = Some("Slow down to get out".into());
                        }
                    } else {
                        play.machinery
                            .tick(None, &play.world, &mut play.fields, step.dt);
                        let timer = scope(Probe::VehicleBoxes);
                        let boxes = play.machinery.boxes();
                        drop(timer);
                        let timer = scope(Probe::Player);
                        let solid = voxel_vehicle::WithVehicles {
                            world: &crate::walls::Walled(&play.world),
                            boxes: &boxes,
                        };
                        play.player.fixed_update(step.dt, &input, &solid);
                        drop(timer);
                        let pose = play.player.camera_pose();
                        let cam = CameraSnapshot::from_pose(pose.eye, pose.yaw, pose.pitch);
                        // Walk cycle from horizontal speed (CHARACTERS.md P3).
                        let vel = play.player.velocity();
                        let speed = (vel[0] * vel[0] + vel[2] * vel[2]).sqrt();
                        play.character.advance(speed, step.dt);
                        let f = cam.forward();
                        if play.shop.open.is_some() {
                            // Shop menu owns F / clicks.
                        } else if play.machinery.tractor.in_reach(pose.eye, [f.x, f.y, f.z]) {
                            play.prompt = Some(format!(
                                "Press F to drive the {}",
                                play.machinery.tractor.kind.name()
                            ));
                            if interact {
                                play.machinery.tractor.enter();
                                play.prompt = None;
                            }
                        } else if let Some(c) = play.machinery.combine.as_mut().filter(|c| {
                            c.h.in_reach(pose.eye, [f.x, f.y, f.z], crate::drive::ENTER_REACH)
                        }) {
                            play.prompt = Some("Press F to drive the harvester".into());
                            if interact {
                                c.enter();
                                play.prompt = None;
                            }
                        } else if let Some(i) =
                            play.machinery.parked_in_reach(pose.eye, [f.x, f.y, f.z])
                        {
                            let name = play
                                .machinery
                                .parked_kind(i)
                                .map_or("tractor", |k| k.name());
                            play.prompt = Some(format!("Press F to drive the {name}"));
                            if interact && play.machinery.take_parked(i) {
                                play.machinery.tractor.enter();
                                play.prompt = None;
                            }
                        } else if let Some((action, text)) = play.story.action(
                            &play.machinery,
                            play.money_pence,
                            false,
                            play.player.feet_position(),
                        ) {
                            play.prompt = Some(text);
                            if interact {
                                play.story
                                    .perform(action, &mut play.machinery, &mut play.economy);
                            }
                        } else if let Some(kind) =
                            crate::shop::ShopUi::nearby(play.player.feet_position())
                        {
                            play.prompt = Some(kind.prompt().into());
                            if interact {
                                play.shop.open_shop(kind);
                                if self.allow_mouse_lock {
                                    step.app.set_cursor_captured(false);
                                }
                                play.prompt = None;
                            }
                        } else if crate::farm::at_porch(play.player.feet_position()) {
                            porch(play, step, &binds, interact);
                        }
                    }
                    // Force feedback: publish this tick's intent for the
                    // DirectInput worker (docs/ux/STEERING_WHEEL.md). Every
                    // tick and every branch: a stale command would keep
                    // effects running after the player steps out or returns
                    // to the menu. The sim thread ANDs `active` with window
                    // focus, and the worker expires commands it stops seeing.
                    if let Ok(settings) = self.settings.lock() {
                        let driven = play.machinery.driven_state();
                        step.app.set_ffb(voxel_input::ffb::FfbCommand {
                            device_id: settings.wheel.selected_device.clone().unwrap_or_default(),
                            active: settings.wheel.ffb.enabled && driven.is_some(),
                            state: voxel_input::ffb::FfbState {
                                engine_on: driven.is_some_and(|s| s.engine_on),
                                rpm_frac: play.machinery.driven_rpm_frac(),
                                plowing_active: play.machinery.working_active(),
                                impact_impulse: f32::from(driven.is_some_and(|s| s.bumped)),
                            },
                            settings: settings.wheel.ffb,
                            published: std::time::Instant::now(),
                        });
                    }
                    let feet = play.player.feet_position();
                    if !crate::farm::at_porch(feet) {
                        play.ripe_scan_timer = 0.0;
                    }
                    play.grandpa.tick(feet, step.dt);
                    let homestead = play.economy.assets(voxel_farms::HOMESTEAD_FARM);
                    let owned = homestead.map(|a| &a.inventory);
                    let leased = homestead.map(|a| &a.leases);
                    let has_harvester = owned.is_some_and(|i| i.owns_harvester())
                        || leased.is_some_and(|l| l.is_leased(voxel_economy::Equipment::Harvester));
                    let headers = match (owned, leased) {
                        (Some(i), Some(l)) => crate::shop::farm_headers(i, l),
                        _ => Vec::new(),
                    };
                    play.machinery
                        .sync_harvester(has_harvester, &headers, &play.world);
                    play.story.tick(
                        &mut play.machinery,
                        &play.fields,
                        &play.clock,
                        &mut play.economy,
                    );
                    // Farms, seats, work rights, trains, snapshots, clock.
                    play.world_tick(step.dt);
                    play.money_pence = play.economy.balance_pence();
                    let feet = play
                        .machinery
                        .driven_state()
                        .map_or_else(|| play.player.feet_position(), |s| s.pos);
                    let out = play.machinery.driven_state().is_none()
                        && crate::walls::is_lost(feet, play.bounds);
                    if out {
                        log::info!("left the map at {feet:?}: respawning");
                        play.player =
                            PlayerController::with_default_config(play.spawn.0, play.spawn.1);
                        play.player.snap_to_world(&play.world);
                    }
                    let target = if play.garage_door.contains_xz(feet[0], feet[2], 280.0) {
                        1.0
                    } else {
                        0.0
                    };
                    let next_open = spring_step(play.garage_open, target, step.dt);
                    if (next_open - play.garage_open).abs() > 0.002 {
                        play.garage_open = next_open;
                        let _t = scope(Probe::Garage);
                        apply_garage_door(&mut play.world, play.garage_door, play.garage_open);
                    }
                    // Live world settings (cache cap, view distance).
                    if let Ok(settings) = self.settings.lock() {
                        apply_world_settings(play, &settings);
                    }
                    // Stream the GPU window with the player (removals and adds
                    // under a per-tick budget). While driving, centre it ahead
                    // of the tractor so the edge it drives toward loads first.
                    let stream_focus = if let Some(s) = play.machinery.driven_state() {
                        // Signed: reversing leads behind the tractor.
                        let lead = (s.speed * STREAM_LEAD_SECONDS)
                            .clamp(-STREAM_LEAD_MAX_M, STREAM_LEAD_MAX_M)
                            / voxel_bricks::VOXEL_SIZE_M;
                        let f = s.forward_xz();
                        [feet[0] + f[0] * lead, feet[1], feet[2] + f[1] * lead]
                    } else {
                        feet
                    };
                    // Vehicle velocity (cubes/s, XZ): eviction steering for
                    // the render thread (victims behind the movement go
                    // first) and the frontier's look-ahead share one value.
                    let velocity = play.machinery.driven_state().map_or([0.0; 2], |s| {
                        let v = s.speed / voxel_bricks::VOXEL_SIZE_M;
                        let f = s.forward_xz();
                        [f[0] * v, f[1] * v]
                    });
                    play.streamer.set_velocity(velocity);
                    let timer = scope(Probe::StreamWindow);
                    play.streamer.update(stream_focus);
                    drop(timer);
                    let timer = scope(Probe::StreamBatch);
                    // Bricks are copied here and built on the upload builder
                    // thread; hold back while the render thread is behind.
                    if voxel_march::bricks_in_flight() < STREAM_IN_FLIGHT_MAX
                        && let Some(batch) = play
                            .streamer
                            .take_batch_owned(&play.world, crate::loading::STREAM_BRICKS_PER_TICK)
                    {
                        play.upload_builder.send_owned(batch);
                    }
                    drop(timer);
                    let (adds, removes) = play.streamer.pending();
                    gauge(Gauge::StreamPending, (adds + removes) as u64);
                    // Idle fields stamp nothing. Harvest / driven tools only
                    // dirty columns; this budget keeps large fields cheap.
                    let stamped = play
                        .fields
                        .stamp_budgeted(&mut play.world, StampBudget::default());
                    gauge(Gauge::FieldPending, stamped.remaining as u64);
                    let events = play.fields.take_work_events();
                    // Cull against the camera on screen. The on-foot eye stays
                    // where the player got in, often more than 64 m from the tool.
                    let view = if let Some(c) = play.machinery.driven_combine() {
                        c.camera(&play.world)
                    } else if play.machinery.tractor.occupied {
                        play.machinery.tractor.camera(&play.world)
                    } else {
                        let pose = play.player.camera_pose();
                        voxel_march::CameraSnapshot::from_pose(pose.eye, pose.yaw, pose.pitch)
                    };
                    let eye = view.eye;
                    let forward = view.forward();
                    let heading = play.machinery.driven_state().map_or(view.yaw, |s| s.yaw);
                    let wet = play.weather.sample(&play.clock).wetness;
                    let timer = scope(Probe::WorkParticles);
                    play.particles.emit(
                        &events,
                        eye,
                        [forward.x, forward.y, forward.z],
                        heading,
                        wet,
                        |x, z| play.world.max_solid_y(x, z),
                    );
                    play.particles.step(step.dt);
                    drop(timer);
                    let timer = scope(Probe::DirtyUpload);
                    // The drained list fans out to the macro summaries
                    // (T2.2): player edits must propagate to the RAM tier
                    // too, not just the GPU upload queue.
                    let dirty = play.upload_queue.enqueue_dirty(&mut play.world);
                    play.frontier.sync_dirty(&play.world, &dirty);
                    drop(timer);
                    let _t = scope(Probe::Frontier);
                    // Open world: build / drop chunks round the player, ahead
                    // of a moving vehicle. Must follow `enqueue_dirty`.
                    // (`velocity` was hoisted above the streamer update so
                    // the batch hint carries it — T1.2.)
                    play.frontier.tick(
                        &mut play.world,
                        &mut play.fields,
                        &mut play.streamer,
                        feet,
                        velocity,
                    );
                    // Coarse macro words (T2.3): drain the frontier's dirty
                    // grid into the renderer channel. The first drain after
                    // (re)configuration is a whole-buffer write covering the
                    // seeded farm state; later drains are a handful of slots.
                    if let Some(u) = play.frontier.take_macro_dirty() {
                        let _ = play.macro_tx.send(voxel_march::MacroWordBatch {
                            side: u.side as u32,
                            whole: u.whole,
                            slots: u.slots,
                            words: u.words,
                        });
                    }
                    // Edits outside the window stay off the GPU (the window
                    // uploads them fresh when it reaches them).
                    let batch = play.streamer.filter(play.upload_queue.take_budgeted());
                    play.upload_builder.send(batch);
                    let (mx, mz) = (input.move_x, input.move_z);
                    let (dx, dy) = input.look_delta;
                    if (mx != 0.0 || mz != 0.0 || dx != 0.0 || dy != 0.0) && !play.logged_motion {
                        log::info!(
                            "walkable input ok: move=({mx:.0},{mz:.0}) look=({dx:.1},{dy:.1}) tick {}",
                            step.tick
                        );
                        play.logged_motion = true;
                    }
                }
            }
        }
        if leave_to_menu {
            log::info!("Leaving play → Main Menu (same EventLoop)");
            self.back_to_menu(step, leave_error.take(), true);
        }
        match select_result {
            Some(SelectResult::Confirm(id)) => match self.select_ctx {
                SelectCtx::NewGame { host } => {
                    // The chosen farmer is persisted before the world loads
                    // (CHARACTERS.md P4); the meta records it for Continue.
                    crate::profile::save_character_id(id);
                    if let Err(e) = self.enter_walkable(MenuAction::NewGame { host }) {
                        self.back_to_menu(step, Some(e.message()), false);
                    }
                }
                SelectCtx::Join => {
                    let info = self.join.as_ref().and_then(|j| j.info.clone());
                    if let Some(info) = info {
                        crate::profile::set_mp_skin(info.seed, id);
                        if let Some(j) = &self.join {
                            j.net.set_skin(id);
                        }
                        self.start_join_loading(&info);
                    } else {
                        self.back_to_menu(step, None, false);
                    }
                }
            },
            Some(SelectResult::Cancel) => {
                log::info!("Character select → Main Menu (same EventLoop)");
                self.back_to_menu(step, None, false);
            }
            None => {}
        }
        if let Some(action) = enter_play {
            if let MenuAction::Join { addr, invite } = action {
                self.begin_join(addr, invite);
            } else if action.is_new_world() {
                // New worlds pick a character first (CHARACTERS.md P4).
                self.select_ctx = SelectCtx::NewGame {
                    host: action.hosts(),
                };
                let preselect = crate::profile::character_id();
                self.mode = SessionMode::CharacterSelect(Box::new(CharacterSelectSim::new(
                    preselect,
                    Arc::clone(&self.surface_size),
                )));
                step.app.set_cursor_captured(false);
            } else if let Err(e) = self.enter_walkable(action) {
                self.back_to_menu(step, Some(e.message()), false);
            }
        }
    }

    fn snapshot(&self) -> Self::Snapshot {
        match &self.mode {
            SessionMode::Menu(menu) => SessionSnapshot::Menu(Box::new(menu.snapshot())),
            SessionMode::CharacterSelect(select) => {
                SessionSnapshot::CharacterSelect(select.snapshot())
            }
            SessionMode::Loading(loading) => SessionSnapshot::Loading(loading.snapshot()),
            SessionMode::Walkable(play) => {
                let _t = scope(Probe::Snapshot);
                let pose = play.player.camera_pose();
                let settings = self.settings.lock().map(|s| s.clone()).unwrap_or_default();
                let camera = if let Some(cam) = crate::tractor_shots::camera_override() {
                    cam
                } else if let Some(cam) = crate::lod_shots::camera_override() {
                    cam.snapshot(play.spawn.0)
                } else if let Some(c) = play.machinery.driven_combine() {
                    c.camera(&play.world)
                } else if play.machinery.tractor.occupied {
                    play.machinery.tractor.camera(&play.world)
                } else {
                    CameraSnapshot::from_pose(pose.eye, pose.yaw, pose.pitch)
                };
                let feet = play.player.feet_position();
                let (tags, markers) = play.tags_and_markers();
                SessionSnapshot::Walkable(Box::new(PlaySnapshot {
                    camera,
                    pause: play.pause.clone(),
                    settings: settings.clone(),
                    map_data: Arc::clone(&play.map_data),
                    map_view: play.map_view,
                    markers: MapMarkers {
                        player: play.machinery.driven_state().map_or(feet, |s| s.pos),
                        player_yaw: camera.yaw,
                        tractor: play.machinery.tractor.state.pos,
                        tractor_yaw: play.machinery.tractor.state.yaw,
                        driving: play.machinery.driven_state().is_some(),
                    },
                    tractor: play.machinery.tractor.state.clone(),
                    tractor_kind: play.machinery.tractor.kind,
                    extra_tractors: play.machinery.parked_tractors(),
                    implements: play
                        .machinery
                        .implements
                        .iter()
                        .map(|i| i.state.clone())
                        .collect(),
                    status_hud: play.machinery.status_stack(&settings.binds),
                    combine: play
                        .machinery
                        .combine
                        .as_ref()
                        .map(|c| (c.h.clone(), c.beacon_phase())),
                    headers: play.machinery.headers.iter().map(|w| w.header).collect(),
                    npc: (
                        play.grandpa.feet,
                        play.grandpa.yaw,
                        play.grandpa.body.pose(),
                    ),
                    farm_panel: play
                        .farm_panel
                        .then_some((play.story.fields, play.story.crops)),
                    notice: play.machinery.notice.clone(),
                    character: play.character.clone(),
                    player_feet: Vec3::from(feet),
                    camera_look: (pose.yaw, pose.pitch),
                    tractor_lamps: play.machinery.tractor.state.engine_on,
                    beacon_phase: play.machinery.tractor.beacon_phase(),
                    vehicle_hud: match play.machinery.driven_combine() {
                        Some(c) => Some(c.vehicle_hud()),
                        None => play
                            .machinery
                            .tractor
                            .occupied
                            .then(|| play.machinery.tractor.hud()),
                    },
                    prompt: play.prompt.clone(),
                    time: play.time,
                    nickname: play.nickname.clone(),
                    money_pence: play.money_pence,
                    shop: play.shop.clone(),
                    story: play.story.hud(),
                    field: {
                        let from = play.machinery.driven_state().map_or(feet, |s| s.pos);
                        let fwd = camera.forward();
                        crate::field_hud::look_or_stand(
                            &play.fields,
                            &play.map_data,
                            camera.eye,
                            [fwd.x, fwd.y, fwd.z],
                            from,
                        )
                    },
                    compass: {
                        let from = play.machinery.driven_state().map_or(feet, |s| s.pos);
                        let implements: Vec<[f32; 3]> = play
                            .machinery
                            .implements
                            .iter()
                            .map(|i| i.state.pos)
                            .collect();
                        crate::field_hud::compass_marks(
                            camera.yaw,
                            from,
                            play.machinery.tractor.state.pos,
                            &implements,
                        )
                    },
                    quest_menu: play.quest_menu,
                    clock: play.clock,
                    weather: play.weather.sample(&play.clock),
                    dev: play.dev.clone(),
                    residue_tiles: play.fields.residue_tiles(),
                    residue_gen: play.fields.residue_generation(),
                    residue_visible: play.residue_visible && play.fields.residue_visible(),
                    remote: play.remote_draw(),
                    name_tags: tags,
                    tag_range: world_net::name_tag_range_cubes(
                        settings.view_distance.params().load_m(),
                    ),
                    player_markers: markers,
                    land: play.land_info(),
                    farms: play
                        .farms_ui
                        .is_open()
                        .then(|| (play.farms_ui.clone(), play.farms_view())),
                    work_particles: play
                        .particles
                        .draws()
                        .into_iter()
                        .map(|d| voxel_march::WorkParticle {
                            pos: [d.pos[0], d.pos[1], d.pos[2], d.size * 0.5],
                            color: [d.color[0], d.color[1], d.color[2], 1.0],
                        })
                        .collect(),
                }))
            }
        }
    }
}

struct BootRenderer {
    menu: MenuRenderer,
    select: CharacterSelectRenderer,
    walkable: MarchOverlayRenderer,
    map: MapRenderer,
    ui: UiDraw,
    /// Money, toast and quest bar animation.
    fx: crate::ui_fx::UiFx,
    gpu_resident: Arc<AtomicU32>,
    settings: Arc<Mutex<GameSettings>>,
}

impl Renderer<SessionSnapshot> for BootRenderer {
    fn resize(&mut self, surface: &SurfaceInfo<'_>) {
        self.menu.resize(surface);
        let _ = surface;
    }

    fn render(&mut self, frame: &mut Frame<'_, SessionSnapshot>) {
        let in_play = matches!(frame.sim.current.as_ref(), SessionSnapshot::Walkable(_));
        self.walkable
            .begin_profile_frame(&mut frame.target, frame.dt, in_play);
        if let Ok(settings) = self.settings.lock() {
            self.walkable.apply_settings(&settings);
        }
        if !in_play {
            self.fx.reset();
        }
        let menu_snap = match frame.sim.current.as_ref() {
            SessionSnapshot::Menu(snap) => Some((**snap).clone()),
            SessionSnapshot::CharacterSelect(snap) => {
                let snap = snap.clone();
                self.select.draw_on_frame(frame, &snap);
                return;
            }
            SessionSnapshot::Loading(snap) => {
                let snap = snap.clone();
                self.menu.draw_loading_on_frame(frame, &snap);
                let resident = self.walkable.poll_uploads(&frame.target);
                self.gpu_resident.store(resident, Ordering::Relaxed);
                return;
            }
            SessionSnapshot::Walkable(_) => None,
        };
        if let Some(snap) = menu_snap {
            self.menu.draw_on_frame(frame, &snap);
        } else {
            let timer = scope(Probe::StateCopy);
            let play = match frame.sim.current.as_ref() {
                SessionSnapshot::Walkable(play) => play.clone(),
                _ => return,
            };
            // Vehicles, interpolated between the last two sim ticks.
            let prev = match frame.sim.previous.as_ref() {
                SessionSnapshot::Walkable(p) => Some(p.clone()),
                _ => None,
            };
            let alpha = frame.sim.alpha;
            drop(timer);
            let timer = scope(Probe::VehicleAnim);
            // No sweep across the farm on the tick the active tractor swaps.
            let tractor = match &prev {
                Some(p) if p.tractor_kind == play.tractor_kind => {
                    lerp_state(&p.tractor, &play.tractor, alpha)
                }
                _ => play.tractor.clone(),
            };
            let implements: Vec<_> = play
                .implements
                .iter()
                .enumerate()
                .map(
                    |(k, b)| match prev.as_ref().and_then(|p| p.implements.get(k)) {
                        Some(a) => crate::drive::lerp_implement(a, b, alpha),
                        None => b.clone(),
                    },
                )
                .collect();
            self.walkable.ensure_shot_tractors(frame.target.device);
            let mut instances = self.walkable.fleet_instances(
                &tractor,
                play.tractor_kind,
                &play.extra_tractors,
                &implements,
                play.tractor_lamps,
                play.beacon_phase,
            );
            if let Some((harvester, beacon)) = &play.combine {
                let mut h = harvester.clone();
                if let Some((a, _)) = prev.as_ref().and_then(|p| p.combine.as_ref()) {
                    h.state = lerp_state(&a.state, &h.state, alpha);
                    h.auger = a.auger + (h.auger - a.auger) * alpha;
                    h.lower = a.lower + (h.lower - a.lower) * alpha;
                }
                instances.extend(self.walkable.harvester_instances(&h, *beacon));
            }
            instances.extend(self.walkable.detached_header_instances(&play.headers));
            let (npc_feet, npc_yaw, npc_pose) = play.npc;
            self.walkable
                .set_npc(frame.target.device, 2, npc_feet, npc_yaw, npc_pose);
            self.walkable
                .set_remote_players(frame.target.device, &play.remote);
            gauge(
                Gauge::Vehicles,
                (1 + play.extra_tractors.len() + implements.len()) as u64,
            );
            self.walkable.set_vehicles(instances);
            // First-person body (CHARACTERS.md P3): on foot only, head
            // hidden, facing the camera. Feet lerp with the vehicle pass so
            // the body does not step at high refresh rates.
            if !play.markers.driving {
                self.walkable
                    .set_character(frame.target.device, play.character.id);
                let mut pose = play.character.pose();
                let moving = pose.speed > 1.0;
                // Looking down pitches the torso slightly forward while moving.
                pose.pitch_lean = if moving {
                    (-play.camera_look.1).clamp(-0.6, 0.6) * 0.25
                } else {
                    0.0
                };
                let feet = prev.as_ref().map_or(play.player_feet, |p| {
                    p.player_feet.lerp(play.player_feet, frame.sim.alpha)
                });
                self.walkable
                    .set_character_pose(feet.to_array(), play.camera_look.0, pose, true);
            }
            drop(timer);
            let timer = scope(Probe::Lighting);
            self.walkable.set_lighting(crate::weather::lighting(
                crate::daylight::lighting_for(&play.clock),
                &play.weather,
            ));
            self.walkable
                .set_weather(crate::weather::scene(&play.weather));
            drop(timer);
            let resident = self.walkable.poll_uploads(&frame.target);
            self.gpu_resident.store(resident, Ordering::Relaxed);
            // Mowing changes residue every tick. Patch the columns that
            // changed. A full rebuild of the ~105 MiB plane, and a repack of
            // every column, happens only when the grid or visibility changes.
            let show_residue = play.residue_visible && !play.residue_tiles.is_empty();
            let timer = scope(Probe::ResidueSync);
            self.walkable
                .sync_residue_tiles(&play.residue_tiles, play.residue_gen, show_residue);
            drop(timer);
            gauge(Gauge::Particles, play.work_particles.len() as u64);
            self.walkable
                .set_work_particles(play.work_particles.clone());
            self.walkable.render(frame);

            let timer = scope(Probe::Hud);
            let screen = (frame.target.width, frame.target.height);
            self.map
                .ensure_uploaded(frame.target.device, frame.target.queue, &play.map_data);
            self.ui.begin();
            // Effects hold still under the pause menu.
            let fx_dt = if play.pause.open {
                0.0
            } else {
                frame.dt.as_secs_f32()
            };
            self.fx.update(
                fx_dt,
                play.money_pence,
                play.notice.as_ref(),
                &play.shop.status,
                &play.story.quest,
            );
            let card_visible = !play.pause.open
                && !play.map_view.open
                && !play.story.modal
                && !play.quest_menu
                && play.shop.open.is_none();
            self.fx
                .update_quest_card(frame.dt.as_secs_f32(), &play.story.quest, card_visible);
            let quest_key =
                crate::settings::key_label(play.settings.binds.key(BindAction::QuestLog));
            if play.map_view.open {
                let t = play.map_view.transform(&play.map_data, screen);
                self.map.draw(
                    &mut frame.target,
                    0,
                    &t,
                    &play.map_data,
                    play.map_view.selected,
                    play.map_view.hover,
                    play.time,
                );
                draw_full_map_overlay(
                    &mut self.ui,
                    screen,
                    &t,
                    &play.map_view,
                    &play.map_data,
                    &play.markers,
                );
                crate::map_ui::draw_player_markers(&mut self.ui, &t, &play.player_markers, false);
                crate::map_ui::draw_land_card(
                    &mut self.ui,
                    screen,
                    play.land.as_ref(),
                    &play.map_view,
                );
            } else if !play.pause.open {
                let t = minimap_transform(screen, play.markers.player, play.camera.yaw);
                self.map
                    .draw(&mut frame.target, 1, &t, &play.map_data, 0, 0, play.time);
                draw_minimap_overlay(&mut self.ui, &t, &play.map_data, &play.markers);
                crate::map_ui::draw_player_markers(&mut self.ui, &t, &play.player_markers, true);
                crate::nametags::draw_name_tags(
                    &mut self.ui,
                    screen,
                    &play.camera,
                    play.settings.fov,
                    &play.name_tags,
                    play.tag_range,
                );
                if let Some(hud) = &play.vehicle_hud {
                    crate::hud::draw_vehicle_hud(&mut self.ui, screen, hud);
                    if let Some(stack) = &play.status_hud {
                        crate::hud::draw_status_stack(&mut self.ui, screen, stack);
                    }
                } else {
                    crate::hud::draw_crosshair(&mut self.ui, screen, play.prompt.is_some());
                }
                crate::story::draw_quest_hud(
                    &mut self.ui,
                    screen,
                    &play.story,
                    self.fx.quest_card(),
                    self.fx.quest_bar(),
                    self.fx.time(),
                    &quest_key,
                );
                let money = crate::profile::format_money(self.fx.money_shown());
                crate::hud::draw_identity(&mut self.ui, screen, &play.nickname, &money);
                let (time, date) = crate::clock::hud_lines(play.clock.date());
                let clock_x = crate::hud::draw_clock(
                    &mut self.ui,
                    screen,
                    &time,
                    &date,
                    !play.clock.is_daylight(),
                );
                let (kind, temp) = crate::weather::hud_lines(&play.weather);
                crate::hud::draw_weather(
                    &mut self.ui,
                    screen,
                    clock_x,
                    play.weather.kind,
                    &kind,
                    &temp,
                    !play.clock.is_daylight(),
                );
                if play.settings.show_compass {
                    crate::hud::draw_compass(&mut self.ui, screen, play.camera.yaw, &play.compass);
                    crate::hud::draw_compass_players(
                        &mut self.ui,
                        screen,
                        play.camera.yaw,
                        play.markers.player,
                        &play.player_markers,
                    );
                }
                if let Some(field) = &play.field {
                    crate::hud::draw_field_hud(&mut self.ui, screen, field);
                }
                if let Some(text) = play.prompt {
                    crate::hud::draw_prompt(&mut self.ui, screen, &text);
                }
                if let Some((fields, crops)) = &play.farm_panel {
                    crate::farm::draw_farm_panel(&mut self.ui, screen, fields, crops);
                }
                if play.quest_menu {
                    crate::story::draw_quest_menu(
                        &mut self.ui,
                        screen,
                        &play.story.quest,
                        self.fx.quest_bar(),
                        self.fx.time(),
                        &quest_key,
                    );
                }
                if play.shop.open.is_some() {
                    crate::shop::draw_shop(
                        &mut self.ui,
                        screen,
                        &play.shop,
                        self.fx.money_shown(),
                        play.clock.date().month,
                    );
                }
                dev_menu::draw_dev_menu(&mut self.ui, screen, &play.dev);
                if let Some((ui_state, view)) = &play.farms {
                    crate::farms_ui::draw_farms(
                        &mut self.ui,
                        screen.0,
                        screen.1,
                        ui_state,
                        view,
                        self.fx.time(),
                    );
                }
                let board = play.shop.open.map(|_| crate::shop::board_box(screen));
                self.fx.draw_floaters(&mut self.ui, screen, board);
                if play.story.modal {
                    crate::story::draw_alpha_modal(&mut self.ui, screen, play.story.ok_hover);
                }
            }
            if !play.pause.open && !play.story.modal {
                let window_open = play.shop.open.is_some()
                    || play.quest_menu
                    || play.farm_panel.is_some()
                    || play.farms.is_some()
                    || play.dev.open;
                self.fx.draw_toasts(&mut self.ui, screen, window_open);
            }
            if play.pause.open {
                let settings_snap = play.pause.settings_open.then(|| {
                    let shown = play.pause.ui.shown(&play.settings).clone();
                    MenuSnapshot::settings_view(shown, &play.pause.ui)
                });
                draw_pause_overlay(
                    &mut self.ui,
                    frame.target.width,
                    frame.target.height,
                    &play.pause,
                    settings_snap.as_ref(),
                );
            }
            {
                self.ui.encode(
                    frame.target.queue,
                    frame.target.encoder,
                    frame.target.view,
                    (frame.target.width, frame.target.height),
                );
            }
            drop(timer);
            self.walkable.end_profile_frame(&mut frame.target);
        }
    }
}

pub fn run_boot(
    config: AppConfig,
    shadow: ShadowTechnique,
    shot: MenuShot,
    pause_shot: bool,
    allow_mouse_lock: bool,
    direct_play: bool,
) -> ExitCode {
    crate::saves::migrate_legacy();
    let skip_splash = config.frame_limit.is_some() || config.time_limit.is_some() || pause_shot;
    let play_intent = Arc::new(Mutex::new(None));
    let surface_size = Arc::new(Mutex::new((config.width.max(1), config.height.max(1))));
    let mut loaded = GameSettings::load();
    loaded.shadow_technique = shadow.as_str().into();
    if let Some(o) = crate::settings::OVERRIDES.get() {
        o.apply(&mut loaded);
        log::info!("settings overrides from launch arguments: {o:?}");
    }
    let settings = Arc::new(Mutex::new(loaded));

    let (upload_tx, upload_rx) = upload_channel();
    let (macro_tx, macro_rx) = voxel_march::macro_channel();
    let overlay_enabled = new_overlay_flag();
    if let Ok(s) = settings.lock() {
        overlay_enabled.store(s.show_overlay, Ordering::Relaxed);
    }
    let heatmap_enabled = Arc::new(AtomicBool::new(false));
    let shadow_technique = Arc::new(AtomicU32::new(shadow.pack()));
    let gpu_resident = Arc::new(AtomicU32::new(0));
    let gpu_resident_render = Arc::clone(&gpu_resident);

    let size_for_sim = Arc::clone(&surface_size);
    let size_for_render = Arc::clone(&surface_size);
    let size_for_select = Arc::clone(&surface_size);
    let play_for_sim = Arc::clone(&play_intent);
    let overlay_for_sim = Arc::clone(&overlay_enabled);
    let heatmap_for_sim = Arc::clone(&heatmap_enabled);
    let shadow_for_sim = Arc::clone(&shadow_technique);
    let settings_for_sim = Arc::clone(&settings);
    let settings_for_render = Arc::clone(&settings);

    log::info!(
        "Voxel-Game {} splash → Main Menu (single EventLoop session)",
        env!("CARGO_PKG_VERSION")
    );

    let start_mode = if pause_shot || direct_play {
        let world = settings
            .lock()
            .map(|s| crate::loading::WorldStart::from_settings(&s))
            .unwrap_or_default();
        SessionMode::Loading(Box::new(Loading::start(
            MenuAction::NewGame { host: false },
            upload_tx.clone(),
            Arc::clone(&gpu_resident),
            world,
            None,
        )))
    } else {
        SessionMode::Menu(Box::new(MenuSim::new(
            skip_splash,
            play_for_sim,
            size_for_sim,
            Arc::clone(&settings),
            shot,
        )))
    };

    let spike_log = crate::loading::world_cache_path()
        .parent()
        .and_then(|cache| cache.parent())
        .map(|saves| saves.join("perf_spikes.log"));

    let result = app::run(
        config,
        BootSim {
            mode: start_mode,
            play_intent,
            upload_tx,
            macro_tx,
            overlay_enabled: overlay_for_sim,
            heatmap_enabled: heatmap_for_sim,
            shadow_technique: shadow_for_sim,
            gpu_resident,
            settings: settings_for_sim,
            allow_mouse_lock,
            pause_shot,
            surface_size,
            shop_capture_requested: false,
            dev_capture_requested: false,
            join: None,
            select_ctx: SelectCtx::NewGame { host: false },
            host_on_load: false,
        },
        move |surface: &SurfaceInfo<'_>| {
            log::info!(
                "Boot renderer: {}×{} {:?} adapter={}",
                surface.width,
                surface.height,
                surface.format,
                surface.gpu.adapter_summary().name
            );
            let mut boot = BootRenderer {
                menu: MenuRenderer::new(surface, size_for_render),
                select: CharacterSelectRenderer::new(
                    surface.device,
                    surface.format,
                    size_for_select,
                ),
                walkable: MarchOverlayRenderer::new(
                    surface,
                    upload_rx,
                    voxel_march::BrickUploadBatch::default(),
                    Arc::clone(&overlay_enabled),
                    Arc::clone(&heatmap_enabled),
                    Arc::clone(&shadow_technique),
                    shadow,
                ),
                ui: UiDraw::new(surface.device, surface.queue, surface.format),
                fx: crate::ui_fx::UiFx::default(),
                map: MapRenderer::new(surface.device, surface.format),
                gpu_resident: Arc::clone(&gpu_resident_render),
                settings: settings_for_render,
            };
            // Coarse macro word channel (T2.3): the sim drains the frontier
            // grid into it every play tick; the renderer applies it inside
            // its budgeted upload poll.
            boot.walkable.set_macro_channel(macro_rx);
            if let Some(path) = spike_log {
                boot.walkable.set_spike_log(path);
            }
            boot
        },
    );

    match result {
        Ok(reason) => {
            log::info!("Boot session exited: {reason:?}");
            if matches!(reason, ExitReason::FrameLimit) {
                return ExitCode::SUCCESS;
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            log::error!("{error}");
            ExitCode::from(1)
        }
    }
}

/// On the porch: `F` sleeps until morning, the wait key skips to ripe
/// wheat. Both advance the clock as the F8 time skip does, so crops, grass,
/// weather and lease rent follow; vehicles are left as they are.
fn porch(
    play: &mut WalkablePlay,
    step: &StepContext<'_>,
    binds: &crate::settings::ControlBinds,
    interact: bool,
) {
    use crate::farm::WAKE_HOUR;
    play.ripe_scan_timer -= step.dt;
    if play.ripe_scan_timer <= 0.0 {
        play.ripe_scan_timer = 1.0;
        play.ripe_wait = crate::farm::days_until_ripe(&play.fields);
    }
    let mut prompt = format!("Press F to sleep until {WAKE_HOUR:02}:00");
    if let Some(days) = play.ripe_wait {
        let days = days.ceil() as i64;
        let key = crate::settings::key_label(binds.key(BindAction::WaitRipe));
        prompt.push_str(&format!(
            " · {key} to wait until the wheat is ripe ({days} days"
        ));
        let rent = play
            .economy
            .my_assets()
            .map_or(0, |a| a.leases.daily_pence())
            * days;
        if rent > 0 {
            prompt.push_str(&format!(", rent {}", crate::profile::format_money(rent)));
        }
        prompt.push(')');
    }
    play.prompt = Some(prompt);
    let wait = step.input.key_pressed(binds.key(BindAction::WaitRipe));
    let ripe_in = play.ripe_wait.filter(|_| wait);
    if !interact && ripe_in.is_none() {
        return;
    }
    if let Some(days) = ripe_in {
        let minutes = (f64::from(days) * 24.0 * 60.0).ceil() as u32 + 1;
        play.clock.add_minutes(minutes);
    }
    let minutes = dev_menu::minutes_until(play.clock.date(), WAKE_HOUR);
    play.clock.add_minutes(minutes);
    play.ripe_scan_timer = 0.0;
    // Save on the next tick, after growth has caught up.
    play.clock_save_timer = crate::clock::AUTOSAVE_REAL_SECONDS;
    play.machinery
        .notice(format!("Woke up on {}", play.clock.date()));
}

/// Mow every growing hay column, stamp the field, and stand at the south
/// edge of the tutorial hay looking north.
fn mow_tutorial_field(play: &mut WalkablePlay) {
    let cols: Vec<(i32, i32)> = play
        .fields
        .iter_cells()
        .filter(|(_, c)| {
            c.crop == voxel_field::CropKind::Hay && c.cover == voxel_field::Cover::Growing
        })
        .map(|(k, _)| k)
        .collect();
    for (x, z) in cols {
        play.fields
            .apply_tool(x, z, voxel_field::AttachmentKind::Mower, 0.0);
    }
    play.fields.stamp_all(&mut play.world);
    play.upload_queue.enqueue_dirty(&mut play.world);
    let (x, z) = (5052.0, -3750.0);
    let y = play
        .world
        .max_solid_y(x as i32, z as i32)
        .map(|g| g as f32 + 2.0)
        .unwrap_or(80.0);
    play.player = PlayerController::with_default_config([x, y, z], 0.0);
    play.player.snap_to_world(&play.world);
    play.streamer.update(play.player.feet_position());
    log::info!("mow-field: {} residue columns", play.fields.count_residue());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_intent_enters_walkable_without_second_run_contract() {
        assert!(MenuAction::Continue { host: false }.enters_play());
        assert!(MenuAction::NewGame { host: false }.enters_play());
        assert!(!MenuAction::Quit.enters_play());
    }

    #[test]
    fn menu_actions_map_to_slot_plans() {
        assert_eq!(
            slot_plan(MenuAction::NewGame { host: true }),
            SlotPlan::Create
        );
        assert_eq!(
            slot_plan(MenuAction::Continue { host: false }),
            SlotPlan::Recent
        );
        assert_eq!(
            slot_plan(MenuAction::LoadSlot {
                slot: 3,
                host: true
            }),
            SlotPlan::Slot(3)
        );
        let addr = SocketAddrV4::new(std::net::Ipv4Addr::LOCALHOST, 1);
        assert_eq!(
            slot_plan(MenuAction::Join {
                addr,
                invite: false
            }),
            SlotPlan::None
        );
    }

    #[test]
    fn invite_state_follows_the_lookup() {
        let lan = || None;
        assert_eq!(
            invite_from_lookup(LookupState::Pending, 43933, lan),
            InviteState::Looking
        );
        assert!(matches!(
            invite_from_lookup(LookupState::Failed("x".into()), 43933, lan),
            InviteState::Failed(_)
        ));
    }

    #[test]
    fn host_closing_reads_as_the_host_ended_the_game() {
        assert_eq!(
            session_end_message(&JoinError::Closed),
            "The host ended the game."
        );
    }

    #[test]
    fn remote_poses_ease_and_snap_on_teleport() {
        let near = smooth_toward([0.0; 3], [10.0, 0.0, 0.0], 1.0 / 60.0);
        assert!(near[0] > 0.0 && near[0] < 10.0);
        assert_eq!(
            smooth_toward([0.0; 3], [100.0, 0.0, 0.0], 0.016),
            [100.0, 0.0, 0.0]
        );
        // Yaw takes the short way round.
        let y = smooth_yaw(3.0, -3.0, 1.0);
        assert!(y > 3.0, "{y}");
    }

    #[test]
    fn walkable_snapshot_implements_march_view() {
        let spec = voxel_vehicle::tractor_spec();
        let snap = SessionSnapshot::Walkable(Box::new(PlaySnapshot {
            camera: CameraSnapshot::TEST_OVER_SLAB,
            pause: PauseState::default(),
            settings: GameSettings::default(),
            map_data: Arc::new(MapData {
                overview: voxel_walkable_map::OverviewImage {
                    width: 1,
                    height: 1,
                    rgba: vec![0; 4],
                },
                plots: voxel_walkable_map::PlotLayout {
                    width: 1,
                    height: 1,
                    ids: vec![0],
                    plots: Vec::new(),
                },
                frontier: None,
                pois: Vec::new(),
            }),
            map_view: MapView::default(),
            markers: MapMarkers {
                player: [0.0; 3],
                player_yaw: 0.0,
                tractor: [0.0; 3],
                tractor_yaw: 0.0,
                driving: false,
            },
            tractor: voxel_vehicle::VehicleState::parked(&spec, [0.0; 3], 0.0),
            tractor_kind: voxel_vehicle::TractorKind::Mid,
            extra_tractors: Vec::new(),
            implements: Vec::new(),
            status_hud: None,
            notice: None,
            character: CharacterBody::new(1),
            player_feet: Vec3::ZERO,
            camera_look: (0.0, 0.0),
            tractor_lamps: false,
            beacon_phase: 0.0,
            vehicle_hud: None,
            prompt: None,
            time: 0.0,
            nickname: "Farmer".into(),
            money_pence: 0,
            shop: crate::shop::ShopUi::default(),
            story: crate::story::StoryHud {
                quest: voxel_quest::QuestLog::new().view(&voxel_quest::WorldStatus::default()),
                modal: false,
                ok_hover: false,
                owed_pence: 0,
            },
            field: None,
            combine: None,
            headers: Vec::new(),
            npc: ([0.0; 3], 0.0, CharacterBody::new(2).pose()),
            farm_panel: None,
            compass: Vec::new(),
            quest_menu: false,
            clock: voxel_time::GameClock::default(),
            weather: voxel_weather::WeatherSample::default(),
            dev: dev_menu::DevMenu::default(),
            residue_tiles: std::sync::Arc::new(Vec::new()),
            residue_gen: 0,
            residue_visible: true,
            name_tags: Vec::new(),
            tag_range: 0.0,
            player_markers: Vec::new(),
            land: None,
            farms: None,
            work_particles: Vec::new(),
            remote: Vec::new(),
        }));
        assert_eq!(snap.march_camera(), CameraSnapshot::TEST_OVER_SLAB);
    }
}
