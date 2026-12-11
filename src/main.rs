#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]
#![allow(non_snake_case)]

mod ai;
mod config;
mod render;
mod save;
mod sim;
mod types;
mod ui;

use std::collections::HashSet;
use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::{Duration, Instant};

use softbuffer::{Context, Surface};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowId};

use config::GameConfig;
use render::Renderer;
use types::{
    pal, BuildCategory, Camera, Color, ConfigEdit, Rect, Selection, Tool, UiAction, UiButton,
    UiModal, World, MAX_ZOOM, MIN_ZOOM,
};

struct App {
    // Field drop order matters: drop surface before context before window.
    surface: Option<Surface<Rc<Window>, Rc<Window>>>,
    _context: Option<Context<Rc<Window>>>,
    window: Option<Rc<Window>>,

    renderer: Renderer,
    world: World,
    camera: Camera,
    draft_config: GameConfig,
    modal: UiModal,

    category: BuildCategory,
    tool: Tool,
    selection: Selection,

    win_w: u32,
    win_h: u32,
    mouse_x: f32,
    mouse_y: f32,
    mouse_in_window: bool,

    panning: bool,
    pan_moved: bool,
    last_pan: (f32, f32),
    held_keys: HashSet<KeyCode>,

    ui_buttons: Vec<UiButton>,
    ui_rects: Vec<Rect>,
    status_flash: Option<(String, Color, f32)>,
    exit_requested: bool,

    last_tick: Instant,
    next_frame: Instant,
    sim_accum: f32,
}

impl App {
    fn new() -> Self {
        let now = Instant::now();
        let mut status_flash = None;
        let (world, camera, modal, draft_config) = if save::save_exists() {
            match save::load_game() {
                Ok((w, cam)) => {
                    let cfg = w.config.clone();
                    status_flash = Some((
                        "Auto-loaded saved colony (asciiBase_save.json)".to_string(),
                        pal::GOOD,
                        3.0,
                    ));
                    (w, cam, UiModal::None, cfg)
                }
                Err(err) => {
                    let cfg = GameConfig::default();
                    let mut w = sim::create_world(cfg.clone());
                    w.paused = true;
                    status_flash = Some((
                        format!("Save load failed ({}), configure a new colony", err),
                        pal::WARN,
                        4.0,
                    ));
                    (w, Camera::default_colony(), UiModal::NewGameConfig, cfg)
                }
            }
        } else {
            let cfg = GameConfig::default();
            let mut w = sim::create_world(cfg.clone());
            w.paused = true;
            (w, Camera::default_colony(), UiModal::NewGameConfig, cfg)
        };

        Self {
            surface: None,
            _context: None,
            window: None,
            renderer: Renderer::new(),
            world,
            camera,
            draft_config,
            modal,
            category: BuildCategory::Structures,
            tool: Tool::Select,
            selection: Selection::None,
            win_w: 1320,
            win_h: 820,
            mouse_x: 660.0,
            mouse_y: 410.0,
            mouse_in_window: false,
            panning: false,
            pan_moved: false,
            last_pan: (0.0, 0.0),
            held_keys: HashSet::new(),
            ui_buttons: Vec::new(),
            ui_rects: Vec::new(),
            status_flash,
            exit_requested: false,
            last_tick: now,
            next_frame: now,
            sim_accum: 0.0,
        }
    }

    fn is_blocking_modal(&self) -> bool {
        matches!(self.modal, UiModal::NewGameConfig | UiModal::QuitConfirm)
    }

    fn flash(&mut self, msg: impl Into<String>, color: Color) {
        self.status_flash = Some((msg.into(), color, 2.8));
    }

    fn toggle_fullscreen(&mut self) {
        let msg = if let Some(w) = &self.window {
            let entering = w.fullscreen().is_none();
            if entering {
                w.set_fullscreen(Some(Fullscreen::Borderless(None)));
            } else {
                w.set_fullscreen(None);
            }
            w.request_redraw();
            Some(if entering {
                "Fullscreen mode (F11 to exit)"
            } else {
                "Windowed mode (F11 for Fullscreen)"
            })
        } else {
            None
        };
        if let Some(m) = msg {
            self.flash(m, pal::UI_ACCENT);
        }
    }

