//! The simulation thread: fixed-step updates on their own clock.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

use super::clock::FixedStep;
use super::handle::{AppHandle, Shared, SnapshotSlot, lock};
use super::hooks::{Simulation, StepContext};
use super::thread_guard::ThreadGuard;
use crate::threads::Workers;

pub(crate) const THREAD_NAME: &str = "vx-sim";

pub(crate) struct SimThread<S: Simulation> {
    pub shared: Arc<Shared>,
    pub simulation: S,
    pub slot: Arc<SnapshotSlot<S::Snapshot>>,
    pub workers: Arc<Workers>,
    pub hz: u32,
    pub wheel_hwnd: Option<isize>,
}

impl<S: Simulation> SimThread<S> {
    pub fn run(self) {
        // Declared first so it is dropped last, after the simulation.
        let _guard = ThreadGuard::new(&self.shared, "sim", |shared| &shared.sim_done);
        self.run_loop();
    }

    fn run_loop(self) {
        let Self {
            shared,
            mut simulation,
            slot,
            workers,
            hz,
            wheel_hwnd,
        } = self;
        let handle = AppHandle {
            shared: Arc::clone(&shared),
        };

        let mut clock = FixedStep::new(hz);
        let step = clock.step();
        let dt = step.as_secs_f32();
        let mut tick: u64 = 0;
        let mut last = Instant::now();
        let mut controllers = voxel_input::InputManager::new(wheel_hwnd, Arc::clone(&shared.ffb));

        while !shared.stop.load(Ordering::Acquire) {
            let now = Instant::now();
            let steps = clock.advance(now.duration_since(last));
            last = now;

            for _ in 0..steps {
                if shared.stop.load(Ordering::Acquire) {
                    break;
                }

                // Scripted actions share the collector with the window.
                let sim_time = Duration::from_secs_f64(f64::from(dt) * tick as f64);
                let effects = {
                    let mut input = lock(&shared.input);
                    let mut script = lock(&shared.script);
                    match script.as_mut() {
                        Some(queue) => queue.apply(sim_time, &mut input),
                        None => Default::default(),
                    }
                };
                if let Some(captured) = effects.capture_cursor {
                    handle.set_cursor_captured(captured);
                }
                if let Some(path) = effects.capture_frame {
                    *lock(&shared.capture_path) = Some(path);
                }
                if effects.exit {
                    handle.request_exit();
                }

                controllers.poll();
                let wheels = controllers.wheels().to_vec();
                if let Ok(mut current) = shared.wheels.try_lock() {
                    *current = wheels.clone();
                }
                let profile = lock(&shared.wheel_profile).clone();
                let wheel = voxel_input::wheel::map_wheel(&wheels, &profile);
                let mut device = controllers.primary();
                // Publish the raw pad buttons for the Controller tab capture
                // UI before remapping them.
                if let Ok(mut raw) = shared.pad_raw.try_lock() {
                    *raw = device.buttons.clone();
                }
                // Physical pad buttons → logical actions (Controller tab
                // remap). Wheel buttons are already logical and are merged
                // below untouched. An empty binding list keeps the stock
                // mapping.
                let bindings = lock(&shared.pad_bindings).clone();
                let bindings = if bindings.is_empty() {
                    voxel_input::bindings::default_pad_bindings()
                } else {
                    bindings
                };
                device.buttons =
                    voxel_input::bindings::remap_pad_buttons(&device.buttons, &bindings);
                if wheel.connected {
                    // Controllers and wheels can coexist. Never let a
                    // nonselected wheel zero out a held gamepad pedal.
                    device.throttle =
                        voxel_input::bindings::merge_pedal(device.throttle, wheel.throttle);
                    device.brake = voxel_input::bindings::merge_pedal(device.brake, wheel.brake);
                    device.steer = voxel_input::bindings::merge_steer(device.steer, wheel.steer);
                    device.clutch = wheel.clutch;
                    for button in wheel.buttons {
                        if !device.buttons.contains(&button) {
                            device.buttons.push(button);
                        }
                    }
                    device.connected = true;
                    if device.name.is_empty() {
                        device.name = wheel.name;
                        device.kind = wheel.kind;
                    }
                }
                let focused;
                let input = {
                    let mut collector = lock(&shared.input);
                    focused = collector.is_focused();
                    let snapshot = if focused { device } else { Default::default() };
                    collector.device(snapshot);
                    collector.take_tick()
                };

                let started = Instant::now();
                simulation.fixed_update(&StepContext {
                    dt,
                    tick,
                    input: &input,
                    app: &handle,
                    workers: &workers,
                });
                // Focus gating: force feedback must stop whenever the window
                // loses focus, regardless of what the game logic requested.
                if let Ok(mut slot) = shared.ffb.try_lock()
                    && let Some(cmd) = slot.as_mut()
                {
                    cmd.active &= focused;
                }
                let finished = Instant::now();

                tick += 1;
                slot.publish(simulation.snapshot(), tick, finished);
                lock(&shared.stats)
                    .sim_times
                    .record(finished.duration_since(started));
            }

            thread::sleep(clock.until_next());
        }

        if !clock.dropped().is_zero() {
            log::warn!(
                "simulation could not keep up: {:.1} ms of wall time was dropped",
                clock.dropped().as_secs_f64() * 1000.0
            );
        }
    }
}
