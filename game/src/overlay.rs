//! Shared march + F3 overlay renderer used by walkable, smokes, and the boot session.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::Receiver;

use voxel_blocks::BlockTable;
use voxel_engine::app::{Frame, Renderer, StepContext, SurfaceInfo};
use voxel_march::{MarchRenderer, MarchView, ShadowTechnique};
use voxel_perf_hud::{DisplayInfo, PanelRenderer, PerfOverlay, TextBlock, TextLine};
use voxel_player::PlayerInput;
use voxel_prof::{Probe, Profiler, Severity, scope};

use crate::gpu_timer::GpuTimer;

use crate::settings::{BindAction, ControlBinds};

/// Shared on/off for the F3 overlay (sim toggles, render reads).
pub fn new_overlay_flag() -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(true))
}

/// Applies one F3 edge to the shared flag. Returns the new enabled state.
pub fn apply_f3_toggle(flag: &AtomicBool, f3_pressed: bool) -> bool {
    if f3_pressed {
        let was = flag.fetch_xor(true, Ordering::SeqCst);
        !was
    } else {
        flag.load(Ordering::SeqCst)
    }
}

pub fn player_input_from_step(
    step: &StepContext<'_>,
    binds: &ControlBinds,
    stick_sensitivity: f32,
) -> PlayerInput {
    let device = step.input.device();
    let stick_y = if device.steer.abs() > 0.12 {
        device.steer
    } else {
        0.0
    };
    PlayerInput {
        move_x: (step.input.axis(
            binds.key(BindAction::MoveLeft),
            binds.key(BindAction::MoveRight),
        ) + stick_y * stick_sensitivity)
            .clamp(-1.0, 1.0),
        move_z: (step.input.axis(
            binds.key(BindAction::MoveBack),
            binds.key(BindAction::MoveForward),
        ) + if device.walk_forward.abs() > 0.12 {
            device.walk_forward * stick_sensitivity
        } else {
            0.0
        })
        .clamp(-1.0, 1.0),
        jump: step.input.key_pressed(binds.key(BindAction::Jump))
            || step
                .input
                .pad_pressed(voxel_engine::input::PadButton::South),
        sprint: step.input.key_down(binds.key(BindAction::Sprint)),
        look_delta: {
            let (mx, my) = step.input.mouse_delta();
            (
                mx + if device.look_x.abs() > 0.12 {
                    device.look_x * 12.0 * stick_sensitivity
                } else {
                    0.0
                },
                my - if device.look_y.abs() > 0.12 {
                    device.look_y * 12.0 * stick_sensitivity
                } else {
                    0.0
                },
            )
        },
    }
}

pub fn handle_debug_toggles(
    step: &StepContext<'_>,
    overlay_enabled: &AtomicBool,
    heatmap_enabled: &AtomicBool,
    shadow_technique: &AtomicU32,
    pause_open: bool,
    binds: &ControlBinds,
) {
    if step.input.key_pressed(binds.key(BindAction::Overlay)) {
        let on = apply_f3_toggle(overlay_enabled, true);
        log::info!("F3: performance overlay {}", if on { "on" } else { "off" });
    }
    if step.input.key_pressed(binds.key(BindAction::Heatmap)) {
        let on = apply_f3_toggle(heatmap_enabled, true);
        log::info!("F4: ray-step heatmap {}", if on { "on" } else { "off" });
    }
    if step.input.key_pressed(binds.key(BindAction::CycleShadows)) {
        let cur = ShadowTechnique::from_packed(shadow_technique.load(Ordering::Relaxed))
            .unwrap_or(ShadowTechnique::Cascades);
        let next = cur.next();
        shadow_technique.store(next.pack(), Ordering::Relaxed);
        log::info!("F5: shadow technique → {}", next.label());
    }
    if !pause_open
        && step
            .input
            .mouse_button_pressed(voxel_engine::input::MouseButton::Left)
        && !step.input.cursor_captured()
    {
        step.app.set_cursor_captured(true);
    }
}

