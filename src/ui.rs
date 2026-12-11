use crate::config::{GameConfig, PlanetPreset};
use crate::render::Renderer;
use crate::sim;
use crate::types::{
    pal, AgentKind, BuildCategory, BuildingKind, ColonistRole, Color, ComponentKind, ConfigEdit,
    EclipsePhase, HoverInfo, Pos, Rect, ResourceKind, Selection, StormKind, StormPhase, Tool,
    UiAction, UiButton, UiModal, World,
};

const TOP_BAR_H: i32 = 56;
const BOTTOM_BAR_H: i32 = 76;
const INSPECTOR_W: i32 = 272;

#[allow(clippy::too_many_arguments)]
pub fn draw_ui(
    r: &mut Renderer,
    world: &World,
    draft_config: &GameConfig,
    modal: UiModal,
    category: BuildCategory,
    tool: Tool,
    selection: Selection,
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

    // 1) Top HUD bar
    draw_top_bar(r, world, modal, mouse, buttons, rects, &mut ui_hover);

    // 2) Bottom Build Bar
    draw_bottom_bar(r, category, tool, mouse, buttons, rects, &mut ui_hover);

    // 3) Right Inspector Panel (when no modal covers it)
    if selection != Selection::None && modal == UiModal::None {
        draw_inspector(r, world, tool, selection, mouse, buttons, rects, &mut ui_hover);
    }

    // 4) Bottom-left Activity Log
    draw_activity_log(r, world, h);

    // 5) Active Hazard / Pause / Tool Banners (below top bar)
    let blocking = matches!(modal, UiModal::NewGameConfig | UiModal::QuitConfirm);
    if !blocking {
        let mut banner_y = TOP_BAR_H + 8;

        // Disaster / Intruder alert strip
        if let Some((alert_txt, alert_col)) = active_alert_banner(world) {
            let bw = (r.measure_text(&alert_txt, 12) + 26).min(w - 24);
            let rect = Rect::new((w - bw) / 2, banner_y, bw, 24);
            r.fill_rect_alpha(rect, Color::rgb(46, 16, 16), 0.94);
            r.stroke_rect(rect, alert_col);
            r.draw_text_centered(rect, &alert_txt, 12, alert_col);
            banner_y += 28;
        }

        // PAUSED banner
        if world.paused {
            let bw = 356;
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
            let hover = HoverInfo {
                title: "Simulation Paused".to_string(),
                title_color: pal::WARN,
                lines: vec![
                    ("Queue buildings or interior components safely.".to_string(), pal::UI_TEXT),
                    (
                        "Click here, click open ground, or press P / Pause to resume.".to_string(),
                        pal::UI_MUTED,
                    ),
                ],
            };
            if hovered {
                ui_hover = Some(hover.clone());
            }
            buttons.push(UiButton {
                rect,
                action: UiAction::TogglePause,
                hover: Some(hover),
            });
            rects.push(rect);
            banner_y += 30;
        }

        // Active placement / demolish tool badge
        if tool != Tool::Select {
            let label = match tool {
                Tool::PlaceBuilding(k) => {
                    format!(
                        "Placing: {}  [Left-Click: Place | Right-Click/Esc: Cancel]",
                        k.name()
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

    // 6) Transient flash notification above build bar
    if let Some((msg, col)) = flash {
        let tw = (r.measure_text(msg, 13) + 22).min(w - 24);
        let rect = Rect::new((w - tw) / 2, h - BOTTOM_BAR_H - 32, tw, 24);
        r.fill_rect_alpha(rect, pal::UI_BG, 0.94);
        r.stroke_rect(rect, col);
        r.draw_text_centered(rect, msg, 13, col);
    }

    // 7) Modals (rendered last so their buttons take priority on click)
    match modal {
        UiModal::Recruitment => {
            draw_recruitment_modal(r, world, mouse, buttons, rects, &mut ui_hover);
        }
        UiModal::NewGameConfig => {
            ui_hover = None;
            draw_config_modal(r, draft_config, mouse, buttons, rects, &mut ui_hover);
        }
        UiModal::QuitConfirm => {
            ui_hover = None;
            draw_quit_modal(r, mouse, buttons, rects, &mut ui_hover);
        }
        UiModal::None => {}
    }

    ui_hover
}

fn active_alert_banner(world: &World) -> Option<(String, Color)> {
    if world.stats.hostile_count > 0 {
        return Some((
            format!(
                "SECURITY ALERT: {} Armed Intruder(s) detected! Guards engaging!",
                world.stats.hostile_count
            ),
            pal::DANGER,
        ));
    }
    if let Some(m) = world.meteors.iter().find(|m| m.detected) {
        return Some((
            format!(
                "METEOR INBOUND ({}, {}) — Impact in {:.0}s! Airlocks set to Human Priority!",
                m.target.x, m.target.y, m.time_to_impact
            ),
            pal::DANGER,
        ));
    }
    match world.env.storm_phase {
        StormPhase::Warning {
            kind, time_left, ..
        } => Some((
            format!(
                "ALERT: {} in {:.0}s — Evacuating outdoors (Humans before Bots at Airlocks)",
                kind.name(),
                time_left
            ),
            pal::WARN,
        )),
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

fn draw_top_bar(
    r: &mut Renderer,
    world: &World,
    modal: UiModal,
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

    r.draw_text(8, 7, "asciiBase", 14, pal::UI_ACCENT);

    let s = &world.stats;
    let solar_pct = (world.env.effective_solar_factor(&world.config) * 100.0).round();
    let wind_pct = (world.env.effective_wind_factor() * 100.0).round();
    let mut x = 86;

    // Power pill
    let p_net = s.power_gen - s.power_use;
    let p_col = if p_net >= 0.0 {
        pal::GOOD
    } else if s.power_stored > 10.0 {
        pal::WARN
    } else {
        pal::DANGER
    };
    let p_txt = format!("⚡{:+.0}", p_net);
    let p_rect = draw_stat_pill(r, x, 5, &p_txt, p_col, mouse);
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
                    format!("Solar Efficiency: {:.0}%  |  Wind Output: {:.0}%", solar_pct, wind_pct),
                    pal::UI_ACCENT,
                ),
                (
                    format!("Stored in Collectors: {:.0} / {:.0}", s.power_stored, s.power_cap),
                    pal::WARN,
                ),
            ],
        });
    }
    x += p_rect.w + 4;

    // Battery pill
    if s.power_cap > 0.0 {
        let pct = (s.power_stored / s.power_cap * 100.0).round();
        let b_col = if pct > 35.0 { pal::WARN } else { pal::DANGER };
        let b_txt = format!("■{:.0}%", pct);
        let b_rect = draw_stat_pill(r, x, 5, &b_txt, b_col, mouse);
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
                        "Sustains the base through nights, eclipses, and captures Lightning Rod surges."
                            .to_string(),
                        pal::UI_MUTED,
                    ),
                ],
            });
        }
        x += b_rect.w + 4;
    }

    // Water pill
    let w_net = s.water_gen - s.water_use;
    let w_col = if w_net >= 0.0 {
        Color::rgb(82, 204, 250)
    } else {
        pal::DANGER
    };
    let w_txt = format!("≈{:+.0}", w_net);
    let w_rect = draw_stat_pill(r, x, 5, &w_txt, w_col, mouse);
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
                    "Needed by O2 Generators, Bio-Domes, Canteens, and Labs.".to_string(),
                    pal::UI_MUTED,
                ),
            ],
        });
    }
    x += w_rect.w + 4;

    // Oxygen pill
    let o_col = if s.oxygen_cap >= s.oxygen_use && s.oxygen_cap > 0.0 {
        Color::rgb(112, 232, 246)
    } else {
        pal::DANGER
    };
    let o_txt = format!("Θ{:.0}/{:.0}", s.oxygen_use, s.oxygen_cap);
    let o_rect = draw_stat_pill(r, x, 5, &o_txt, o_col, mouse);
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
                    "Connect domes via corridors or shared walls to an O2 Generator.".to_string(),
                    pal::UI_MUTED,
                ),
            ],
        });
    }
    x += o_rect.w + 4;

    // Day/Weather/Solar/Wind pill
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
        let storm_desc = match world.env.storm_phase {
            StormPhase::Clear => "Weather: Clear".to_string(),
            StormPhase::Warning {
                kind, time_left, ..
            } => format!("Approaching: {} ({:.0}s)", kind.name(), time_left),
            StormPhase::Active {
                kind, time_left, ..
            } => format!("Active: {} ({:.0}s left)", kind.name(), time_left),
        };
        *ui_hover = Some(HoverInfo {
            title: format!("Day {} — {}", world.env.day_count, time_lbl),
            title_color: env_col,
            lines: vec![
                (storm_desc, pal::UI_TEXT),
                (
                    format!(
                        "Live Solar: {:.0}% (Base {}%)  |  Live Wind: {:.0}% (Base {}%)",
                        solar_pct, world.config.solar_level, wind_pct, world.config.wind_level
                    ),
                    pal::UI_ACCENT,
                ),
                (
                    format!(
                        "Map: {}  |  Danger: {}",
                        world.config.map_size.name(),
                        world.config.danger_level.name()
                    ),
                    pal::UI_MUTED,
                ),
            ],
        });
    }
    x += env_rect.w + 4;

    // Crew & Bots pill
    let c_txt = if s.hostile_count > 0 {
        format!("☺{} Ω{} ☻{}", s.colonist_count, s.bot_count, s.hostile_count)
    } else {
        format!("☺{} Ω{}", s.colonist_count, s.bot_count)
    };
    let c_col = if s.hostile_count > 0 {
        pal::DANGER
    } else {
        pal::UI_TEXT
    };
    let c_rect = draw_stat_pill(r, x, 5, &c_txt, c_col, mouse);
    if c_rect.contains(mouse.0, mouse.1) {
        let mut counts = [0usize; 5];
        for a in &world.agents {
            if !a.hostile {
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
                (
                    "Click 'Policy' to configure settler hiring and idle Bot airlock range."
                        .to_string(),
                    pal::UI_MUTED,
                ),
            ],
        });
    }

    // Right side of Row 1: Speed, Pause, Policy, Load, Save, New
    let mut rx = w - 8;
    for &(spd, lbl) in &[(4u8, "4x"), (2u8, "2x"), (1u8, "1x")] {
        let bw = 28;
        rx -= bw;
        let rect = Rect::new(rx, 4, bw, 22);
        let active = !world.paused && (world.sim_speed - spd as f32).abs() < 0.1;
        draw_button(
            r,
            rect,
            lbl,
            11,
            active,
            pal::UI_TEXT,
            mouse,
            UiAction::SetSpeed(spd),
            Some(HoverInfo {
                title: format!("Speed {}", lbl),
                title_color: pal::UI_ACCENT,
                lines: vec![("Hotkeys 1, 2, 3 also adjust speed.".to_string(), pal::UI_MUTED)],
            }),
            buttons,
            ui_hover,
        );
        rx -= 3;
    }

    rx -= 34;
    let pause_rect = Rect::new(rx, 4, 34, 22);
    draw_button(
        r,
        pause_rect,
        if world.paused { "▶" } else { "❚❚" },
        11,
        world.paused,
        if world.paused { pal::WARN } else { pal::UI_TEXT },
        mouse,
        UiAction::TogglePause,
        Some(HoverInfo {
            title: if world.paused {
                "Resume Simulation"
            } else {
                "Pause Simulation"
            }
            .to_string(),
            title_color: pal::WARN,
            lines: vec![("Hotkey: P or <Pause>.".to_string(), pal::UI_MUTED)],
        }),
        buttons,
        ui_hover,
    );
    rx -= 6;

    // Colony Policy (Recruitment + Bot Safety Range) button
    rx -= 52;
    draw_button(
        r,
        Rect::new(rx, 4, 52, 22),
        "Policy",
        11,
        modal == UiModal::Recruitment,
        pal::GOOD,
        mouse,
        UiAction::ToggleRecruitPanel,
        Some(HoverInfo {
            title: "Colony Policy (Hiring & Bots)".to_string(),
            title_color: pal::GOOD,
            lines: vec![
                (
                    "Set which colonist roles can arrive via Landing Pads.".to_string(),
                    pal::UI_TEXT,
                ),
                (
                    format!(
                        "Configure outdoor Idle Bot Airlock Range (currently {} tiles).",
                        world.recruitment.bot_airlock_range
                    ),
                    pal::UI_ACCENT,
                ),
            ],
        }),
        buttons,
        ui_hover,
    );
    rx -= 4;

    // Load button
    rx -= 44;
    draw_button(
        r,
        Rect::new(rx, 4, 44, 22),
        "Load",
        11,
        false,
        pal::UI_TEXT,
        mouse,
        UiAction::LoadGame,
        Some(HoverInfo {
            title: "Load Colony".to_string(),
            title_color: pal::UI_ACCENT,
            lines: vec![("Reloads asciiBase_save.json.".to_string(), pal::UI_TEXT)],
        }),
        buttons,
        ui_hover,
    );
    rx -= 4;

    // Save button
    rx -= 44;
    draw_button(
        r,
        Rect::new(rx, 4, 44, 22),
        "Save",
        11,
        false,
        pal::UI_ACCENT,
        mouse,
        UiAction::SaveGame,
        Some(HoverInfo {
            title: "Save Colony".to_string(),
            title_color: pal::UI_ACCENT,
            lines: vec![(
                "Saves to asciiBase_save.json (also auto-saves on exit).".to_string(),
                pal::UI_TEXT,
            )],
        }),
        buttons,
        ui_hover,
    );
    rx -= 4;

    // New / Config button
    rx -= 44;
    draw_button(
        r,
        Rect::new(rx, 4, 44, 22),
        "New",
        11,
        modal == UiModal::NewGameConfig,
        pal::WARN,
        mouse,
        UiAction::OpenConfigMenu,
        Some(HoverInfo {
            title: "New Colony / Config Menu".to_string(),
            title_color: pal::WARN,
            lines: vec![(
                "Restart from a Fresh Landing or configure map size, crew, weather & hazards."
                    .to_string(),
                pal::UI_TEXT,
            )],
        }),
        buttons,
        ui_hover,
    );

    // Row 2: Resource stock ticker + Right-side Defense/Console indicators
    let mut res_x = 8;
    for kind in ResourceKind::ALL {
        let count = world.stats.resource_counts[kind.idx()];
        let label = format!("{}{}:{}", kind.glyph(), kind.short_name(), count);
        let tw = r.measure_text(&label, 11) + 8;
        let rect = Rect::new(res_x, 34, tw, 18);
        if rect.contains(mouse.0, mouse.1) {
            r.fill_rect(rect, pal::UI_HOVER);
            *ui_hover = Some(HoverInfo {
                title: format!("{} ({})", kind.name(), count),
                title_color: kind.color(),
                lines: vec![(kind.description().to_string(), pal::UI_TEXT)],
            });
        }
        let col = if count == 0 {
            kind.color().dim(0.45)
        } else {
            kind.color()
        };
        r.draw_text(res_x + 4, 37, &label, 11, col);
        res_x += tw + 1;
        if res_x > w - 180 {
            break;
        }
    }

    // Compact Control/Defense status badges on right of Row 2
    let badges = [
        ("✦Las", s.laser_count > 0, "Anti-Meteor Laser Defense"),
        ("◎Scp", s.telescope_count > 0 && s.telescope_manned, "Telescope + Console"),
        ("♫Rad", s.radio_manned, "Manned Radio Console"),
        ("§Sec", s.security_manned, "Manned Security Console"),
    ];
    let mut bx = w - 8;
    for (lbl, active, desc) in badges {
        let tw = r.measure_text(lbl, 10) + 8;
        bx -= tw;
        if bx < res_x + 8 {
            break;
        }
        let rect = Rect::new(bx, 34, tw, 18);
        let col = if active { pal::GOOD } else { pal::UI_MUTED.dim(0.55) };
        r.fill_rect(rect, pal::UI_PANEL);
        r.stroke_rect(rect, if active { pal::GOOD } else { pal::UI_BORDER });
        r.draw_text_centered(rect, lbl, 10, col);
        if rect.contains(mouse.0, mouse.1) {
            *ui_hover = Some(HoverInfo {
                title: desc.to_string(),
                title_color: col,
                lines: vec![(
                    if active {
                        "Status: ONLINE & ACTIVE".to_string()
                    } else {
                        "Status: Offline / Unmanned (Build Control Center + Console)".to_string()
                    },
                    pal::UI_TEXT,
                )],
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
    let tw = r.measure_text(text, 11) + 12;
    let rect = Rect::new(x, y, tw, 20);
    let bg = if rect.contains(mouse.0, mouse.1) {
        pal::UI_HOVER
    } else {
        pal::UI_PANEL
    };
    r.fill_rect(rect, bg);
    r.stroke_rect(rect, pal::UI_BORDER);
    r.draw_text_centered(rect, text, 11, color);
    rect
}

fn draw_bottom_bar(
    r: &mut Renderer,
    category: BuildCategory,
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

    // Row 1: Category tabs + Demolish + Cancel
    let mut tx = 10;
    for cat in BuildCategory::ALL {
        let rect = Rect::new(tx, y0 + 5, 84, 22);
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
        tx += 90;
    }

    tx += 10;
    let demo_rect = Rect::new(tx, y0 + 5, 92, 22);
    draw_button(
        r,
        demo_rect,
        "× Demolish",
        12,
        tool == Tool::Demolish,
        pal::DANGER,
        mouse,
        UiAction::SelectDemolish,
        Some(HoverInfo {
            title: "Demolish / Salvage Tool".to_string(),
            title_color: pal::DANGER,
            lines: vec![
                ("Click any building, blueprint, or component to remove it.".to_string(), pal::UI_TEXT),
                ("Demolishing the Colony Lander salvages 4 Metal & 4 Bioplastic.".to_string(), pal::GOOD),
            ],
        }),
        buttons,
        ui_hover,
    );
    tx += 98;

    if tool != Tool::Select {
        draw_button(
            r,
            Rect::new(tx, y0 + 5, 76, 22),
            "Cancel",
            12,
            false,
            pal::WARN,
            mouse,
            UiAction::CancelTool,
            None,
            buttons,
            ui_hover,
        );
        tx += 82;
    }

    let hint = "Scroll: Zoom | Right-Drag: Pan | P: Pause | F11: Fullscreen | Esc: Quit";
    let hw = r.measure_text(hint, 11);
    if w - hw - 12 > tx + 10 {
        r.draw_text(w - hw - 12, y0 + 10, hint, 11, pal::UI_MUTED);
    }

    // Row 2: Buildings in active category (auto-sized so all 9 Exterior structures fit cleanly)
    let kinds: Vec<BuildingKind> = BuildingKind::BUILDABLE
        .iter()
        .copied()
        .filter(|k| k.category() == category)
        .collect();

    let count = kinds.len().max(1) as i32;
    let gap = 5;
    let avail = (w - 20 - gap * (count - 1)).max(200);
    let btn_w = (avail / count).clamp(84, 118);

    let mut bx = 10;
    for kind in kinds {
        let rect = Rect::new(bx, y0 + 32, btn_w, 38);
        let active = tool == Tool::PlaceBuilding(kind);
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
            kind.accent_color()
        } else {
            pal::UI_BORDER
        };
        r.fill_rect(rect, bg);
        r.stroke_rect(rect, border);

        r.draw_glyph_centered(rect.x + 13, rect.y + 19, kind.icon_glyph(), 15, kind.accent_color());
        r.draw_text(rect.x + 25, rect.y + 5, kind.short_name(), 11, pal::UI_TEXT);
        let cost_str = format_cost_short(kind.cost());
        r.draw_text(rect.x + 25, rect.y + 21, &cost_str, 10, pal::UI_MUTED);

        let hover = building_tool_hover(kind);
        if hovered {
            *ui_hover = Some(hover.clone());
        }
        buttons.push(UiButton {
            rect,
            action: UiAction::SelectBuildTool(kind),
            hover: Some(hover),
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
    mouse: (i32, i32),
    buttons: &mut Vec<UiButton>,
    rects: &mut Vec<Rect>,
    ui_hover: &mut Option<HoverInfo>,
) {
    let w = r.width();
    let h = r.height();
    let panel_x = w - INSPECTOR_W - 8;
    let panel_y = TOP_BAR_H + 8;
    let max_h = (h - TOP_BAR_H - BOTTOM_BAR_H - 16).max(200);
    let panel_h = max_h.min(485);
    let panel = Rect::new(panel_x, panel_y, INSPECTOR_W, panel_h);

    r.fill_rect_alpha(panel, pal::UI_BG, 0.95);
    r.stroke_rect(panel, pal::UI_BORDER);
    rects.push(panel);

    let x = panel.x + 10;
    let inner_w = panel.w - 20;
    let mut y = panel.y + 10;

    match selection {
        Selection::Building(id) => {
            let Some(b) = world.building(id) else { return };
            let title = format!("{} {}", b.kind.icon_glyph(), b.kind.name());
            r.draw_text(x, y, &title, 15, b.kind.accent_color());
            y += 22;
            r.draw_hline(x, y, inner_w, pal::UI_BORDER);
            y += 8;

            if !b.built {
                let pct = (b.build_progress / b.kind.build_work() * 100.0).clamp(0.0, 100.0);
                r.draw_text(x, y, &format!("Blueprint ({:.0}% built)", pct), 12, pal::BLUEPRINT);
                y += 18;
                let missing = b.missing_materials();
                if missing.is_empty() {
                    r.draw_text(x, y, "Materials ready — awaiting Engineer/Bot", 11, pal::GOOD);
                } else {
                    r.draw_text(x, y, "Needs delivery:", 11, pal::WARN);
                    y += 16;
                    for (res, cnt) in missing {
                        r.draw_text(
                            x + 8,
                            y,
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
                } else if b.is_operational() {
                    ("Operational", pal::GOOD)
                } else {
                    ("Offline (Check Power/Water/Repair)", pal::DANGER)
                };
                r.draw_text(x, y, &format!("Status: {}", status.0), 12, status.1);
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
                let wind_f = world.env.effective_wind_factor();
                let pd = sim::effective_building_power(b.kind, solar_f, wind_f);
                if b.kind.power_delta().abs() > 0.01 {
                    let pcol = if pd > 0.0 {
                        pal::GOOD
                    } else if b.powered {
                        pal::UI_TEXT
                    } else {
                        pal::DANGER
                    };
                    let lbl = if matches!(b.kind, BuildingKind::SolarPanel | BuildingKind::WindTurbine)
                    {
                        format!("Power: {:+.1} (Base {:+.0})", pd, b.kind.power_delta())
                    } else {
                        format!("Power: {:+.1}", pd)
                    };
                    r.draw_text(x, y, &lbl, 11, pcol);
                    y += 15;
                }
                let wd = b.kind.water_delta();
                if wd.abs() > 0.01 {
                    let wcol = if wd > 0.0 {
                        Color::rgb(82, 204, 250)
                    } else if b.watered {
                        pal::UI_TEXT
                    } else {
                        pal::DANGER
                    };
                    r.draw_text(x, y, &format!("Water: {:+.1}", wd), 11, wcol);
                    y += 15;
                }
                if b.kind.is_interior() || b.kind == BuildingKind::ColonyShip {
                    let (otxt, ocol) = if b.pressurized {
                        ("Pressurized (Breathable O2)", pal::GOOD)
                    } else {
                        ("DEPRESSURIZED — No O2!", pal::DANGER)
                    };
                    r.draw_text(x, y, otxt, 11, ocol);
                    y += 16;
                }

                if b.kind == BuildingKind::ColonyShip {
                    r.draw_text(x, y, "Emergency shelter & O2 cabin.", 11, pal::UI_MUTED);
                    y += 15;
                    r.draw_text(
                        x,
                        y,
                        "Salvage later for +4 Metal & +4 Bioplastic.",
                        11,
                        pal::WARN,
                    );
                } else if b.kind == BuildingKind::LightningRod {
                    r.draw_text(x, y, "Shields radius 14 from lightning bolts.", 11, pal::UI_ACCENT);
                    y += 15;
                    r.draw_text(
                        x,
                        y,
                        "Harvests +140 Power per bolt into Collectors.",
                        11,
                        pal::GOOD,
                    );
                } else if b.kind == BuildingKind::Laser {
                    let ready = if b.laser_cooldown <= 0.1 {
                        "Ready to intercept detected meteors"
                    } else {
                        "Recharging capacitor..."
                    };
                    r.draw_text(x, y, ready, 11, pal::UI_ACCENT);
                }

                let allowed = b.kind.allowed_components();
                if !allowed.is_empty() {
                    y += 4;
                    r.draw_hline(x, y, inner_w, pal::UI_BORDER);
                    y += 8;
                    r.draw_text(x, y, "Build Inside Dome:", 12, pal::UI_ACCENT);
                    y += 18;
                    for &ck in allowed {
                        if y + 30 > panel.y + panel.h - 40 {
                            break;
                        }
                        let rect = Rect::new(x, y, inner_w, 26);
                        let active = tool == Tool::PlaceComponent(ck);
                        let lbl =
                            format!("{} {} ({})", ck.glyph(), ck.name(), format_cost_short(ck.cost()));
                        let hover = component_tool_hover(ck);
                        draw_button(
                            r,
                            rect,
                            &lbl,
                            11,
                            active,
                            ck.color(),
                            mouse,
                            UiAction::SelectComponentTool(ck),
                            Some(hover),
                            buttons,
                            ui_hover,
                        );
                        y += 30;
                    }
                }
            }

            let btn_y = panel.y + panel.h - 32;
            let half = (inner_w - 6) / 2;
            if b.built {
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
            r.draw_text(
                x,
                y,
                &format!("{} {}", c.kind.glyph(), c.kind.name()),
                15,
                c.kind.color(),
            );
            y += 22;
            r.draw_hline(x, y, inner_w, pal::UI_BORDER);
            y += 8;

            if !c.built {
                let pct = (c.build_progress / c.kind.build_work() * 100.0).clamp(0.0, 100.0);
                r.draw_text(x, y, &format!("Blueprint ({:.0}% built)", pct), 12, pal::BLUEPRINT);
                y += 18;
                for (res, cnt) in c.missing_materials() {
                    r.draw_text(
                        x + 6,
                        y,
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
                r.draw_text(
                    x,
                    y,
                    if host_ok {
                        "Status: Active"
                    } else {
                        "Status: Host Dome Offline"
                    },
                    12,
                    if host_ok { pal::GOOD } else { pal::DANGER },
                );
                y += 18;

                if c.kind.is_control_console() {
                    let manned = c
                        .occupied_by
                        .and_then(|aid| world.agent(aid))
                        .map(|a| a.pos == c.pos)
                        .unwrap_or(false);
                    r.draw_text(
                        x,
                        y,
                        if manned {
                            "Station: MANNED (Active)"
                        } else {
                            "Station: Unmanned (Waiting for operator)"
                        },
                        11,
                        if manned { pal::GOOD } else { pal::WARN },
                    );
                    y += 18;
                } else if c.kind == ComponentKind::Armory {
                    let guns_here = world
                        .items
                        .iter()
                        .filter(|i| {
                            i.kind == ResourceKind::Gun && i.pos == c.pos && i.carried_by.is_none()
                        })
                        .count();
                    r.draw_text(
                        x,
                        y,
                        &format!("Stored Laser Pistols: {}", guns_here),
                        11,
                        ResourceKind::Gun.color(),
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
                    r.draw_text(x, y, loaded, 11, pal::UI_TEXT);
                    y += 16;
                } else if !c.kind.inputs().is_empty() {
                    let loaded_str = if c.loaded_inputs.is_empty() {
                        "None".to_string()
                    } else {
                        c.loaded_inputs
                            .iter()
                            .map(|k| k.short_name())
                            .collect::<Vec<_>>()
                            .join(", ")
                    };
                    r.draw_text(x, y, &format!("Loaded: {}", loaded_str), 11, pal::UI_TEXT);
                    y += 16;
                }

                if let Some(out) = c.kind.output() {
                    r.draw_text(
                        x,
                        y,
                        &format!("Produces: {} {}", out.glyph(), out.name()),
                        11,
                        out.color(),
                    );
                    y += 16;
                }

                if let Some(role) = c.kind.operator_role() {
                    r.draw_text(x, y, &format!("Operator: {}", role.name()), 11, role.color());
                    y += 16;
                }

                if c.kind == ComponentKind::BotWorkbench {
                    y += 6;
                    r.draw_text(
                        x,
                        y,
                        &format!("Target Bot: {}", c.bot_recipe.name()),
                        12,
                        c.bot_recipe.color(),
                    );
                    y += 20;
                    draw_button(
                        r,
                        Rect::new(x, y, inner_w, 26),
                        "Cycle Bot (Work/Carry/Build/Drill)",
                        11,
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
            let title_col = if exposed_hostile {
                pal::DANGER
            } else {
                a.kind.color()
            };
            let role_lbl = if exposed_hostile {
                "ARMED INTRUDER"
            } else {
                a.kind.role_name()
            };
            r.draw_text(
                x,
                y,
                &format!("{} {} ({})", a.kind.glyph(), a.name, role_lbl),
                14,
                title_col,
            );
            y += 22;
            r.draw_hline(x, y, inner_w, pal::UI_BORDER);
            y += 8;

            r.draw_text(x, y, &format!("Task: {}", a.status_text), 11, pal::UI_ACCENT);
            y += 16;
            if a.kind.is_human() {
                let loc = if a.in_suit {
                    "Surface (EVA Suit)"
                } else {
                    "Inside Base"
                };
                let arm = if a.armed && !a.disguised {
                    " | Armed ⌐"
                } else {
                    ""
                };
                r.draw_text(x, y, &format!("{}{}", loc, arm), 11, pal::UI_MUTED);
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
                r.draw_text(x, y, "Autonomous Unit (Yields Airlocks to Humans)", 10, pal::UI_MUTED);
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

                // Live Bot Safety Tether setting directly accessible when selecting any Bot
                r.draw_hline(x, y, inner_w, pal::UI_BORDER);
                y += 8;
                r.draw_text(x, y, "Idle Outdoor Airlock Range:", 11, pal::UI_ACCENT);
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
                r.draw_text(x, y, "Applies to all idle bots outdoors.", 10, pal::UI_MUTED);
                y += 18;
            }

            if let Some(iid) = a.carrying {
                if let Some(it) = world.item(iid) {
                    r.draw_text(
                        x,
                        y,
                        &format!("Carrying: {} {}", it.kind.glyph(), it.kind.name()),
                        11,
                        it.kind.color(),
                    );
                }
            }
        }
        Selection::None => {}
    }
}

fn draw_quit_modal(
    r: &mut Renderer,
    mouse: (i32, i32),
    buttons: &mut Vec<UiButton>,
    rects: &mut Vec<Rect>,
    ui_hover: &mut Option<HoverInfo>,
) {
    let sw = r.width();
    let sh = r.height();
    r.fill_rect_alpha(Rect::new(0, 0, sw, sh), Color::rgb(6, 8, 12), 0.72);

    let pw = 440;
    let ph = 158;
    let px = (sw - pw) / 2;
    let py = (sh - ph) / 2;
    let panel = Rect::new(px, py, pw, ph);
    r.fill_rect(panel, pal::UI_BG);
    r.stroke_rect(panel, pal::WARN);
    rects.push(panel);

    let x = px + 16;
    let inner_w = pw - 32;

    r.draw_text(x, py + 14, "Quit asciiBase?", 16, pal::WARN);
    draw_button(
        r,
        Rect::new(px + pw - 36, py + 10, 24, 22),
        "×",
        13,
        false,
        pal::UI_TEXT,
        mouse,
        UiAction::CloseModal,
        None,
        buttons,
        ui_hover,
    );
    r.draw_hline(x, py + 38, inner_w, pal::UI_BORDER);

    r.draw_text(
        x,
        py + 50,
        "Save your colony to asciiBase_save.json before exiting?",
        12,
        pal::UI_TEXT,
    );
    r.draw_text(
        x,
        py + 70,
        "Press Esc or click Cancel to return to your colony.",
        11,
        pal::UI_MUTED,
    );

    let btn_y = py + ph - 44;
    let gap = 8;
    let btn_w = (inner_w - gap * 2) / 3;

    draw_button(
        r,
        Rect::new(x, btn_y, btn_w, 30),
        "Save & Quit",
        12,
        true,
        pal::GOOD,
        mouse,
        UiAction::ConfirmSaveAndQuit,
        None,
        buttons,
        ui_hover,
    );
    draw_button(
        r,
        Rect::new(x + btn_w + gap, btn_y, btn_w, 30),
        "Quit (No Save)",
        12,
        false,
        pal::DANGER,
        mouse,
        UiAction::ConfirmQuitNoSave,
        None,
        buttons,
        ui_hover,
    );
    draw_button(
        r,
        Rect::new(x + (btn_w + gap) * 2, btn_y, btn_w, 30),
        "Cancel",
        12,
        false,
        pal::UI_TEXT,
        mouse,
        UiAction::CloseModal,
        None,
        buttons,
        ui_hover,
    );
}

fn draw_recruitment_modal(
    r: &mut Renderer,
    world: &World,
    mouse: (i32, i32),
    buttons: &mut Vec<UiButton>,
    rects: &mut Vec<Rect>,
    ui_hover: &mut Option<HoverInfo>,
) {
    let pw = 404;
    let ph = 394;
    let px = (r.width() - pw) / 2;
    let py = TOP_BAR_H + 28;
    let panel = Rect::new(px, py, pw, ph);

    r.fill_rect_alpha(panel, pal::UI_BG, 0.97);
    r.stroke_rect(panel, pal::GOOD);
    rects.push(panel);

    let x = px + 14;
    let inner_w = pw - 28;
    let mut y = py + 12;

    r.draw_text(x, y, "Colony Policy (Recruitment & Bots)", 15, pal::GOOD);
    draw_button(
        r,
        Rect::new(px + pw - 34, py + 8, 24, 22),
        "×",
        13,
        false,
        pal::UI_TEXT,
        mouse,
        UiAction::CloseModal,
        None,
        buttons,
        ui_hover,
    );
    y += 24;
    r.draw_hline(x, y, inner_w, pal::UI_BORDER);
    y += 10;

    // Master Visitors Toggle
    r.draw_text(x, y + 4, "Landing Pad Visitors:", 12, pal::UI_TEXT);
    let allow = world.recruitment.allow_visitors;
    draw_button(
        r,
        Rect::new(px + pw - 134, y, 120, 24),
        if allow { "ALLOWED" } else { "BLOCKED" },
        11,
        allow,
        if allow { pal::GOOD } else { pal::DANGER },
        mouse,
        UiAction::ToggleAllowVisitors,
        None,
        buttons,
        ui_hover,
    );
    y += 32;

    // Max Population Cap
    r.draw_text(
        x,
        y + 4,
        &format!("Population Limit (Now {}):", world.stats.colonist_count),
        12,
        pal::UI_TEXT,
    );
    draw_stepper(
        r,
        px + pw - 134,
        y,
        120,
        &format!("{}", world.recruitment.max_colonists),
        pal::UI_ACCENT,
        mouse,
        UiAction::AdjustMaxColonists(-2),
        UiAction::AdjustMaxColonists(2),
        buttons,
        ui_hover,
    );
    y += 32;

    r.draw_hline(x, y, inner_w, pal::UI_BORDER);
    y += 8;
    r.draw_text(x, y, "Accepted Colonist Roles (0 = Reject):", 12, pal::UI_ACCENT);
    y += 22;

    let total_w = world.recruitment.total_weight();
    for (idx, role) in ColonistRole::ALL.iter().enumerate() {
        let cur_count = world
            .agents
            .iter()
            .filter(|a| !a.hostile && a.kind == AgentKind::Human(*role))
            .count();
        let wt = world.recruitment.role_weights[idx];
        let pct_str = if wt == 0 || total_w == 0 {
            "OFF".to_string()
        } else {
            format!("{} ({:.0}%)", wt, (wt as f32 / total_w as f32) * 100.0)
        };
        r.draw_text(
            x,
            y + 4,
            &format!("{} (Now: {})", role.name(), cur_count),
            12,
            role.color(),
        );
        draw_stepper(
            r,
            px + pw - 134,
            y,
            120,
            &pct_str,
            if wt == 0 { pal::UI_MUTED } else { role.color() },
            mouse,
            UiAction::AdjustRoleWeight(idx, -1),
            UiAction::AdjustRoleWeight(idx, 1),
            buttons,
            ui_hover,
        );
        y += 28;
    }

    // Bot Safety Policy Section
    y += 4;
    r.draw_hline(x, y, inner_w, pal::UI_BORDER);
    y += 10;
    r.draw_text(x, y + 4, "Idle Bot Airlock Range:", 12, pal::WARN);
    let rng = world.recruitment.bot_airlock_range;
    let rng_lbl = if rng == 0 {
        "Indoors (0)".to_string()
    } else {
        format!("{} tiles", rng)
    };
    draw_stepper(
        r,
        px + pw - 134,
        y,
        120,
        &rng_lbl,
        if rng == 0 { pal::GOOD } else { pal::WARN },
        mouse,
        UiAction::AdjustBotAirlockRange(-1),
        UiAction::AdjustBotAirlockRange(1),
        buttons,
        ui_hover,
    );
    y += 30;
    r.draw_text(
        x,
        y,
        "Idle bots indoors roam freely; outdoor idle bots stay within",
        10,
        pal::UI_MUTED,
    );
    r.draw_text(
        x,
        y + 13,
        "this range of an Airlock (0 = return inside the base when idle).",
        10,
        pal::UI_MUTED,
    );
}

fn draw_config_modal(
    r: &mut Renderer,
    cfg: &GameConfig,
    mouse: (i32, i32),
    buttons: &mut Vec<UiButton>,
    rects: &mut Vec<Rect>,
    ui_hover: &mut Option<HoverInfo>,
) {
    let sw = r.width();
    let sh = r.height();
    r.fill_rect_alpha(Rect::new(0, 0, sw, sh), Color::rgb(6, 8, 12), 0.76);

    let pw = 880.min(sw - 28);
    let ph = 600.min(sh - 28);
    let px = (sw - pw) / 2;
    let py = (sh - ph) / 2;
    let panel = Rect::new(px, py, pw, ph);
    r.fill_rect(panel, pal::UI_BG);
    r.stroke_rect(panel, pal::UI_ACCENT);
    rects.push(panel);

    let x0 = px + 16;
    let inner_w = pw - 32;
    let mut y = py + 12;

    r.draw_text(x0, y, "New Colony Mission Configuration", 16, pal::UI_ACCENT);
    draw_button(
        r,
        Rect::new(px + pw - 36, py + 10, 24, 22),
        "×",
        13,
        false,
        pal::UI_TEXT,
        mouse,
        UiAction::CloseModal,
        None,
        buttons,
        ui_hover,
    );
    y += 26;

    // Quick Planet Presets bar
    r.draw_text(x0, y + 4, "Quick Presets:", 11, pal::UI_MUTED);
    let presets = [
        ("Desert World", PlanetPreset::DesertWorld, Color::rgb(236, 174, 88)),
        ("Storm World", PlanetPreset::StormWorld, Color::rgb(112, 206, 255)),
        ("Gas Giant Moon", PlanetPreset::GasGiantMoon, Color::rgb(176, 146, 248)),
        ("Peaceful Sandbox", PlanetPreset::PeacefulSandbox, pal::GOOD),
    ];
    let mut pre_x = x0 + 96;
    for (lbl, preset, col) in presets {
        let bw = 136;
        draw_button(
            r,
            Rect::new(pre_x, y, bw, 22),
            lbl,
            11,
            false,
            col,
            mouse,
            UiAction::ApplyPlanetPreset(preset),
            None,
            buttons,
            ui_hover,
        );
        pre_x += bw + 8;
    }
    y += 30;
    r.draw_hline(x0, y, inner_w, pal::UI_BORDER);
    y += 10;

    let col_gap = 20;
    let col_w = (inner_w - col_gap) / 2;
    let lx = x0;
    let rx = x0 + col_w + col_gap;

    // ===================== LEFT COLUMN: Start, Map, Crew & Cargo =====================
    let mut ly = y;
    r.draw_text(lx, ly, "Colony Setup & Starting Crew", 13, pal::WARN);
    ly += 20;

    // Start Mode
    r.draw_text(lx, ly + 4, "Start Scenario:", 11, pal::UI_TEXT);
    draw_stepper(
        r,
        lx + col_w - 196,
        ly,
        196,
        cfg.start_mode.name(),
        pal::UI_ACCENT,
        mouse,
        UiAction::ConfigAction(ConfigEdit::ToggleStartMode),
        UiAction::ConfigAction(ConfigEdit::ToggleStartMode),
        buttons,
        ui_hover,
    );
    ly += 26;

    // Map Size
    r.draw_text(lx, ly + 4, "World Map Size:", 11, pal::UI_TEXT);
    draw_stepper(
        r,
        lx + col_w - 196,
        ly,
        196,
        cfg.map_size.name(),
        pal::GOOD,
        mouse,
        UiAction::ConfigAction(ConfigEdit::StepMapSize(-1)),
        UiAction::ConfigAction(ConfigEdit::StepMapSize(1)),
        buttons,
        ui_hover,
    );
    ly += 26;

    // Initial Crew + Starter Bots
    r.draw_text(lx, ly + 4, "Initial Crew:", 11, pal::UI_TEXT);
    draw_stepper(
        r,
        lx + 86,
        ly,
        96,
        &format!("{} Crew", cfg.initial_crew),
        pal::UI_TEXT,
        mouse,
        UiAction::ConfigAction(ConfigEdit::AdjustCrew(-1)),
        UiAction::ConfigAction(ConfigEdit::AdjustCrew(1)),
        buttons,
        ui_hover,
    );
    r.draw_text(lx + 198, ly + 4, "Bots:", 11, pal::UI_TEXT);
    draw_stepper(
        r,
        lx + col_w - 102,
        ly,
        102,
        &format!("{} Bots", cfg.starter_bots),
        pal::UI_ACCENT,
        mouse,
        UiAction::ConfigAction(ConfigEdit::AdjustStarterBots(-1)),
        UiAction::ConfigAction(ConfigEdit::AdjustStarterBots(1)),
        buttons,
        ui_hover,
    );
    ly += 30;

    // Crew Role Percentages
    let counts = cfg.crew_pct.compute_counts(cfg.initial_crew);
    let pct_sum = cfg.crew_pct.total();
    r.draw_text(
        lx,
        ly,
        &format!("Crew Role Weights (Sum {}% -> exact headcount):", pct_sum),
        11,
        pal::UI_MUTED,
    );
    ly += 17;

    let role_pcts = [
        cfg.crew_pct.worker,
        cfg.crew_pct.biologist,
        cfg.crew_pct.engineer,
        cfg.crew_pct.medic,
        cfg.crew_pct.guard,
    ];
    for (i, role) in ColonistRole::ALL.iter().enumerate() {
        r.draw_text(
            lx + 4,
            ly + 4,
            &format!("{}  ->  {}", role.name(), counts[i]),
            11,
            role.color(),
        );
        draw_stepper(
            r,
            lx + col_w - 148,
            ly,
            148,
            &format!("{}%", role_pcts[i]),
            role.color(),
            mouse,
            UiAction::ConfigAction(ConfigEdit::AdjustRolePct(i, -5)),
            UiAction::ConfigAction(ConfigEdit::AdjustRolePct(i, 5)),
            buttons,
            ui_hover,
        );
        ly += 24;
    }
    ly += 8;

    // Initial Ship Resources (2x3 sub-grid)
    r.draw_text(lx, ly, "Initial Ship Cargo Resources:", 11, pal::WARN);
    ly += 18;
    let res_items = [
        (0usize, "Metal", cfg.resources.metal, ResourceKind::Metal.color()),
        (1, "Bioplastic", cfg.resources.bioplastic, ResourceKind::Bioplastic.color()),
        (2, "Meals", cfg.resources.meals, ResourceKind::Meal.color()),
        (3, "Spares", cfg.resources.spares, ResourceKind::Spares.color()),
        (4, "Med Supp.", cfg.resources.med_supplies, ResourceKind::MedicalSupplies.color()),
        (5, "Semicond.", cfg.resources.semiconductors, ResourceKind::Semiconductors.color()),
    ];
    let sub_w = (col_w - 10) / 2;
    for (slot, (idx, name, val, col)) in res_items.iter().enumerate() {
        let sx = lx + (slot as i32 % 2) * (sub_w + 10);
        let sy = ly + (slot as i32 / 2) * 26;
        r.draw_text(sx, sy + 4, name, 11, *col);
        draw_stepper(
            r,
            sx + sub_w - 92,
            sy,
            92,
            &format!("{}", val),
            *col,
            mouse,
            UiAction::ConfigAction(ConfigEdit::AdjustRes(*idx, -1)),
            UiAction::ConfigAction(ConfigEdit::AdjustRes(*idx, 1)),
            buttons,
            ui_hover,
        );
    }

    // ===================== RIGHT COLUMN: Environment, Visitors & Hazards =====================
    let mut ry = y;
    r.draw_text(rx, ry, "Planet Environment, Power & Hazards", 13, pal::WARN);
    ry += 20;

    let ctrl_w = 186;
    let ctrl_x = rx + col_w - ctrl_w;

    r.draw_text(rx, ry + 4, "Visitor Frequency:", 11, pal::UI_TEXT);
    draw_stepper(
        r,
        ctrl_x,
        ry,
        ctrl_w,
        cfg.visitor_rate.name(),
        pal::GOOD,
        mouse,
        UiAction::ConfigAction(ConfigEdit::StepVisitorRate(-1)),
        UiAction::ConfigAction(ConfigEdit::StepVisitorRate(1)),
        buttons,
        ui_hover,
    );
    ry += 28;

    r.draw_text(rx, ry + 4, "Bad Visitor (Intruder) Risk:", 11, pal::UI_TEXT);
    draw_stepper(
        r,
        ctrl_x,
        ry,
        ctrl_w,
        cfg.intruder_risk.name(),
        pal::DANGER,
        mouse,
        UiAction::ConfigAction(ConfigEdit::StepIntruderRisk(-1)),
        UiAction::ConfigAction(ConfigEdit::StepIntruderRisk(1)),
        buttons,
        ui_hover,
    );
    ry += 28;

    r.draw_text(rx, ry + 4, "Planet Danger (Meteors/Storms):", 11, pal::UI_TEXT);
    draw_stepper(
        r,
        ctrl_x,
        ry,
        ctrl_w,
        cfg.danger_level.name(),
        pal::WARN,
        mouse,
        UiAction::ConfigAction(ConfigEdit::StepDanger(-1)),
        UiAction::ConfigAction(ConfigEdit::StepDanger(1)),
        buttons,
        ui_hover,
    );
    ry += 28;

    r.draw_text(rx, ry + 4, "Day / Night Cycle:", 11, pal::UI_TEXT);
    draw_button(
        r,
        Rect::new(ctrl_x, ry, ctrl_w, 22),
        if cfg.day_night_enabled {
            "ENABLED (Night = 0 Solar)"
        } else {
            "DISABLED (Always Day)"
        },
        11,
        cfg.day_night_enabled,
        if cfg.day_night_enabled {
            pal::UI_ACCENT
        } else {
            pal::UI_MUTED
        },
        mouse,
        UiAction::ConfigAction(ConfigEdit::ToggleDayNight),
        None,
        buttons,
        ui_hover,
    );
    ry += 28;

    r.draw_text(rx, ry + 4, "Dust & Electric Storms:", 11, pal::UI_TEXT);
    draw_button(
        r,
        Rect::new(ctrl_x, ry, ctrl_w, 22),
        if cfg.storms_enabled {
            "ENABLED (+Wind / Lightning)"
        } else {
            "DISABLED"
        },
        11,
        cfg.storms_enabled,
        if cfg.storms_enabled {
            pal::WARN
        } else {
            pal::UI_MUTED
        },
        mouse,
        UiAction::ConfigAction(ConfigEdit::ToggleStorms),
        None,
        buttons,
        ui_hover,
    );
    ry += 32;

    r.draw_hline(rx, ry, col_w, pal::UI_BORDER);
    ry += 10;

    r.draw_text(rx, ry + 4, "Solar Energy Intensity:", 11, pal::UI_TEXT);
    draw_stepper(
        r,
        ctrl_x,
        ry,
        ctrl_w,
        &format!("{}%", cfg.solar_level),
        Color::rgb(248, 212, 92),
        mouse,
        UiAction::ConfigAction(ConfigEdit::AdjustSolar(-25)),
        UiAction::ConfigAction(ConfigEdit::AdjustSolar(25)),
        buttons,
        ui_hover,
    );
    ry += 28;

    r.draw_text(rx, ry + 4, "Base Wind Strength:", 11, pal::UI_TEXT);
    draw_stepper(
        r,
        ctrl_x,
        ry,
        ctrl_w,
        &format!("{}%", cfg.wind_level),
        Color::rgb(138, 222, 248),
        mouse,
        UiAction::ConfigAction(ConfigEdit::AdjustWind(-25)),
        UiAction::ConfigAction(ConfigEdit::AdjustWind(25)),
        buttons,
        ui_hover,
    );
    ry += 28;

    r.draw_text(rx, ry + 4, "Wind Variability:", 11, pal::UI_TEXT);
    draw_stepper(
        r,
        ctrl_x,
        ry,
        ctrl_w,
        cfg.wind_variability.name(),
        Color::rgb(138, 222, 248),
        mouse,
        UiAction::ConfigAction(ConfigEdit::StepWindVar(-1)),
        UiAction::ConfigAction(ConfigEdit::StepWindVar(1)),
        buttons,
        ui_hover,
    );
    ry += 28;

    r.draw_text(rx, ry + 4, "Gas Giant Eclipses:", 11, pal::UI_TEXT);
    draw_stepper(
        r,
        ctrl_x,
        ry,
        ctrl_w,
        cfg.eclipse_level.name(),
        Color::rgb(184, 152, 248),
        mouse,
        UiAction::ConfigAction(ConfigEdit::StepEclipse(-1)),
        UiAction::ConfigAction(ConfigEdit::StepEclipse(1)),
        buttons,
        ui_hover,
    );
    ry += 34;

    r.draw_text(
        rx,
        ry,
        "Dust Storms cut Solar by 50-70% while surging Wind power.",
        10,
        pal::UI_MUTED,
    );
    r.draw_text(
        rx,
        ry + 14,
        "Electric Storms spawn Lightning harvested by Lightning Rods.",
        10,
        pal::UI_MUTED,
    );
    r.draw_text(
        rx,
        ry + 28,
        "During disasters, humans cut ahead of robots at Airlocks.",
        10,
        pal::UI_MUTED,
    );

    // ===================== FOOTER =====================
    let foot_y = py + ph - 44;
    r.draw_hline(x0, foot_y - 8, inner_w, pal::UI_BORDER);
    draw_button(
        r,
        Rect::new(x0, foot_y, 160, 30),
        "Resume Current Game",
        12,
        false,
        pal::UI_TEXT,
        mouse,
        UiAction::CloseModal,
        None,
        buttons,
        ui_hover,
    );
    draw_button(
        r,
        Rect::new(px + pw - 236, foot_y, 220, 30),
        "▶ LAUNCH NEW COLONY",
        13,
        true,
        pal::GOOD,
        mouse,
        UiAction::StartConfiguredGame,
        None,
        buttons,
        ui_hover,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_stepper(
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
    let btn_w = 24;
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

fn draw_activity_log(r: &mut Renderer, world: &World, screen_h: i32) {
    let count = world.logs.len().min(4);
    if count == 0 {
        return;
    }
    let box_w = 530.min(r.width() - 296).max(260);
    let box_h = (count as i32) * 16 + 10;
    let rect = Rect::new(8, screen_h - BOTTOM_BAR_H - box_h - 8, box_w, box_h);
    r.fill_rect_alpha(rect, pal::UI_BG, 0.78);
    r.stroke_rect(rect, Color::rgb(44, 54, 70));

    let start = world.logs.len().saturating_sub(count);
    for (i, entry) in world.logs[start..].iter().enumerate() {
        let mut msg = format!("[D{}] {}", entry.day, entry.text);
        if msg.chars().count() > 78 {
            msg = msg.chars().take(75).collect::<String>() + "...";
        }
        r.draw_text(rect.x + 8, rect.y + 5 + (i as i32) * 16, &msg, 11, entry.color);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_button(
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
        if let Some(ref info) = hover {
            *ui_hover = Some(info.clone());
        }
    }
    buttons.push(UiButton { rect, action, hover });
}

fn draw_progress_bar(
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
    r.draw_text(x, y, label, 11, pal::UI_TEXT);
    let pct_str = format!("{:.0}%", frac * 100.0);
    let pw = r.measure_text(&pct_str, 11);
    r.draw_text(x + w - pw, y, &pct_str, 11, col);

    let bar = Rect::new(x, y + 13, w, 6);
    r.fill_rect(bar, Color::rgb(16, 20, 26));
    let fill_w = ((w - 2) as f32 * frac).round() as i32;
    if fill_w > 0 {
        r.fill_rect(Rect::new(bar.x + 1, bar.y + 1, fill_w, bar.h - 2), col);
    }
    r.stroke_rect(bar, Color::rgb(52, 62, 78));
}

fn cond_color(v: f32) -> Color {
    if v >= 60.0 {
        pal::GOOD
    } else if v >= 30.0 {
        pal::WARN
    } else {
        pal::DANGER
    }
}

fn format_cost_short(cost: &[(ResourceKind, u8)]) -> String {
    cost.iter()
        .map(|(k, n)| format!("{}{}", n, k.short_name()))
        .collect::<Vec<_>>()
        .join(" ")
}

fn building_tool_hover(kind: BuildingKind) -> HoverInfo {
    let mut lines = Vec::new();
    lines.push((kind.description().to_string(), pal::UI_TEXT));
    let (w, h) = kind.size();
    let cost_full = kind
        .cost()
        .iter()
        .map(|(r, n)| format!("{} {}x{}", r.glyph(), r.name(), n))
        .collect::<Vec<_>>()
        .join("  ");
    lines.push((format!("Size: {}x{}  |  Cost: {}", w, h, cost_full), pal::WARN));

    let mut stats = Vec::new();
    if kind.power_delta().abs() > 0.01 {
        stats.push(format!("Base Power {:+.1}", kind.power_delta()));
    }
    if kind.water_delta().abs() > 0.01 {
        stats.push(format!("Water {:+.1}", kind.water_delta()));
    }
    if kind.oxygen_capacity() > 0.0 {
        stats.push(format!("O2 Cap +{:.0}", kind.oxygen_capacity()));
    } else if kind.oxygen_use() > 0.0 {
        stats.push(format!("O2 Use -{:.1}", kind.oxygen_use()));
    }
    if kind.power_storage() > 0.0 {
        stats.push(format!("Storage {:.0}", kind.power_storage()));
    }
    if !stats.is_empty() {
        lines.push((stats.join("  |  "), pal::UI_ACCENT));
    }

    let comps = kind.allowed_components();
    if !comps.is_empty() {
        let names = comps.iter().map(|c| c.short_name()).collect::<Vec<_>>().join(", ");
        lines.push((format!("Interior options: {}", names), pal::UI_MUTED));
    }

    HoverInfo {
        title: format!("{} {}", kind.icon_glyph(), kind.name()),
        title_color: kind.accent_color(),
        lines,
    }
}

fn component_tool_hover(kind: ComponentKind) -> HoverInfo {
    let mut lines = Vec::new();
    lines.push((kind.description().to_string(), pal::UI_TEXT));
    let cost_full = kind
        .cost()
        .iter()
        .map(|(r, n)| format!("{} {}x{}", r.glyph(), r.name(), n))
        .collect::<Vec<_>>()
        .join("  ");
    lines.push((
        format!("Cost: {}  |  Power: -{:.1}", cost_full, kind.power_draw()),
        pal::WARN,
    ));
    if let Some(role) = kind.operator_role() {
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

    match tool {
        Tool::PlaceBuilding(kind) => {
            let origin = sim::centered_origin(kind, pos);
            let mut info = building_tool_hover(kind);
            match sim::can_place_building(world, kind, origin) {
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
            let mut info = component_tool_hover(kind);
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

    // 1) Colonist, Bot, or Intruder on tile
    if let Some(a) = world.agents.iter().find(|a| a.pos == pos) {
        let exposed = a.hostile && !a.disguised;
        let title_col = if exposed { pal::DANGER } else { a.kind.color() };
        let role_lbl = if exposed {
            "ARMED INTRUDER"
        } else {
            a.kind.role_name()
        };
        let mut lines = vec![(format!("Task: {}", a.status_text), pal::UI_ACCENT)];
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
            lines.push((format!("Integrity & Charge: {:.0}%", a.integrity), pal::GOOD));
        }
        if world.disaster_imminent() && !exposed {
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

    // 2) Component on tile
    if let Some(cid) = tile.component_id {
        if let Some(c) = world.component(cid) {
            let mut lines = vec![(c.kind.description().to_string(), pal::UI_TEXT)];
            if !c.built {
                let pct = (c.build_progress / c.kind.build_work() * 100.0).clamp(0.0, 100.0);
                lines.push((format!("Blueprint — {:.0}% built", pct), pal::BLUEPRINT));
                let miss = c.missing_materials();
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
            } else if c.work_progress > 0.01 {
                let pct = (c.work_progress / c.kind.work_time() * 100.0).clamp(0.0, 100.0);
                lines.push((format!("Production: {:.0}%", pct), pal::GOOD));
            }
            if !ground_items.is_empty() {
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

    // 3) Ground item alone
    if !ground_items.is_empty() {
        let first = ground_items[0];
        let mut lines = vec![(first.kind.description().to_string(), pal::UI_TEXT)];
        if ground_items.len() > 1 {
            lines.push((
                format!("Stack on tile: {} items", ground_items.len()),
                pal::UI_MUTED,
            ));
        }
        return Some(HoverInfo {
            title: format!("{} {}", first.kind.glyph(), first.kind.name()),
            title_color: first.kind.color(),
            lines,
        });
    }

    // 4) Building on tile
    if let Some(bid) = tile.building_id {
        if let Some(b) = world.building(bid) {
            let mut lines = vec![(b.kind.description().to_string(), pal::UI_TEXT)];
            if !b.built {
                let pct = (b.build_progress / b.kind.build_work() * 100.0).clamp(0.0, 100.0);
                lines.push((format!("Blueprint — {:.0}% built", pct), pal::BLUEPRINT));
                let miss = b.missing_materials();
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
                } else if b.is_operational() {
                    "Operational"
                } else {
                    "Offline (No Power/Water or Damaged)"
                };
                lines.push((
                    format!("{}  |  Condition: {:.0}%", state, b.condition),
                    if b.is_operational() { pal::GOOD } else { pal::WARN },
                ));
                if matches!(b.kind, BuildingKind::SolarPanel | BuildingKind::WindTurbine) {
                    let sf = world.env.effective_solar_factor(&world.config);
                    let wf = world.env.effective_wind_factor();
                    let cur_p = sim::effective_building_power(b.kind, sf, wf);
                    lines.push((
                        format!("Current Output: {:+.1} Power", cur_p),
                        pal::UI_ACCENT,
                    ));
                }
                if b.kind.is_interior() || b.kind == BuildingKind::ColonyShip {
                    lines.push((
                        if b.pressurized {
                            "Pressurized (O2 OK)".to_string()
                        } else {
                            "DEPRESSURIZED — connect to O2 Generator!".to_string()
                        },
                        if b.pressurized {
                            pal::UI_ACCENT
                        } else {
                            pal::DANGER
                        },
                    ));
                }
                if b.kind == BuildingKind::LandingPad {
                    if let Some(sh) = world.shuttles.iter().find(|s| s.pad_id == b.id) {
                        lines.push((
                            if sh.revealed_hostile {
                                "HOSTILE RAIDER SHIP DOCKED!".to_string()
                            } else {
                                "Visitor Shuttle docked — disembarking passengers".to_string()
                            },
                            if sh.revealed_hostile {
                                pal::DANGER
                            } else {
                                pal::GOOD
                            },
                        ));
                    }
                }
                if !b.kind.allowed_components().is_empty() {
                    lines.push((
                        "Click dome to build interior components.".to_string(),
                        pal::UI_MUTED,
                    ));
                }
            }
            return Some(HoverInfo {
                title: format!("{} {}", b.kind.icon_glyph(), b.kind.name()),
                title_color: b.kind.accent_color(),
                lines,
            });
        }
    }

    // 5) Terrain tile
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

    let mut box_w = r.measure_text(&info.title, title_sz);
    for (line, _) in &info.lines {
        box_w = box_w.max(r.measure_text(line, line_sz));
    }
    box_w = (box_w + pad * 2 + 4).min(440);
    let box_h = pad * 2 + 18 + (info.lines.len() as i32) * 15;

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

    r.draw_text(tx + pad, ty + pad, &info.title, title_sz, info.title_color);
    let mut ly = ty + pad + 18;
    for (line, col) in &info.lines {
        r.draw_text(tx + pad, ly, line, line_sz, *col);
        ly += 15;
    }
}

