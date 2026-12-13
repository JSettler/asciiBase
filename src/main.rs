#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]
#![allow(non_snake_case)]

mod ai;
mod config;
mod modals;
mod render;
mod save;
mod sim;
mod sound;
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
use sound::{Sfx, SoundEngine};
use types::{
    pal, BuildCategory, BuildingTier, Camera, Color, ConfigEdit, ConfigTab, Rect, Selection,
    StatsViewState, Tool, UiAction, UiButton, UiModal, World, MAX_ZOOM, MIN_ZOOM,
};

struct App {
    // Field drop order matters: drop surface before context before window.
    surface: Option<Surface<Rc<Window>, Rc<Window>>>,
    _context: Option<Context<Rc<Window>>>,
    window: Option<Rc<Window>>,

    renderer: Renderer,
    sound: SoundEngine,
    world: World,
    camera: Camera,
    draft_config: GameConfig,
    config_tab: ConfigTab,
    stats_view: StatsViewState,
    modal: UiModal,

    category: BuildCategory,
    selected_tier: BuildingTier,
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
    last_sfx_time: [f32; Sfx::COUNT],
    app_elapsed: f32,

    last_tick: Instant,
    next_frame: Instant,
    sim_accum: f32,
}

impl App {
    fn new() -> Self {
        let now = Instant::now();
        let sound = SoundEngine::new();
        let mut status_flash = None;

        let (world, camera, modal, draft_config) = match save::auto_load_on_start() {
            Some(Ok((w, cam, is_ironman))) => {
                let cfg = w.config.clone();
                let msg = if is_ironman {
                    "IRONMAN RESUMED — Save consumed! Progress only saves upon quitting."
                        .to_string()
                } else {
                    "Auto-loaded saved colony (asciiBase_save.json)".to_string()
                };
                let col = if is_ironman { pal::DANGER } else { pal::GOOD };
                status_flash = Some((msg, col, 4.5));
                (w, cam, UiModal::None, cfg)
            }
            Some(Err(err)) => {
                let cfg = GameConfig::default();
                let mut w = sim::create_world(cfg.clone());
                w.paused = true;
                status_flash = Some((
                    format!("Auto-load failed ({}) — configure a new colony", err),
                    pal::WARN,
                    4.5,
                ));
                (w, Camera::default_colony(), UiModal::NewGameConfig, cfg)
            }
            None => {
                let cfg = GameConfig::default();
                let mut w = sim::create_world(cfg.clone());
                w.paused = true;
                (w, Camera::default_colony(), UiModal::NewGameConfig, cfg)
            }
        };

        Self {
            surface: None,
            _context: None,
            window: None,
            renderer: Renderer::new(),
            sound,
            world,
            camera,
            draft_config,
            config_tab: ConfigTab::ModeAndCrew,
            stats_view: StatsViewState::default(),
            modal,
            category: BuildCategory::Structures,
            selected_tier: BuildingTier::Small,
            tool: Tool::Select,
            selection: Selection::None,
            win_w: 1360,
            win_h: 840,
            mouse_x: 680.0,
            mouse_y: 420.0,
            mouse_in_window: false,
            panning: false,
            pan_moved: false,
            last_pan: (0.0, 0.0),
            held_keys: HashSet::new(),
            ui_buttons: Vec::new(),
            ui_rects: Vec::new(),
            status_flash,
            exit_requested: false,
            last_sfx_time: [-10.0; Sfx::COUNT],
            app_elapsed: 0.0,
            last_tick: now,
            next_frame: now,
            sim_accum: 0.0,
        }
    }

    fn is_blocking_modal(&self) -> bool {
        matches!(
            self.modal,
            UiModal::NewGameConfig | UiModal::QuitConfirm | UiModal::Trade | UiModal::Distress
        )
    }

    fn shift_held(&self) -> bool {
        self.held_keys.contains(&KeyCode::ShiftLeft)
            || self.held_keys.contains(&KeyCode::ShiftRight)
    }

    fn play_sfx(&mut self, sfx: Sfx) {
        let idx = sfx as usize;
        if self.app_elapsed - self.last_sfx_time[idx] >= 0.055 {
            self.last_sfx_time[idx] = self.app_elapsed;
            self.sound.play(sfx);
        }
    }

    fn drain_world_sfx(&mut self) {
        let queued: Vec<Sfx> = self.world.pending_sfx.drain(..).collect();
        for s in queued {
            self.play_sfx(s);
        }
    }