/// One character body to draw this frame.
struct CharacterPending {
    /// Feet anchor in world voxels (follows the controller on slopes).
    feet: [f32; 3],
    /// Facing yaw (radians); the body turns with the camera.
    yaw: f32,
    pose: voxel_character::CharacterPose,
    /// First person hides the head.
    hide_head: bool,
}

/// First-person body pull-back in voxels (CHARACTERS.md P3). The eye sits
/// directly above the body origin, so a level torso only shows the flat top of
/// the shoulders and looking down shows the spine. Pulling the body back along
/// its facing puts the camera slightly ahead of it, so a downward look frames
/// the chest. Tunable: raise for more, lower for less.
const FP_BODY_BACK: f32 = 4.0;

/// World matrix for one character body: feet anchor `feet`, facing `yaw`.
///
/// The first-person body (`hide_head`) is pulled back along its facing by
/// [`FP_BODY_BACK`] so the camera frames the chest when looking down; other
/// bodies (the ambient NPC) are not offset.
fn body_world_matrix(feet: [f32; 3], yaw: f32, hide_head: bool) -> glam::Mat4 {
    let world =
        glam::Mat4::from_translation(glam::Vec3::from(feet)) * glam::Mat4::from_rotation_y(yaw);
    if hide_head {
        world * glam::Mat4::from_translation(glam::Vec3::Z * -FP_BODY_BACK)
    } else {
        world
    }
}

/// March pass + vehicles + WP-E12 perf overlay composited on top.
pub struct MarchOverlayRenderer {
    march: MarchRenderer,
    vehicles: voxel_vehicle::VehicleDrawer,
    /// Every catalog tractor's parts and meshes, in `TractorKind::ALL` order.
    tractors: Vec<(
        voxel_vehicle::TractorKind,
        voxel_vehicle::Articulated,
        Vec<voxel_vehicle::MeshId>,
    )>,
    /// Implement parts and meshes, in `ImplementKind::ALL` order.
    implements: Vec<(voxel_vehicle::Articulated, Vec<voxel_vehicle::MeshId>)>,
    /// Vehicles to draw this frame (set by the session before `render`).
    pending_vehicles: Vec<voxel_vehicle::VehicleInstance>,
    pending_work: Vec<voxel_march::WorkParticle>,
    /// First-person body pass (CHARACTERS.md P3): the selected farmer.
    character: voxel_character::CharacterDrawer,
    /// Catalog id of the uploaded character (0 = none yet).
    character_id: u8,
    character_meshes: Option<voxel_character::CharacterMeshes>,
    character_rig: Option<voxel_character::CharacterRig>,
    /// Body to draw this frame (set by the session before `render`).
    pending_character: Option<CharacterPending>,
    /// The ambient grandpa: meshes (uploaded once) and this frame's pose.
    npc_model: Option<(
        voxel_character::CharacterMeshes,
        voxel_character::CharacterRig,
    )>,
    pending_npc: Option<CharacterPending>,
    /// Other players' models, built once per catalog id.
    remote_models: std::collections::HashMap<
        u8,
        (
            voxel_character::CharacterMeshes,
            voxel_character::CharacterRig,
        ),
    >,
    /// Other players to draw this frame: (catalog id, body).
    pending_remote: Vec<(u8, CharacterPending)>,
    /// Combine harvester parts and meshes.
    harvester: (voxel_vehicle::Articulated, Vec<voxel_vehicle::MeshId>),
    /// Parts and meshes per row of `voxel_vehicle::HEADERS`.
    headers: Vec<(voxel_vehicle::Articulated, Vec<voxel_vehicle::MeshId>)>,
    overlay: PerfOverlay,
    overlay_enabled: Arc<AtomicBool>,
    heatmap_enabled: Arc<AtomicBool>,
    shadow_technique: Arc<AtomicU32>,
    adapter_name: String,
    log_overlay_once: bool,
    profiler: Profiler,
    /// Whether timing collection was on last frame (F3 off→on edge clears
    /// stale pre-hide rows).
    was_collecting: bool,
    gpu_timer: Option<GpuTimer>,
    /// The F3 timing table (its own vertex buffer, so it cannot overwrite
    /// the panel above it).
    table: PanelRenderer,
    table_lines: Vec<TextLine>,
    table_refreshed: std::time::Instant,
}

