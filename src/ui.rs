use crate::config::GameConfig;
use crate::help;
use crate::modals;
use crate::render::Renderer;
use crate::settings::AppSettings;
use crate::sim;
use crate::types::{
    pal, AgentKind, BaseAlertLevel, BuildCategory, BuildingKind, BuildingTier, CameraFollow,
    ColonistRole, Color, ComponentKind, ConfigTab, EclipsePhase, HelpTab, HoverInfo, PolicyTab,
    Pos, Rect, ResourceKind, Selection, ShuttleKind, StatsViewState, StormKind, StormPhase, Tool,
    UiAction, UiButton, UiModal, World, LASER_DEFENSE_RADIUS, MED_CABINET_CAP, OXYGEN_MAX_HOPS,
};

pub const TOP_BAR_H: i32 = 56;
pub const BOTTOM_BAR_H: i32 = 78;
const INSPECTOR_W: i32 = 288;

#[allow(clippy::too_many_arguments)]
pub fn draw_ui(
    r: &mut Renderer,
    world: &World,
    draft_config: &GameConfig,
    settings: &AppSettings,
    config_tab: ConfigTab,
    policy_tab: PolicyTab,
    help_tab: HelpTab,
    stats_view: &StatsViewState,
    modal: UiModal,
    category: BuildCategory,
    selected_tier: BuildingTier,
    tool: Tool,
    selection: Selection,
    camera_follow: CameraFollow,
    mouse: (i32, i32),
    flash: Option<(&str, Color)>,
    buttons: &mut Vec<UiButton>,
    rects: &mut Vec<Rect>,
) -> Option<HoverInfo> {
    buttons.clear();
    rects.clear();
    let w = r.width();
    let h = r.height();
    let mut ui_hover: Option<HoverInfo> = None;

    draw_top_bar(
        r,
        world,
        settings,
        modal,
        camera_follow,
        mouse,
        buttons,
        rects,
        &mut ui_hover,
    );

    draw_bottom_bar(
        r,
        world,
        category,
        selected_tier,
        tool,
        mouse,
        buttons,
        rects,
        &mut ui_hover,
    );

    if selection != Selection::None && modal == UiModal::None {
        draw_inspector(
            r,
            world,
            tool,
            selection,
            camera_follow,
            mouse,
            buttons,
            rects,
            &mut ui_hover,
        );
    }

    draw_activity_log(r, world, h);

    let blocking = matches!(
        modal,
        UiModal::NewGameConfig
            | UiModal::QuitConfirm
            | UiModal::Trade
            | UiModal::Distress
            | UiModal::Settings
            | UiModal::Help
            | UiModal::GameOver
    );
    if !blocking {
        let mut banner_y = TOP_BAR_H + 8;
        if let Some((alert_txt, alert_col)) = active_alert_banner(world) {
            let bw = (r.measure_text(&alert_txt, 12) + 26).min(w - 24);
            let rect = Rect::new((w - bw) / 2, banner_y, bw, 24);
            r.fill_rect_alpha(rect, Color::rgb(46, 16, 16), 0.94);
            r.stroke_rect(rect, alert_col);
            r.draw_text_centered(rect, &alert_txt, 12, alert_col);
            banner_y += 28;
        }
        if world.config.effective_distress_and_rep() {
            if let Some(ref call) = world.pending_distress {
                let txt = format!(
                    "♫ DISTRESS CALL: {} ({:.0}s) — Click to Offer Aid (Est. ¢{})",
                    call.aid_summary(),
                    call.expires_in.max(0.0),
                    call.estimated_payout()
                );
                let bw = (r.measure_text(&txt, 12) + 24).min(w - 24);
                let rect = Rect::new((w - bw) / 2, banner_y, bw, 25);
                draw_button(
                    r,
                    rect,
                    &txt,
                    12,
                    false,
                    pal::GOOD,
                    mouse,
                    UiAction::OpenDistressModal,
                    Some(HoverInfo {
                        title: "Incoming Radio Distress Signal".to_string(),
                        title_color: pal::GOOD,
                        lines: vec![
                            ("Click to view requested assistance and decide.".to_string(), pal::UI_TEXT),
                            ("Helping earns Coins (¢) & Reputation; rejecting lowers Reputation.".to_string(), pal::UI_MUTED),
                        ],
                    }),
                    buttons,
                    &mut ui_hover,
                );
                rects.push(rect);
                banner_y += 29;
            }
        }
        if let Some(ref tr) = world.active_trader {
            let txt = if let Some(ref pt) = tr.pending_trade {
                format!(
                    "¢ TRADER LOADING: {} — {} crate(s) left to haul to Pad ({:.0}s)",
                    tr.name,
                    pt.remaining_outbound_crates(),
                    tr.time_left.max(0.0)
                )
            } else {
                format!(
                    "¢ TRADER DOCKED: {} ({}) — {:.0}s left — Click to Barter / Buy Patents",
                    tr.name,
                    tr.price_tier_label(),
                    tr.time_left.max(0.0)
                )
            };
            let col = if tr.pending_trade.is_some() {
                pal::GOOD
            } else {
                Color::rgb(248, 212, 82)
            };
            let bw = (r.measure_text(&txt, 12) + 24).min(w - 24);
            let rect = Rect::new((w - bw) / 2, banner_y, bw, 25);
            draw_button(
                r,
                rect,
                &txt,
                12,
                false,
                col,
                mouse,
                UiAction::OpenTradeModal,
                Some(HoverInfo {
                    title: format!("Trader: {}", tr.name),
                    title_color: col,
                    lines: vec![(
                        if tr.pending_trade.is_some() {
                            "Crew/bots are hauling your traded crates onto the Landing Pad. Merchant leaves cargo upon departure."
                                .to_string()
                        } else {
                            "Click to trade resources, Coins (¢), and Blueprint Patents."
                                .to_string()
                        },
                        pal::UI_TEXT,
                    )],
                }),
                buttons,
                &mut ui_hover,
            );
            rects.push(rect);
            banner_y += 29;
        }
        if world.paused && world.allows_tactical_pause() {
            let bw = 376.min(w - 24);
            let rect = Rect::new((w - bw) / 2, banner_y, bw, 26);
            let hovered = rect.contains(mouse.0, mouse.1);
            let bg = if hovered {
                Color::rgb(96, 74, 24)
            } else {
                Color::rgb(68, 52, 18)
            };
            r.fill_rect(rect, bg);
            r.stroke_rect(rect, pal::WARN);
            r.draw_text_centered(
                rect,
                "PAUSED — Press P / Pause or Click Ground to Resume",
                12,
                pal::WARN,
            );
            if hovered {
                ui_hover = Some(HoverInfo {
                    title: "Simulation Paused".to_string(),
                    title_color: pal::WARN,
                    lines: vec![
                        ("Queue buildings or interior components safely.".to_string(), pal::UI_TEXT),
                        ("Click here, click open ground, or press P / Pause to resume.".to_string(), pal::UI_MUTED),
                    ],
                });
            }
            buttons.push(UiButton {
                rect,
                action: UiAction::TogglePause,
            });
            rects.push(rect);
            banner_y += 30;
        }
        if tool != Tool::Select {
            let label = match tool {
                Tool::PlaceBuilding(k, tier) => {
                    format!(
                        "Placing: {}  [Left-Click: Place | Right-Click/Esc: Cancel]",
                        k.tiered_name(tier)
                    )
                }
                Tool::PlaceComponent(k) => {
                    format!(
                        "Placing: {} (inside {})  [Left-Click: Place | Right-Click/Esc: Cancel]",
                        k.name(),
                        k.host_building().name()
                    )
                }
                Tool::Demolish => {
                    "DEMOLISH MODE  [Left-Click Structure/Component | Right-Click/Esc: Cancel]"
                        .to_string()
                }
                Tool::Select => String::new(),
            };
            let tw = (r.measure_text(&label, 12) + 20).min(w - 24);
            let rect = Rect::new((w - tw) / 2, banner_y, tw, 24);
            let border = if tool == Tool::Demolish {
                pal::DANGER
            } else {
                pal::UI_ACCENT
            };
            r.fill_rect_alpha(rect, pal::UI_BG, 0.92);
            r.stroke_rect(rect, border);
            r.draw_text_centered(rect, &label, 12, border);
        }
    }

    if let Some((msg, col)) = flash {
        let tw = (r.measure_text(msg, 12) + 22).min(w - 24);
        let rect = Rect::new((w - tw) / 2, h - BOTTOM_BAR_H - 32, tw, 24);
        r.fill_rect_alpha(rect, pal::UI_BG, 0.94);
        r.stroke_rect(rect, col);
        r.draw_text_centered(rect, msg, 12, col);
    }

    match modal {
        UiModal::Recruitment => {
            modals::draw_policy_modal(r, world, policy_tab, mouse, buttons, rects, &mut ui_hover);
        }
        UiModal::Priorities => {
            modals::draw_priorities_modal(r, world, mouse, buttons, rects, &mut ui_hover);
        }
        UiModal::Statistics => {
            modals::draw_stats_modal(r, world, stats_view, mouse, buttons, rects, &mut ui_hover);
        }
        UiModal::Trade => {
            ui_hover = None;
            modals::draw_trade_modal(r, world, mouse, buttons, rects, &mut ui_hover);
        }
        UiModal::Distress => {
            ui_hover = None;
            modals::draw_distress_modal(r, world, mouse, buttons, rects, &mut ui_hover);
        }
        UiModal::Settings => {
            ui_hover = None;
            modals::draw_settings_modal(r, settings, mouse, buttons, rects, &mut ui_hover);
        }
        UiModal::Help => {
            ui_hover = None;
            help::draw_help_modal(r, help_tab, mouse, buttons, rects, &mut ui_hover);
        }
        UiModal::NewGameConfig => {
            ui_hover = None;
            modals::draw_config_modal(
                r,
                draft_config,
                config_tab,
                mouse,
                buttons,
                rects,
                &mut ui_hover,
            );
        }
        UiModal::QuitConfirm => {
            ui_hover = None;
            modals::draw_quit_modal(r, world, mouse, buttons, rects, &mut ui_hover);
        }
        UiModal::GameOver => {
            ui_hover = None;
            modals::draw_game_over_modal(r, world, mouse, buttons, rects, &mut ui_hover);
        }
        UiModal::None => {}
    }

    ui_hover
}