    fn flash(&mut self, msg: impl Into<String>, color: Color) {
        self.status_flash = Some((msg.into(), color, 3.0));
    }

    fn save_on_exit(&self) {
        if self.world.config.ironman {
            let _ = save::save_ironman(&self.world, self.camera);
        } else {
            let _ = save::save_standard(&self.world, self.camera);
        }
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
            self.play_sfx(Sfx::UiToggle);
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
        self.play_sfx(Sfx::PauseToggle);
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
        if self.modal == UiModal::Statistics {
            if scroll_y > 0.1 {
                self.stats_view.step_time_window(-1);
            } else if scroll_y < -0.1 {
                self.stats_view.step_time_window(1);
            }
            return;
        }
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

        // 2) Blocking modals swallow background clicks
        if self.is_blocking_modal() {
            return;
        }
        if matches!(self.modal, UiModal::Recruitment | UiModal::Statistics) {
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
            Tool::PlaceBuilding(kind, tier) => {
                let origin = sim::centered_origin(kind, tier, tile);
                match sim::place_building(&mut self.world, kind, tier, origin) {
                    Ok(id) => {
                        self.selection = Selection::Building(id);
                        self.play_sfx(Sfx::PlaceBlueprint);
                        self.flash(
                            format!("Queued {} blueprint", kind.tiered_name(tier)),
                            pal::UI_ACCENT,
                        );
                    }
                    Err(reason) => {
                        self.play_sfx(Sfx::Error);
                        self.flash(reason, pal::DANGER);
                    }
                }
            }
            Tool::PlaceComponent(kind) => match sim::place_component(&mut self.world, kind, tile) {
                Ok(id) => {
                    self.selection = Selection::Component(id);
                    self.play_sfx(Sfx::PlaceBlueprint);
                    self.flash(format!("Queued {} blueprint", kind.name()), pal::UI_ACCENT);
                }
                Err(reason) => {
                    self.play_sfx(Sfx::Error);
                    self.flash(reason, pal::DANGER);
                }
            },
            Tool::Demolish => {
                if sim::demolish_at(&mut self.world, tile) {
                    self.selection = Selection::None;
                    self.play_sfx(Sfx::Demolish);
                    self.flash("Structure demolished", pal::WARN);
                } else {
                    self.play_sfx(Sfx::Error);
                    self.flash("Nothing to demolish here", pal::UI_MUTED);
                }
            }
            Tool::Select => {
                let hit = sim::select_at(&self.world, tile);
                // Clicking a Landing Pad with a docked Trader opens the Trade screen directly
                if let Selection::Building(bid) = hit {
                    if let Some(ref tr) = self.world.active_trader {
                        let on_pad = self
                            .world
                            .shuttles
                            .iter()
                            .any(|s| s.id == tr.shuttle_id && s.pad_id == bid);
                        if on_pad {
                            self.selection = hit;
                            self.modal = UiModal::Trade;
                            self.play_sfx(Sfx::UiClick);
                            return;
                        }
                    }
                }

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
                        self.play_sfx(Sfx::UiClick);
                        self.flash(
                            "Dome selected (PAUSED) — queue components or click ground to resume",
                            pal::WARN,
                        );
                    } else {
                        self.world.paused = false;
                        self.play_sfx(Sfx::PauseToggle);
                        self.flash("Simulation resumed", pal::GOOD);
                    }
                } else {
                    if hit != Selection::None {
                        self.play_sfx(Sfx::UiClick);
                    }
                    self.selection = hit;
                }
            }
        }
    }

    fn dispatch_ui_action(&mut self, action: UiAction) {
        match action {
            UiAction::TogglePause => self.toggle_pause(),
            UiAction::ToggleMute => {
                let muted = self.sound.toggle_mute();
                self.flash(
                    if muted { "Audio muted" } else { "Audio unmuted" },
                    pal::UI_ACCENT,
                );
            }
            UiAction::SetSpeed(s) => {
                self.world.sim_speed = s as f32;
                self.world.paused = false;
                self.play_sfx(Sfx::UiClick);
                self.flash(format!("Speed set to {}x", s), pal::UI_ACCENT);
            }
            UiAction::SaveGame => {
                if self.world.config.ironman {
                    self.play_sfx(Sfx::Error);
                    self.flash(
                        "IRONMAN MODE: Manual saving is disabled (saves encrypted on exit only)",
                        pal::DANGER,
                    );
                } else {
                    match save::save_standard(&self.world, self.camera) {
                        Ok(()) => {
                            self.play_sfx(Sfx::UiToggle);
                            self.flash("Saved colony to asciiBase_save.json", pal::GOOD);
                        }
                        Err(e) => {
                            self.play_sfx(Sfx::Error);
                            self.flash(format!("Save failed: {}", e), pal::DANGER);
                        }
                    }
                }
            }
            UiAction::LoadGame => {
                if self.world.config.ironman {
                    self.play_sfx(Sfx::Error);
                    self.flash(
                        "IRONMAN MODE: Loading is disabled during play (quit & restart to resume)",
                        pal::DANGER,
                    );
                } else {
                    match save::load_standard() {
                        Ok((w, cam)) => {
                            self.draft_config = w.config.clone();
                            self.world = w;
                            self.camera = cam;
                            self.selection = Selection::None;
                            self.tool = Tool::Select;
                            self.modal = UiModal::None;
                            self.play_sfx(Sfx::UiToggle);
                            self.flash("Loaded saved colony", pal::GOOD);
                        }
                        Err(e) => {
                            self.play_sfx(Sfx::Error);
                            self.flash(format!("Load failed: {}", e), pal::DANGER);
                        }
                    }
                }
            }
            UiAction::OpenConfigMenu => {
                self.draft_config = self.world.config.clone();
                self.world.paused = true;
                self.modal = UiModal::NewGameConfig;
                self.play_sfx(Sfx::UiClick);
            }
            UiAction::SelectConfigTab(tab) => {
                self.config_tab = tab;
                self.play_sfx(Sfx::UiClick);
            }
            UiAction::CloseModal => {
                self.modal = UiModal::None;
                self.play_sfx(Sfx::UiClick);
            }
            UiAction::ConfirmSaveAndQuit => {
                let res = if self.world.config.ironman {
                    save::save_ironman(&self.world, self.camera)
                } else {
                    save::save_standard(&self.world, self.camera)
                };
                match res {
                    Ok(()) => {
                        self.exit_requested = true;
                    }
                    Err(e) => {
                        self.modal = UiModal::None;
                        self.play_sfx(Sfx::Error);
                        self.flash(format!("Save failed ({}) — quit cancelled", e), pal::DANGER);
                    }
                }
            }
            UiAction::ConfirmQuitNoSave => {
                if self.world.config.ironman {
                    // Abandoning an Ironman run without saving deletes any leftover ironman file
                    save::delete_ironman_save();
                }
                self.exit_requested = true;
            }
            UiAction::ToggleRecruitPanel => {
                self.modal = if self.modal == UiModal::Recruitment {
                    UiModal::None
                } else {
                    UiModal::Recruitment
                };
                self.play_sfx(Sfx::UiClick);
            }
            UiAction::ToggleStatsPanel => {
                self.modal = if self.modal == UiModal::Statistics {
                    UiModal::None
                } else {
                    UiModal::Statistics
                };
                self.play_sfx(Sfx::UiClick);
            }
            UiAction::OpenTradeModal => {
                if self.world.active_trader.is_some() {
                    self.modal = if self.modal == UiModal::Trade {
                        UiModal::None
                    } else {
                        UiModal::Trade
                    };
                    self.play_sfx(Sfx::UiClick);
                } else {
                    self.play_sfx(Sfx::Error);
                    self.flash("No Trader ship currently docked", pal::UI_MUTED);
                }
            }
            UiAction::OpenDistressModal => {
                if self.world.pending_distress.is_some() {
                    self.modal = UiModal::Distress;
                    self.play_sfx(Sfx::UiClick);
                } else {
                    self.play_sfx(Sfx::Error);
                    self.flash("No active Distress Call on radio", pal::UI_MUTED);
                }
            }
            UiAction::AcceptDistress => match sim::respond_distress(&mut self.world, true) {
                Ok(msg) => {
                    self.modal = UiModal::None;
                    self.play_sfx(Sfx::UiToggle);
                    self.flash(msg, pal::GOOD);
                }
                Err(reason) => {
                    self.play_sfx(Sfx::Error);
                    self.flash(reason, pal::DANGER);
                }
            },
            UiAction::RejectDistress => {
                let _ = sim::respond_distress(&mut self.world, false);
                self.modal = UiModal::None;
                self.play_sfx(Sfx::UiClick);
                self.flash("Distress call rejected", pal::WARN);
            }
            UiAction::TradeAdjustBuy(idx, delta) => {
                sim::trade_adjust_buy(&mut self.world, idx, delta);
                self.play_sfx(Sfx::UiClick);
            }
            UiAction::TradeAdjustSell(idx, delta) => {
                sim::trade_adjust_sell(&mut self.world, idx, delta);
                self.play_sfx(Sfx::UiClick);
            }
            UiAction::TradeTogglePatent(patent) => {
                sim::trade_toggle_patent(&mut self.world, patent);
                self.play_sfx(Sfx::UiClick);
            }
            UiAction::TradeClearCart => {
                sim::trade_clear_cart(&mut self.world);
                self.play_sfx(Sfx::UiClick);
            }
            UiAction::TradeExecute => match sim::trade_execute(&mut self.world) {
                Ok(msg) => {
                    self.play_sfx(Sfx::TradeDeal);
                    self.flash(msg, pal::GOOD);
                }
                Err(reason) => {
                    self.play_sfx(Sfx::Error);
                    self.flash(reason, pal::DANGER);
                }
            },
            UiAction::StatsSelectSeries(series) => {
                self.stats_view.series = series;
                self.play_sfx(Sfx::UiClick);
            }
            UiAction::StatsStepTimeZoom(d) => {
                self.stats_view.step_time_window(d);
                self.play_sfx(Sfx::UiClick);
            }
            UiAction::StatsStepYZoom(d) => {
                self.stats_view.step_y_scale(d);
                self.play_sfx(Sfx::UiClick);
            }
            UiAction::StartConfiguredGame => {
                let mut new_world = sim::create_world(self.draft_config.clone());
                new_world.paused = false;
                if new_world.config.ironman {
                    // Ensure no previous Ironman save file lingers while running
                    save::delete_ironman_save();
                }
                self.world = new_world;
                self.camera = Camera::default_colony();
                self.selection = Selection::None;
                self.selected_tier = BuildingTier::Small;
                self.tool = Tool::Select;
                self.modal = UiModal::None;
                self.play_sfx(Sfx::ShuttleLand);
                if self.world.config.ironman {
                    self.flash(
                        "IRONMAN COLONY DEPLOYED — Encrypted save only on Quit!",
                        pal::DANGER,
                    );
                } else {
                    self.flash("New colony deployed!", pal::GOOD);
                }
            }
            UiAction::ApplyPlanetPreset(preset) => {
                self.draft_config.apply_preset(preset);
                self.play_sfx(Sfx::UiToggle);
            }
            UiAction::ConfigAction(edit) => {
                self.apply_config_edit(edit);
                self.play_sfx(Sfx::UiClick);
            }
            UiAction::ToggleAllowVisitors => {
                self.world.recruitment.allow_visitors = !self.world.recruitment.allow_visitors;
                self.play_sfx(Sfx::UiToggle);
            }
            UiAction::AdjustMaxColonists(delta) => {
                let v = (self.world.recruitment.max_colonists as i32 + delta as i32).clamp(1, 80);
                self.world.recruitment.max_colonists = v as u8;
                self.play_sfx(Sfx::UiClick);
            }
            UiAction::AdjustRoleWeight(idx, delta) => {
                if idx < 5 {
                    let v = (self.world.recruitment.role_weights[idx] as i32 + delta as i32)
                        .clamp(0, 5);
                    self.world.recruitment.role_weights[idx] = v as u8;
                    self.play_sfx(Sfx::UiClick);
                }
            }
            UiAction::AdjustBotAirlockRange(delta) => {
                let v =
                    (self.world.recruitment.bot_airlock_range as i32 + delta as i32).clamp(0, 20);
                self.world.recruitment.bot_airlock_range = v as u8;
                self.play_sfx(Sfx::UiClick);
            }
            UiAction::SelectCategory(cat) => {
                self.category = cat;
                self.play_sfx(Sfx::UiClick);
            }
            UiAction::SelectBuildTier(tier) => {
                self.selected_tier = tier;
                // Update active build tool if currently placing a scalable building
                if let Tool::PlaceBuilding(kind, _) = self.tool {
                    let effective = if kind.is_scalable() && self.world.is_tier_unlocked(kind, tier)
                    {
                        tier
                    } else {
                        BuildingTier::Small
                    };
                    self.tool = Tool::PlaceBuilding(kind, effective);
                }
                self.play_sfx(Sfx::UiClick);
            }
            UiAction::SelectBuildTool(kind) => {
                let tier = if kind.is_scalable() {
                    if self.world.is_tier_unlocked(kind, self.selected_tier) {
                        self.selected_tier
                    } else {
                        self.play_sfx(Sfx::Error);
                        self.flash(
                            format!(
                                "{} tier locked — buy Patent from a Trader first!",
                                self.selected_tier.name()
                            ),
                            pal::WARN,
                        );
                        return;
                    }
                } else {
                    BuildingTier::Small
                };

                if self.tool == Tool::PlaceBuilding(kind, tier) {
                    self.tool = Tool::Select;
                } else {
                    self.tool = Tool::PlaceBuilding(kind, tier);
                }
                self.play_sfx(Sfx::UiClick);
            }
            UiAction::SelectComponentTool(kind) => {
                if self.tool == Tool::PlaceComponent(kind) {
                    self.tool = Tool::Select;
                } else {
                    self.tool = Tool::PlaceComponent(kind);
                }
                self.play_sfx(Sfx::UiClick);
            }
            UiAction::SelectDemolish => {
                self.tool = if self.tool == Tool::Demolish {
                    Tool::Select
                } else {
                    Tool::Demolish
                };
                self.play_sfx(Sfx::UiClick);
            }
            UiAction::CancelTool => {
                self.tool = Tool::Select;
                self.play_sfx(Sfx::UiClick);
            }
            UiAction::ToggleBuildingEnabled(id) => {
                sim::toggle_building_enabled(&mut self.world, id);
                self.play_sfx(Sfx::UiToggle);
            }
            UiAction::DemolishBuilding(id) => {
                if sim::demolish_building(&mut self.world, id) {
                    self.selection = Selection::None;
                    self.play_sfx(Sfx::Demolish);
                    self.flash("Building demolished", pal::WARN);
                }
            }
            UiAction::DemolishComponent(id) => {
                if sim::demolish_component(&mut self.world, id) {
                    self.selection = Selection::None;
                    self.play_sfx(Sfx::Demolish);
                    self.flash("Component demolished", pal::WARN);
                }
            }
            UiAction::CycleBotRecipe(id) => {
                sim::cycle_bot_recipe(&mut self.world, id);
                self.play_sfx(Sfx::UiClick);
            }
        }
    }

    fn apply_config_edit(&mut self, edit: ConfigEdit) {
        // Holding Shift turns ±1% steps into sub-1% (±0.1%) micro-steps!
        let fine = self.shift_held();
        let adj_pm = |val: &mut u16, raw_delta: i16, min: u16, max: u16| {
            let d = if fine && raw_delta.abs() == 10 {
                raw_delta.signum()
            } else {
                raw_delta
            };
            let next = (*val as i32 + d as i32).clamp(min as i32, max as i32);
            *val = next as u16;
        };

        let cfg = &mut self.draft_config;
        match edit {
            ConfigEdit::ToggleGameMode => cfg.game_mode = cfg.game_mode.toggle(),
            ConfigEdit::ToggleIronman => cfg.ironman = !cfg.ironman,
            ConfigEdit::ToggleStartMode => cfg.start_mode = cfg.start_mode.toggle(),
            ConfigEdit::StepMapSize(d) => cfg.map_size = cfg.map_size.step(d),
            ConfigEdit::AdjustCrew(d) => {
                cfg.initial_crew = (cfg.initial_crew as i32 + d as i32).clamp(1, 24) as u8;
            }
            ConfigEdit::AdjustRolePm(idx, d) => {
                let slot = match idx {
                    0 => &mut cfg.crew_pct.worker_pm,
                    1 => &mut cfg.crew_pct.biologist_pm,
                    2 => &mut cfg.crew_pct.engineer_pm,
                    3 => &mut cfg.crew_pct.medic_pm,
                    _ => &mut cfg.crew_pct.guard_pm,
                };
                adj_pm(slot, d, 0, 1000);
            }
            ConfigEdit::AdjustBotRole(idx, d) => {
                let slot = match idx {
                    0 => &mut cfg.starter_bots.worker,
                    1 => &mut cfg.starter_bots.carrier,
                    2 => &mut cfg.starter_bots.constructor,
                    _ => &mut cfg.starter_bots.driller,
                };
                *slot = (*slot as i32 + d as i32).clamp(0, 10) as u8;
            }
            ConfigEdit::AdjustRes(idx, d) => match idx {
                0 => cfg.resources.metal = (cfg.resources.metal as i32 + d as i32).clamp(0, 80) as u8,
                1 => {
                    cfg.resources.bioplastic =
                        (cfg.resources.bioplastic as i32 + d as i32).clamp(0, 80) as u8
                }
                2 => cfg.resources.meals = (cfg.resources.meals as i32 + d as i32).clamp(0, 60) as u8,
                3 => cfg.resources.spares = (cfg.resources.spares as i32 + d as i32).clamp(0, 40) as u8,
                4 => {
                    cfg.resources.med_supplies =
                        (cfg.resources.med_supplies as i32 + d as i32).clamp(0, 40) as u8
                }
                5 => {
                    cfg.resources.semiconductors =
                        (cfg.resources.semiconductors as i32 + d as i32).clamp(0, 40) as u8
                }
                _ => {
                    cfg.resources.credits =
                        (cfg.resources.credits as i32 + d as i32 * 5).clamp(0, 500) as u16
                }
            },
            ConfigEdit::ToggleDayNight => cfg.day_night_enabled = !cfg.day_night_enabled,
            ConfigEdit::ToggleStorms => cfg.storms_enabled = !cfg.storms_enabled,
            ConfigEdit::ToggleReputation => cfg.reputation_enabled = !cfg.reputation_enabled,
            ConfigEdit::ToggleDynamicRaiders => cfg.dynamic_raiders = !cfg.dynamic_raiders,
            ConfigEdit::AdjustSolarPm(d) => adj_pm(&mut cfg.solar_level_pm, d, 0, 3000),
            ConfigEdit::AdjustWindPm(d) => adj_pm(&mut cfg.wind_level_pm, d, 0, 3000),
            ConfigEdit::AdjustWindVarPm(d) => adj_pm(&mut cfg.wind_variability_pm, d, 0, 1000),
            ConfigEdit::AdjustEclipsePm(d) => adj_pm(&mut cfg.eclipse_rate_pm, d, 0, 4000),
            ConfigEdit::AdjustStormPm(d) => adj_pm(&mut cfg.storm_rate_pm, d, 0, 4000),
            ConfigEdit::AdjustElectricSharePm(d) => {
                adj_pm(&mut cfg.electric_storm_share_pm, d, 0, 1000)
            }
            ConfigEdit::AdjustMeteorPm(d) => adj_pm(&mut cfg.meteor_rate_pm, d, 0, 4000),
            ConfigEdit::AdjustVisitorPm(d) => adj_pm(&mut cfg.visitor_rate_pm, d, 0, 4000),
            ConfigEdit::AdjustTraderPm(d) => adj_pm(&mut cfg.trader_rate_pm, d, 0, 4000),
            ConfigEdit::AdjustIntruderPm(d) => adj_pm(&mut cfg.intruder_risk_pm, d, 0, 1000),
            ConfigEdit::AdjustPlaguePm(d) => adj_pm(&mut cfg.plague_risk_pm, d, 0, 1000),
            ConfigEdit::AdjustRaiderScalePm(d) => adj_pm(&mut cfg.raider_scaling_pm, d, 0, 4000),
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
        // Close trade/distress modal automatically if ship departed or call expired
        if self.modal == UiModal::Trade && self.world.active_trader.is_none() {
            self.modal = UiModal::None;
        }
        if self.modal == UiModal::Distress && self.world.pending_distress.is_none() {
            self.modal = UiModal::None;
        }
    }

    fn update_and_render(&mut self) {
        let now = Instant::now();
        let real_dt = now.duration_since(self.last_tick).as_secs_f32().min(0.1);
        self.last_tick = now;
        self.app_elapsed += real_dt;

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

        self.drain_world_sfx();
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
            self.config_tab,
            &self.stats_view,
            self.modal,
            self.category,
            self.selected_tier,
            self.tool,
            self.selection,
            self.sound.is_muted(),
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
            .with_title("asciiBase v0.3 — Colony Survival")
            .with_inner_size(LogicalSize::new(1360, 840))
            .with_min_inner_size(LogicalSize::new(1020, 680));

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
                self.save_on_exit();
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
                            self.play_sfx(Sfx::UiClick);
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
                                    self.play_sfx(Sfx::UiClick);
                                } else if self.tool != Tool::Select {
                                    self.tool = Tool::Select;
                                    self.play_sfx(Sfx::UiClick);
                                } else if self.selection != Selection::None {
                                    self.selection = Selection::None;
                                    self.play_sfx(Sfx::UiClick);
                                } else {
                                    self.modal = UiModal::QuitConfirm;
                                    self.play_sfx(Sfx::UiClick);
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