impl MarchOverlayRenderer {
    pub fn new(
        surface: &SurfaceInfo<'_>,
        upload_rx: Receiver<voxel_march::BrickUploadBatch>,
        initial: voxel_march::BrickUploadBatch,
        overlay_enabled: Arc<AtomicBool>,
        heatmap_enabled: Arc<AtomicBool>,
        shadow_technique: Arc<AtomicU32>,
        initial_shadow: ShadowTechnique,
    ) -> Self {
        let mut march = MarchRenderer::new(surface, upload_rx, BlockTable::builtin());
        // Client-only scenery past the world edge (never stored or saved);
        // the farm's edge opens onto the generated open world.
        march.set_backdrop_forest(Some([
            voxel_walkable_map::WORLD_BOUNDS_MIN[0] as f32,
            voxel_walkable_map::WORLD_BOUNDS_MIN[2] as f32,
            voxel_walkable_map::WORLD_BOUNDS_MAX[0] as f32,
            voxel_walkable_map::WORLD_BOUNDS_MAX[2] as f32,
        ]));
        // The GPU atlas is the only cell copy the game needs (saves ~1.2 GB).
        march.set_retain_cpu_cells(false);
        march.upload_initial(surface.device, surface.queue, initial);
        march.set_shadow_technique(initial_shadow);
        shadow_technique.store(initial_shadow.pack(), Ordering::Relaxed);
        log::info!(
            "march: {} bricks resident on GPU (skips on; F4 = heatmap; F5 = shadow; technique={})",
            march.hud.resident_bricks,
            initial_shadow.label()
        );
        let started = std::time::Instant::now();
        let mut vehicles = voxel_vehicle::VehicleDrawer::new(surface.device, surface.format);
        let mut catalog = Vec::new();
        for kind in voxel_vehicle::TractorKind::ALL {
            let parts = voxel_vehicle::parts_of(kind);
            let ids = vehicles.add_articulated(surface.device, &parts);
            catalog.push((kind, parts, ids));
        }
        let implements = voxel_vehicle::ImplementKind::ALL
            .iter()
            .map(|&kind| {
                let (parts, _) = voxel_vehicle::implement(kind);
                let ids = vehicles.add_articulated(surface.device, &parts);
                (parts, ids)
            })
            .collect();
        let harvester_parts = voxel_vehicle::harvester_parts();
        let harvester_ids = vehicles.add_articulated(surface.device, &harvester_parts);
        let headers = voxel_vehicle::HEADERS
            .iter()
            .map(|spec| {
                let parts = voxel_vehicle::header_parts(spec);
                let ids = vehicles.add_articulated(surface.device, &parts);
                (parts, ids)
            })
            .collect();
        log::info!(
            "machinery meshes (tractor catalog + {} implements) built in {:.1?}",
            voxel_vehicle::ImplementKind::ALL.len(),
            started.elapsed()
        );
        Self {
            march,
            vehicles,
            tractors: catalog,
            implements,
            pending_vehicles: Vec::new(),
            pending_work: Vec::new(),
            character: voxel_character::CharacterDrawer::new(surface.device, surface.format),
            character_id: 0,
            character_meshes: None,
            character_rig: None,
            pending_character: None,
            npc_model: None,
            pending_npc: None,
            remote_models: std::collections::HashMap::new(),
            pending_remote: Vec::new(),
            harvester: (harvester_parts, harvester_ids),
            headers,
            overlay: PerfOverlay::new(surface.device, surface.queue, surface.format),
            overlay_enabled,
            heatmap_enabled,
            shadow_technique,
            adapter_name: surface.gpu.adapter_summary().name.clone(),
            log_overlay_once: true,
            profiler: Profiler::new(),
            was_collecting: true,
            gpu_timer: GpuTimer::new(surface.device, surface.queue),
            table: PanelRenderer::new(surface.device, surface.queue, surface.format),
            table_lines: Vec::new(),
            table_refreshed: std::time::Instant::now(),
        }
    }
}

impl MarchOverlayRenderer {
    /// Writes lag spikes to `path` as well as the F3 table.
    pub fn set_spike_log(&mut self, path: std::path::PathBuf) {
        self.profiler.set_spike_log(path);
    }