    fn clamp_camera(&mut self) {
        if let Some((hw, hh)) = self.world.config.map_size.half_bounds() {
            let min_x = (-hw + 2) as f32;
            let max_x = (hw - 2) as f32;
            let min_y = (-hh + 2) as f32;
            let max_y = (hh - 2) as f32;
            self.camera.x = self.camera.x.clamp(min_x, max_x);
            self.camera.y = self.camera.y.clamp(min_y, max_y);
        }
    }

    fn toggle_pause(&mut self) {
        self.world.paused = !self.world.paused;
        if self.world.paused {
            self.flash(
                "PAUSED — queue blueprints or click open ground / press P to resume",
                pal::WARN,
            );
        } else {
            self.flash("Simulation resumed", pal::GOOD);
        }
    }

    fn handle_zoom(&mut self, scroll_y: f32) {
        if self.is_blocking_modal() {
            return;
        }
        if scroll_y.abs() < 0.001 || self.win_w == 0 || self.win_h == 0 {
            return;
        }
        let vw = self.win_w as i32;
        let vh = self.win_h as i32;
        let (wx_before, wy_before) =
            self.camera.screen_to_world(self.mouse_x, self.mouse_y, vw, vh);

        let factor: f32 = if scroll_y > 0.0 { 1.12 } else { 1.0 / 1.12 };
        let steps = scroll_y.abs().clamp(0.5, 4.0);
        let scale = factor.powf(steps);
        self.camera.zoom = (self.camera.zoom * scale).clamp(MIN_ZOOM, MAX_ZOOM);

        let (wx_after, wy_after) =
            self.camera.screen_to_world(self.mouse_x, self.mouse_y, vw, vh);
        self.camera.x += wx_before - wx_after;
        self.camera.y += wy_before - wy_after;
        self.clamp_camera();
    }

    fn handle_left_click(&mut self) {
        let mx = self.mouse_x as i32;
        let my = self.mouse_y as i32;

        // 1) Check interactive UI buttons first (topmost modal buttons are appended last, so reverse)
        for btn in self.ui_buttons.clone().into_iter().rev() {
            if btn.rect.contains(mx, my) {
                self.dispatch_ui_action(btn.action);
                return;
            }
        }

        // 2) If a full blocking modal is open, swallow clicks outside buttons
        if self.is_blocking_modal() {
            return;
        }
        if self.modal == UiModal::Recruitment {
            if !self.ui_rects.iter().any(|r| r.contains(mx, my)) {
                self.modal = UiModal::None;
            }
            return;
        }

        // 3) Click inside passive UI panel background -> consume without unpausing
        if self.ui_rects.iter().any(|r| r.contains(mx, my)) {
            return;
        }

        // 4) Map interaction
        let tile = self
            .camera
            .screen_to_tile(self.mouse_x, self.mouse_y, self.win_w as i32, self.win_h as i32);

        match self.tool {
            Tool::PlaceBuilding(kind) => {
                let origin = sim::centered_origin(kind, tile);
                match sim::place_building(&mut self.world, kind, origin) {
                    Ok(id) => {
                        self.selection = Selection::Building(id);
                        self.flash(format!("Queued {} blueprint", kind.name()), pal::UI_ACCENT);
                    }
                    Err(reason) => {
                        self.flash(reason, pal::DANGER);
                    }
                }
            }
            Tool::PlaceComponent(kind) => match sim::place_component(&mut self.world, kind, tile) {
                Ok(id) => {
                    self.selection = Selection::Component(id);
                    self.flash(format!("Queued {} blueprint", kind.name()), pal::UI_ACCENT);
                }
                Err(reason) => {
                    self.flash(reason, pal::DANGER);
                }
            },
            Tool::Demolish => {
                if sim::demolish_at(&mut self.world, tile) {
                    self.selection = Selection::None;
                    self.flash("Structure demolished", pal::WARN);
                } else {
                    self.flash("Nothing to demolish here", pal::UI_MUTED);
                }
            }
            Tool::Select => {
                let hit = sim::select_at(&self.world, tile);
                if self.world.paused {
                    let selecting_dome_for_planning = match hit {
                        Selection::Building(id) if hit != self.selection => self
                            .world
                            .building(id)
                            .map(|b| b.built && !b.kind.allowed_components().is_empty())
                            .unwrap_or(false),
                        _ => false,
                    };
                    self.selection = hit;
                    if selecting_dome_for_planning {
                        self.flash(
                            "Dome selected (PAUSED) — queue components or click ground to resume",
                            pal::WARN,
                        );
                    } else {
                        self.world.paused = false;
                        self.flash("Simulation resumed", pal::GOOD);
                    }
                } else {
                    self.selection = hit;
                }
            }
        }
    }