fn active_alert_banner(world: &World) -> Option<(String, Color)> {
    if world.stats.hostile_count > 0 {
        return Some((
            format!(
                "SECURITY ALERT: {} Armed Intruder(s) attacking colony! {}",
                world.stats.hostile_count,
                if world.alert_level == BaseAlertLevel::Red {
                    "RED ALERT active!"
                } else {
                    "Raise Red Alert (A:R) at Control Center!"
                }
            ),
            pal::DANGER,
        ));
    }
    if world.config.effective_stretchers() && world.stats.downed_count > 0 {
        return Some((
            format!(
                "MEDICAL EMERGENCY: {} colonist(s) downed outdoors! Dispatching Medic & Stretcher Rescue!",
                world.stats.downed_count
            ),
            pal::DANGER,
        ));
    }
    if let Some(m) = world.meteors.iter().find(|m| m.detected) {
        let evac_hint = if world.active_evacuation() {
            "Evacuating indoors!"
        } else {
            "Set Yellow Alert (A:Y) to evacuate!"
        };
        return Some((
            format!(
                "METEOR INBOUND ({}, {}) — Impact in {:.0}s! {}",
                m.target.x, m.target.y, m.time_to_impact, evac_hint
            ),
            pal::DANGER,
        ));
    }
    match world.env.storm_phase {
        StormPhase::Warning {
            kind, time_left, ..
        } => {
            let hint = if world.active_evacuation() {
                "Evacuating indoors (Humans first at Airlocks)"
            } else {
                "Raise Yellow Alert (A:Y) at Control Center to evacuate!"
            };
            Some((
                format!("ALERT: {} in {:.0}s — {}", kind.name(), time_left, hint),
                pal::WARN,
            ))
        }
        StormPhase::Active {
            kind,
            intensity,
            time_left,
        } => {
            let extra = match kind {
                StormKind::Dust => format!("Solar -{:.0}%, Wind Surge", 50.0 + 20.0 * intensity),
                StormKind::Electric => "Lightning Hazard + Wind Surge".to_string(),
            };
            Some((
                format!("{} ACTIVE ({:.0}s left) — {}", kind.name(), time_left, extra),
                pal::DANGER,
            ))
        }
        StormPhase::Clear => {
            if world.alert_level == BaseAlertLevel::Red {
                return Some((
                    "RED ALERT ACTIVE — Civilians sheltered, Guards mobilized (click A:0 to clear)"
                        .to_string(),
                    pal::DANGER,
                ));
            }
            if world.alert_level == BaseAlertLevel::Yellow {
                return Some((
                    "YELLOW ALERT ACTIVE — All crew & bots staying indoors (click A:0 to clear)"
                        .to_string(),
                    pal::WARN,
                ));
            }
            if world.config.effective_plague() && world.stats.infected_count > 0 {
                return Some((
                    format!(
                        "BIOHAZARD: {} colonist(s) infected with Space Plague! Treat in Sick Bay!",
                        world.stats.infected_count
                    ),
                    Color::rgb(142, 248, 92),
                ));
            }
            if let EclipsePhase::Active { time_left, .. } = world.env.eclipse_phase {
                Some((
                    format!("GAS GIANT ECLIPSE ({:.0}s left) — Solar power blocked", time_left),
                    pal::WARN,
                ))
            } else {
                None
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_top_bar(
    r: &mut Renderer,
    world: &World,
    settings: &AppSettings,
    modal: UiModal,
    camera_follow: CameraFollow,
    mouse: (i32, i32),
    buttons: &mut Vec<UiButton>,
    rects: &mut Vec<Rect>,
    ui_hover: &mut Option<HoverInfo>,
) {
    let w = r.width();
    let bar = Rect::new(0, 0, w, TOP_BAR_H);
    r.fill_rect(bar, pal::UI_BG);
    r.draw_hline(0, TOP_BAR_H - 1, w, pal::UI_BORDER);
    r.draw_hline(0, 30, w, Color::rgb(36, 44, 58));
    rects.push(bar);

    r.draw_text(6, 7, "asciiBase", 12, pal::UI_ACCENT);
    let mut x = 68;

    let badge_lbl = world.config.game_mode.short_badge();
    let badge_col = if world.config.is_ironman() {
        pal::DANGER
    } else if world.config.is_pure_pb1() {
        pal::WARN
    } else if world.config.has_custom_priorities() {
        pal::GOOD
    } else {
        pal::UI_ACCENT
    };
    let m_rect = draw_stat_pill(r, x, 5, badge_lbl, badge_col, mouse);
    if m_rect.contains(mouse.0, mouse.1) {
        let mut lines = vec![(
            format!("Ruleset: {}", world.config.game_mode.name()),
            pal::UI_TEXT,
        )];
        lines.push((
            format!(
                "Lander: {} | Alerts: {} | Trade Pause: {}",
                if world.config.has_pb1_lander() { "PB1 Salvage" } else { "Shelter" },
                if world.config.effective_auto_evac() { "Auto-Evac" } else { "Manual CC" },
                if world.config.pause_on_trade { "ON" } else { "LIVE" }
            ),
            pal::UI_ACCENT,
        ));
        if world.config.is_ironman() {
            lines.push((
                "2i IRONMAN: Pure PB1 rules locked, secret precomputed RNG, exit-only save."
                    .to_string(),
                pal::DANGER,
            ));
        } else {
            lines.push((
                format!(
                    "Save-Scum RNG: {} | Bot-Repairs-Bot: {} | MOB Cap: {}",
                    if world.config.effective_free_savescum_rng() { "ON" } else { "Fixed" },
                    if world.config.effective_bot_repairs_bots() { "ON" } else { "OFF" },
                    world.config.max_mobs_per_tile
                ),
                pal::UI_MUTED,
            ));
        }
        *ui_hover = Some(HoverInfo {
            title: "Active Campaign Mode".to_string(),
            title_color: badge_col,
            lines,
        });
    }
    x += m_rect.w + 3;

    let s = &world.stats;
    let solar_pct = (world.env.effective_solar_factor(&world.config) * 100.0).round();
    let wind_pct = (world.env.effective_wind_factor(&world.config) * 100.0).round();

    let p_net = s.power_gen - s.power_use;
    let p_col = if p_net >= 0.0 {
        pal::GOOD
    } else if s.power_stored > 10.0 && s.power_throughput + s.power_gen >= s.power_use {
        pal::WARN
    } else {
        pal::DANGER
    };
    let p_rect = draw_stat_pill(r, x, 5, &format!("⚡{:+.0}", p_net), p_col, mouse);
    if p_rect.contains(mouse.0, mouse.1) {
        *ui_hover = Some(HoverInfo {
            title: "Colony Power Grid".to_string(),
            title_color: p_col,
            lines: vec![
                (
                    format!("Generation: +{:.1}  |  Demand: -{:.1}", s.power_gen, s.power_use),
                    pal::UI_TEXT,
                ),
                (
                    format!("Solar: {:.0}%  |  Wind: {:.0}%", solar_pct, wind_pct),
                    pal::UI_ACCENT,
                ),
                (
                    format!(
                        "Stored: {:.0}/{:.0}  |  Max Discharge Rate: {:.0}/s",
                        s.power_stored, s.power_cap, s.power_throughput
                    ),
                    pal::WARN,
                ),
            ],
        });
    }
    x += p_rect.w + 3;

    if s.power_cap > 0.0 {
        let pct = (s.power_stored / s.power_cap * 100.0).round();
        let b_col = if pct > 35.0 { pal::WARN } else { pal::DANGER };
        let b_rect = draw_stat_pill(r, x, 5, &format!("■{:.0}%", pct), b_col, mouse);
        if b_rect.contains(mouse.0, mouse.1) {
            *ui_hover = Some(HoverInfo {
                title: "Power Collectors".to_string(),
                title_color: b_col,
                lines: vec![
                    (
                        format!("Stored: {:.0} / {:.0} ({:.0}%)", s.power_stored, s.power_cap, pct),
                        pal::UI_TEXT,
                    ),
                    (
                        format!("Max Charge/Discharge Throughput: {:.1} Power/s", s.power_throughput),
                        pal::WARN,
                    ),
                ],
            });
        }
        x += b_rect.w + 3;
    }

    let w_net = s.water_gen - s.water_use;
    let w_col = if w_net >= 0.0 {
        Color::rgb(82, 204, 250)
    } else if s.water_stored > 5.0 {
        pal::WARN
    } else {
        pal::DANGER
    };
    let w_lbl = if s.water_cap > 0.0 {
        let wpct = (s.water_stored / s.water_cap * 100.0).round();
        format!("≈{:+.0} ◉{:.0}%", w_net, wpct)
    } else {
        format!("≈{:+.0}", w_net)
    };
    let w_rect = draw_stat_pill(r, x, 5, &w_lbl, w_col, mouse);
    if w_rect.contains(mouse.0, mouse.1) {
        *ui_hover = Some(HoverInfo {
            title: "Colony Water Network".to_string(),
            title_color: w_col,
            lines: vec![
                (
                    format!("Extraction: +{:.1}  |  Demand: -{:.1}", s.water_gen, s.water_use),
                    pal::UI_TEXT,
                ),
                (
                    format!("Water Tank Reserves: {:.0} / {:.0}", s.water_stored, s.water_cap),
                    Color::rgb(82, 204, 250),
                ),
            ],
        });
    }
    x += w_rect.w + 3;

    let o_col = if s.oxygen_cap >= s.oxygen_use && s.oxygen_cap > 0.0 {
        Color::rgb(112, 232, 246)
    } else {
        pal::DANGER
    };
    let o_rect = draw_stat_pill(
        r,
        x,
        5,
        &format!("Θ{:.0}/{:.0}", s.oxygen_use, s.oxygen_cap),
        o_col,
        mouse,
    );
    if o_rect.contains(mouse.0, mouse.1) {
        *ui_hover = Some(HoverInfo {
            title: "Pressurized Oxygen".to_string(),
            title_color: o_col,
            lines: vec![
                (
                    format!("Dome Demand: {:.1}  |  Capacity: {:.1}", s.oxygen_use, s.oxygen_cap),
                    pal::UI_TEXT,
                ),
                (
                    format!(
                        "O2 spreads up to {} connected dome hops from each Oxygen Generator.",
                        OXYGEN_MAX_HOPS
                    ),
                    pal::UI_MUTED,
                ),
            ],
        });
    }
    x += o_rect.w + 3;

    let time_lbl = world.env.time_label(&world.config);
    let env_col = match world.env.storm_phase {
        StormPhase::Active { .. } => pal::DANGER,
        StormPhase::Warning { .. } => pal::WARN,
        StormPhase::Clear => match world.env.eclipse_phase {
            EclipsePhase::Active { .. } => pal::WARN,
            EclipsePhase::None => {
                if time_lbl == "NIGHT" {
                    Color::rgb(142, 168, 242)
                } else {
                    pal::UI_TEXT
                }
            }
        },
    };
    let env_txt = format!(
        "D{} {} ☀{:.0}% ≋{:.0}%",
        world.env.day_count, time_lbl, solar_pct, wind_pct
    );
    let env_rect = draw_stat_pill(r, x, 5, &env_txt, env_col, mouse);
    if env_rect.contains(mouse.0, mouse.1) {
        let (st_used, st_cap) = world.storage_used_and_cap();
        *ui_hover = Some(HoverInfo {
            title: format!("Day {} — {}", world.env.day_count, time_lbl),
            title_color: env_col,
            lines: vec![
                (
                    format!("Live Solar: {:.0}%  |  Live Wind: {:.0}%", solar_pct, wind_pct),
                    pal::UI_ACCENT,
                ),
                (
                    format!(
                        "Storage Slots: {}/{}  |  Today Meteors: {}",
                        st_used, st_cap, world.day_meteors
                    ),
                    pal::UI_MUTED,
                ),
            ],
        });
    }
    x += env_rect.w + 3;

    let gc = s.resource_counts[ResourceKind::Credit.idx()];
    let gc_rect = draw_stat_pill(r, x, 5, &format!("¢{}", gc), Color::rgb(248, 212, 82), mouse);
    if gc_rect.contains(mouse.0, mouse.1) {
        *ui_hover = Some(HoverInfo {
            title: format!("Colony Coins (¢{} combined in 1 Coin Crate)", gc),
            title_color: Color::rgb(248, 212, 82),
            lines: vec![
                ("All ¢1 Coins combine into 1 Coin Crate (smallest trade unit is ¢1).".to_string(), pal::UI_TEXT),
                (format!("Patents owned: {}", world.unlocked_patents.len()), pal::UI_ACCENT),
            ],
        });
    }
    x += gc_rect.w + 3;

    if world.config.effective_reputation() {
        let rep = world.reputation.round() as i32;
        let rep_col = if rep >= 60 {
            pal::GOOD
        } else if rep >= 30 {
            pal::WARN
        } else {
            pal::DANGER
        };
        let rep_rect = draw_stat_pill(r, x, 5, &format!("★{}", rep), rep_col, mouse);
        if rep_rect.contains(mouse.0, mouse.1) {
            *ui_hover = Some(HoverInfo {
                title: format!("Colony Reputation: {} / 100", rep),
                title_color: rep_col,
                lines: vec![
                    ("Higher Reputation improves Trader discounts & attracts better merchants.".to_string(), pal::UI_TEXT),
                    ("Very low Reputation (< 30) lowers colonist morale.".to_string(), pal::UI_MUTED),
                ],
            });
        }
        x += rep_rect.w + 3;
    }

    let c_txt = if s.hostile_count > 0 {
        format!("☺{} Ω{} ☻{}", s.colonist_count, s.bot_count, s.hostile_count)
    } else {
        format!("☺{} Ω{}", s.colonist_count, s.bot_count)
    };
    let c_col = if s.hostile_count > 0 || s.downed_count > 0 {
        pal::DANGER
    } else {
        pal::UI_TEXT
    };
    let c_rect = draw_stat_pill(r, x, 5, &c_txt, c_col, mouse);
    if c_rect.contains(mouse.0, mouse.1) {
        let mut counts = [0usize; 5];
        for a in &world.agents {
            if !a.hostile && !a.is_tourist && !a.is_distress_guest {
                if let AgentKind::Human(role) = a.kind {
                    let idx = ColonistRole::ALL.iter().position(|&r| r == role).unwrap_or(0);
                    counts[idx] += 1;
                }
            }
        }
        *ui_hover = Some(HoverInfo {
            title: format!(
                "Colony Personnel ({} / {} max)",
                s.colonist_count, world.recruitment.max_colonists
            ),
            title_color: pal::UI_ACCENT,
            lines: vec![
                (
                    format!(
                        "Workers: {}  |  Biologists: {}  |  Engineers: {}",
                        counts[0], counts[1], counts[2]
                    ),
                    pal::UI_TEXT,
                ),
                (
                    format!(
                        "Medics: {}  |  Guards: {}  |  Bots: {}",
                        counts[3], counts[4], s.bot_count
                    ),
                    pal::GOOD,
                ),
            ],
        });
    }

    let mut rx = w - 6;
    for &(spd, lbl) in &[(4u8, "4x"), (2u8, "2x"), (1u8, "1x")] {
        let bw = 23;
        rx -= bw;
        let active = !world.paused && (world.sim_speed - spd as f32).abs() < 0.1;
        draw_button(
            r,
            Rect::new(rx, 4, bw, 22),
            lbl,
            10,
            active,
            pal::UI_TEXT,
            mouse,
            UiAction::SetSpeed(spd),
            None,
            buttons,
            ui_hover,
        );
        rx -= 2;
    }

    if world.allows_tactical_pause() {
        rx -= 24;
        draw_button(
            r,
            Rect::new(rx, 4, 24, 22),
            if world.paused { "▶" } else { "❚❚" },
            10,
            world.paused,
            if world.paused { pal::WARN } else { pal::UI_TEXT },
            mouse,
            UiAction::TogglePause,
            Some(HoverInfo {
                title: if world.paused { "Resume (P)" } else { "Pause (P)" }.to_string(),
                title_color: pal::WARN,
                lines: vec![("Hotkey: P or <Pause>.".to_string(), pal::UI_MUTED)],
            }),
            buttons,
            ui_hover,
        );
        rx -= 3;
    } else {
        rx -= 2;
    }

    let has_cc = s.has_control_center;
    for &lvl in &[BaseAlertLevel::Red, BaseAlertLevel::Yellow, BaseAlertLevel::None] {
        let bw = 24;
        rx -= bw;
        let active = world.alert_level == lvl;
        let col = if !has_cc && lvl != BaseAlertLevel::None {
            pal::UI_MUTED.dim(0.45)
        } else if active {
            lvl.color()
        } else {
            lvl.color().dim(0.75)
        };
        let tip = HoverInfo {
            title: format!("Base Alert: {}", lvl.name()),
            title_color: lvl.color(),
            lines: vec![
                (
                    match lvl {
                        BaseAlertLevel::None => "Normal Operations — exterior work permitted.".to_string(),
                        BaseAlertLevel::Yellow => "Yellow Alert — Recalls all colonists & bots indoors (storms/meteors).".to_string(),
                        BaseAlertLevel::Red => "Red Alert — Shelters civilians indoors & mobilizes Guards for intruders.".to_string(),
                    },
                    pal::UI_TEXT,
                ),
                (
                    if has_cc {
                        "Control Center ONLINE — Alert switching enabled.".to_string()
                    } else {
                        "Requires a built, powered Control Center!".to_string()
                    },
                    if has_cc { pal::GOOD } else { pal::DANGER },
                ),
            ],
        };
        draw_button(
            r,
            Rect::new(rx, 4, bw, 22),
            lvl.short_label(),
            9,
            active,
            col,
            mouse,
            UiAction::SetAlertLevel(lvl),
            Some(tip),
            buttons,
            ui_hover,
        );
        rx -= 2;
    }
    rx -= 2;

    if !world.config.is_ironman() {
        rx -= 28;
        let active = camera_follow == CameraFollow::WorstColonist;
        draw_button(
            r,
            Rect::new(rx, 4, 28, 22),
            "Foc",
            10,
            active,
            if active { pal::WARN } else { pal::UI_TEXT },
            mouse,
            UiAction::ToggleWorstFocus,
            Some(HoverInfo {
                title: "Worst-Stats Auto-Focus Camera".to_string(),
                title_color: pal::WARN,
                lines: vec![(
                    "Automatically tracks whichever colonist currently has the lowest vital stats."
                        .to_string(),
                    pal::UI_TEXT,
                )],
            }),
            buttons,
            ui_hover,
        );
        rx -= 2;
    }

    if world.config.has_custom_priorities() {
        rx -= 32;
        draw_button(
            r,
            Rect::new(rx, 4, 32, 22),
            "Prio",
            10,
            modal == UiModal::Priorities,
            pal::WARN,
            mouse,
            UiAction::OpenPrioritiesModal,
            Some(HoverInfo {
                title: "Custom Role AI Priorities (Mode 3n)".to_string(),
                title_color: pal::WARN,
                lines: vec![("Fine-tune job priorities (including Engineer Telescope Console 'Scpe').".to_string(), pal::UI_TEXT)],
            }),
            buttons,
            ui_hover,
        );
        rx -= 2;
    }

    rx -= 20;
    draw_button(
        r,
        Rect::new(rx, 4, 20, 22),
        "?",
        11,
        modal == UiModal::Help,
        pal::GOOD,
        mouse,
        UiAction::OpenHelpModal,
        Some(HoverInfo {
            title: "Field Manual & Tips (F1)".to_string(),
            title_color: pal::GOOD,
            lines: vec![("Open the complete asciiBase PB1 manual.".to_string(), pal::UI_TEXT)],
        }),
        buttons,
        ui_hover,
    );
    rx -= 2;

    rx -= 28;
    draw_button(
        r,
        Rect::new(rx, 4, 28, 22),
        "Set",
        10,
        modal == UiModal::Settings,
        if settings.muted { pal::UI_MUTED } else { pal::UI_ACCENT },
        mouse,
        UiAction::OpenSettingsModal,
        Some(HoverInfo {
            title: "Audio & Display Settings".to_string(),
            title_color: pal::UI_ACCENT,
            lines: vec![
                (format!("SFX Volume: {}%{}", settings.sfx_volume, if settings.muted { " (Muted)" } else { "" }), pal::UI_TEXT),
                (format!("Max FPS: {}  |  Bright: {}%  |  Gamma: {}.{:02}", settings.fps_label(), settings.brightness_pct, settings.gamma_pct / 100, settings.gamma_pct % 100), pal::UI_MUTED),
            ],
        }),
        buttons,
        ui_hover,
    );
    rx -= 2;

    rx -= 32;
    draw_button(
        r,
        Rect::new(rx, 4, 32, 22),
        "Stat",
        10,
        modal == UiModal::Statistics,
        pal::UI_ACCENT,
        mouse,
        UiAction::ToggleStatsPanel,
        Some(HoverInfo {
            title: "Colony Statistics Graphs".to_string(),
            title_color: pal::UI_ACCENT,
            lines: vec![("Historical graphs for utilities, weather, meteors, crew & all resources.".to_string(), pal::UI_TEXT)],
        }),
        buttons,
        ui_hover,
    );
    rx -= 2;

    rx -= 28;
    draw_button(
        r,
        Rect::new(rx, 4, 28, 22),
        "Pol",
        10,
        modal == UiModal::Recruitment,
        pal::GOOD,
        mouse,
        UiAction::ToggleRecruitPanel,
        Some(HoverInfo {
            title: "Colony Policy & Manufacture Limits".to_string(),
            title_color: pal::GOOD,
            lines: vec![("Hiring ratios, Trade-Pause rule & custom Manufacture Caps.".to_string(), pal::UI_TEXT)],
        }),
        buttons,
        ui_hover,
    );
    rx -= 2;

    let im = world.config.is_ironman();
    rx -= 32;
    draw_button(
        r,
        Rect::new(rx, 4, 32, 22),
        "Load",
        10,
        false,
        if im { pal::UI_MUTED.dim(0.6) } else { pal::UI_TEXT },
        mouse,
        UiAction::LoadGame,
        Some(HoverInfo {
            title: if im { "Load (Locked — 2i Ironman)" } else { "Load Colony" }.to_string(),
            title_color: if im { pal::DANGER } else { pal::UI_ACCENT },
            lines: vec![(
                if im {
                    "2i Ironman saves resume automatically on restart.".to_string()
                } else {
                    "Reloads asciiBase_save.json.".to_string()
                },
                pal::UI_TEXT,
            )],
        }),
        buttons,
        ui_hover,
    );
    rx -= 2;

    rx -= 32;
    draw_button(
        r,
        Rect::new(rx, 4, 32, 22),
        "Save",
        10,
        false,
        if im { pal::UI_MUTED.dim(0.6) } else { pal::UI_ACCENT },
        mouse,
        UiAction::SaveGame,
        Some(HoverInfo {
            title: if im { "Save (Locked — 2i Ironman)" } else { "Save Colony" }.to_string(),
            title_color: if im { pal::DANGER } else { pal::UI_ACCENT },
            lines: vec![(
                if im {
                    "2i Ironman writes an encrypted save only when quitting.".to_string()
                } else {
                    "Saves to asciiBase_save.json.".to_string()
                },
                pal::UI_TEXT,
            )],
        }),
        buttons,
        ui_hover,
    );
    rx -= 2;

    rx -= 30;
    draw_button(
        r,
        Rect::new(rx, 4, 30, 22),
        "New",
        10,
        modal == UiModal::NewGameConfig,
        pal::WARN,
        mouse,
        UiAction::OpenConfigMenu,
        Some(HoverInfo {
            title: "New Colony / Pre-Game Configurator".to_string(),
            title_color: pal::WARN,
            lines: vec![("Configure a new colony (1n / 2n / 2i / 3n), seed & sliders.".to_string(), pal::UI_TEXT)],
        }),
        buttons,
        ui_hover,
    );

    let mut res_x = 6;
    for kind in ResourceKind::ALL {
        if kind == ResourceKind::Stretcher && !world.config.effective_stretchers() {
            continue;
        }
        let count = world.stats.resource_counts[kind.idx()];
        let label = format!("{}{}:{}", kind.glyph(), kind.short_name(), count);
        let tw = r.measure_text(&label, 10) + 6;
        if res_x + tw > w - 224 {
            break;
        }
        let rect = Rect::new(res_x, 34, tw, 18);
        if rect.contains(mouse.0, mouse.1) {
            r.fill_rect(rect, pal::UI_HOVER);
            *ui_hover = Some(HoverInfo {
                title: format!("{} ({})", kind.name(), count),
                title_color: kind.color(),
                lines: vec![
                    (kind.description().to_string(), pal::UI_TEXT),
                    (format!("Base Trade Value: ¢{}", kind.base_value()), pal::WARN),
                ],
            });
        }
        let col = if count == 0 {
            kind.color().dim(0.45)
        } else {
            kind.color()
        };
        r.draw_text(res_x + 3, 38, &label, 10, col);
        res_x += tw + 1;
    }

    let scope_pct = (world.pb1_meteor_detection_prob() * 100.0).round() as u32;
    let scope_lbl = if world.config.uses_pb1_telescopes() && s.telescope_effective_pairs > 0 {
        format!("◎{}%", scope_pct)
    } else {
        "◎Scp".to_string()
    };
    let scope_desc = if world.config.uses_pb1_telescopes() {
        format!(
            "PB1 Meteor Detection: {}% ({} Telescope(s), {} Engineer-Manned Console(s) -> {} active pair(s); 1=60% .. 5=99%)",
            scope_pct, s.telescope_count, s.telescope_manned_count, s.telescope_effective_pairs
        )
    } else {
        "Telescope + Console (Mode 1n)".to_string()
    };

    let badges: [(String, bool, String, String); 4] = [
        (
            "✦Las".to_string(),
            s.laser_count > 0,
            "Anti-Meteor Laser Defense".to_string(),
            format!(
                "{} powered Laser(s) online (Coverage radius: {:.0} tiles)",
                s.laser_count, LASER_DEFENSE_RADIUS
            ),
        ),
        (
            scope_lbl,
            s.telescope_count > 0 && s.telescope_manned,
            "Telescope Array".to_string(),
            scope_desc,
        ),
        (
            "♫Rad".to_string(),
            s.radio_manned,
            "Manned Radio Console".to_string(),
            if s.radio_manned {
                "Status: ONLINE & MANNED".to_string()
            } else {
                "Status: Offline / Unmanned".to_string()
            },
        ),
        (
            "§Sec".to_string(),
            s.security_manned,
            "Manned Security Console".to_string(),
            if s.security_manned {
                "Status: ONLINE & MANNED".to_string()
            } else {
                "Status: Offline / Unmanned".to_string()
            },
        ),
    ];

    let mut bx = w - 6;
    for (lbl, active, title, detail) in badges {
        let tw = r.measure_text(&lbl, 10) + 8;
        bx -= tw;
        if bx < res_x + 6 {
            break;
        }
        let rect = Rect::new(bx, 34, tw, 18);
        let col = if active {
            pal::GOOD
        } else {
            pal::UI_MUTED.dim(0.55)
        };
        r.fill_rect(rect, pal::UI_PANEL);
        r.stroke_rect(rect, if active { pal::GOOD } else { pal::UI_BORDER });
        r.draw_text_centered(rect, &lbl, 10, col);
        if rect.contains(mouse.0, mouse.1) {
            *ui_hover = Some(HoverInfo {
                title,
                title_color: col,
                lines: vec![(detail, pal::UI_TEXT)],
            });
        }
        bx -= 3;
    }
}

fn draw_stat_pill(
    r: &mut Renderer,
    x: i32,
    y: i32,
    text: &str,
    color: Color,
    mouse: (i32, i32),
) -> Rect {
    let tw = r.measure_text(text, 10) + 10;
    let rect = Rect::new(x, y, tw, 20);
    let bg = if rect.contains(mouse.0, mouse.1) {
        pal::UI_HOVER
    } else {
        pal::UI_PANEL
    };
    r.fill_rect(rect, bg);
    r.stroke_rect(rect, pal::UI_BORDER);
    r.draw_text_centered(rect, text, 10, color);
    rect
}

#[allow(clippy::too_many_arguments)]
fn draw_bottom_bar(
    r: &mut Renderer,
    world: &World,
    category: BuildCategory,
    selected_tier: BuildingTier,
    tool: Tool,
    mouse: (i32, i32),
    buttons: &mut Vec<UiButton>,
    rects: &mut Vec<Rect>,
    ui_hover: &mut Option<HoverInfo>,
) {
    let w = r.width();
    let h = r.height();
    let y0 = h - BOTTOM_BAR_H;
    let bar = Rect::new(0, y0, w, BOTTOM_BAR_H);
    r.fill_rect(bar, pal::UI_BG);
    r.draw_hline(0, y0, w, pal::UI_BORDER);
    rects.push(bar);

    let mut tx = 10;
    for cat in BuildCategory::ALL {
        let rect = Rect::new(tx, y0 + 5, 78, 22);
        let active = category == cat;
        draw_button(
            r,
            rect,
            cat.name(),
            12,
            active,
            if active { pal::UI_ACCENT } else { pal::UI_TEXT },
            mouse,
            UiAction::SelectCategory(cat),
            None,
            buttons,
            ui_hover,
        );
        tx += 83;
    }

    tx += 8;
    r.draw_text(tx, y0 + 10, "Tier:", 11, pal::UI_MUTED);
    tx += 34;
    let tiers: &[BuildingTier] = if world.config.effective_huge_tier() {
        &BuildingTier::ALL
    } else {
        &BuildingTier::PB1_TIERS
    };
    for &tier in tiers {
        let rect = Rect::new(tx, y0 + 5, 28, 22);
        let active = selected_tier == tier;
        let any_unlocked = tier == BuildingTier::Small
            || BuildingKind::BUILDABLE
                .iter()
                .any(|&k| k.is_scalable() && world.is_tier_unlocked(k, tier));
        let col = if active {
            pal::WARN
        } else if any_unlocked {
            pal::UI_TEXT
        } else {
            pal::UI_MUTED.dim(0.55)
        };
        let hover = HoverInfo {
            title: format!("Build Tier: {}", tier.name()),
            title_color: col,
            lines: vec![(
                if tier == BuildingTier::Small {
                    "Standard starter blueprint tier (always unlocked).".to_string()
                } else if any_unlocked {
                    format!("{} blueprint(s) unlocked via Trader Patents.", tier.name())
                } else {
                    format!("Locked — buy {} Patents from visiting Traders!", tier.name())
                },
                pal::UI_TEXT,
            )],
        };
        draw_button(
            r,
            rect,
            tier.short_code(),
            11,
            active,
            col,
            mouse,
            UiAction::SelectBuildTier(tier),
            Some(hover),
            buttons,
            ui_hover,
        );
        tx += 31;
    }

    tx += 10;
    draw_button(
        r,
        Rect::new(tx, y0 + 5, 88, 22),
        "× Demolish",
        11,
        tool == Tool::Demolish,
        pal::DANGER,
        mouse,
        UiAction::SelectDemolish,
        Some(HoverInfo {
            title: "Demolish / Salvage Tool".to_string(),
            title_color: pal::DANGER,
            lines: vec![
                ("Click any structure, blueprint, or component to dismantle it.".to_string(), pal::UI_TEXT),
                ("Built structures refund ~50% of materials; blueprints refund 100% delivered.".to_string(), pal::GOOD),
            ],
        }),
        buttons,
        ui_hover,
    );
    tx += 94;

    if tool != Tool::Select {
        draw_button(
            r,
            Rect::new(tx, y0 + 5, 68, 22),
            "Cancel",
            11,
            false,
            pal::WARN,
            mouse,
            UiAction::CancelTool,
            None,
            buttons,
            ui_hover,
        );
        tx += 74;
    }

    let hint = if world.allows_tactical_pause() {
        "Scroll: Zoom | Right-Drag: Pan | P: Pause | F1: Help | F11: Fullscreen | Esc: Quit"
    } else {
        "Scroll: Zoom | Right-Drag: Pan | 1/2/3: Speed | F1: Help | F11: Fullscreen | Esc: Quit"
    };
    let hw = r.measure_text(hint, 10);
    if w - hw - 10 > tx + 8 {
        r.draw_text(w - hw - 10, y0 + 11, hint, 10, pal::UI_MUTED);
    }

    let kinds: Vec<BuildingKind> = BuildingKind::BUILDABLE
        .iter()
        .copied()
        .filter(|k| {
            k.category() == category
                && (*k != BuildingKind::PowerCable || world.config.uses_manual_cables())
        })
        .collect();
    let count = kinds.len().max(1) as i32;
    let gap = 4;
    let avail = (w - 20 - gap * (count - 1)).max(200);
    let btn_w = (avail / count).clamp(72, 118);
    let mut bx = 10;

    for kind in kinds {
        let tier = if kind.is_scalable() {
            selected_tier
        } else {
            BuildingTier::Small
        };
        let unlocked = world.is_tier_unlocked(kind, tier);
        let rect = Rect::new(bx, y0 + 33, btn_w, 39);
        let active = tool == Tool::PlaceBuilding(kind, tier);
        let hovered = rect.contains(mouse.0, mouse.1);
        let bg = if active {
            pal::UI_ACTIVE
        } else if !unlocked {
            Color::rgb(20, 22, 28)
        } else if hovered {
            pal::UI_HOVER
        } else {
            pal::UI_PANEL
        };
        let border = if active {
            pal::UI_ACCENT
        } else if !unlocked {
            Color::rgb(48, 52, 62)
        } else if hovered {
            kind.accent_color()
        } else {
            pal::UI_BORDER
        };
        r.fill_rect(rect, bg);
        r.stroke_rect(rect, border);
        let icon_col = if unlocked {
            kind.accent_color()
        } else {
            pal::UI_MUTED.dim(0.45)
        };
        r.draw_glyph_centered(rect.x + 12, rect.y + 19, kind.icon_glyph(), 14, icon_col);
        let lbl = if kind.is_scalable() && tier != BuildingTier::Small {
            format!("{}·{}", tier.short_code(), kind.short_name())
        } else {
            kind.short_name().to_string()
        };
        let txt_w = (rect.w - 25).max(16);
        r.draw_text_clipped(
            rect.x + 22,
            rect.y + 5,
            txt_w,
            &lbl,
            10,
            if unlocked { pal::UI_TEXT } else { pal::UI_MUTED.dim(0.6) },
        );
        let sub = if unlocked {
            let cost = kind.cost_for(tier, world.config.is_classic());
            format_cost_short(&cost)
        } else {
            "🔒 Patent".to_string()
        };
        r.draw_text_clipped(
            rect.x + 22,
            rect.y + 21,
            txt_w,
            &sub,
            9,
            if unlocked { pal::UI_MUTED } else { pal::WARN.dim(0.75) },
        );
        if hovered {
            *ui_hover = Some(building_tool_hover(world, kind, tier, unlocked));
        }
        buttons.push(UiButton {
            rect,
            action: UiAction::SelectBuildTool(kind),
        });
        bx += btn_w + gap;
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_inspector(
    r: &mut Renderer,
    world: &World,
    tool: Tool,
    selection: Selection,
    camera_follow: CameraFollow,
    mouse: (i32, i32),
    buttons: &mut Vec<UiButton>,
    rects: &mut Vec<Rect>,
    ui_hover: &mut Option<HoverInfo>,
) {
    let w = r.width();
    let h = r.height();
    let panel_x = w - INSPECTOR_W - 8;
    let panel_y = TOP_BAR_H + 8;
    let max_h = (h - TOP_BAR_H - BOTTOM_BAR_H - 16).max(220);
    let panel_h = max_h.min(548);
    let panel = Rect::new(panel_x, panel_y, INSPECTOR_W, panel_h);
    r.fill_rect_alpha(panel, pal::UI_BG, 0.95);
    r.stroke_rect(panel, pal::UI_BORDER);
    rects.push(panel);

    let x = panel.x + 10;
    let inner_w = panel.w - 20;
    let bottom_limit = panel.y + panel.h - 38;
    let mut y = panel.y + 10;
    let pb1_lander = world.config.has_pb1_lander();

    match selection {
        Selection::Building(id) => {
            let Some(b) = world.building(id) else { return };
            let title = format!("{} {}", b.kind.icon_glyph(), b.kind.tiered_name(b.tier));
            r.draw_text_clipped(x, y, inner_w, &title, 14, b.kind.accent_color());
            y += 22;
            r.draw_hline(x, y, inner_w, pal::UI_BORDER);
            y += 8;

            if !b.built {
                let pct = (b.build_progress / b.build_work() * 100.0).clamp(0.0, 100.0);
                r.draw_text_clipped(
                    x,
                    y,
                    inner_w,
                    &format!("Blueprint ({:.0}% built)", pct),
                    12,
                    pal::BLUEPRINT,
                );
                y += 18;
                let missing = b.missing_materials(world.config.is_classic());
                if missing.is_empty() {
                    r.draw_text_clipped(
                        x,
                        y,
                        inner_w,
                        "Materials ready — awaiting Engineer/Bot",
                        11,
                        pal::GOOD,
                    );
                } else {
                    r.draw_text_clipped(x, y, inner_w, "Needs delivery:", 11, pal::WARN);
                    y += 16;
                    for (res, cnt) in missing {
                        if y + 15 > bottom_limit {
                            break;
                        }
                        r.draw_text_clipped(
                            x + 8,
                            y,
                            inner_w - 8,
                            &format!("{} {} x{}", res.glyph(), res.name(), cnt),
                            11,
                            res.color(),
                        );
                        y += 15;
                    }
                }
            } else {
                let status = if !b.enabled {
                    ("Powered Down", pal::UI_MUTED)
                } else if b.kind == BuildingKind::ColonyShip && pb1_lander {
                    ("Unpowered Landing Craft (Salvage)", pal::WARN)
                } else if b.is_operational() {
                    ("Operational", pal::GOOD)
                } else {
                    ("Offline (Power/Water/Repair)", pal::DANGER)
                };
                r.draw_text_clipped(x, y, inner_w, &format!("Status: {}", status.0), 12, status.1);
                y += 18;

                draw_progress_bar(
                    r,
                    x,
                    y,
                    inner_w,
                    "Condition",
                    b.condition,
                    100.0,
                    cond_color(b.condition),
                );
                y += 22;

                let solar_f = world.env.effective_solar_factor(&world.config);
                let wind_f = world.env.effective_wind_factor(&world.config);
                let pd = sim::effective_building_power(b.kind, b.tier, pb1_lander, solar_f, wind_f);
                let base_pd = b.power_delta(pb1_lander);
                if base_pd.abs() > 0.01 {
                    let pcol = if pd > 0.0 {
                        pal::GOOD
                    } else if b.powered {
                        pal::UI_TEXT
                    } else {
                        pal::DANGER
                    };
                    let lbl = if matches!(b.kind, BuildingKind::SolarPanel | BuildingKind::WindTurbine)
                    {
                        format!("Power: {:+.1} (Base {:+.0})", pd, base_pd)
                    } else {
                        format!("Power: {:+.1}", pd)
                    };
                    r.draw_text_clipped(x, y, inner_w, &lbl, 11, pcol);
                    y += 15;
                }

                let wd = b.water_delta();
                if wd.abs() > 0.01 {
                    let wcol = if wd > 0.0 {
                        Color::rgb(82, 204, 250)
                    } else if b.watered {
                        pal::UI_TEXT
                    } else {
                        pal::DANGER
                    };
                    r.draw_text_clipped(x, y, inner_w, &format!("Water: {:+.1}", wd), 11, wcol);
                    y += 15;
                }

                if b.kind == BuildingKind::PowerCollector {
                    r.draw_text_clipped(
                        x,
                        y,
                        inner_w,
                        &format!(
                            "Capacity: {:.0}  |  Max Rate: {:.0}/s",
                            b.power_storage(pb1_lander),
                            b.power_throughput(pb1_lander)
                        ),
                        11,
                        pal::WARN,
                    );
                    y += 16;
                } else if b.kind == BuildingKind::WaterStorage {
                    r.draw_text_clipped(
                        x,
                        y,
                        inner_w,
                        &format!(
                            "Water Tank Capacity: {:.0}  (Colony: {:.0}/{:.0})",
                            b.water_storage(),
                            world.stats.water_stored,
                            world.stats.water_cap
                        ),
                        11,
                        Color::rgb(82, 204, 250),
                    );
                    y += 16;
                } else if b.kind == BuildingKind::Storage {
                    let here = world
                        .items
                        .iter()
                        .filter(|i| i.carried_by.is_none() && b.contains(i.pos))
                        .count();
                    let cap = b.storage_slot_capacity();
                    r.draw_text_clipped(
                        x,
                        y,
                        inner_w,
                        &format!("Crate Slots Used: {} / {}", here, cap),
                        11,
                        if here >= cap { pal::DANGER } else { pal::GOOD },
                    );
                    y += 16;
                } else if b.kind == BuildingKind::Mine {
                    let inside = world.miners_inside(b.id);
                    r.draw_text_clipped(
                        x,
                        y,
                        inner_w,
                        &format!("Miners Inside Shaft: {} / 2", inside),
                        11,
                        if inside > 0 { pal::GOOD } else { pal::UI_MUTED },
                    );
                    y += 15;
                    r.draw_text_clipped(
                        x,
                        y,
                        inner_w,
                        "Human Workers risk injury inside; Driller Bots are safe & fast.",
                        10,
                        pal::WARN,
                    );
                    y += 15;
                } else if b.kind == BuildingKind::Laser {
                    r.draw_text_clipped(
                        x,
                        y,
                        inner_w,
                        &format!(
                            "Defense Coverage Radius: {:.0} tiles",
                            LASER_DEFENSE_RADIUS
                        ),
                        11,
                        pal::UI_ACCENT,
                    );
                    y += 15;
                    let pct = (world.pb1_meteor_detection_prob() * 100.0).round();
                    r.draw_text_clipped(
                        x,
                        y,
                        inner_w,
                        &format!(
                            "Current Intercept Odds: {:.0}% ({} Telescope pair(s))",
                            pct, world.stats.telescope_effective_pairs
                        ),
                        10,
                        if pct >= 60.0 { pal::GOOD } else { pal::DANGER },
                    );
                    y += 15;
                } else if b.kind == BuildingKind::Telescope {
                    let pct = (world.pb1_meteor_detection_prob() * 100.0).round();
                    r.draw_text_clipped(
                        x,
                        y,
                        inner_w,
                        &format!(
                            "Array Detection: {:.0}% ({} Scope / {} Eng-Console)",
                            pct,
                            world.stats.telescope_count,
                            world.stats.telescope_manned_count
                        ),
                        10,
                        pal::UI_ACCENT,
                    );
                    y += 15;
                    r.draw_text_clipped(
                        x,
                        y,
                        inner_w,
                        "PB1: 1 pair = 60% .. 5 Engineer-manned pairs = 99%.",
                        10,
                        pal::UI_MUTED,
                    );
                    y += 15;
                }

                if b.kind.is_interior() || (b.kind == BuildingKind::ColonyShip && !pb1_lander) {
                    let (otxt, ocol) = if b.pressurized {
                        ("Pressurized (Breathable O2)", pal::GOOD)
                    } else {
                        ("DEPRESSURIZED — No O2 (or >5 hops)!", pal::DANGER)
                    };
                    r.draw_text_clipped(x, y, inner_w, otxt, 11, ocol);
                    y += 16;
                }

                if b.kind == BuildingKind::Airlock {
                    let (atxt, acol) = if b.is_operational() {
                        ("Cycling Ready (Powered & Functional)", pal::GOOD)
                    } else {
                        ("SEALED — Must be powered & >5% cond!", pal::DANGER)
                    };
                    r.draw_text_clipped(x, y, inner_w, atxt, 10, acol);
                    y += 15;
                } else if b.kind == BuildingKind::ColonyShip {
                    if pb1_lander {
                        r.draw_text_clipped(
                            x,
                            y,
                            inner_w,
                            "PB1 Lander: Non-enterable, 0 O2, 0 Power.",
                            11,
                            pal::WARN,
                        );
                        y += 15;
                        r.draw_text_clipped(
                            x,
                            y,
                            inner_w,
                            "Build Airlock + O2 + Power, then Salvage for materials!",
                            10,
                            pal::UI_MUTED,
                        );
                        y += 16;
                    } else {
                        r.draw_text_clipped(
                            x,
                            y,
                            inner_w,
                            "Emergency shelter & O2 cabin (Shelter Lander).",
                            11,
                            pal::UI_MUTED,
                        );
                        y += 16;
                    }
                } else if b.kind == BuildingKind::PowerCable {
                    r.draw_text_clipped(
                        x,
                        y,
                        inner_w,
                        "Transports Power & Water outdoors.",
                        11,
                        pal::UI_ACCENT,
                    );
                    y += 16;
                } else if matches!(b.kind, BuildingKind::LandingPad | BuildingKind::LargeLandingPad)
                {
                    if let Some(ref tr) = world.active_trader {
                        let here = world
                            .shuttles
                            .iter()
                            .any(|s| s.id == tr.shuttle_id && s.pad_id == b.id);
                        if here {
                            if let Some(ref pt) = tr.pending_trade {
                                r.draw_text_clipped(
                                    x,
                                    y,
                                    inner_w,
                                    &format!(
                                        "Loading Ship: {} crate(s) left to haul",
                                        pt.remaining_outbound_crates()
                                    ),
                                    11,
                                    pal::GOOD,
                                );
                                y += 16;
                            }
                            draw_button(
                                r,
                                Rect::new(x, y, inner_w, 24),
                                &format!("¢ Open Trade ({})", tr.name),
                                11,
                                true,
                                Color::rgb(248, 212, 82),
                                mouse,
                                UiAction::OpenTradeModal,
                                None,
                                buttons,
                                ui_hover,
                            );
                            y += 28;
                            draw_button(
                                r,
                                Rect::new(x, y, inner_w, 22),
                                "× Dismiss Trader Early",
                                10,
                                false,
                                pal::WARN,
                                mouse,
                                UiAction::DismissTrader,
                                None,
                                buttons,
                                ui_hover,
                            );
                            y += 26;
                        }
                    }
                    r.draw_text_clipped(
                        x,
                        y,
                        inner_w,
                        if b.is_operational() {
                            "Traders: Ready (Walkable Pad Powered)"
                        } else {
                            "Traders: Offline (Needs Power)"
                        },
                        10,
                        if b.is_operational() { pal::GOOD } else { pal::DANGER },
                    );
                    y += 14;
                    let v_ok = world.visitors_base_ready();
                    r.draw_text_clipped(
                        x,
                        y,
                        inner_w,
                        if v_ok {
                            "Visitors: Base Life-Support OK"
                        } else {
                            "Visitors: Need Airlock + O2 Gen + Water"
                        },
                        10,
                        if v_ok { pal::GOOD } else { pal::WARN },
                    );
                    y += 14;
                    if world.config.effective_picky_visitors() {
                        let (can_ok, tab_ok, bunks, quiet) = world.visitor_amenity_summary();
                        r.draw_text_clipped(
                            x,
                            y,
                            inner_w,
                            &format!(
                                "Picky Amenities: Cant:{} Tbl:{} Bnk:{} 1-Exit:{}",
                                if can_ok { "✓" } else { "×" },
                                if tab_ok { "✓" } else { "×" },
                                bunks,
                                if quiet { "✓" } else { "×" }
                            ),
                            10,
                            pal::UI_MUTED,
                        );
                        y += 15;
                    }
                } else if b.kind == BuildingKind::LightningRod {
                    r.draw_text_clipped(
                        x,
                        y,
                        inner_w,
                        "Shields radius 14.5 & harvests +140 Power.",
                        11,
                        pal::GOOD,
                    );
                    y += 16;
                }

                let prod_comps: Vec<(u32, ComponentKind, u8)> = world
                    .components
                    .iter()
                    .filter(|c| c.built && c.building_id == id && c.kind.is_production_station())
                    .map(|c| (c.id, c.kind, c.priority))
                    .collect();
                if prod_comps.len() > 1 && y + 48 < bottom_limit {
                    y += 2;
                    r.draw_hline(x, y, inner_w, pal::UI_BORDER);
                    y += 6;
                    r.draw_text_clipped(
                        x,
                        y,
                        inner_w,
                        "Production Priorities (0=Off, 5=Max):",
                        11,
                        pal::WARN,
                    );
                    y += 16;
                    for (cid, ckind, prio) in prod_comps.iter().take(4) {
                        if y + 24 > bottom_limit {
                            break;
                        }
                        r.draw_text_clipped(
                            x,
                            y + 4,
                            inner_w - 104,
                            &format!("{} {}", ckind.glyph(), ckind.short_name()),
                            11,
                            ckind.color(),
                        );
                        draw_stepper(
                            r,
                            x + inner_w - 98,
                            y,
                            98,
                            &if *prio == 0 {
                                "OFF".to_string()
                            } else {
                                format!("P{}", prio)
                            },
                            if *prio == 0 { pal::UI_MUTED } else { pal::WARN },
                            mouse,
                            UiAction::AdjustComponentPriority(*cid, -1),
                            UiAction::AdjustComponentPriority(*cid, 1),
                            buttons,
                            ui_hover,
                        );
                        y += 25;
                    }
                }

                let allowed = b
                    .kind
                    .allowed_components_for(world.config.effective_stretchers());
                if !allowed.is_empty() && y + 44 < bottom_limit {
                    y += 4;
                    r.draw_hline(x, y, inner_w, pal::UI_BORDER);
                    y += 7;
                    r.draw_text_clipped(x, y, inner_w, "Build Inside Dome:", 12, pal::UI_ACCENT);
                    y += 18;
                    for &ck in &allowed {
                        if y + 27 > bottom_limit {
                            break;
                        }
                        let rect = Rect::new(x, y, inner_w, 24);
                        let active = tool == Tool::PlaceComponent(ck);
                        let cost = ck.cost_for(world.config.is_classic());
                        let lbl =
                            format!("{} {} ({})", ck.glyph(), ck.name(), format_cost_short(&cost));
                        let hover = component_tool_hover(world, ck);
                        draw_button(
                            r,
                            rect,
                            &lbl,
                            10,
                            active,
                            ck.color(),
                            mouse,
                            UiAction::SelectComponentTool(ck),
                            Some(hover),
                            buttons,
                            ui_hover,
                        );
                        y += 27;
                    }
                }
            }

            let btn_y = panel.y + panel.h - 32;
            let half = (inner_w - 6) / 2;
            if b.built {
                if b.kind == BuildingKind::ColonyShip && pb1_lander {
                    draw_button(
                        r,
                        Rect::new(x, btn_y, inner_w, 24),
                        "Salvage Colony Lander",
                        11,
                        false,
                        pal::WARN,
                        mouse,
                        UiAction::DemolishBuilding(id),
                        None,
                        buttons,
                        ui_hover,
                    );
                } else {
                    let p_lbl = if b.enabled { "Power Off" } else { "Power On" };
                    draw_button(
                        r,
                        Rect::new(x, btn_y, half, 24),
                        p_lbl,
                        11,
                        !b.enabled,
                        pal::WARN,
                        mouse,
                        UiAction::ToggleBuildingEnabled(id),
                        None,
                        buttons,
                        ui_hover,
                    );
                    let demo_lbl = if b.kind == BuildingKind::ColonyShip {
                        "Salvage"
                    } else {
                        "Demolish"
                    };
                    draw_button(
                        r,
                        Rect::new(x + half + 6, btn_y, half, 24),
                        demo_lbl,
                        11,
                        false,
                        pal::DANGER,
                        mouse,
                        UiAction::DemolishBuilding(id),
                        None,
                        buttons,
                        ui_hover,
                    );
                }
            } else {
                draw_button(
                    r,
                    Rect::new(x, btn_y, inner_w, 24),
                    "Cancel Blueprint",
                    11,
                    false,
                    pal::DANGER,
                    mouse,
                    UiAction::DemolishBuilding(id),
                    None,
                    buttons,
                    ui_hover,
                );
            }
        }
        Selection::Component(id) => {
            let Some(c) = world.component(id) else { return };
            let classic = world.config.is_classic();
            r.draw_text_clipped(
                x,
                y,
                inner_w,
                &format!("{} {}", c.kind.glyph(), c.kind.name()),
                14,
                c.kind.color(),
            );
            y += 22;
            r.draw_hline(x, y, inner_w, pal::UI_BORDER);
            y += 8;

            if !c.built {
                let pct = (c.build_progress / c.kind.build_work() * 100.0).clamp(0.0, 100.0);
                r.draw_text_clipped(
                    x,
                    y,
                    inner_w,
                    &format!("Blueprint ({:.0}% built)", pct),
                    12,
                    pal::BLUEPRINT,
                );
                y += 18;
                for (res, cnt) in c.missing_materials(classic) {
                    r.draw_text_clipped(
                        x + 6,
                        y,
                        inner_w - 6,
                        &format!("Needs: {} {} x{}", res.glyph(), res.name(), cnt),
                        11,
                        res.color(),
                    );
                    y += 15;
                }
            } else {
                let host_ok = world
                    .building(c.building_id)
                    .map(|b| b.is_operational())
                    .unwrap_or(false);
                r.draw_text_clipped(
                    x,
                    y,
                    inner_w,
                    if host_ok {
                        "Status: Active"
                    } else {
                        "Status: Host Dome Offline"
                    },
                    12,
                    if host_ok { pal::GOOD } else { pal::DANGER },
                );
                y += 18;

                if c.kind.is_production_station() {
                    r.draw_text_clipped(x, y + 4, 145, "Workstation Priority:", 11, pal::WARN);
                    draw_stepper(
                        r,
                        x + inner_w - 110,
                        y,
                        110,
                        &if c.priority == 0 {
                            "OFF (0)".to_string()
                        } else {
                            format!("Level {}", c.priority)
                        },
                        if c.priority == 0 { pal::UI_MUTED } else { pal::WARN },
                        mouse,
                        UiAction::AdjustComponentPriority(id, -1),
                        UiAction::AdjustComponentPriority(id, 1),
                        buttons,
                        ui_hover,
                    );
                    y += 28;
                }

                if c.kind.is_control_console() {
                    let manned = c
                        .occupied_by
                        .and_then(|aid| world.agent(aid))
                        .map(|a| a.pos == c.pos)
                        .unwrap_or(false);
                    r.draw_text_clipped(
                        x,
                        y,
                        inner_w,
                        if manned {
                            "Station: MANNED (Active)"
                        } else {
                            "Station: Unmanned"
                        },
                        11,
                        if manned { pal::GOOD } else { pal::WARN },
                    );
                    y += 16;
                    if c.kind == ComponentKind::TelescopeConsole && world.config.uses_pb1_telescopes()
                    {
                        r.draw_text_clipped(
                            x,
                            y,
                            inner_w,
                            "Operator: Human Engineer ONLY (PB1 rule)",
                            10,
                            pal::UI_ACCENT,
                        );
                        y += 16;
                    }
                } else if c.kind == ComponentKind::Armory {
                    let guns_here = world
                        .items
                        .iter()
                        .filter(|i| {
                            i.kind == ResourceKind::Gun && i.pos == c.pos && i.carried_by.is_none()
                        })
                        .count();
                    r.draw_text_clipped(
                        x,
                        y,
                        inner_w,
                        &format!("Stored Laser Pistols: {}", guns_here),
                        11,
                        ResourceKind::Gun.color(),
                    );
                    y += 18;
                } else if c.kind == ComponentKind::MedicalCabinet {
                    let meds_here = world
                        .items
                        .iter()
                        .filter(|i| {
                            i.kind == ResourceKind::MedicalSupplies
                                && i.pos == c.pos
                                && i.carried_by.is_none()
                        })
                        .count();
                    r.draw_text_clipped(
                        x,
                        y,
                        inner_w,
                        &format!("Stored Med Supplies: {} / {}", meds_here, MED_CABINET_CAP),
                        11,
                        ResourceKind::MedicalSupplies.color(),
                    );
                    y += 18;
                }

                if c.kind.output().is_some() || c.kind == ComponentKind::BotWorkbench {
                    let pct = (c.work_progress / c.kind.work_time() * 100.0).clamp(0.0, 100.0);
                    draw_progress_bar(r, x, y, inner_w, "Cycle Progress", pct, 100.0, pal::GOOD);
                    y += 24;
                }
                if c.kind == ComponentKind::MealMaker {
                    let loaded = if c.loaded_inputs.is_empty() {
                        "Empty (wants Veg or Lab Meat)"
                    } else {
                        "Loaded — cooking Meal"
                    };
                    r.draw_text_clipped(x, y, inner_w, loaded, 11, pal::UI_TEXT);
                    y += 16;
                } else if !c.kind.inputs_for(classic).is_empty() {
                    let req_str = c
                        .kind
                        .inputs_for(classic)
                        .iter()
                        .map(|k| k.short_name())
                        .collect::<Vec<_>>()
                        .join(" + ");
                    r.draw_text_clipped(x, y, inner_w, &format!("Recipe: {}", req_str), 10, pal::UI_MUTED);
                    y += 14;
                    let loaded_str = if c.loaded_inputs.is_empty() {
                        "None".to_string()
                    } else {
                        c.loaded_inputs
                            .iter()
                            .map(|k| k.short_name())
                            .collect::<Vec<_>>()
                            .join(", ")
                    };
                    r.draw_text_clipped(
                        x,
                        y,
                        inner_w,
                        &format!("Loaded: {}", loaded_str),
                        11,
                        pal::UI_TEXT,
                    );
                    y += 16;
                }
                if let Some(out) = c.kind.output() {
                    r.draw_text_clipped(
                        x,
                        y,
                        inner_w,
                        &format!("Produces: {} {}", out.glyph(), out.name()),
                        11,
                        out.color(),
                    );
                    y += 16;
                }
                if c.kind == ComponentKind::BotWorkbench {
                    y += 6;
                    r.draw_text_clipped(
                        x,
                        y,
                        inner_w,
                        &format!("Target Bot: {}", c.bot_recipe.name()),
                        12,
                        c.bot_recipe.color(),
                    );
                    y += 20;
                    let btn_lbl = if world.config.effective_extended_bots() {
                        "Cycle Bot (Work/Carry/Build/Drill/Guard)"
                    } else {
                        "Cycle Bot (Carrier / Constructor / Driller)"
                    };
                    draw_button(
                        r,
                        Rect::new(x, y, inner_w, 26),
                        btn_lbl,
                        10,
                        false,
                        pal::UI_ACCENT,
                        mouse,
                        UiAction::CycleBotRecipe(id),
                        None,
                        buttons,
                        ui_hover,
                    );
                }
            }

            let btn_y = panel.y + panel.h - 32;
            draw_button(
                r,
                Rect::new(x, btn_y, inner_w, 24),
                if c.built {
                    "Demolish Component"
                } else {
                    "Cancel Blueprint"
                },
                11,
                false,
                pal::DANGER,
                mouse,
                UiAction::DemolishComponent(id),
                None,
                buttons,
                ui_hover,
            );
        }
        Selection::Agent(id) => {
            let Some(a) = world.agent(id) else { return };
            let exposed_hostile = a.hostile && !a.disguised;
            let looks_tourist = a.is_tourist || (a.hostile && a.disguised);
            let title_col = if exposed_hostile {
                pal::DANGER
            } else if looks_tourist {
                Color::rgb(162, 232, 216)
            } else if a.is_distress_guest {
                Color::rgb(246, 222, 132)
            } else {
                a.kind.color()
            };
            let role_lbl = if exposed_hostile {
                "ARMED INTRUDER"
            } else if looks_tourist {
                "Tourist"
            } else if a.is_distress_guest {
                "Distress Survivor"
            } else {
                a.kind.role_name()
            };
            let display_task = if a.hostile && a.disguised {
                "Sightseeing"
            } else {
                &a.status_text
            };
            r.draw_text_clipped(
                x,
                y,
                inner_w,
                &format!("{} {} ({})", a.kind.glyph(), a.name, role_lbl),
                14,
                title_col,
            );
            y += 22;
            r.draw_hline(x, y, inner_w, pal::UI_BORDER);
            y += 8;
            r.draw_text_clipped(
                x,
                y,
                inner_w,
                &format!("Task: {}", display_task),
                11,
                pal::UI_ACCENT,
            );
            y += 16;

            if a.inside_mine.is_some() {
                r.draw_text_clipped(
                    x,
                    y,
                    inner_w,
                    "Location: Inside Ore Mine Shaft",
                    11,
                    pal::WARN,
                );
                y += 16;
            }
            if a.downed {
                r.draw_text_clipped(
                    x,
                    y,
                    inner_w,
                    "DOWNED! Needs Field Med + 2-Unit Stretcher!",
                    11,
                    pal::DANGER,
                );
                y += 16;
            }
            if a.infected && !a.disguised {
                r.draw_text_clipped(
                    x,
                    y,
                    inner_w,
                    "STATUS: INFECTED (Space Plague!)",
                    11,
                    Color::rgb(142, 255, 92),
                );
                y += 16;
            }

            if a.kind.is_human() {
                let loc = if a.inside_mine.is_some() {
                    "Ore Mine Interior (EVA Suit)"
                } else if a.in_suit {
                    "Surface (EVA Suit)"
                } else {
                    "Inside Base"
                };
                let arm = if a.armed && !a.disguised {
                    " | Armed ⌐"
                } else {
                    ""
                };
                r.draw_text_clipped(x, y, inner_w, &format!("{}{}", loc, arm), 11, pal::UI_MUTED);
                y += 18;
                draw_progress_bar(r, x, y, inner_w, "Health", a.health, 100.0, cond_color(a.health));
                y += 22;
                draw_progress_bar(r, x, y, inner_w, "Oxygen", a.oxygen, 100.0, cond_color(a.oxygen));
                y += 22;
                draw_progress_bar(
                    r,
                    x,
                    y,
                    inner_w,
                    "Nutrition",
                    a.nutrition,
                    100.0,
                    cond_color(a.nutrition),
                );
                y += 22;
                draw_progress_bar(
                    r,
                    x,
                    y,
                    inner_w,
                    "Hydration",
                    a.hydration,
                    100.0,
                    cond_color(a.hydration),
                );
                y += 22;
                draw_progress_bar(r, x, y, inner_w, "Rest", a.sleep, 100.0, cond_color(a.sleep));
                y += 22;
                draw_progress_bar(r, x, y, inner_w, "Morale", a.morale, 100.0, cond_color(a.morale));
                y += 24;
            } else {
                let note = if world.config.effective_bot_repairs_bots() {
                    "Repaired by Auto-Repair Pod, Engineers & Constructor Bots."
                } else {
                    "PB1: Repaired ONLY by Auto-Repair Pod or human Engineers!"
                };
                r.draw_text_clipped(x, y, inner_w, note, 10, pal::UI_MUTED);
                y += 18;
                draw_progress_bar(
                    r,
                    x,
                    y,
                    inner_w,
                    "Integrity & Charge",
                    a.integrity,
                    100.0,
                    cond_color(a.integrity),
                );
                y += 26;
                if world.config.effective_bot_tether() {
                    r.draw_hline(x, y, inner_w, pal::UI_BORDER);
                    y += 8;
                    r.draw_text_clipped(
                        x,
                        y,
                        inner_w,
                        "Idle Outdoor Airlock Range:",
                        11,
                        pal::UI_ACCENT,
                    );
                    y += 17;
                    let rng = world.recruitment.bot_airlock_range;
                    let rng_lbl = if rng == 0 {
                        "Indoors Only (0)".to_string()
                    } else {
                        format!("{} tiles", rng)
                    };
                    draw_stepper(
                        r,
                        x,
                        y,
                        inner_w,
                        &rng_lbl,
                        if rng == 0 { pal::GOOD } else { pal::WARN },
                        mouse,
                        UiAction::AdjustBotAirlockRange(-1),
                        UiAction::AdjustBotAirlockRange(1),
                        buttons,
                        ui_hover,
                    );
                    y += 28;
                }
            }

            if let Some(iid) = a.carrying {
                if let Some(it) = world.item(iid) {
                    let qty = if it.kind == ResourceKind::Credit {
                        format!(" (¢{})", it.amount)
                    } else {
                        String::new()
                    };
                    r.draw_text_clipped(
                        x,
                        y,
                        inner_w,
                        &format!("Carrying: {} {}{}", it.kind.glyph(), it.kind.name(), qty),
                        11,
                        it.kind.color(),
                    );
                }
            }

            let btn_y = panel.y + panel.h - 32;
            let is_following = camera_follow == CameraFollow::Agent(id);
            draw_button(
                r,
                Rect::new(x, btn_y, inner_w, 24),
                if is_following {
                    "◎ Stop Following Unit"
                } else {
                    "◎ Follow Unit with Camera"
                },
                11,
                is_following,
                if is_following { pal::GOOD } else { pal::UI_ACCENT },
                mouse,
                UiAction::ToggleFollowAgent(id),
                None,
                buttons,
                ui_hover,
            );
        }
        Selection::None => {}
    }
}

fn draw_activity_log(r: &mut Renderer, world: &World, screen_h: i32) {
    let count = world.logs.len().min(4);
    if count == 0 {
        return;
    }
    let box_w = 550.min(r.width() - INSPECTOR_W - 24).max(240);
    let box_h = (count as i32) * 16 + 10;
    let rect = Rect::new(8, screen_h - BOTTOM_BAR_H - box_h - 8, box_w, box_h);
    r.fill_rect_alpha(rect, pal::UI_BG, 0.78);
    r.stroke_rect(rect, Color::rgb(44, 54, 70));
    let start = world.logs.len().saturating_sub(count);
    for (i, entry) in world.logs[start..].iter().enumerate() {
        let msg = format!("[D{}] {}", entry.day, entry.text);
        r.draw_text_clipped(
            rect.x + 8,
            rect.y + 5 + (i as i32) * 16,
            box_w - 16,
            &msg,
            11,
            entry.color,
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_button(
    r: &mut Renderer,
    rect: Rect,
    label: &str,
    size: u16,
    active: bool,
    text_color: Color,
    mouse: (i32, i32),
    action: UiAction,
    hover: Option<HoverInfo>,
    buttons: &mut Vec<UiButton>,
    ui_hover: &mut Option<HoverInfo>,
) {
    let hovered = rect.contains(mouse.0, mouse.1);
    let bg = if active {
        pal::UI_ACTIVE
    } else if hovered {
        pal::UI_HOVER
    } else {
        pal::UI_PANEL
    };
    let border = if active {
        pal::UI_ACCENT
    } else if hovered {
        text_color
    } else {
        pal::UI_BORDER
    };
    r.fill_rect(rect, bg);
    r.stroke_rect(rect, border);
    r.draw_text_centered(rect, label, size, text_color);
    if hovered {
        if let Some(info) = hover {
            *ui_hover = Some(info);
        }
    }
    buttons.push(UiButton { rect, action });
}

#[allow(clippy::too_many_arguments)]
pub fn draw_stepper(
    r: &mut Renderer,
    x: i32,
    y: i32,
    w: i32,
    val_label: &str,
    val_col: Color,
    mouse: (i32, i32),
    dec_action: UiAction,
    inc_action: UiAction,
    buttons: &mut Vec<UiButton>,
    ui_hover: &mut Option<HoverInfo>,
) {
    let btn_w = 22;
    draw_button(
        r,
        Rect::new(x, y, btn_w, 22),
        "◀",
        10,
        false,
        pal::UI_TEXT,
        mouse,
        dec_action,
        None,
        buttons,
        ui_hover,
    );
    let mid = Rect::new(x + btn_w + 2, y, (w - btn_w * 2 - 4).max(20), 22);
    r.fill_rect(mid, Color::rgb(16, 20, 28));
    r.stroke_rect(mid, Color::rgb(46, 58, 76));
    r.draw_text_centered(mid, val_label, 11, val_col);
    draw_button(
        r,
        Rect::new(x + w - btn_w, y, btn_w, 22),
        "▶",
        10,
        false,
        pal::UI_TEXT,
        mouse,
        inc_action,
        None,
        buttons,
        ui_hover,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn draw_fine_stepper(
    r: &mut Renderer,
    x: i32,
    y: i32,
    w: i32,
    val_label: &str,
    val_col: Color,
    mouse: (i32, i32),
    big_dec: UiAction,
    small_dec: UiAction,
    small_inc: UiAction,
    big_inc: UiAction,
    buttons: &mut Vec<UiButton>,
    ui_hover: &mut Option<HoverInfo>,
) {
    let bw = 20;
    let tip = Some(HoverInfo {
        title: "Fine Value Stepper".to_string(),
        title_color: pal::UI_ACCENT,
        lines: vec![
            ("« / » : Large step".to_string(), pal::UI_TEXT),
            ("‹ / › : Fine step — Hold SHIFT + Click for micro-steps (±0.1%)!".to_string(), pal::GOOD),
        ],
    });
    draw_button(
        r,
        Rect::new(x, y, bw, 22),
        "«",
        11,
        false,
        pal::UI_MUTED,
        mouse,
        big_dec,
        tip.clone(),
        buttons,
        ui_hover,
    );
    draw_button(
        r,
        Rect::new(x + bw + 1, y, bw, 22),
        "‹",
        12,
        false,
        pal::UI_TEXT,
        mouse,
        small_dec,
        tip.clone(),
        buttons,
        ui_hover,
    );
    let mid_x = x + bw * 2 + 3;
    let mid_w = (w - bw * 4 - 6).max(36);
    let mid = Rect::new(mid_x, y, mid_w, 22);
    r.fill_rect(mid, Color::rgb(16, 20, 28));
    r.stroke_rect(mid, Color::rgb(46, 58, 76));
    r.draw_text_centered(mid, val_label, 11, val_col);
    draw_button(
        r,
        Rect::new(x + w - bw * 2 - 1, y, bw, 22),
        "›",
        12,
        false,
        pal::UI_TEXT,
        mouse,
        small_inc,
        tip.clone(),
        buttons,
        ui_hover,
    );
    draw_button(
        r,
        Rect::new(x + w - bw, y, bw, 22),
        "»",
        11,
        false,
        pal::UI_MUTED,
        mouse,
        big_inc,
        tip,
        buttons,
        ui_hover,
    );
}

pub fn draw_progress_bar(
    r: &mut Renderer,
    x: i32,
    y: i32,
    w: i32,
    label: &str,
    val: f32,
    max: f32,
    col: Color,
) {
    let frac = (val / max.max(1.0)).clamp(0.0, 1.0);
    let pct_str = format!("{:.0}%", frac * 100.0);
    let pw = r.measure_text(&pct_str, 11);
    r.draw_text_clipped(x, y, (w - pw - 6).max(20), label, 11, pal::UI_TEXT);
    r.draw_text(x + w - pw, y, &pct_str, 11, col);
    let bar = Rect::new(x, y + 13, w, 6);
    r.fill_rect(bar, Color::rgb(16, 20, 26));
    let fill_w = ((w - 2) as f32 * frac).round() as i32;
    if fill_w > 0 {
        r.fill_rect(Rect::new(bar.x + 1, bar.y + 1, fill_w, bar.h - 2), col);
    }
    r.stroke_rect(bar, Color::rgb(52, 62, 78));
}

pub fn cond_color(v: f32) -> Color {
    if v >= 60.0 {
        pal::GOOD
    } else if v >= 30.0 {
        pal::WARN
    } else {
        pal::DANGER
    }
}

pub fn format_cost_short(cost: &[(ResourceKind, u8)]) -> String {
    cost.iter()
        .map(|(k, n)| format!("{}{}", n, k.short_name()))
        .collect::<Vec<_>>()
        .join(" ")
}

fn building_tool_hover(
    world: &World,
    kind: BuildingKind,
    tier: BuildingTier,
    unlocked: bool,
) -> HoverInfo {
    let pb1_lander = world.config.has_pb1_lander();
    let mut lines = Vec::new();
    lines.push((kind.description().to_string(), pal::UI_TEXT));
    let (w, h) = kind.tiered_size(tier);
    let cost = kind.cost_for(tier, world.config.is_classic());
    let cost_full = cost
        .iter()
        .map(|(r, n)| format!("{} {}x{}", r.glyph(), r.name(), n))
        .collect::<Vec<_>>()
        .join("  ");
    lines.push((format!("Size: {}x{}  |  Cost: {}", w, h, cost_full), pal::WARN));

    let mut stats = Vec::new();
    let pd = kind.power_delta_for(tier, pb1_lander);
    if pd.abs() > 0.01 {
        stats.push(format!("Base Power {:+.1}", pd));
    }
    let wd = kind.water_delta_for(tier);
    if wd.abs() > 0.01 {
        stats.push(format!("Water {:+.1}", wd));
    }
    let ws = kind.water_storage_for(tier);
    if ws > 0.0 {
        stats.push(format!("Water Cap {:.0}", ws));
    }
    let o2c = kind.oxygen_capacity_for(tier, pb1_lander);
    let o2u = kind.oxygen_use_for(tier);
    if o2c > 0.0 {
        stats.push(format!("O2 Cap +{:.0} ({} hops)", o2c, OXYGEN_MAX_HOPS));
    } else if o2u > 0.0 {
        stats.push(format!("O2 Use -{:.1}", o2u));
    }
    let ps = kind.power_storage_for(tier, pb1_lander);
    if ps > 0.0 {
        stats.push(format!(
            "Battery {:.0} ({:.0}/s)",
            ps,
            kind.power_throughput_for(tier, pb1_lander)
        ));
    }
    if kind == BuildingKind::Laser {
        stats.push(format!("Radius {:.0}t", LASER_DEFENSE_RADIUS));
    }
    if !stats.is_empty() {
        lines.push((stats.join("  |  "), pal::UI_ACCENT));
    }
    if !unlocked {
        lines.push((
            format!("🔒 Locked — purchase the {} Patent from a Trader!", tier.name()),
            pal::DANGER,
        ));
    }
    let comps = kind.allowed_components_for(world.config.effective_stretchers());
    if !comps.is_empty() {
        let names = comps.iter().map(|c| c.short_name()).collect::<Vec<_>>().join(", ");
        lines.push((format!("Interior options: {}", names), pal::UI_MUTED));
    }
    HoverInfo {
        title: format!("{} {}", kind.icon_glyph(), kind.tiered_name(tier)),
        title_color: kind.accent_color(),
        lines,
    }
}

fn component_tool_hover(world: &World, kind: ComponentKind) -> HoverInfo {
    let classic = world.config.is_classic();
    let mut lines = Vec::new();
    lines.push((kind.description().to_string(), pal::UI_TEXT));
    let cost = kind.cost_for(classic);
    let cost_full = cost
        .iter()
        .map(|(r, n)| format!("{} {}x{}", r.glyph(), r.name(), n))
        .collect::<Vec<_>>()
        .join("  ");
    lines.push((
        format!("Cost: {}  |  Power: -{:.1}", cost_full, kind.power_draw()),
        pal::WARN,
    ));
    let inputs = kind.inputs_for(classic);
    if !inputs.is_empty() {
        let in_str = inputs
            .iter()
            .map(|r| r.name())
            .collect::<Vec<_>>()
            .join(" + ");
        lines.push((format!("Inputs: {}", in_str), pal::UI_ACCENT));
    }
    if kind == ComponentKind::TelescopeConsole && world.config.uses_pb1_telescopes() {
        lines.push((
            "Operated by: Human Engineer ONLY (1 pair=60% .. 5 pairs=99%)".to_string(),
            ColonistRole::Engineer.color(),
        ));
    } else if let Some(role) = kind.operator_role() {
        lines.push((format!("Operated by: {}", role.name()), role.color()));
    }
    HoverInfo {
        title: format!("{} {}", kind.glyph(), kind.name()),
        title_color: kind.color(),
        lines,
    }
}

pub fn build_world_hover(world: &World, pos: Pos, tool: Tool) -> Option<HoverInfo> {
    if !world.in_bounds(pos) {
        return None;
    }
    let classic = world.config.is_classic();
    let pb1_lander = world.config.has_pb1_lander();

    match tool {
        Tool::PlaceBuilding(kind, tier) => {
            let origin = sim::centered_origin(kind, tier, pos);
            let mut info = building_tool_hover(world, kind, tier, true);
            match sim::can_place_building(world, kind, tier, origin) {
                Ok(()) => info
                    .lines
                    .push(("✓ Valid location — Left-Click to queue blueprint".to_string(), pal::GOOD)),
                Err(reason) => info
                    .lines
                    .push((format!("× Cannot place: {}", reason), pal::DANGER)),
            }
            return Some(info);
        }
        Tool::PlaceComponent(kind) => {
            let mut info = component_tool_hover(world, kind);
            match sim::can_place_component(world, kind, pos) {
                Ok(()) => info
                    .lines
                    .push(("✓ Valid floor tile — Left-Click to queue blueprint".to_string(), pal::GOOD)),
                Err(reason) => info
                    .lines
                    .push((format!("× Cannot place: {}", reason), pal::DANGER)),
            }
            return Some(info);
        }
        _ => {}
    }

    if let Some(a) = world
        .agents
        .iter()
        .find(|a| a.inside_mine.is_none() && a.pos == pos)
    {
        let exposed = a.hostile && !a.disguised;
        let looks_tourist = a.is_tourist || (a.hostile && a.disguised);
        let title_col = if exposed || a.downed {
            pal::DANGER
        } else if looks_tourist {
            Color::rgb(162, 232, 216)
        } else if a.is_distress_guest {
            Color::rgb(246, 222, 132)
        } else {
            a.kind.color()
        };
        let role_lbl = if exposed {
            "ARMED INTRUDER"
        } else if looks_tourist {
            "Tourist"
        } else if a.is_distress_guest {
            "Distress Survivor"
        } else {
            a.kind.role_name()
        };
        let task_str = if a.hostile && a.disguised {
            "Sightseeing"
        } else {
            &a.status_text
        };
        let mut lines = vec![(format!("Task: {}", task_str), pal::UI_ACCENT)];
        if a.downed {
            lines.push(("DOWNED — Needs Field Med + 2-Unit Stretcher Rescue!".to_string(), pal::DANGER));
        }
        if a.infected && !a.disguised {
            lines.push((
                "INFECTED — Space Plague! Needs Medic + Med Supplies".to_string(),
                Color::rgb(142, 255, 92),
            ));
        }
        if a.kind.is_human() {
            lines.push((
                format!(
                    "HP {:.0}%  |  O2 {:.0}%  |  Food {:.0}%  |  Water {:.0}%",
                    a.health, a.oxygen, a.nutrition, a.hydration
                ),
                pal::UI_TEXT,
            ));
            let arm = if a.armed && !a.disguised { "  |  Armed ⌐" } else { "" };
            lines.push((
                format!(
                    "Rest {:.0}%  |  Morale {:.0}%  |  {}{}",
                    a.sleep,
                    a.morale,
                    if a.in_suit { "EVA Suit" } else { "Indoors" },
                    arm
                ),
                pal::UI_MUTED,
            ));
        } else {
            lines.push((
                format!("Integrity & Charge: {:.0}% (breaks at 0%!)", a.integrity),
                cond_color(a.integrity),
            ));
        }
        if world.active_evacuation() && !exposed {
            lines.push((
                format!("Airlock Evac Priority: #{}", a.kind.airlock_priority() + 1),
                pal::WARN,
            ));
        }
        if let Some(iid) = a.carrying {
            if let Some(it) = world.item(iid) {
                lines.push((
                    format!("Carrying: {} {}", it.kind.glyph(), it.kind.name()),
                    it.kind.color(),
                ));
            }
        }
        return Some(HoverInfo {
            title: format!("{} {} ({})", a.kind.glyph(), a.name, role_lbl),
            title_color: title_col,
            lines,
        });
    }

    let ground_items: Vec<&crate::types::ItemEntity> = world
        .items
        .iter()
        .filter(|i| i.carried_by.is_none() && i.pos == pos)
        .collect();
    let tile = world.tile_at(pos);

    if let Some(cid) = tile.component_id {
        if let Some(c) = world.component(cid) {
            let mut lines = vec![(c.kind.description().to_string(), pal::UI_TEXT)];
            if !c.built {
                let pct = (c.build_progress / c.kind.build_work() * 100.0).clamp(0.0, 100.0);
                lines.push((format!("Blueprint — {:.0}% built", pct), pal::BLUEPRINT));
                let miss = c.missing_materials(classic);
                if !miss.is_empty() {
                    lines.push((format!("Needs: {}", format_cost_short(&miss)), pal::WARN));
                }
            } else if c.kind.is_control_console() {
                let manned = c
                    .occupied_by
                    .and_then(|aid| world.agent(aid))
                    .map(|a| a.pos == c.pos)
                    .unwrap_or(false);
                lines.push((
                    if manned {
                        "Station: MANNED".to_string()
                    } else {
                        "Station: Unmanned".to_string()
                    },
                    if manned { pal::GOOD } else { pal::WARN },
                ));
            } else if c.kind == ComponentKind::MedicalCabinet {
                let meds_here = ground_items
                    .iter()
                    .filter(|i| i.kind == ResourceKind::MedicalSupplies)
                    .count();
                lines.push((
                    format!("Stored Med Supplies: {} / {}", meds_here, MED_CABINET_CAP),
                    ResourceKind::MedicalSupplies.color(),
                ));
            } else if c.work_progress > 0.01 {
                let pct = (c.work_progress / c.kind.work_time() * 100.0).clamp(0.0, 100.0);
                lines.push((
                    format!("Production: {:.0}%  |  Priority: {}", pct, c.priority),
                    pal::GOOD,
                ));
            }
            if !ground_items.is_empty() && c.kind != ComponentKind::MedicalCabinet {
                lines.push((
                    format!(
                        "Item here: {} x{}",
                        ground_items[0].kind.name(),
                        ground_items.len()
                    ),
                    ground_items[0].kind.color(),
                ));
            }
            return Some(HoverInfo {
                title: format!("{} {}", c.kind.glyph(), c.kind.name()),
                title_color: c.kind.color(),
                lines,
            });
        }
    }

    if !ground_items.is_empty() {
        let first = ground_items[0];
        let mut lines = vec![(first.kind.description().to_string(), pal::UI_TEXT)];
        if first.kind == ResourceKind::Credit {
            let total_coins: u32 = ground_items
                .iter()
                .filter(|i| i.kind == ResourceKind::Credit)
                .map(|i| i.amount as u32)
                .sum();
            lines.push((
                format!("Combined Coin Crate on tile: ¢{}", total_coins),
                Color::rgb(248, 216, 82),
            ));
        } else {
            let crate_lbl = if first.is_primary {
                "Primary Crate"
            } else {
                "Crafted Crate (Store in Storage Dome!)"
            };
            let dur_pct =
                (first.durability / first.max_durability.max(1.0) * 100.0).clamp(0.0, 100.0);
            let days_left = first.durability / crate::types::DAY_LENGTH_SECS;
            lines.push((
                format!("{} — {:.0}% ({:.1}d left)", crate_lbl, dur_pct, days_left),
                if first.is_primary {
                    pal::UI_ACCENT
                } else {
                    cond_color(dur_pct)
                },
            ));
            if ground_items.len() > 1 {
                lines.push((
                    format!("Stack on tile: {} crates", ground_items.len()),
                    pal::UI_MUTED,
                ));
            }
        }
        return Some(HoverInfo {
            title: format!("{} {}", first.kind.glyph(), first.kind.name()),
            title_color: first.kind.color(),
            lines,
        });
    }

    if let Some(bid) = tile.building_id {
        if let Some(b) = world.building(bid) {
            let mut lines = vec![(b.kind.description().to_string(), pal::UI_TEXT)];
            if !b.built {
                let pct = (b.build_progress / b.build_work() * 100.0).clamp(0.0, 100.0);
                lines.push((format!("Blueprint — {:.0}% built", pct), pal::BLUEPRINT));
                let miss = b.missing_materials(classic);
                if !miss.is_empty() {
                    lines.push((format!("Needs: {}", format_cost_short(&miss)), pal::WARN));
                } else {
                    lines.push((
                        "Materials delivered — awaiting construction".to_string(),
                        pal::GOOD,
                    ));
                }
            } else {
                let state = if !b.enabled {
                    "Powered Down"
                } else if b.kind == BuildingKind::ColonyShip && pb1_lander {
                    "Unpowered Landing Craft (Salvage Only)"
                } else if b.is_operational() {
                    "Operational"
                } else {
                    "Offline (No Power/Water or Damaged)"
                };
                lines.push((
                    format!("{}  |  Condition: {:.0}%", state, b.condition),
                    if b.is_operational() { pal::GOOD } else { pal::WARN },
                ));
                if b.kind == BuildingKind::Mine {
                    lines.push((
                        format!("Miners working inside tunnel: {} / 2", world.miners_inside(b.id)),
                        pal::UI_ACCENT,
                    ));
                }
                if b.kind == BuildingKind::Storage {
                    let here = world
                        .items
                        .iter()
                        .filter(|i| i.carried_by.is_none() && b.contains(i.pos))
                        .count();
                    lines.push((
                        format!("Storage Slots: {} / {}", here, b.storage_slot_capacity()),
                        pal::UI_ACCENT,
                    ));
                }
                if b.kind == BuildingKind::Airlock && !b.is_operational() {
                    lines.push((
                        "SEALED: Unpowered/broken Airlocks cannot be entered!".to_string(),
                        pal::DANGER,
                    ));
                }
                if matches!(b.kind, BuildingKind::SolarPanel | BuildingKind::WindTurbine) {
                    let sf = world.env.effective_solar_factor(&world.config);
                    let wf = world.env.effective_wind_factor(&world.config);
                    let cur_p =
                        sim::effective_building_power(b.kind, b.tier, pb1_lander, sf, wf);
                    lines.push((format!("Current Output: {:+.1} Power", cur_p), pal::UI_ACCENT));
                }
                if b.kind.is_interior() || (b.kind == BuildingKind::ColonyShip && !pb1_lander) {
                    lines.push((
                        if b.pressurized {
                            "Pressurized (O2 OK)".to_string()
                        } else {
                            "DEPRESSURIZED — connect within 5 hops of O2 Gen!".to_string()
                        },
                        if b.pressurized {
                            pal::UI_ACCENT
                        } else {
                            pal::DANGER
                        },
                    ));
                }
                if matches!(b.kind, BuildingKind::LandingPad | BuildingKind::LargeLandingPad) {
                    if let Some(sh) = world.shuttles.iter().find(|s| s.pad_id == b.id) {
                        let txt = match sh.kind {
                            ShuttleKind::Trader => "Trader Ship docked — Left-Click to Barter!",
                            ShuttleKind::DistressAid => "Distress Vessel docked — receiving aid",
                            ShuttleKind::Tourist => "Tourist Shuttle docked — visitors disembarking",
                            ShuttleKind::Colonist => "Colonist Shuttle docked — settlers disembarking",
                        };
                        lines.push((txt.to_string(), pal::GOOD));
                    }
                }
            }
            return Some(HoverInfo {
                title: format!("{} {}", b.kind.icon_glyph(), b.kind.tiered_name(b.tier)),
                title_color: b.kind.accent_color(),
                lines,
            });
        }
    }

    Some(HoverInfo {
        title: tile.terrain.name().to_string(),
        title_color: tile.terrain.colors().0,
        lines: vec![
            (tile.terrain.description().to_string(), pal::UI_TEXT),
            (format!("Coordinates: ({}, {})", pos.x, pos.y), pal::UI_MUTED),
        ],
    })
}

pub fn draw_tooltip(r: &mut Renderer, info: &HoverInfo, mouse_x: i32, mouse_y: i32) {
    let pad = 8;
    let title_sz = 13u16;
    let line_sz = 11u16;
    let max_content_w = 430;
    let mut wrapped: Vec<(String, Color)> = Vec::new();
    let mut widest = r.measure_text(&info.title, title_sz).min(max_content_w);
    for (raw, col) in &info.lines {
        if r.measure_text(raw, line_sz) <= max_content_w {
            widest = widest.max(r.measure_text(raw, line_sz));
            wrapped.push((raw.clone(), *col));
            continue;
        }
        let mut cur = String::new();
        for word in raw.split_whitespace() {
            let cand = if cur.is_empty() {
                word.to_string()
            } else {
                format!("{} {}", cur, word)
            };
            if r.measure_text(&cand, line_sz) <= max_content_w || cur.is_empty() {
                cur = cand;
            } else {
                widest = widest.max(r.measure_text(&cur, line_sz).min(max_content_w));
                wrapped.push((cur, *col));
                cur = word.to_string();
            }
        }
        if !cur.is_empty() {
            widest = widest.max(r.measure_text(&cur, line_sz).min(max_content_w));
            wrapped.push((cur, *col));
        }
    }
    let box_w = (widest + pad * 2 + 4).min(max_content_w + pad * 2 + 4);
    let box_h = pad * 2 + 18 + (wrapped.len() as i32) * 15;
    let sw = r.width();
    let sh = r.height();
    let mut tx = mouse_x + 16;
    let mut ty = mouse_y + 16;
    if tx + box_w + 6 > sw {
        tx = (mouse_x - box_w - 12).max(6);
    }
    if ty + box_h + 6 > sh {
        ty = (mouse_y - box_h - 12).max(6);
    }
    let rect = Rect::new(tx, ty, box_w, box_h);
    r.fill_rect_alpha(rect, Color::rgb(14, 18, 26), 0.96);
    r.stroke_rect(rect, info.title_color.dim(0.85));
    let content_w = box_w - pad * 2;
    r.draw_text_clipped(tx + pad, ty + pad, content_w, &info.title, title_sz, info.title_color);
    let mut ly = ty + pad + 18;
    for (line, col) in &wrapped {
        r.draw_text_clipped(tx + pad, ly, content_w, line, line_sz, *col);
        ly += 15;
    }
}