    /// Call first in every frame: closes the previous frame's timings and
    /// starts this frame's GPU timestamps. Collection is gated on F3
    /// visibility: while hidden, `record`/`scope` are no-ops and no GPU
    /// stamps are written, but the readback ring still drains so in-flight
    /// frames flush.
    pub fn begin_profile_frame(
        &mut self,
        target: &mut voxel_engine::app::RenderTarget<'_>,
        dt: std::time::Duration,
        in_play: bool,
    ) {
        let visible = self.overlay_enabled.load(Ordering::Relaxed);
        if visible && !self.was_collecting {
            // F3 reopened: drop pre-hide history so the table starts clean.
            self.profiler.reset();
        }
        voxel_prof::set_recording_enabled(visible);
        self.was_collecting = visible;
        if visible {
            self.profiler.end_frame(dt, in_play);
        }
        if let Some(timer) = &mut self.gpu_timer {
            timer.begin(target.device, target.encoder, in_play && visible);
        }
    }

    fn gpu_mark(&mut self, encoder: &mut wgpu::CommandEncoder, probe: Probe) {
        if let Some(timer) = &mut self.gpu_timer {
            timer.mark(encoder, probe);
        }
    }

    /// Call after the HUD: finishes the GPU timestamps and draws the timing
    /// table under the F3 panel, on top of everything else. While hidden,
    /// skips the GpuUi stamp and resolve entirely (with `active=false` in
    /// `begin`, `current` is `None`, so both would be no-ops anyway).
    pub fn end_profile_frame(&mut self, target: &mut voxel_engine::app::RenderTarget<'_>) {
        if !self.overlay_enabled.load(Ordering::Relaxed) {
            return;
        }
        self.gpu_mark(target.encoder, Probe::GpuUi);
        if let Some(timer) = &mut self.gpu_timer {
            timer.end(target.encoder);
        }
        let _t = scope(Probe::Overlay);
        // Four updates a second: readable, and cheap.
        if self.table_lines.is_empty() || self.table_refreshed.elapsed().as_millis() >= 250 {
            self.table_refreshed = std::time::Instant::now();
            self.table_lines = self
                .profiler
                .lines()
                .into_iter()
                .map(|l| TextLine::new(l.text, severity_color(l.severity)))
                .collect();
        }
        let top = self.overlay.panel_bottom() + 8;
        let block = table_block(self.table_lines.clone(), top, target.height);
        self.table.encode_text_block(
            target.queue,
            target.encoder,
            target.view,
            (target.width, target.height),
            &block,
        );
    }

    /// Connects the coarse macro word grid channel of the inner march
    /// renderer (T2.3). Without it the renderer keeps its provisional
    /// all-empty grid (conservative miss).
    pub fn set_macro_channel(&mut self, rx: Receiver<voxel_march::MacroWordBatch>) {
        self.march.set_macro_channel(rx);
    }

    /// Ingests pending brick uploads without drawing (loading screen).
    /// Returns the resident brick count.
    pub fn poll_uploads(&mut self, target: &voxel_engine::app::RenderTarget<'_>) -> u32 {
        // Nothing else draws while loading: spend most of the frame on it.
        self.march
            .set_upload_frame_budget(std::time::Duration::from_millis(120));
        self.march.poll_uploads(target.device, target.queue);
        self.march
            .set_upload_frame_budget(std::time::Duration::from_millis(4));
        self.march.hud.resident_bricks
    }

    fn tractor_mesh(
        &self,
        kind: voxel_vehicle::TractorKind,
    ) -> (&voxel_vehicle::Articulated, &[voxel_vehicle::MeshId]) {
        // Every kind is uploaded at start-up (catalog order), so the lookup
        // only falls back to the first model if the catalog changed shape.
        let (_, parts, ids) = self
            .tractors
            .iter()
            .find(|(k, _, _)| *k == kind)
            .unwrap_or(&self.tractors[0]);
        (parts, ids.as_slice())
    }