    fn dispatch_ui_action(&mut self, action: UiAction) {
        match action {
            UiAction::TogglePause => self.toggle_pause(),
            UiAction::SetSpeed(s) => {
                self.world.sim_speed = s as f32;
                self.world.paused = false;
                self.flash(format!("Speed set to {}x", s), pal::UI_ACCENT);
            }
            UiAction::SaveGame => match save::save_game(&self.world, self.camera) {
                Ok(()) => self.flash("Saved colony to asciiBase_save.json", pal::GOOD),
                Err(e) => self.flash(format!("Save failed: {}", e), pal::DANGER),
            },
            UiAction::LoadGame => match save::load_game() {
                Ok((w, cam)) => {
                    self.draft_config = w.config.clone();
                    self.world = w;
                    self.camera = cam;
                    self.selection = Selection::None;
                    self.tool = Tool::Select;
                    self.modal = UiModal::None;
                    self.flash("Loaded saved colony", pal::GOOD);
                }
                Err(e) => self.flash(format!("Load failed: {}", e), pal::DANGER),
            },
            UiAction::OpenConfigMenu => {
                self.draft_config = self.world.config.clone();
                self.world.paused = true;
                self.modal = UiModal::NewGameConfig;
            }
            UiAction::CloseModal => {
                self.modal = UiModal::None;
            }
            UiAction::ConfirmSaveAndQuit => match save::save_game(&self.world, self.camera) {
                Ok(()) => {
                    self.exit_requested = true;
                }
                Err(e) => {
                    self.modal = UiModal::None;
                    self.flash(format!("Save failed ({}) — quit cancelled", e), pal::DANGER);
                }
            },
            UiAction::ConfirmQuitNoSave => {
                self.exit_requested = true;
            }
            UiAction::ToggleRecruitPanel => {
                if self.modal == UiModal::Recruitment {
                    self.modal = UiModal::None;
                } else {
                    self.modal = UiModal::Recruitment;
                }
            }
            UiAction::StartConfiguredGame => {
                let mut new_world = sim::create_world(self.draft_config.clone());
                new_world.paused = false;
                self.world = new_world;
                self.camera = Camera::default_colony();
                self.selection = Selection::None;
                self.tool = Tool::Select;
                self.modal = UiModal::None;
                self.flash("New colony deployed!", pal::GOOD);
            }
            UiAction::ApplyPlanetPreset(preset) => {
                self.draft_config.apply_preset(preset);
            }
            UiAction::ConfigAction(edit) => self.apply_config_edit(edit),
            UiAction::ToggleAllowVisitors => {
                self.world.recruitment.allow_visitors = !self.world.recruitment.allow_visitors;
            }
            UiAction::AdjustMaxColonists(delta) => {
                let v = (self.world.recruitment.max_colonists as i32 + delta as i32).clamp(4, 60);
                self.world.recruitment.max_colonists = v as u8;
            }
            UiAction::AdjustRoleWeight(idx, delta) => {
                if idx < 5 {
                    let v = (self.world.recruitment.role_weights[idx] as i32 + delta as i32)
                        .clamp(0, 5);
                    self.world.recruitment.role_weights[idx] = v as u8;
                }
            }
            UiAction::AdjustBotAirlockRange(delta) => {
                let v =
                    (self.world.recruitment.bot_airlock_range as i32 + delta as i32).clamp(0, 20);
                self.world.recruitment.bot_airlock_range = v as u8;
            }
            UiAction::SelectCategory(cat) => {
                self.category = cat;
            }
            UiAction::SelectBuildTool(kind) => {
                if self.tool == Tool::PlaceBuilding(kind) {
                    self.tool = Tool::Select;
                } else {
                    self.tool = Tool::PlaceBuilding(kind);
                }
            }
            UiAction::SelectComponentTool(kind) => {
                if self.tool == Tool::PlaceComponent(kind) {
                    self.tool = Tool::Select;
                } else {
                    self.tool = Tool::PlaceComponent(kind);
                }
            }
            UiAction::SelectDemolish => {
                if self.tool == Tool::Demolish {
                    self.tool = Tool::Select;
                } else {
                    self.tool = Tool::Demolish;
                }
            }
            UiAction::CancelTool => {
                self.tool = Tool::Select;
            }
            UiAction::ToggleBuildingEnabled(id) => {
                sim::toggle_building_enabled(&mut self.world, id);
            }
            UiAction::DemolishBuilding(id) => {
                if sim::demolish_building(&mut self.world, id) {
                    self.selection = Selection::None;
                    self.flash("Building demolished", pal::WARN);
                }
            }
            UiAction::DemolishComponent(id) => {
                if sim::demolish_component(&mut self.world, id) {
                    self.selection = Selection::None;
                    self.flash("Component demolished", pal::WARN);
                }
            }
            UiAction::CycleBotRecipe(id) => {
                sim::cycle_bot_recipe(&mut self.world, id);
            }
        }
    }