    /// Instances for the tractor and every implement in their poses.
    pub fn fleet_instances(
        &self,
        tractor: &voxel_vehicle::VehicleState,
        tractor_kind: voxel_vehicle::TractorKind,
        extra_tractors: &[(voxel_vehicle::TractorKind, voxel_vehicle::VehicleState)],
        implements: &[voxel_vehicle::ImplementState],
        lamps_on: bool,
        beacon_phase: f32,
    ) -> Vec<voxel_vehicle::VehicleInstance> {
        let world = glam::Mat4::from_cols_array_2d(&tractor.model_matrix());
        let pose = voxel_vehicle::PoseInput {
            fold: 0.0,
            rolled: tractor.rolled,
            steer: tractor.steer,
            aux: 0.0,
        };
        let subject = crate::tractor_shots::subject().unwrap_or(tractor_kind);
        let (parts, ids) = self.tractor_mesh(subject);
        let mut out =
            voxel_vehicle::articulated_instances(parts, ids, world, pose, lamps_on, beacon_phase);
        for (kind, state) in extra_tractors {
            let world = glam::Mat4::from_cols_array_2d(&state.model_matrix());
            let pose = voxel_vehicle::PoseInput {
                fold: 0.0,
                rolled: state.rolled,
                steer: state.steer,
                aux: 0.0,
            };
            let (parts, ids) = self.tractor_mesh(*kind);
            out.extend(voxel_vehicle::articulated_instances(
                parts,
                ids,
                world,
                pose,
                false,
                beacon_phase,
            ));
        }
        for state in implements {
            let k = voxel_vehicle::ImplementKind::ALL
                .iter()
                .position(|&kind| kind == state.kind)
                .unwrap_or(0);
            let (parts, ids) = &self.implements[k];
            out.extend(voxel_vehicle::articulated_instances(
                parts,
                ids,
                state.matrix(),
                state.pose(),
                // Implement lamps light with the tractor when hitched.
                lamps_on && state.attached,
                beacon_phase,
            ));
        }
        out
    }

    /// Instances for the combine harvester in its pose.
    pub fn harvester_instances(
        &self,
        harvester: &voxel_vehicle::Harvester,
        beacon_phase: f32,
    ) -> Vec<voxel_vehicle::VehicleInstance> {
        let (parts, ids) = &self.harvester;
        let lamps = harvester.state.engine_on;
        let mut out = harvester.instances(parts, ids, lamps, beacon_phase);
        if let Some((parts, ids)) = harvester.header().and_then(|h| self.header_meshes(h.id)) {
            out.extend(harvester.header_instances(parts, ids, lamps));
        }
        out
    }

    /// Instances for headers standing in the world.
    pub fn detached_header_instances(
        &self,
        headers: &[voxel_vehicle::DetachedHeader],
    ) -> Vec<voxel_vehicle::VehicleInstance> {
        headers
            .iter()
            .filter_map(|h| Some((h, self.header_meshes(h.spec.id)?)))
            .flat_map(|(h, (parts, ids))| h.instances(parts, ids, false))
            .collect()
    }

    fn header_meshes(
        &self,
        id: &str,
    ) -> Option<&(voxel_vehicle::Articulated, Vec<voxel_vehicle::MeshId>)> {
        let row = voxel_vehicle::HEADERS.iter().position(|h| h.id == id)?;
        self.headers.get(row)
    }

    /// Another body drawn by the next [`Renderer::render`] call. The meshes
    /// are uploaded on the first call (there is one such character).
    pub fn set_npc(
        &mut self,
        device: &wgpu::Device,
        id: u8,
        feet: [f32; 3],
        yaw: f32,
        pose: voxel_character::CharacterPose,
    ) {
        if self.npc_model.is_none()
            && let Some(def) = voxel_character::CharacterCatalog::def(id)
        {
            let parts = voxel_character::build_parts(def);
            self.npc_model = Some((
                self.character.add_parts(device, &parts),
                voxel_character::CharacterRig::from_def(def),
            ));
        }
        self.pending_npc = Some(CharacterPending {
            feet,
            yaw,
            pose,
            hide_head: false,
        });
    }

    /// Other players drawn by the next [`Renderer::render`] call:
    /// `(character id, feet, yaw, pose)`. Models are built once per id.
    pub fn set_remote_players(
        &mut self,
        device: &wgpu::Device,
        players: &[(u8, [f32; 3], f32, voxel_character::CharacterPose)],
    ) {
        self.pending_remote.clear();
        for &(id, feet, yaw, pose) in players {
            let def = voxel_character::CharacterCatalog::def(id)
                .or_else(|| voxel_character::CharacterCatalog::def(1));
            let Some(def) = def else { continue };
            if !self.remote_models.contains_key(&def.id) {
                let parts = voxel_character::build_parts(def);
                self.remote_models.insert(
                    def.id,
                    (
                        self.character.add_parts(device, &parts),
                        voxel_character::CharacterRig::from_def(def),
                    ),
                );
            }
            self.pending_remote.push((
                def.id,
                CharacterPending {
                    feet,
                    yaw,
                    pose,
                    hide_head: false,
                },
            ));
        }
    }

    /// Vehicles drawn by the next [`Renderer::render`] call.
    pub fn set_vehicles(&mut self, vehicles: Vec<voxel_vehicle::VehicleInstance>) {
        self.pending_vehicles = vehicles;
    }

    /// Uploads the selected character's meshes (CHARACTERS.md P3). Only
    /// re-uploads when the catalog id changes; called from the session each
    /// frame, so the check is the guard.
    pub fn set_character(&mut self, device: &wgpu::Device, id: u8) {
        if self.character_id == id && self.character_meshes.is_some() {
            return;
        }
        let def = voxel_character::CharacterCatalog::def(id)
            .or_else(|| voxel_character::CharacterCatalog::def(1))
            .expect("the default character exists");
        let started = std::time::Instant::now();
        let parts = voxel_character::build_parts(def);
        self.character_meshes = Some(self.character.add_parts(device, &parts));
        self.character_rig = Some(voxel_character::CharacterRig::from_def(def));
        self.character_id = def.id;
        log::info!(
            "character {} ({}) mesh uploaded in {:.1?}",
            def.id,
            def.name,
            started.elapsed()
        );
    }

    /// The body drawn by the next [`Renderer::render`] call.
    pub fn set_character_pose(
        &mut self,
        feet: [f32; 3],
        yaw: f32,
        pose: voxel_character::CharacterPose,
        hide_head: bool,
    ) {
        self.pending_character = Some(CharacterPending {
            feet,
            yaw,
            pose,
            hide_head,
        });
    }

    pub fn sync_residue_tiles(
        &mut self,
        tiles: &[((i32, i32), [u8; 256])],
        generation: u64,
        visible: bool,
    ) {
        self.march.sync_residue_tiles(tiles, generation, visible);
    }

    pub fn set_work_particles(&mut self, particles: Vec<voxel_march::WorkParticle>) {
        self.pending_work = particles;
    }

    /// Catalog tractor meshes are uploaded with the starter tractor.
    pub fn ensure_shot_tractors(&mut self, _device: &wgpu::Device) {}

    /// Day / night light rig for the marcher and the vehicle pass (see
    /// `daylight`).
    pub fn set_lighting(&mut self, lighting: voxel_march::SceneLighting) {
        self.march.set_lighting(lighting);
    }

    /// Weather for the marcher (snow / wet surfaces, clouds) and the
    /// rain / snow particles (see `weather`).
    pub fn set_weather(&mut self, weather: voxel_march::SceneWeather) {
        self.march.set_weather(weather);
    }

    /// Live graphics knobs from the settings menu. Defaults keep the shipped look.
    pub fn apply_settings(&mut self, settings: &crate::settings::GameSettings) {
        self.march.set_fov_degrees(settings.fov);
        // One resolved view distance drives both the march clip and the
        // skip grid (plan P1.2): the clip never runs past the streamed land.
        let resolved = crate::settings::resolve_distance(settings);
        self.march.set_max_trace_cubes(resolved.clip_cubes);
        self.march.set_lod_distance_scale(settings.lod_distance);
        self.march.set_shadow_technique(settings.shadow_technique());
        self.march.set_shadow_quality(settings.shadow_quality());
        self.march.set_render_scale(settings.render_scale);
        self.march
            .set_temporal_upscale(settings.upscaling.is_temporal());
        // GPU skip grid sized for the view distance's window.
        self.march.set_view_columns(resolved.view_columns());
        self.march.set_visual_fx(settings.effects.visual_fx());
        self.march
            .set_shadow_distance_scale(settings.shadow_distance);
        self.march.set_hq_shadow_level(settings.hq_close_shadow);
        self.march.set_far_lod(settings.far_lod());
        self.march.set_lod_debug(settings.lod_debug_tint);
        self.shadow_technique
            .store(settings.shadow_technique().pack(), Ordering::Relaxed);
    }
}