    fn apply_config_edit(&mut self, edit: ConfigEdit) {
        let cfg = &mut self.draft_config;
        match edit {
            ConfigEdit::ToggleStartMode => cfg.start_mode = cfg.start_mode.toggle(),
            ConfigEdit::StepMapSize(d) => cfg.map_size = cfg.map_size.step(d),
            ConfigEdit::AdjustCrew(d) => {
                cfg.initial_crew = (cfg.initial_crew as i32 + d as i32).clamp(4, 24) as u8;
            }
            ConfigEdit::AdjustStarterBots(d) => {
                cfg.starter_bots = (cfg.starter_bots as i32 + d as i32).clamp(0, 6) as u8;
            }
            ConfigEdit::AdjustRolePct(idx, d) => {
                let slot = match idx {
                    0 => &mut cfg.crew_pct.worker,
                    1 => &mut cfg.crew_pct.biologist,
                    2 => &mut cfg.crew_pct.engineer,
                    3 => &mut cfg.crew_pct.medic,
                    _ => &mut cfg.crew_pct.guard,
                };
                *slot = (*slot as i32 + d as i32).clamp(0, 100) as u8;
            }
            ConfigEdit::AdjustRes(idx, d) => {
                let slot = match idx {
                    0 => &mut cfg.resources.metal,
                    1 => &mut cfg.resources.bioplastic,
                    2 => &mut cfg.resources.meals,
                    3 => &mut cfg.resources.spares,
                    4 => &mut cfg.resources.med_supplies,
                    _ => &mut cfg.resources.semiconductors,
                };
                *slot = (*slot as i32 + d as i32).clamp(0, 60) as u8;
            }
            ConfigEdit::StepVisitorRate(d) => cfg.visitor_rate = cfg.visitor_rate.step(d),
            ConfigEdit::StepIntruderRisk(d) => cfg.intruder_risk = cfg.intruder_risk.step(d),
            ConfigEdit::StepDanger(d) => cfg.danger_level = cfg.danger_level.step(d),
            ConfigEdit::ToggleDayNight => cfg.day_night_enabled = !cfg.day_night_enabled,
            ConfigEdit::ToggleStorms => cfg.storms_enabled = !cfg.storms_enabled,
            ConfigEdit::AdjustSolar(d) => {
                cfg.solar_level = (cfg.solar_level as i32 + d as i32).clamp(25, 200) as u8;
            }
            ConfigEdit::AdjustWind(d) => {
                cfg.wind_level = (cfg.wind_level as i32 + d as i32).clamp(25, 225) as u8;
            }
            ConfigEdit::StepWindVar(d) => cfg.wind_variability = cfg.wind_variability.step(d),
            ConfigEdit::StepEclipse(d) => cfg.eclipse_level = cfg.eclipse_level.step(d),
        }
    }

    fn validate_selection(&mut self) {
        let valid = match self.selection {
            Selection::None => true,
            Selection::Building(id) => self.world.building(id).is_some(),
            Selection::Component(id) => self.world.component(id).is_some(),
            Selection::Agent(id) => self.world.agent(id).is_some(),
        };
        if !valid {
            self.selection = Selection::None;
        }
    }