impl<S> Renderer<S> for MarchOverlayRenderer
where
    S: MarchView,
{
    fn render(&mut self, frame: &mut Frame<'_, S>) {
        self.march
            .set_heatmap_enabled(self.heatmap_enabled.load(Ordering::Relaxed));
        if let Some(tech) =
            ShadowTechnique::from_packed(self.shadow_technique.load(Ordering::Relaxed))
        {
            self.march.set_shadow_technique(tech);
        }
        // March (possibly at reduced resolution), vehicles into the same
        // scene target against the march depth, falling rain / snow over
        // both, then upscale to the frame.
        self.march
            .poll_uploads(frame.target.device, frame.target.queue);
        let a = frame.sim.previous.march_camera();
        let b = frame.sim.current.march_camera();
        let camera = a.lerp(b, frame.sim.alpha);
        let aspect = frame.target.width as f32 / frame.target.height.max(1) as f32;
        {
            let _t = scope(Probe::MarchEncode);
            self.march.draw(&mut frame.target, camera, aspect);
        }
        self.gpu_mark(frame.target.encoder, Probe::GpuWorld);
        let timer = scope(Probe::VehicleDraw);
        if !self.pending_vehicles.is_empty()
            && let Some(depth) = self.march.depth_view()
        {
            let size = self
                .march
                .scene_size(frame.target.width, frame.target.height);
            let color = self.march.scene_view().unwrap_or(frame.target.view);
            self.vehicles.draw(
                &mut frame.target,
                color,
                size,
                depth,
                camera,
                self.march.fov_y_radians(),
                &self.march.prop_lighting(camera.eye),
                &self.pending_vehicles,
            );
        }
        drop(timer);
        self.gpu_mark(frame.target.encoder, Probe::GpuVehicles);
        // First-person body and grandpa after the vehicles (CHARACTERS.md
        // P3): same scene target, depth and lighting. One draw call, since
        // the drawer's instance buffer is rewritten on each.
        let mut bodies = Vec::new();
        let player = self.pending_character.take().zip(
            self.character_meshes
                .as_ref()
                .zip(self.character_rig.as_ref()),
        );
        let npc = self
            .pending_npc
            .take()
            .zip(self.npc_model.as_ref().map(|(m, r)| (m, r)));
        let remote: Vec<_> = std::mem::take(&mut self.pending_remote)
            .into_iter()
            .filter_map(|(id, pc)| Some((pc, self.remote_models.get(&id).map(|(m, r)| (m, r))?)))
            .collect();
        for (pc, (meshes, rig)) in player.into_iter().chain(npc).chain(remote) {
            let world = body_world_matrix(pc.feet, pc.yaw, pc.hide_head);
            bodies.extend(voxel_character::character_instances(
                meshes,
                world,
                rig,
                &pc.pose,
                pc.hide_head,
            ));
        }
        if !bodies.is_empty()
            && let Some(depth) = self.march.depth_view()
        {
            let size = self
                .march
                .scene_size(frame.target.width, frame.target.height);
            let color = self.march.scene_view().unwrap_or(frame.target.view);
            self.character.draw(
                &mut frame.target,
                color,
                size,
                depth,
                camera,
                self.march.fov_y_radians(),
                &self.march.prop_lighting(camera.eye),
                &bodies,
            );
        }
        let timer = scope(Probe::Particles);
        self.march
            .draw_work_particles(&mut frame.target, camera, &self.pending_work);
        self.march.draw_precipitation(&mut frame.target, camera);
        drop(timer);
        self.gpu_mark(frame.target.encoder, Probe::GpuParticles);
        self.march.present(&mut frame.target);
        self.gpu_mark(frame.target.encoder, Probe::GpuUpscale);

        let enabled = self.overlay_enabled.load(Ordering::Relaxed);
        self.overlay.set_enabled(enabled);
        if !enabled {
            return;
        }
        let _t = scope(Probe::Overlay);
        self.overlay.set_display_info(DisplayInfo {
            adapter_name: self.adapter_name.clone(),
            width: frame.target.width,
            height: frame.target.height,
        });
        if !frame.dt.is_zero() {
            self.overlay.push_frame_time(frame.dt);
        }
        let cost = self.overlay.draw(
            frame.target.queue,
            frame.target.encoder,
            frame.target.view,
            (frame.target.width, frame.target.height),
        );
        if self.log_overlay_once && frame.index == 1 {
            self.log_overlay_once = false;
            log::info!(
                "perf overlay draw ok (CPU encode {} µs, adapter {:?})",
                cost.cpu_micros,
                self.adapter_name
            );
        }
    }
}

fn severity_color(severity: Severity) -> [f32; 4] {
    match severity {
        Severity::Title => [1.0, 0.86, 0.45, 1.0],
        Severity::Idle => [0.55, 0.57, 0.55, 1.0],
        Severity::Ok => [0.45, 0.92, 0.45, 1.0],
        Severity::Warn => [1.0, 0.82, 0.20, 1.0],
        Severity::Bad => [1.0, 0.30, 0.24, 1.0],
    }
}

/// The table at the panel's text size, or small text when it would not fit.
fn table_block(lines: Vec<TextLine>, top: u32, height: u32) -> TextBlock {
    // Matches the text drawer: glyph height at scale 2 × 0.8, plus 2 px.
    let line_h = (voxel_perf_hud::font::CELL_H as f32 * 1.6).round() as u32 + 2;
    let normal = lines.len() as u32 * line_h + 24;
    TextBlock {
        lines,
        scale: 2,
        pad: 10,
        origin: (14, top),
        centered: false,
        panel_bg: Some([0.04, 0.04, 0.04, 0.82]),
        glyph_mul: if top + normal <= height { 0.8 } else { 0.5 },
        panel_border: Some([0.78, 0.58, 0.28, 0.92]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f3_toggles_overlay_flag_on_by_default() {
        let flag = new_overlay_flag();
        assert!(flag.load(Ordering::SeqCst));
        assert!(!apply_f3_toggle(&flag, true));
        assert!(!flag.load(Ordering::SeqCst));
        assert!(apply_f3_toggle(&flag, true));
        assert!(flag.load(Ordering::SeqCst));
        assert!(apply_f3_toggle(&flag, false));
    }

    #[test]
    fn first_person_body_is_pulled_back_along_its_facing() {
        let feet = [10.0, 20.0, 30.0];
        // Facing north (yaw 0): forward is +Z, so the body pulls back toward
        // -Z. The feet anchor moves back by FP_BODY_BACK, x/y unchanged.
        let origin = body_world_matrix(feet, 0.0, true).transform_point3(glam::Vec3::ZERO);
        assert!((origin.x - feet[0]).abs() < 1e-4);
        assert!((origin.y - feet[1]).abs() < 1e-4);
        assert!((origin.z - (feet[2] - FP_BODY_BACK)).abs() < 1e-4);
        // Facing east (yaw π/2): forward is +X, so the body pulls back toward
        // -X.
        let east = body_world_matrix(feet, std::f32::consts::FRAC_PI_2, true)
            .transform_point3(glam::Vec3::ZERO);
        assert!((east.x - (feet[0] - FP_BODY_BACK)).abs() < 1e-4);
        assert!((east.z - feet[2]).abs() < 1e-4);
    }

    #[test]
    fn npc_body_is_not_offset() {
        let feet = [10.0, 20.0, 30.0];
        // hide_head = false (the ambient NPC) keeps the feet anchor exactly.
        let origin = body_world_matrix(feet, 0.7, false).transform_point3(glam::Vec3::ZERO);
        let expected = glam::Vec3::from(feet);
        assert!((origin - expected).length() < 1e-4);
    }
}