    fn update_and_render(&mut self) {
        let now = Instant::now();
        let real_dt = now.duration_since(self.last_tick).as_secs_f32().min(0.1);
        self.last_tick = now;

        // Keyboard camera pan (disabled while blocking modals are open)
        if !self.is_blocking_modal() {
            let pan_speed = 18.0 / self.camera.zoom.max(0.5);
            let mut kx = 0.0f32;
            let mut ky = 0.0f32;
            if self.held_keys.contains(&KeyCode::ArrowLeft)
                || self.held_keys.contains(&KeyCode::KeyA)
            {
                kx -= 1.0;
            }
            if self.held_keys.contains(&KeyCode::ArrowRight)
                || self.held_keys.contains(&KeyCode::KeyD)
            {
                kx += 1.0;
            }
            if self.held_keys.contains(&KeyCode::ArrowUp)
                || self.held_keys.contains(&KeyCode::KeyW)
            {
                ky -= 1.0;
            }
            if self.held_keys.contains(&KeyCode::ArrowDown)
                || self.held_keys.contains(&KeyCode::KeyS)
            {
                ky += 1.0;
            }
            if kx != 0.0 || ky != 0.0 {
                self.camera.x += kx * pan_speed * real_dt;
                self.camera.y += ky * pan_speed * real_dt;
                self.clamp_camera();
            }
        }

        // Flash message decay
        if let Some((_, _, ref mut t)) = self.status_flash {
            *t -= real_dt;
            if *t <= 0.0 {
                self.status_flash = None;
            }
        }

        // Fixed-timestep simulation when unpaused & no blocking modal open
        if !self.world.paused && !self.is_blocking_modal() {
            const FIXED_DT: f32 = 1.0 / 30.0;
            self.sim_accum = (self.sim_accum + real_dt * self.world.sim_speed).min(0.25);
            while self.sim_accum >= FIXED_DT {
                sim::step_world(&mut self.world, FIXED_DT);
                self.sim_accum -= FIXED_DT;
            }
        }

        self.validate_selection();

        if self.win_w == 0 || self.win_h == 0 {
            return;
        }

        // Ensure visible chunks are generated before rendering
        let vw = self.win_w as i32;
        let vh = self.win_h as i32;
        let (wx0, wy0) = self.camera.screen_to_world(0.0, 0.0, vw, vh);
        let (wx1, wy1) = self.camera.screen_to_world(vw as f32, vh as f32, vw, vh);
        self.world.ensure_chunks_in_rect(
            wx0.floor() as i32 - 2,
            wy0.floor() as i32 - 2,
            wx1.ceil() as i32 + 2,
            wy1.ceil() as i32 + 2,
        );

        let mx = self.mouse_x as i32;
        let my = self.mouse_y as i32;
        let over_ui =
            self.modal != UiModal::None || self.ui_rects.iter().any(|r| r.contains(mx, my));
        let hover_tile = if self.mouse_in_window && !over_ui {
            let t = self.camera.screen_to_tile(self.mouse_x, self.mouse_y, vw, vh);
            if self.world.in_bounds(t) {
                Some(t)
            } else {
                None
            }
        } else {
            None
        };

        self.renderer.begin_frame(self.win_w, self.win_h);
        self.renderer.render_world(
            &self.world,
            self.camera,
            hover_tile,
            self.tool,
            self.selection,
        );

        let flash_ref = self
            .status_flash
            .as_ref()
            .map(|(text, col, _)| (text.as_str(), *col));

        let ui_hover = ui::draw_ui(
            &mut self.renderer,
            &self.world,
            &self.draft_config,
            self.modal,
            self.category,
            self.tool,
            self.selection,
            (mx, my),
            flash_ref,
            &mut self.ui_buttons,
            &mut self.ui_rects,
        );

        // Hover tooltip
        if self.mouse_in_window && !self.panning {
            let tooltip = if ui_hover.is_some() {
                ui_hover
            } else if self.modal == UiModal::None && !self.ui_rects.iter().any(|r| r.contains(mx, my))
            {
                hover_tile.and_then(|t| ui::build_world_hover(&self.world, t, self.tool))
            } else {
                None
            };
            if let Some(info) = tooltip {
                ui::draw_tooltip(&mut self.renderer, &info, mx, my);
            }
        }

        if let Some(surface) = &mut self.surface {
            if let (Some(nw), Some(nh)) = (NonZeroU32::new(self.win_w), NonZeroU32::new(self.win_h))
            {
                if surface.resize(nw, nh).is_ok() {
                    if let Ok(mut buffer) = surface.buffer_mut() {
                        self.renderer.present_to(&mut buffer);
                        let _ = buffer.present();
                    }
                }
            }
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("asciiBase v0.2 — Colony Survival")
            .with_inner_size(LogicalSize::new(1320, 820))
            .with_min_inner_size(LogicalSize::new(980, 660));

        let window = Rc::new(
            event_loop
                .create_window(attrs)
                .expect("Failed to create window"),
        );
        let size = window.inner_size();
        self.win_w = size.width;
        self.win_h = size.height;

        let context = Context::new(window.clone()).expect("Failed to create softbuffer context");
        let surface =
            Surface::new(&context, window.clone()).expect("Failed to create softbuffer surface");

        self.surface = Some(surface);
        self._context = Some(context);
        self.window = Some(window);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                // Auto-save when closed via OS window button
                let _ = save::save_game(&self.world, self.camera);
                event_loop.exit();
            }
            WindowEvent::Resized(size) => {
                self.win_w = size.width;
                self.win_h = size.height;
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let nx = position.x as f32;
                let ny = position.y as f32;
                if self.panning && !self.is_blocking_modal() {
                    let dx = nx - self.last_pan.0;
                    let dy = ny - self.last_pan.1;
                    if dx.abs() + dy.abs() > 2.0 {
                        self.pan_moved = true;
                    }
                    let t = self.camera.tile_px();
                    self.camera.x -= dx / t;
                    self.camera.y -= dy / t;
                    self.clamp_camera();
                    self.last_pan = (nx, ny);
                }
                self.mouse_x = nx;
                self.mouse_y = ny;
                self.mouse_in_window = true;
            }
            WindowEvent::CursorLeft { .. } => {
                self.mouse_in_window = false;
                self.panning = false;
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let scroll_y = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => (p.y as f32) / 36.0,
                };
                self.handle_zoom(scroll_y);
            }
            WindowEvent::MouseInput { state, button, .. } => match button {
                MouseButton::Right => match state {
                    ElementState::Pressed => {
                        self.panning = true;
                        self.pan_moved = false;
                        self.last_pan = (self.mouse_x, self.mouse_y);
                    }
                    ElementState::Released => {
                        self.panning = false;
                        if !self.pan_moved && self.tool != Tool::Select {
                            self.tool = Tool::Select;
                        }
                    }
                },
                MouseButton::Left => {
                    if state == ElementState::Pressed {
                        self.handle_left_click();
                        if self.exit_requested {
                            event_loop.exit();
                        }
                    }
                }
                _ => {}
            },
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    if event.state == ElementState::Pressed {
                        self.held_keys.insert(code);
                    } else {
                        self.held_keys.remove(&code);
                    }
                }

                if event.state == ElementState::Pressed && !event.repeat {
                    if matches!(event.physical_key, PhysicalKey::Code(KeyCode::F11)) {
                        self.toggle_fullscreen();
                        return;
                    }

                    let is_pause_key = matches!(
                        event.physical_key,
                        PhysicalKey::Code(KeyCode::KeyP) | PhysicalKey::Code(KeyCode::Pause)
                    ) || matches!(event.logical_key, Key::Named(NamedKey::Pause));

                    if is_pause_key && !self.is_blocking_modal() {
                        self.toggle_pause();
                        return;
                    }

                    if let PhysicalKey::Code(code) = event.physical_key {
                        match code {
                            KeyCode::Escape => {
                                if self.modal != UiModal::None {
                                    self.modal = UiModal::None;
                                } else if self.tool != Tool::Select {
                                    self.tool = Tool::Select;
                                } else if self.selection != Selection::None {
                                    self.selection = Selection::None;
                                } else {
                                    self.modal = UiModal::QuitConfirm;
                                }
                            }
                            KeyCode::Digit1 if !self.is_blocking_modal() => {
                                self.world.sim_speed = 1.0;
                                self.world.paused = false;
                            }
                            KeyCode::Digit2 if !self.is_blocking_modal() => {
                                self.world.sim_speed = 2.0;
                                self.world.paused = false;
                            }
                            KeyCode::Digit3 if !self.is_blocking_modal() => {
                                self.world.sim_speed = 4.0;
                                self.world.paused = false;
                            }
                            KeyCode::Home if !self.is_blocking_modal() => {
                                self.camera = Camera::default_colony();
                            }
                            _ => {}
                        }
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                self.update_and_render();
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.exit_requested {
            event_loop.exit();
            return;
        }
        let now = Instant::now();
        if now >= self.next_frame {
            self.next_frame = now + Duration::from_millis(16);
            if let Some(w) = &self.window {
                w.request_redraw();
            }
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(self.next_frame));
    }
}

fn main() {
    let event_loop = EventLoop::new().expect("Failed to create event loop");
    let mut app = App::new();
    event_loop.run_app(&mut app).expect("Event loop error");
}

