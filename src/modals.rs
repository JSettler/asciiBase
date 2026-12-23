use crate::config::{
    fmt_pm, fmt_tenths, GameConfig, GameMode, JobCategory, ManufactureLimits, PlanetPreset,
    RolePriorities,
};
use crate::render::Renderer;
use crate::settings::AppSettings;
use crate::types::{
    pal, AgentKind, ColonistRole, Color, ConfigEdit, ConfigTab, HoverInfo, PolicyTab, Rect,
    ResourceKind, SettingsEdit, StatsSeries, StatsViewState, UiAction, UiButton, World,
};
use crate::ui::{draw_button, draw_fine_stepper, draw_stepper, TOP_BAR_H};

pub fn draw_quit_modal(
    r: &mut Renderer,
    world: &World,
    mouse: (i32, i32),
    buttons: &mut Vec<UiButton>,
    rects: &mut Vec<Rect>,
    ui_hover: &mut Option<HoverInfo>,
) {
    let sw = r.width();
    let sh = r.height();
    r.fill_rect_alpha(Rect::new(0, 0, sw, sh), Color::rgb(6, 8, 12), 0.75);
    let pw = 490.min(sw - 24);
    let ph = if world.config.is_ironman() { 190 } else { 158 };
    let px = (sw - pw) / 2;
    let py = (sh - ph) / 2;
    let panel = Rect::new(px, py, pw, ph);
    r.fill_rect(panel, pal::UI_BG);
    r.stroke_rect(
        panel,
        if world.config.is_ironman() {
            pal::DANGER
        } else {
            pal::WARN
        },
    );
    rects.push(panel);

    let x = px + 16;
    let inner_w = pw - 32;
    r.draw_text_clipped(
        x,
        py + 14,
        inner_w - 34,
        if world.config.is_ironman() {
            "Quit 2i Ironman Campaign?"
        } else {
            "Quit asciiBase?"
        },
        16,
        if world.config.is_ironman() {
            pal::DANGER
        } else {
            pal::WARN
        },
    );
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

    if world.config.is_ironman() {
        r.draw_text_clipped(
            x,
            py + 50,
            inner_w,
            "Save & Quit writes an ENCRYPTED Ironman save (asciiBase_ironman.dat).",
            11,
            pal::UI_TEXT,
        );
        r.draw_text_clipped(
            x,
            py + 68,
            inner_w,
            "When you restart, that save is loaded and IMMEDIATELY DELETED.",
            11,
            pal::WARN,
        );
        r.draw_text_clipped(
            x,
            py + 86,
            inner_w,
            "Choosing 'Abandon Run' permanently erases this Ironman campaign!",
            11,
            pal::DANGER,
        );
    } else {
        r.draw_text_clipped(
            x,
            py + 50,
            inner_w,
            "Save your colony to asciiBase_save.json before exiting?",
            12,
            pal::UI_TEXT,
        );
        r.draw_text_clipped(
            x,
            py + 70,
            inner_w,
            "Press Esc or click Cancel to return to your colony.",
            11,
            pal::UI_MUTED,
        );
    }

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
        if world.config.is_ironman() {
            "Abandon Run"
        } else {
            "Quit (No Save)"
        },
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

pub fn draw_game_over_modal(
    r: &mut Renderer,
    world: &World,
    mouse: (i32, i32),
    buttons: &mut Vec<UiButton>,
    rects: &mut Vec<Rect>,
    ui_hover: &mut Option<HoverInfo>,
) {
    let sw = r.width();
    let sh = r.height();
    r.fill_rect_alpha(Rect::new(0, 0, sw, sh), Color::rgb(12, 4, 6), 0.80);
    let pw = 520.min(sw - 24);
    let ph = 330;
    let px = (sw - pw) / 2;
    let py = (sh - ph) / 2;
    let panel = Rect::new(px, py, pw, ph);
    r.fill_rect(panel, pal::UI_BG);
    r.stroke_rect(panel, pal::DANGER);
    rects.push(panel);

    let x = px + 18;
    let inner_w = pw - 36;
    let mut y = py + 16;
    r.draw_text_clipped(x, y, inner_w, "COLONY LOST — MISSION SUMMARY", 17, pal::DANGER);
    y += 26;
    r.draw_hline(x, y, inner_w, pal::DANGER.dim(0.6));
    y += 12;

    if let Some(ref summary) = world.game_over {
        r.draw_text_clipped(x, y, inner_w, &summary.reason, 12, pal::WARN);
        y += 22;
        let max_pats = if world.config.effective_huge_tier() { 9 } else { 6 };
        let rows = [
            (
                "Campaign Mode:",
                world.config.game_mode.name().to_string(),
                if world.config.is_ironman() {
                    pal::DANGER
                } else {
                    pal::UI_ACCENT
                },
            ),
            ("Days Survived:", format!("Day {}", summary.days_survived), pal::UI_TEXT),
            ("Peak Population:", format!("{} Colonists", summary.peak_colonists), pal::GOOD),
            ("Meteors Shot Down:", format!("{}", summary.meteors_intercepted), pal::UI_ACCENT),
            ("Raiders Neutralized:", format!("{}", summary.raiders_defeated), pal::WARN),
            ("Field Rescues Completed:", format!("{}", summary.rescues_completed), pal::GOOD),
            (
                "Patents Unlocked:",
                format!("{} / {}", world.unlocked_patents.len(), max_pats),
                Color::rgb(248, 212, 82),
            ),
        ];
        for (k, v, col) in rows {
            r.draw_text_clipped(x + 4, y, 210, k, 12, pal::UI_MUTED);
            r.draw_text_clipped(x + 216, y, inner_w - 220, &v, 12, col);
            y += 20;
        }
    }

    let btn_y = py + ph - 46;
    let gap = 10;
    let btn_w = (inner_w - gap * 2) / 3;
    draw_button(
        r,
        Rect::new(x, btn_y, btn_w, 30),
        "New Colony",
        12,
        true,
        pal::GOOD,
        mouse,
        UiAction::OpenConfigMenu,
        None,
        buttons,
        ui_hover,
    );
    draw_button(
        r,
        Rect::new(x + btn_w + gap, btn_y, btn_w, 30),
        "Inspect Map",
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
        Rect::new(x + (btn_w + gap) * 2, btn_y, btn_w, 30),
        "Quit Game",
        12,
        false,
        pal::DANGER,
        mouse,
        UiAction::ConfirmQuitNoSave,
        None,
        buttons,
        ui_hover,
    );
}

pub fn draw_settings_modal(
    r: &mut Renderer,
    settings: &AppSettings,
    mouse: (i32, i32),
    buttons: &mut Vec<UiButton>,
    rects: &mut Vec<Rect>,
    ui_hover: &mut Option<HoverInfo>,
) {
    let sw = r.width();
    let sh = r.height();
    r.fill_rect_alpha(Rect::new(0, 0, sw, sh), Color::rgb(6, 8, 12), 0.72);
    let pw = 480.min(sw - 24);
    let ph = 310;
    let px = (sw - pw) / 2;
    let py = (sh - ph) / 2;
    let panel = Rect::new(px, py, pw, ph);
    r.fill_rect(panel, pal::UI_BG);
    r.stroke_rect(panel, pal::UI_ACCENT);
    rects.push(panel);

    let x = px + 16;
    let inner_w = pw - 32;
    let mut y = py + 14;
    r.draw_text_clipped(x, y, inner_w - 34, "Audio & Display Settings", 15, pal::UI_ACCENT);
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
    r.draw_hline(x, y, inner_w, pal::UI_BORDER);
    y += 14;

    let ctrl_w = 196;
    let cx = x + inner_w - ctrl_w;
    r.draw_text_clipped(x, y + 4, inner_w - ctrl_w - 8, "SFX Loudness / Volume:", 12, pal::UI_TEXT);
    draw_fine_stepper(
        r,
        cx,
        y,
        ctrl_w,
        &format!("{}%", settings.sfx_volume),
        pal::GOOD,
        mouse,
        UiAction::SettingsAction(SettingsEdit::AdjustVolume(-15)),
        UiAction::SettingsAction(SettingsEdit::AdjustVolume(-5)),
        UiAction::SettingsAction(SettingsEdit::AdjustVolume(5)),
        UiAction::SettingsAction(SettingsEdit::AdjustVolume(15)),
        buttons,
        ui_hover,
    );
    y += 32;

    r.draw_text_clipped(x, y + 4, inner_w - ctrl_w - 8, "Sound Effects Output:", 12, pal::UI_TEXT);
    draw_button(
        r,
        Rect::new(cx, y, ctrl_w, 22),
        if settings.muted { "MUTED" } else { "ACTIVE (Synthesized)" },
        11,
        !settings.muted,
        if settings.muted { pal::DANGER } else { pal::GOOD },
        mouse,
        UiAction::SettingsAction(SettingsEdit::ToggleMute),
        None,
        buttons,
        ui_hover,
    );
    y += 34;

    r.draw_text_clipped(x, y + 4, inner_w - ctrl_w - 8, "Max Framerate (FPS):", 12, pal::UI_TEXT);
    draw_fine_stepper(
        r,
        cx,
        y,
        ctrl_w,
        &settings.fps_label(),
        pal::UI_ACCENT,
        mouse,
        UiAction::SettingsAction(SettingsEdit::AdjustMaxFps(-30)),
        UiAction::SettingsAction(SettingsEdit::AdjustMaxFps(-5)),
        UiAction::SettingsAction(SettingsEdit::AdjustMaxFps(5)),
        UiAction::SettingsAction(SettingsEdit::AdjustMaxFps(30)),
        buttons,
        ui_hover,
    );
    y += 28;
    draw_button(
        r,
        Rect::new(cx, y, ctrl_w, 20),
        if settings.max_fps == 0 {
            "Switch to Capped (60 FPS)"
        } else {
            "Set Unlimited FPS"
        },
        10,
        settings.max_fps == 0,
        pal::UI_MUTED,
        mouse,
        UiAction::SettingsAction(SettingsEdit::ToggleUnlimitedFps),
        None,
        buttons,
        ui_hover,
    );
    y += 32;

    r.draw_text_clipped(x, y + 4, inner_w - ctrl_w - 8, "Display Brightness:", 12, pal::UI_TEXT);
    draw_fine_stepper(
        r,
        cx,
        y,
        ctrl_w,
        &format!("{}%", settings.brightness_pct),
        pal::WARN,
        mouse,
        UiAction::SettingsAction(SettingsEdit::AdjustBrightness(-10)),
        UiAction::SettingsAction(SettingsEdit::AdjustBrightness(-2)),
        UiAction::SettingsAction(SettingsEdit::AdjustBrightness(2)),
        UiAction::SettingsAction(SettingsEdit::AdjustBrightness(10)),
        buttons,
        ui_hover,
    );
    y += 32;

    r.draw_text_clipped(x, y + 4, inner_w - ctrl_w - 8, "Gamma Correction:", 12, pal::UI_TEXT);
    let gamma_lbl = format!("{}.{:02}", settings.gamma_pct / 100, settings.gamma_pct % 100);
    draw_fine_stepper(
        r,
        cx,
        y,
        ctrl_w,
        &gamma_lbl,
        pal::WARN,
        mouse,
        UiAction::SettingsAction(SettingsEdit::AdjustGamma(-15)),
        UiAction::SettingsAction(SettingsEdit::AdjustGamma(-5)),
        UiAction::SettingsAction(SettingsEdit::AdjustGamma(5)),
        UiAction::SettingsAction(SettingsEdit::AdjustGamma(15)),
        buttons,
        ui_hover,
    );

    let foot_y = py + ph - 40;
    r.draw_hline(x, foot_y - 8, inner_w, pal::UI_BORDER);
    draw_button(
        r,
        Rect::new(x, foot_y, 140, 26),
        "Reset Defaults",
        11,
        false,
        pal::WARN,
        mouse,
        UiAction::SettingsAction(SettingsEdit::ResetDefaults),
        None,
        buttons,
        ui_hover,
    );
    draw_button(
        r,
        Rect::new(px + pw - 136, foot_y, 120, 26),
        "Done",
        12,
        true,
        pal::GOOD,
        mouse,
        UiAction::CloseModal,
        None,
        buttons,
        ui_hover,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn draw_policy_modal(
    r: &mut Renderer,
    world: &World,
    policy_tab: PolicyTab,
    mouse: (i32, i32),
    buttons: &mut Vec<UiButton>,
    rects: &mut Vec<Rect>,
    ui_hover: &mut Option<HoverInfo>,
) {
    let pw = 560.min(r.width() - 28);
    let ph = 478.min(r.height() - 140).max(380);
    let px = (r.width() - pw) / 2;
    let py = TOP_BAR_H + 22;
    let panel = Rect::new(px, py, pw, ph);
    r.fill_rect_alpha(panel, pal::UI_BG, 0.97);
    r.stroke_rect(panel, pal::GOOD);
    rects.push(panel);

    let x = px + 14;
    let inner_w = pw - 28;
    let mut y = py + 12;
    r.draw_text_clipped(
        x,
        y,
        inner_w - 34,
        "Colony Policy & Manufacture Limits",
        15,
        pal::GOOD,
    );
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
    y += 26;

    let tw = (inner_w - 6) / 2;
    for (i, t) in PolicyTab::ALL.iter().enumerate() {
        let rect = Rect::new(x + (i as i32) * (tw + 6), y, tw, 24);
        let active = policy_tab == *t;
        draw_button(
            r,
            rect,
            t.name(),
            11,
            active,
            if active { pal::GOOD } else { pal::UI_TEXT },
            mouse,
            UiAction::SelectPolicyTab(*t),
            None,
            buttons,
            ui_hover,
        );
    }
    y += 30;
    r.draw_hline(x, y, inner_w, pal::UI_BORDER);
    y += 10;

    match policy_tab {
        PolicyTab::HiringAndBots => {
            r.draw_text_clipped(x, y + 4, inner_w - 150, "Landing Pad Visitors:", 12, pal::UI_TEXT);
            let allow = world.recruitment.allow_visitors;
            draw_button(
                r,
                Rect::new(x + inner_w - 140, y, 140, 24),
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
            y += 28;

            r.draw_text_clipped(
                x,
                y + 4,
                inner_w - 150,
                &format!("Population Limit (Now {}):", world.stats.colonist_count),
                12,
                pal::UI_TEXT,
            );
            draw_stepper(
                r,
                x + inner_w - 140,
                y,
                140,
                &format!("{}", world.recruitment.max_colonists),
                pal::UI_ACCENT,
                mouse,
                UiAction::AdjustMaxColonists(-2),
                UiAction::AdjustMaxColonists(2),
                buttons,
                ui_hover,
            );
            y += 28;

            r.draw_text_clipped(x, y + 4, inner_w - 170, "Pause While Trading:", 12, pal::UI_TEXT);
            let pot = world.config.pause_on_trade;
            let pot_lbl = if world.config.is_ironman() {
                if pot { "PAUSED (2i Lock)" } else { "LIVE (2i Lock)" }
            } else if pot {
                "PAUSED (PB1)"
            } else {
                "LIVE (No Pause)"
            };
            draw_button(
                r,
                Rect::new(x + inner_w - 140, y, 140, 22),
                pot_lbl,
                10,
                pot,
                if world.config.is_ironman() {
                    pal::UI_MUTED
                } else if pot {
                    pal::GOOD
                } else {
                    pal::WARN
                },
                mouse,
                UiAction::TogglePauseOnTrade,
                None,
                buttons,
                ui_hover,
            );
            y += 28;

            r.draw_hline(x, y, inner_w, pal::UI_BORDER);
            y += 8;

            r.draw_text_clipped(
                x,
                y,
                inner_w,
                "Accepted Colonist Roles (0 = Reject):",
                12,
                pal::UI_ACCENT,
            );
            y += 20;
            let total_w = world.recruitment.total_weight();
            for (idx, role) in ColonistRole::ALL.iter().enumerate() {
                let cur_count = world
                    .agents
                    .iter()
                    .filter(|a| {
                        !a.hostile
                            && !a.is_tourist
                            && !a.is_distress_guest
                            && a.kind == AgentKind::Human(*role)
                    })
                    .count();
                let wt = world.recruitment.role_weights[idx];
                let pct_str = if wt == 0 || total_w == 0 {
                    "OFF".to_string()
                } else {
                    format!("{} ({:.0}%)", wt, (wt as f32 / total_w as f32) * 100.0)
                };
                r.draw_text_clipped(
                    x,
                    y + 4,
                    inner_w - 150,
                    &format!("{} (Current: {})", role.name(), cur_count),
                    12,
                    role.color(),
                );
                draw_stepper(
                    r,
                    x + inner_w - 140,
                    y,
                    140,
                    &pct_str,
                    if wt == 0 { pal::UI_MUTED } else { role.color() },
                    mouse,
                    UiAction::AdjustRoleWeight(idx, -1),
                    UiAction::AdjustRoleWeight(idx, 1),
                    buttons,
                    ui_hover,
                );
                y += 26;
            }
            y += 4;
            r.draw_hline(x, y, inner_w, pal::UI_BORDER);
            y += 8;

            if world.config.effective_bot_tether() {
                r.draw_text_clipped(
                    x,
                    y + 4,
                    inner_w - 150,
                    "Idle Bot Outdoor Airlock Range:",
                    12,
                    pal::WARN,
                );
                let rng = world.recruitment.bot_airlock_range;
                let rng_lbl = if rng == 0 {
                    "Indoors (0)".to_string()
                } else {
                    format!("{} tiles", rng)
                };
                draw_stepper(
                    r,
                    x + inner_w - 140,
                    y,
                    140,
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

            let v_ok = world.visitors_base_ready();
            let req_msg = if world.config.has_pb1_lander() {
                "Visitor Status: Needs powered Airlock + O2 Gen + Water (Traders need powered Pad only)."
            } else {
                "Visitor Status: Needs powered Lander OR powered Airlock + O2 Gen + Water."
            };
            r.draw_text_clipped(
                x,
                y,
                inner_w,
                if v_ok {
                    "Visitor Status: Life-Support Ready (Traders need powered Landing Pad only)."
                } else {
                    req_msg
                },
                10,
                if v_ok { pal::GOOD } else { pal::WARN },
            );
        }
        PolicyTab::ManufactureLimits => {
            r.draw_text_clipped(
                x,
                y,
                inner_w,
                "Set Stockpile Caps (0 = Pause crafting that item; «/» ±5, ‹/› ±1):",
                11,
                pal::UI_ACCENT,
            );
            y += 20;
            let col_gap = 14;
            let col_w = (inner_w - col_gap) / 2;
            let current_vals: [usize; 14] = [
                world.stats.resource_counts[ResourceKind::Ore.idx()],
                world.stats.resource_counts[ResourceKind::Metal.idx()],
                world.stats.resource_counts[ResourceKind::Starch.idx()],
                world.stats.resource_counts[ResourceKind::Bioplastic.idx()],
                world.stats.resource_counts[ResourceKind::Vegetables.idx()],
                world.stats.resource_counts[ResourceKind::LabMeat.idx()],
                world.stats.resource_counts[ResourceKind::Meal.idx()],
                world.stats.resource_counts[ResourceKind::MedicinalPlant.idx()],
                world.stats.resource_counts[ResourceKind::MedicalSupplies.idx()],
                world.stats.resource_counts[ResourceKind::Spares.idx()],
                world.stats.resource_counts[ResourceKind::Semiconductors.idx()],
                world.stats.resource_counts[ResourceKind::Gun.idx()],
                world.stats.resource_counts[ResourceKind::Stretcher.idx()],
                world.stats.bot_count,
            ];
            let mut slot = 0i32;
            for i in 0..14 {
                if i == ManufactureLimits::IDX_STRETCHER && !world.config.effective_stretchers() {
                    continue;
                }
                let cx = x + (slot % 2) * (col_w + col_gap);
                let cy = y + (slot / 2) * 32;
                slot += 1;
                let cap = world.manufacture_limits.values[i];
                let cur = current_vals[i];
                let lbl = format!("{} ({})", ManufactureLimits::NAMES[i], cur);
                let col = if cap == 0 {
                    pal::UI_MUTED
                } else if cur >= cap as usize {
                    pal::GOOD
                } else {
                    pal::UI_TEXT
                };
                r.draw_text_clipped(cx, cy + 4, col_w - 122, &lbl, 10, col);
                draw_fine_stepper(
                    r,
                    cx + col_w - 118,
                    cy,
                    118,
                    &if cap == 0 {
                        "OFF".to_string()
                    } else {
                        format!("{}", cap)
                    },
                    if cap == 0 { pal::DANGER } else { pal::WARN },
                    mouse,
                    UiAction::AdjustManufactureLimit(i, -5),
                    UiAction::AdjustManufactureLimit(i, -1),
                    UiAction::AdjustManufactureLimit(i, 1),
                    UiAction::AdjustManufactureLimit(i, 5),
                    buttons,
                    ui_hover,
                );
            }
        }
    }
}

pub fn draw_priorities_modal(
    r: &mut Renderer,
    world: &World,
    mouse: (i32, i32),
    buttons: &mut Vec<UiButton>,
    rects: &mut Vec<Rect>,
    ui_hover: &mut Option<HoverInfo>,
) {
    let pw = 820.min(r.width() - 28);
    let ph = 420.min(r.height() - 140).max(340);
    let px = (r.width() - pw) / 2;
    let py = TOP_BAR_H + 22;
    let panel = Rect::new(px, py, pw, ph);
    r.fill_rect_alpha(panel, pal::UI_BG, 0.97);
    r.stroke_rect(panel, pal::WARN);
    rects.push(panel);

    let x0 = px + 14;
    let inner_w = pw - 28;
    let mut y = py + 12;
    r.draw_text_clipped(
        x0,
        y,
        inner_w - 34,
        "Mode 3n (Classic+ Custom Priorities) — Per-Role AI Task Matrix",
        15,
        pal::WARN,
    );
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
    y += 22;
    r.draw_text_clipped(
        x0,
        y,
        inner_w,
        "Click any active cell to cycle: 0 (OFF) -> 1 (Low) -> 2 (Normal) -> 3 (High) -> 4 (TOP). 'Scpe' = Engineer Telescope Console.",
        10,
        pal::UI_MUTED,
    );
    y += 18;
    r.draw_hline(x0, y, inner_w, pal::UI_BORDER);
    y += 8;

    let name_w = 104;
    let cell_w = ((inner_w - name_w) / (JobCategory::ALL.len() as i32)).max(46);
    r.draw_text_clipped(x0, y, name_w, "Role", 11, pal::UI_ACCENT);
    for (j, job) in JobCategory::ALL.iter().enumerate() {
        let cx = x0 + name_w + (j as i32) * cell_w;
        r.draw_text_centered(
            Rect::new(cx, y, cell_w - 4, 16),
            job.short_name(),
            11,
            pal::UI_ACCENT,
        );
    }
    y += 20;

    let ext_bots = world.config.effective_extended_bots();
    for (r_idx, &rname) in RolePriorities::ROLE_NAMES.iter().enumerate() {
        if !ext_bots && (r_idx == 5 || r_idx == 9) {
            continue;
        }
        let row_col = if r_idx < 5 {
            ColonistRole::ALL[r_idx].color()
        } else {
            pal::UI_ACCENT
        };
        r.draw_text_clipped(x0, y + 5, name_w - 4, rname, 11, row_col);
        for (j_idx, &job) in JobCategory::ALL.iter().enumerate() {
            let rect = Rect::new(x0 + name_w + (j_idx as i32) * cell_w, y, cell_w - 4, 24);
            if !RolePriorities::supports(r_idx, job) {
                r.fill_rect(rect, Color::rgb(16, 19, 25));
                r.draw_text_centered(rect, "—", 11, pal::UI_MUTED.dim(0.4));
                continue;
            }
            let p = world.role_priorities.get(r_idx, job);
            let (lbl, col) = match p {
                0 => ("OFF", pal::UI_MUTED),
                1 => ("1", pal::UI_TEXT),
                2 => ("2", pal::UI_ACCENT),
                3 => ("3", pal::GOOD),
                _ => ("4!", pal::WARN),
            };
            draw_button(
                r,
                rect,
                lbl,
                11,
                p >= 3,
                col,
                mouse,
                UiAction::AdjustRolePriority(r_idx, job, 1),
                None,
                buttons,
                ui_hover,
            );
        }
        y += 28;
    }
}

pub fn draw_stats_modal(
    r: &mut Renderer,
    world: &World,
    view: &StatsViewState,
    mouse: (i32, i32),
    buttons: &mut Vec<UiButton>,
    rects: &mut Vec<Rect>,
    ui_hover: &mut Option<HoverInfo>,
) {
    let sw = r.width();
    let sh = r.height();
    let pw = 920.min(sw - 28);
    let ph = 548.min(sh - 144).max(380);
    let px = (sw - pw) / 2;
    let py = TOP_BAR_H + 16;
    let panel = Rect::new(px, py, pw, ph);
    r.fill_rect_alpha(panel, pal::UI_BG, 0.97);
    r.stroke_rect(panel, pal::UI_ACCENT);
    rects.push(panel);

    let x0 = px + 14;
    let inner_w = pw - 28;
    let mut y = py + 12;
    r.draw_text_clipped(
        x0,
        y,
        inner_w - 310,
        "Colony Statistics (Utilities, Weather, Meteors, Crew & Resources)",
        14,
        pal::UI_ACCENT,
    );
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
    let mut zx = px + pw - 44;
    zx -= 122;
    draw_stepper(
        r,
        zx,
        py + 8,
        122,
        &format!("Y: {}", view.y_scale_label()),
        pal::WARN,
        mouse,
        UiAction::StatsStepYZoom(-1),
        UiAction::StatsStepYZoom(1),
        buttons,
        ui_hover,
    );
    zx -= 136;
    draw_stepper(
        r,
        zx,
        py + 8,
        130,
        &format!("Time: {}", view.window_label()),
        pal::GOOD,
        mouse,
        UiAction::StatsStepTimeZoom(-1),
        UiAction::StatsStepTimeZoom(1),
        buttons,
        ui_hover,
    );
    y += 28;
    r.draw_hline(x0, y, inner_w, pal::UI_BORDER);
    y += 8;

    let side_col_w = 118;
    let side_gap = 4;
    let side_total_w = side_col_w * 2 + side_gap;
    let series_all: Vec<StatsSeries> = StatsSeries::ALL
        .iter()
        .copied()
        .filter(|s| {
            !matches!(s, StatsSeries::Reputation if !world.config.effective_reputation())
                && !matches!(
                    s,
                    StatsSeries::Resource(ResourceKind::Stretcher)
                        if !world.config.effective_stretchers()
                )
        })
        .collect();
    let rows_per_col = (series_all.len() + 1) / 2;
    let row_h = ((ph - 78) / (rows_per_col as i32).max(1)).clamp(19, 28);
    for (idx, &ser) in series_all.iter().enumerate() {
        let col_i = (idx / rows_per_col) as i32;
        let row_i = (idx % rows_per_col) as i32;
        let rect = Rect::new(
            x0 + col_i * (side_col_w + side_gap),
            y + row_i * row_h,
            side_col_w,
            row_h - 2,
        );
        let active = view.series == ser;
        let cur_val = world
            .history
            .last()
            .map(|h| h.value_for(ser))
            .unwrap_or(0.0);
        let lbl = format!("{}: {:.0}", ser.short_name(), cur_val);
        draw_button(
            r,
            rect,
            &lbl,
            10,
            active,
            ser.color(),
            mouse,
            UiAction::StatsSelectSeries(ser),
            None,
            buttons,
            ui_hover,
        );
    }

    let gx = x0 + side_total_w + 12;
    let gy = y;
    let gw = (inner_w - side_total_w - 12).max(200);
    let gh = ph - (gy - py) - 34;
    let chart = Rect::new(gx, gy, gw, gh);
    r.fill_rect(chart, Color::rgb(13, 17, 24));
    r.stroke_rect(chart, pal::UI_BORDER);
    let plot_x = gx + 48;
    let plot_y = gy + 24;
    let plot_w = (gw - 60).max(60);
    let plot_h = (gh - 48).max(60);

    let window_cap = view.window_samples();
    let total_len = world.history.len();
    let start_idx = total_len.saturating_sub(window_cap);
    let slice = &world.history[start_idx..];
    let ser = view.series;
    let col = ser.color();

    let (mut min_v, mut max_v) = (0.0f32, 10.0f32);
    if !slice.is_empty() {
        let mut lo = f32::INFINITY;
        let mut hi = f32::NEG_INFINITY;
        for s in slice {
            let v = s.value_for(ser);
            lo = lo.min(v);
            hi = hi.max(v);
        }
        min_v = lo.min(0.0);
        max_v = hi.max(min_v + 4.0);
    }
    let y_mult = view.y_scale_multiplier();
    if y_mult > 0.0 {
        let span = (max_v - min_v).max(4.0) * y_mult;
        if min_v < 0.0 {
            let mid = (min_v + max_v) * 0.5;
            min_v = mid - span * 0.5;
            max_v = mid + span * 0.5;
        } else {
            min_v = 0.0;
            max_v = span;
        }
    }
    let span = (max_v - min_v).max(1.0);
    let cur_v = slice.last().map(|s| s.value_for(ser)).unwrap_or(0.0);
    let peak_v = slice
        .iter()
        .map(|s| s.value_for(ser))
        .fold(f32::NEG_INFINITY, f32::max);
    let summary = if slice.is_empty() {
        format!("{} — Collecting samples...", ser.name())
    } else {
        format!(
            "{}  |  Now: {:.1}  |  Peak: {:.1}  |  Samples: {}",
            ser.name(),
            cur_v,
            peak_v,
            slice.len()
        )
    };
    r.draw_text_clipped(gx + 10, gy + 6, gw - 20, &summary, 12, col);

    for i in 0..=4 {
        let frac = i as f32 / 4.0;
        let ly = plot_y + plot_h - ((plot_h as f32) * frac).round() as i32;
        let val = min_v + span * frac;
        r.draw_hline(plot_x, ly, plot_w, Color::rgb(28, 36, 48));
        r.draw_text_clipped(gx + 4, ly - 5, 42, &format!("{:.0}", val), 10, pal::UI_MUTED);
    }
    if min_v < 0.0 && max_v > 0.0 {
        let zero_frac = (0.0 - min_v) / span;
        let zy = plot_y + plot_h - ((plot_h as f32) * zero_frac).round() as i32;
        r.draw_hline(plot_x, zy, plot_w, Color::rgb(98, 108, 126));
    }
    if slice.len() >= 2 {
        let n = slice.len();
        let mut prev: Option<(i32, i32)> = None;
        for (i, sample) in slice.iter().enumerate() {
            let x_frac = i as f32 / (n - 1) as f32;
            let y_frac = ((sample.value_for(ser) - min_v) / span).clamp(0.0, 1.0);
            let px_i = plot_x + ((plot_w as f32) * x_frac).round() as i32;
            let py_i = plot_y + plot_h - ((plot_h as f32) * y_frac).round() as i32;
            if let Some((lx, ly)) = prev {
                r.draw_line(lx, ly, px_i, py_i, col, 245);
                r.draw_line(lx, ly + 1, px_i, py_i + 1, col, 160);
            }
            prev = Some((px_i, py_i));
        }
        let t0 = slice.first().unwrap().time_secs;
        let t1 = slice.last().unwrap().time_secs;
        let t_mid = (t0 + t1) * 0.5;
        r.draw_text(plot_x, plot_y + plot_h + 6, &fmt_mmss(t0), 10, pal::UI_MUTED);
        r.draw_text(
            plot_x + plot_w / 2 - 16,
            plot_y + plot_h + 6,
            &fmt_mmss(t_mid),
            10,
            pal::UI_MUTED,
        );
        let end_lbl = fmt_mmss(t1);
        let ew = r.measure_text(&end_lbl, 10);
        r.draw_text(plot_x + plot_w - ew, plot_y + plot_h + 6, &end_lbl, 10, pal::UI_MUTED);
    } else {
        r.draw_text_clipped(
            plot_x + 12,
            plot_y + plot_h / 2,
            plot_w - 20,
            "Samples are recorded every 4 seconds of colony time...",
            11,
            pal::UI_MUTED,
        );
    }
    r.draw_text_clipped(
        gx,
        py + ph - 22,
        gw,
        "Scroll-Wheel or Time/Y controls above zoom the time range and vertical scale.",
        10,
        pal::UI_MUTED,
    );
}

fn fmt_mmss(secs: f32) -> String {
    let s = secs.max(0.0) as u32;
    format!("{:02}:{:02}", s / 60, s % 60)
}

pub fn draw_trade_modal(
    r: &mut Renderer,
    world: &World,
    mouse: (i32, i32),
    buttons: &mut Vec<UiButton>,
    rects: &mut Vec<Rect>,
    ui_hover: &mut Option<HoverInfo>,
) {
    let Some(ref tr) = world.active_trader else {
        return;
    };
    let sw = r.width();
    let sh = r.height();
    r.fill_rect_alpha(Rect::new(0, 0, sw, sh), Color::rgb(6, 8, 12), 0.72);
    let pw = 860.min(sw - 28);
    let ph = 594.min(sh - 30);
    let px = (sw - pw) / 2;
    let py = (sh - ph) / 2;
    let panel = Rect::new(px, py, pw, ph);
    r.fill_rect(panel, pal::UI_BG);
    r.stroke_rect(panel, Color::rgb(248, 212, 82));
    rects.push(panel);

    let x0 = px + 14;
    let inner_w = pw - 28;
    let mut y = py + 12;
    let colony_gc = world.stats.resource_counts[ResourceKind::Credit.idx()] as i32;
    let time_tag = if world.config.pause_on_trade {
        "[PAUSED]"
    } else {
        "[LIVE TIME]"
    };
    r.draw_text_clipped(
        x0,
        y,
        inner_w - 34,
        &format!(
            "¢ Orbital Merchant: {} ({}, {:.0}s left) {}",
            tr.name,
            tr.price_tier_label(),
            tr.time_left.max(0.0),
            time_tag
        ),
        15,
        Color::rgb(248, 212, 82),
    );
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
    y += 22;

    if let Some(ref pt) = tr.pending_trade {
        r.draw_text_clipped(
            x0,
            y,
            inner_w,
            &format!(
                "TRADE IN PROGRESS: Crew/Bots are hauling {} remaining crate(s) to the Landing Pad. Close window to resume!",
                pt.remaining_outbound_crates()
            ),
            11,
            pal::GOOD,
        );
    } else {
        r.draw_text_clipped(
            x0,
            y,
            inner_w,
            &format!(
                "Colony Coins: ¢{} (1 combined Coin Crate) | Price Mod: {:.0}% | Crew haul sold crates to Pad; Merchant leaves cargo on departure.",
                colony_gc,
                tr.effective_price_mult(world) * 100.0
            ),
            10,
            pal::UI_MUTED,
        );
    }
    y += 18;
    r.draw_hline(x0, y, inner_w, pal::UI_BORDER);
    y += 8;

    let left_w = (inner_w * 59) / 100;
    let right_x = x0 + left_w + 14;
    let right_w = inner_w - left_w - 14;
    r.draw_text(x0, y, "Resource", 11, pal::UI_ACCENT);
    r.draw_text(x0 + 106, y, "You", 11, pal::UI_MUTED);
    r.draw_text(x0 + 142, y, "Sell (¢)", 11, pal::GOOD);
    r.draw_text(x0 + 272, y, "Ship", 11, pal::UI_MUTED);
    r.draw_text(x0 + 310, y, "Buy (¢)", 11, pal::WARN);

    let mut ly = y + 18;
    let mult = tr.effective_price_mult(world);
    for (idx, &kind) in ResourceKind::TRADEABLE.iter().enumerate() {
        if kind == ResourceKind::Stretcher && !world.config.effective_stretchers() {
            continue;
        }
        let own = world.available_resource_count(kind);
        let ship_qty = tr.stock[idx];
        let sell_p = tr.sell_price(kind, mult);
        let buy_p = tr.buy_price(kind, mult);
        let sell_sel = tr.sell_cart[idx];
        let buy_sel = tr.buy_cart[idx];
        r.draw_text_clipped(
            x0,
            ly + 4,
            102,
            &format!("{} {}", kind.glyph(), kind.short_name()),
            11,
            kind.color(),
        );
        r.draw_text(x0 + 106, ly + 4, &format!("{}", own), 11, pal::UI_TEXT);
        draw_stepper(
            r,
            x0 + 138,
            ly,
            122,
            &format!("{} (¢{})", sell_sel, sell_p),
            if sell_sel > 0 { pal::GOOD } else { pal::UI_MUTED },
            mouse,
            UiAction::TradeAdjustSell(idx, -1),
            UiAction::TradeAdjustSell(idx, 1),
            buttons,
            ui_hover,
        );
        r.draw_text(x0 + 272, ly + 4, &format!("{}", ship_qty), 11, pal::UI_TEXT);
        draw_stepper(
            r,
            x0 + 304,
            ly,
            (left_w - 304).max(116),
            &format!("{} (¢{})", buy_sel, buy_p),
            if buy_sel > 0 { pal::WARN } else { pal::UI_MUTED },
            mouse,
            UiAction::TradeAdjustBuy(idx, -1),
            UiAction::TradeAdjustBuy(idx, 1),
            buttons,
            ui_hover,
        );
        ly += 25;
    }

    let mut ry = y;
    r.draw_text_clipped(right_x, ry, right_w, "Blueprint Patents For Sale:", 12, pal::WARN);
    ry += 20;
    if tr.patents.is_empty() {
        r.draw_text_clipped(
            right_x,
            ry,
            right_w,
            "This merchant has no new patents.",
            11,
            pal::UI_MUTED,
        );
    } else {
        for &pat in &tr.patents {
            let owned = world.unlocked_patents.contains(&pat);
            let selected = tr.selected_patents.contains(&pat);
            let price = tr.patent_price(pat, mult);
            let rect = Rect::new(right_x, ry, right_w, 46);
            let lbl = if owned {
                format!("✓ {} (OWNED)", pat.name())
            } else if selected {
                format!("✓ {} [¢{}]", pat.name(), price)
            } else {
                format!("{} [¢{}]", pat.name(), price)
            };
            let col = if owned {
                pal::UI_MUTED
            } else if selected {
                pal::GOOD
            } else {
                Color::rgb(248, 212, 82)
            };
            let hover = HoverInfo {
                title: pat.name().to_string(),
                title_color: col,
                lines: vec![
                    (pat.description().to_string(), pal::UI_TEXT),
                    (format!("Price from this trader: ¢{}", price), pal::WARN),
                ],
            };
            draw_button(
                r,
                rect,
                &lbl,
                11,
                selected,
                col,
                mouse,
                UiAction::TradeTogglePatent(pat),
                Some(hover),
                buttons,
                ui_hover,
            );
            ry += 52;
        }
    }

    let foot_y = py + ph - 52;
    r.draw_hline(x0, foot_y - 8, inner_w, pal::UI_BORDER);
    let net_gc = tr.net_credit_delta(mult);
    let balance_txt = if let Some(ref pt) = tr.pending_trade {
        format!(
            "Hauling Order Active: {} crate(s) left to deliver to Pad before Merchant departs!",
            pt.remaining_outbound_crates()
        )
    } else if net_gc > 0 {
        format!("Trade Balance: You RECEIVE +¢{} Coins upon Merchant departure", net_gc)
    } else if net_gc < 0 {
        let cost = -net_gc;
        if colony_gc >= cost {
            format!("Trade Balance: You PAY -¢{} Coins (Have ¢{})", cost, colony_gc)
        } else {
            format!(
                "Trade Balance: Need ¢{} Coins (Only have ¢{} — sell items to barter!)",
                cost, colony_gc
            )
        }
    } else {
        "Trade Balance: Even Barter (¢0)".to_string()
    };
    let bal_col = if tr.pending_trade.is_some() {
        pal::GOOD
    } else if net_gc < 0 && colony_gc < -net_gc {
        pal::DANGER
    } else if net_gc > 0 {
        pal::GOOD
    } else {
        Color::rgb(248, 212, 82)
    };
    r.draw_text_clipped(x0, foot_y - 2, inner_w, &balance_txt, 12, bal_col);

    draw_button(
        r,
        Rect::new(x0, foot_y + 18, 96, 26),
        "Clear Cart",
        11,
        false,
        pal::UI_MUTED,
        mouse,
        UiAction::TradeClearCart,
        None,
        buttons,
        ui_hover,
    );
    draw_button(
        r,
        Rect::new(x0 + 104, foot_y + 18, 134, 26),
        "× Dismiss Trader",
        11,
        false,
        pal::WARN,
        mouse,
        UiAction::DismissTrader,
        Some(HoverInfo {
            title: "Dismiss Merchant Ship".to_string(),
            title_color: pal::WARN,
            lines: vec![(
                "Send this Trader away early (refunds any partially delivered crates).".to_string(),
                pal::UI_TEXT,
            )],
        }),
        buttons,
        ui_hover,
    );
    let pot = world.config.pause_on_trade;
    let pot_lbl = if world.config.is_ironman() {
        if pot { "Trade: PAUSED (Lock)" } else { "Trade: LIVE (Lock)" }
    } else if pot {
        "Trade Pause: ON"
    } else {
        "Trade Pause: OFF"
    };
    draw_button(
        r,
        Rect::new(x0 + 246, foot_y + 18, 152, 26),
        pot_lbl,
        10,
        pot,
        if world.config.is_ironman() {
            pal::UI_MUTED
        } else if pot {
            pal::GOOD
        } else {
            pal::WARN
        },
        mouse,
        UiAction::TogglePauseOnTrade,
        Some(HoverInfo {
            title: "Pause While Trading".to_string(),
            title_color: pal::UI_ACCENT,
            lines: vec![(
                if world.config.is_ironman() {
                    "Locked to your PGC choice in 2i Ironman mode.".to_string()
                } else {
                    "Click to switch between PB1 Paused Trading and Live-Time Trading.".to_string()
                },
                pal::UI_TEXT,
            )],
        }),
        buttons,
        ui_hover,
    );
    let exec_lbl = if tr.pending_trade.is_some() {
        "HAULING TO PAD..."
    } else {
        "¢ CONFIRM TRADE"
    };
    draw_button(
        r,
        Rect::new(px + pw - 214, foot_y + 14, 200, 30),
        exec_lbl,
        13,
        tr.pending_trade.is_none(),
        if tr.pending_trade.is_some() {
            pal::UI_MUTED
        } else {
            pal::GOOD
        },
        mouse,
        if tr.pending_trade.is_some() {
            UiAction::CloseModal
        } else {
            UiAction::TradeExecute
        },
        None,
        buttons,
        ui_hover,
    );
}

pub fn draw_distress_modal(
    r: &mut Renderer,
    world: &World,
    mouse: (i32, i32),
    buttons: &mut Vec<UiButton>,
    rects: &mut Vec<Rect>,
    ui_hover: &mut Option<HoverInfo>,
) {
    let Some(ref call) = world.pending_distress else {
        return;
    };
    let sw = r.width();
    let sh = r.height();
    r.fill_rect_alpha(Rect::new(0, 0, sw, sh), Color::rgb(6, 8, 12), 0.72);
    let pw = 520.min(sw - 24);
    let ph = 330;
    let px = (sw - pw) / 2;
    let py = (sh - ph) / 2;
    let panel = Rect::new(px, py, pw, ph);
    r.fill_rect(panel, pal::UI_BG);
    r.stroke_rect(panel, pal::GOOD);
    rects.push(panel);

    let x = px + 16;
    let inner_w = pw - 32;
    let mut y = py + 14;
    r.draw_text_clipped(
        x,
        y,
        inner_w - 34,
        &format!("♫ Incoming Distress Call — {}", call.vessel_name),
        15,
        pal::GOOD,
    );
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
    y += 24;
    r.draw_hline(x, y, inner_w, pal::UI_BORDER);
    y += 10;

    r.draw_text_clipped(
        x,
        y,
        inner_w,
        &format!(
            "A crippled vessel requests docking ({} crew). Signal expires in {:.0}s.",
            call.survivors,
            call.expires_in.max(0.0)
        ),
        12,
        pal::UI_TEXT,
    );
    y += 22;
    r.draw_text_clipped(x, y, inner_w, "Requested Colony Assistance:", 12, pal::UI_ACCENT);
    y += 20;
    let mut ready_count = 0usize;
    let mut potential_pay = 0u16;
    for &aid in &call.needs {
        let avail = world.distress_aid_available(aid);
        if avail {
            ready_count += 1;
            potential_pay += aid.payout();
        }
        let col = if avail { pal::GOOD } else { pal::WARN };
        let status = if avail {
            format!("✓ {} (+¢{}) — Available", aid.name(), aid.payout())
        } else {
            format!("○ {} (+¢{}) — Facility/Stock missing", aid.name(), aid.payout())
        };
        r.draw_text_clipped(x + 8, y, inner_w - 8, &status, 11, col);
        y += 18;
    }
    y += 10;
    r.draw_text_clipped(
        x,
        y,
        inner_w,
        &format!(
            "Current Estimated Payout: ¢{} ({}/{} requests ready)",
            potential_pay,
            ready_count,
            call.needs.len()
        ),
        12,
        Color::rgb(248, 212, 82),
    );
    y += 18;
    if world.config.effective_reputation() {
        r.draw_text_clipped(
            x,
            y,
            inner_w,
            "Accepting & aiding boosts Reputation (+Rep). Rejecting lowers Reputation (-8).",
            11,
            pal::UI_MUTED,
        );
        y += 16;
    }
    if world.config.effective_plague() && world.config.plague_risk_pm > 0 {
        r.draw_text_clipped(
            x,
            y,
            inner_w,
            &format!(
                "Caution: Visitors carry a {} risk of Space Plague infection!",
                fmt_pm(world.config.plague_risk_pm)
            ),
            11,
            Color::rgb(168, 238, 108),
        );
    }

    let btn_y = py + ph - 44;
    let half = (inner_w - 12) / 2;
    draw_button(
        r,
        Rect::new(x, btn_y, half, 30),
        "✓ Accept & Offer Aid",
        12,
        true,
        pal::GOOD,
        mouse,
        UiAction::AcceptDistress,
        None,
        buttons,
        ui_hover,
    );
    draw_button(
        r,
        Rect::new(x + half + 12, btn_y, half, 30),
        "× Reject Distress Call",
        12,
        false,
        pal::DANGER,
        mouse,
        UiAction::RejectDistress,
        None,
        buttons,
        ui_hover,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn draw_config_modal(
    r: &mut Renderer,
    cfg: &GameConfig,
    tab: ConfigTab,
    mouse: (i32, i32),
    buttons: &mut Vec<UiButton>,
    rects: &mut Vec<Rect>,
    ui_hover: &mut Option<HoverInfo>,
) {
    let sw = r.width();
    let sh = r.height();
    r.fill_rect(Rect::new(0, 0, sw, sh), Color::rgb(9, 12, 18));
    let pw = 956.min(sw - 20);
    let ph = 656.min(sh - 20);
    let px = (sw - pw) / 2;
    let py = (sh - ph) / 2;
    let panel = Rect::new(px, py, pw, ph);
    r.fill_rect(panel, pal::UI_BG);
    r.stroke_rect(
        panel,
        if cfg.is_ironman() {
            pal::DANGER
        } else {
            pal::UI_ACCENT
        },
    );
    rects.push(panel);

    let x0 = px + 16;
    let inner_w = pw - 32;
    let mut y = py + 12;
    r.draw_text_clipped(
        x0,
        y,
        inner_w - 34,
        "Pre-Game Configurator (v0.5 PB1 Edition) — Hold SHIFT + Click ‹/› for 0.1% Micro-Steps",
        15,
        pal::UI_ACCENT,
    );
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

    r.draw_text(x0, y + 4, "Presets:", 11, pal::UI_MUTED);
    let presets = [
        ("Desert", PlanetPreset::DesertWorld, Color::rgb(236, 174, 88)),
        ("Storm World", PlanetPreset::StormWorld, Color::rgb(112, 206, 255)),
        ("Gas Moon (0 Wind)", PlanetPreset::GasGiantMoon, Color::rgb(176, 146, 248)),
        ("ULTRA Nightmare", PlanetPreset::NightmareUltra, pal::DANGER),
        ("Sandbox (1n)", PlanetPreset::PeacefulSandbox, pal::GOOD),
    ];
    let mut pre_x = x0 + 62;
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
        pre_x += bw + 6;
    }
    y += 28;

    let tab_w = (inner_w - 18) / 4;
    for (i, t) in ConfigTab::ALL.iter().enumerate() {
        let rect = Rect::new(x0 + (i as i32) * (tab_w + 6), y, tab_w, 26);
        let active = tab == *t;
        draw_button(
            r,
            rect,
            t.name(),
            11,
            active,
            if active { pal::WARN } else { pal::UI_TEXT },
            mouse,
            UiAction::SelectConfigTab(*t),
            None,
            buttons,
            ui_hover,
        );
    }
    y += 32;
    r.draw_hline(x0, y, inner_w, pal::UI_BORDER);
    y += 10;

    let col_gap = 20;
    let col_w = (inner_w - col_gap) / 2;
    let lx = x0;
    let rx = x0 + col_w + col_gap;

    match tab {
        ConfigTab::ModeAndRules => {
            let mut ly = y;
            r.draw_text_clipped(lx, ly, col_w, "Game Mode (1n / 2n / 2i / 3n)", 13, pal::WARN);
            ly += 22;
            let cw = 236;
            let lcx = lx + col_w - cw;
            r.draw_text_clipped(lx, ly + 4, col_w - cw - 6, "Main Game Mode:", 11, pal::UI_TEXT);
            draw_stepper(
                r,
                lcx,
                ly,
                cw,
                cfg.game_mode.name(),
                if cfg.is_ironman() {
                    pal::DANGER
                } else if cfg.is_pure_pb1() {
                    pal::WARN
                } else if cfg.has_custom_priorities() {
                    pal::GOOD
                } else {
                    pal::UI_ACCENT
                },
                mouse,
                UiAction::ConfigAction(ConfigEdit::StepGameMode(-1)),
                UiAction::ConfigAction(ConfigEdit::StepGameMode(1)),
                buttons,
                ui_hover,
            );
            ly += 28;

            let mode_box = Rect::new(lx, ly, col_w, 134);
            r.fill_rect(
                mode_box,
                if cfg.is_ironman() {
                    Color::rgb(42, 16, 18)
                } else {
                    Color::rgb(16, 20, 28)
                },
            );
            r.stroke_rect(
                mode_box,
                if cfg.is_ironman() {
                    pal::DANGER
                } else if cfg.is_pure_pb1() {
                    pal::WARN
                } else {
                    pal::UI_BORDER
                },
            );
            match cfg.game_mode {
                GameMode::Standard => {
                    r.draw_text_clipped(lx + 8, ly + 6, col_w - 16, "1n: STANDARD (CASUAL) RULES:", 11, pal::UI_ACCENT);
                    r.draw_text_clipped(lx + 8, ly + 23, col_w - 16, "• Automatic wireless power/water links within 11 tiles.", 10, pal::UI_TEXT);
                    r.draw_text_clipped(lx + 8, ly + 38, col_w - 16, "• Emergency repairs, raw veggies edible, passive HP regen.", 10, pal::UI_TEXT);
                    r.draw_text_clipped(lx + 8, ly + 53, col_w - 16, "• Streamlined Telescope/Laser rules; Pause anytime (P).", 10, pal::UI_TEXT);
                    r.draw_text_clipped(lx + 8, ly + 68, col_w - 16, "• All QoL features ON by default (toggle any at right).", 10, pal::GOOD);
                    r.draw_text_clipped(lx + 8, ly + 83, col_w - 16, "• Manual Save/Load, Custom Seeds & Unlimited Maps allowed.", 10, pal::UI_MUTED);
                }
                GameMode::ClassicNormal => {
                    r.draw_text_clipped(lx + 8, ly + 6, col_w - 16, "2n: CLASSIC (PB1 STRICT — CONFIGURABLE QoL):", 11, pal::WARN);
                    r.draw_text_clipped(lx + 8, ly + 23, col_w - 16, "• Defaults to authentic PB1 (salvage Lander, manual Alerts, 3 Bots,", 10, pal::UI_TEXT);
                    r.draw_text_clipped(lx + 8, ly + 38, col_w - 16, "  no Bot->Bot repair, PB1 Engineer-only Telescopes & Cables).", 10, pal::UI_TEXT);
                    r.draw_text_clipped(lx + 8, ly + 53, col_w - 16, "• Any QoL feature can be toggled ON at right before launch!", 10, pal::GOOD);
                    r.draw_text_clipped(lx + 8, ly + 68, col_w - 16, "• Tactical Pause (P), Save/Load, Custom Seeds & Unlimited Maps.", 10, pal::UI_ACCENT);
                    r.draw_text_clipped(lx + 8, ly + 83, col_w - 16, "• Default: Non-predestined RNG on Load for save-scumming.", 10, pal::UI_MUTED);
                }
                GameMode::ClassicIronman => {
                    r.draw_text_clipped(lx + 8, ly + 6, col_w - 16, "2i: CLASSIC IRONMAN (MAXIMUM PB1 FIDELITY):", 11, pal::DANGER);
                    r.draw_text_clipped(lx + 8, ly + 23, col_w - 16, "• Pure PB1 rules LOCKED: salvage Lander, manual CC Alerts, 3 Bots,", 10, pal::UI_TEXT);
                    r.draw_text_clipped(lx + 8, ly + 38, col_w - 16, "  no Bot->Bot repair, Engineer-only Telescopes (60%-99%), Cables.", 10, pal::UI_TEXT);
                    r.draw_text_clipped(lx + 8, ly + 53, col_w - 16, "• Unmodded PB1 Pause: NO tactical pause (Trading pauses by default).", 10, pal::WARN);
                    r.draw_text_clipped(lx + 8, ly + 68, col_w - 16, "• Encrypted exit-only save deleted on load; fixed valley map; MOB 2-4.", 10, pal::DANGER);
                    r.draw_text_clipped(lx + 8, ly + 83, col_w - 16, "• Secret random seed; ALL random events PRECOMPUTED from start!", 10, pal::WARN);
                    r.draw_text_clipped(lx + 8, ly + 98, col_w - 16, "• Game ALWAYS ends when the last human colonist perishes.", 10, pal::UI_MUTED);
                }
                GameMode::ClassicCustomPrio => {
                    r.draw_text_clipped(lx + 8, ly + 6, col_w - 16, "3n: CLASSIC+ (CUSTOM PRIORITIES & QoL EXTRAS):", 11, pal::GOOD);
                    r.draw_text_clipped(lx + 8, ly + 23, col_w - 16, "• Classic strict economy + Cables + PB1 Engineer Telescopes.", 10, pal::UI_TEXT);
                    r.draw_text_clipped(lx + 8, ly + 38, col_w - 16, "• Unlocks live 'Prio' AI matrix (incl. Engineer Scpe priority) + Pause.", 10, pal::GOOD);
                    r.draw_text_clipped(lx + 8, ly + 53, col_w - 16, "• All QoL features (Shelter Lander, Auto-Evac, Extra Bots, Bot->Bot", 10, pal::UI_TEXT);
                    r.draw_text_clipped(lx + 8, ly + 68, col_w - 16, "  repair, Stretchers, etc.) ON by default — toggle any at right!", 10, pal::UI_ACCENT);
                    r.draw_text_clipped(lx + 8, ly + 83, col_w - 16, "• Manual Save/Load, Custom Seeds & Unlimited Maps supported.", 10, pal::UI_MUTED);
                }
            }
            ly += 146;

            r.draw_text_clipped(lx, ly, col_w, "Random Seed & Event Determinism", 13, pal::WARN);
            ly += 22;
            if cfg.is_ironman() {
                let sbox = Rect::new(lx, ly, col_w, 108);
                r.fill_rect(sbox, Color::rgb(38, 18, 22));
                r.stroke_rect(sbox, pal::DANGER);
                r.draw_text_clipped(lx + 8, ly + 8, col_w - 16, "2i IRONMAN RNG LOCK:", 11, pal::DANGER);
                r.draw_text_clipped(lx + 8, ly + 26, col_w - 16, "• Custom Seed is hidden & disabled to prevent seed-scouting.", 10, pal::UI_TEXT);
                r.draw_text_clipped(lx + 8, ly + 42, col_w - 16, "• A fresh secret OS-entropy seed is generated on every new launch.", 10, pal::UI_TEXT);
                r.draw_text_clipped(lx + 8, ly + 58, col_w - 16, "• Once started, the entire random event sequence is PRECOMPUTED", 10, pal::WARN);
                r.draw_text_clipped(lx + 8, ly + 74, col_w - 16, "  and saved encrypted so events can never be rerolled.", 10, pal::WARN);
            } else {
                r.draw_text_clipped(lx, ly + 4, col_w - cw - 6, "Custom Seed (0=Rand):", 11, pal::UI_TEXT);
                let seed_lbl = if cfg.custom_seed == 0 {
                    "RANDOM (New)".to_string()
                } else {
                    format!("#{}", cfg.custom_seed)
                };
                draw_fine_stepper(
                    r,
                    lcx,
                    ly,
                    cw - 42,
                    &seed_lbl,
                    if cfg.custom_seed == 0 {
                        pal::GOOD
                    } else {
                        pal::UI_ACCENT
                    },
                    mouse,
                    UiAction::ConfigAction(ConfigEdit::AdjustCustomSeed(-100)),
                    UiAction::ConfigAction(ConfigEdit::AdjustCustomSeed(-1)),
                    UiAction::ConfigAction(ConfigEdit::AdjustCustomSeed(1)),
                    UiAction::ConfigAction(ConfigEdit::AdjustCustomSeed(100)),
                    buttons,
                    ui_hover,
                );
                draw_button(
                    r,
                    Rect::new(lcx + cw - 38, ly, 38, 22),
                    "Rnd",
                    10,
                    cfg.custom_seed == 0,
                    pal::GOOD,
                    mouse,
                    UiAction::ConfigAction(ConfigEdit::ResetCustomSeed),
                    None,
                    buttons,
                    ui_hover,
                );
                ly += 30;

                r.draw_text_clipped(lx, ly + 4, col_w - cw - 6, "Event RNG on Load:", 11, pal::UI_TEXT);
                draw_button(
                    r,
                    Rect::new(lcx, ly, cw, 24),
                    if cfg.free_savescum_rng {
                        "NOT PREDESTINED (Save-Scum ON)"
                    } else {
                        "PREDESTINED (Fixed Stream)"
                    },
                    10,
                    cfg.free_savescum_rng,
                    if cfg.free_savescum_rng {
                        pal::GOOD
                    } else {
                        pal::WARN
                    },
                    mouse,
                    UiAction::ConfigAction(ConfigEdit::ToggleFreeSavescumRng),
                    Some(HoverInfo {
                        title: "Reload RNG Behavior (2n / 1n / 3n)".to_string(),
                        title_color: pal::UI_ACCENT,
                        lines: vec![
                            ("ON (Default): Reloading a save re-rolls future random events for effective save-scumming.".to_string(), pal::GOOD),
                            ("OFF: Random event sequence stays precomputed & fixed across reloads.".to_string(), pal::WARN),
                        ],
                    }),
                    buttons,
                    ui_hover,
                );
                ly += 32;
                r.draw_text_clipped(
                    lx,
                    ly,
                    col_w,
                    "• Set a fixed Custom Seed (>0) to replay the exact same planet & events.",
                    10,
                    pal::UI_MUTED,
                );
                r.draw_text_clipped(
                    lx,
                    ly + 15,
                    col_w,
                    "• Leave Seed at 0 (RANDOM) for a fresh planet on every new campaign.",
                    10,
                    pal::UI_MUTED,
                );
            }

            let mut ry = y;
            r.draw_text_clipped(rx, ry, col_w, "World, Blueprints & Campaign Rules", 13, pal::WARN);
            ry += 20;
            let rcx = rx + col_w - cw;

            r.draw_text_clipped(rx, ry + 4, col_w - cw - 6, "Start Scenario:", 11, pal::UI_TEXT);
            draw_stepper(
                r,
                rcx,
                ry,
                cw,
                cfg.start_mode.name(),
                pal::UI_ACCENT,
                mouse,
                UiAction::ConfigAction(ConfigEdit::ToggleStartMode),
                UiAction::ConfigAction(ConfigEdit::ToggleStartMode),
                buttons,
                ui_hover,
            );
            ry += 25;

            r.draw_text_clipped(rx, ry + 4, col_w - cw - 6, "World Map Size:", 11, pal::UI_TEXT);
            draw_stepper(
                r,
                rcx,
                ry,
                cw,
                cfg.map_size.name(),
                pal::GOOD,
                mouse,
                UiAction::ConfigAction(ConfigEdit::StepMapSize(-1)),
                UiAction::ConfigAction(ConfigEdit::StepMapSize(1)),
                buttons,
                ui_hover,
            );
            ry += 25;

            r.draw_text_clipped(rx, ry + 4, col_w - cw - 6, "Starting Blueprints:", 11, pal::UI_TEXT);
            draw_stepper(
                r,
                rcx,
                ry,
                cw,
                cfg.starting_blueprints.name(),
                Color::rgb(248, 212, 82),
                mouse,
                UiAction::ConfigAction(ConfigEdit::StepStartBlueprints(-1)),
                UiAction::ConfigAction(ConfigEdit::StepStartBlueprints(1)),
                buttons,
                ui_hover,
            );
            ry += 25;

            r.draw_text_clipped(rx, ry + 4, col_w - cw - 6, "Game Over Condition:", 11, pal::UI_TEXT);
            let go_lbl = if cfg.is_ironman() {
                "Last Human (2i Ironman Lock)".to_string()
            } else {
                cfg.game_over_cond.name().to_string()
            };
            draw_stepper(
                r,
                rcx,
                ry,
                cw,
                &go_lbl,
                if cfg.is_ironman() { pal::DANGER } else { pal::WARN },
                mouse,
                UiAction::ConfigAction(ConfigEdit::ToggleGameOverCond),
                UiAction::ConfigAction(ConfigEdit::ToggleGameOverCond),
                buttons,
                ui_hover,
            );
            ry += 25;

            r.draw_text_clipped(rx, ry + 4, col_w - cw - 6, "Auto-Pause Disasters:", 11, pal::UI_TEXT);
            let ap_lbl = if cfg.is_ironman() {
                "LOCKED OFF (2i PB1 Rules)"
            } else if cfg.auto_pause_disasters {
                "ON (Alerts Pause Game)"
            } else {
                "OFF"
            };
            draw_button(
                r,
                Rect::new(rcx, ry, cw, 22),
                ap_lbl,
                10,
                cfg.effective_auto_pause(),
                if cfg.is_ironman() {
                    pal::UI_MUTED.dim(0.6)
                } else if cfg.auto_pause_disasters {
                    pal::GOOD
                } else {
                    pal::UI_MUTED
                },
                mouse,
                UiAction::ConfigAction(ConfigEdit::ToggleAutoPauseDisasters),
                None,
                buttons,
                ui_hover,
            );
            ry += 25;

            let mob_range_hint = if cfg.is_ironman() { "(2-4)" } else { "(1-8)" };
            r.draw_text_clipped(
                rx,
                ry + 4,
                col_w - cw - 6,
                &format!("Max MOBs/Tile {}:", mob_range_hint),
                11,
                pal::UI_TEXT,
            );
            draw_stepper(
                r,
                rcx,
                ry,
                cw,
                &format!("{} unit(s) / tile", cfg.max_mobs_per_tile),
                pal::UI_ACCENT,
                mouse,
                UiAction::ConfigAction(ConfigEdit::AdjustMaxMobsPerTile(-1)),
                UiAction::ConfigAction(ConfigEdit::AdjustMaxMobsPerTile(1)),
                buttons,
                ui_hover,
            );
            ry += 25;

            r.draw_text_clipped(rx, ry + 4, col_w - cw - 6, "Pause While Trading:", 11, pal::UI_TEXT);
            draw_button(
                r,
                Rect::new(rcx, ry, cw, 22),
                if cfg.pause_on_trade {
                    "PAUSED (PB1 Default)"
                } else {
                    "LIVE TIME (Realism Challenge)"
                },
                10,
                cfg.pause_on_trade,
                if cfg.pause_on_trade { pal::GOOD } else { pal::WARN },
                mouse,
                UiAction::ConfigAction(ConfigEdit::TogglePauseOnTrade),
                Some(HoverInfo {
                    title: "Pause While Trading".to_string(),
                    title_color: pal::UI_ACCENT,
                    lines: vec![
                        ("Default ON (original PB1 pauses while trading).".to_string(), pal::GOOD),
                        ("Turn OFF for real-time trading challenge. Locked in 2i once started; changeable in-game in 1n/2n/3n.".to_string(), pal::UI_TEXT),
                    ],
                }),
                buttons,
                ui_hover,
            );
            ry += 28;

            r.draw_hline(rx, ry, col_w, pal::UI_BORDER);
            ry += 8;

            if cfg.is_ironman() {
                r.draw_text_clipped(
                    rx,
                    ry,
                    col_w,
                    "2i Ironman — Pure PB1 Rules Locked:",
                    12,
                    pal::DANGER,
                );
                ry += 20;
                let notes = [
                    "• PB1 Colony Lander (non-enterable, 0 O2 / 0 Power — salvage only).",
                    "• Manual Yellow/Red Alerts via Control Center (Auto-Evac OFF).",
                    "• Strictly 3 PB1 Bots only (Carrier, Constructor, Driller; die at 0%).",
                    "• Constructor Bots CANNOT repair other Bots (Engineers/Pods only).",
                    "• Engineer-only Telescope Consoles (1=60% .. 5=99%), Laser radius 28.",
                    "• Fixed valley map only (no Unlimited Chunks), MOB cap 2-4.",
                    "• Non-PB1 extras (Stretchers, Plague, Distress, Huge Tier) OFF.",
                ];
                for n in notes {
                    r.draw_text_clipped(rx, ry, col_w, n, 10, pal::UI_TEXT);
                    ry += 16;
                }
            } else {
                let heading = if cfg.game_mode == GameMode::ClassicNormal {
                    "2n Rules & QoL Toggles (Defaults = Pure PB1; Change Any!):"
                } else {
                    "Rules & QoL Toggles (Defaults = asciiBase QoL; Change Any!):"
                };
                r.draw_text_clipped(
                    rx,
                    ry,
                    col_w,
                    heading,
                    11,
                    if cfg.game_mode == GameMode::ClassicNormal {
                        pal::WARN
                    } else {
                        pal::GOOD
                    },
                );
                ry += 19;

                let toggles: [(&str, bool, ConfigEdit, &str); 10] = [
                    (
                        if cfg.pb1_lander { "Lander: PB1" } else { "Lander: Shelter" },
                        !cfg.pb1_lander,
                        ConfigEdit::TogglePb1Lander,
                        "PB1: Salvage-only (0 O2/Power). Shelter: Pressurized cabin + trickle power.",
                    ),
                    (
                        if cfg.auto_evacuate { "Alerts: Auto-Evac" } else { "Alerts: Manual CC" },
                        cfg.auto_evacuate,
                        ConfigEdit::ToggleAutoEvac,
                        "Manual CC (PB1): Control Center required for Yellow/Red Alerts. Auto-Evac: Automatic.",
                    ),
                    (
                        if cfg.extended_bots { "Bots: All 5" } else { "Bots: PB1 (3)" },
                        cfg.extended_bots,
                        ConfigEdit::ToggleExtendedBots,
                        "PB1 (3): Carrier, Constructor, Driller only. All 5: adds Worker & Guard Bots.",
                    ),
                    (
                        if cfg.enable_stretchers { "Stretchers: ON" } else { "Stretchers: OFF" },
                        cfg.enable_stretchers,
                        ConfigEdit::ToggleStretchers,
                        "ON: Outdoor Downed state & 2-unit Stretcher rescues. OFF: PB1 instant death.",
                    ),
                    (
                        if cfg.bot_repairs_bots { "Bot->Bot Rpr: ON" } else { "Bot->Bot Rpr: OFF" },
                        cfg.bot_repairs_bots,
                        ConfigEdit::ToggleBotRepairsBots,
                        "OFF (PB1): Only human Engineers & Auto-Repair Pods repair Bots. ON: Constructor Bots too.",
                    ),
                    (
                        if cfg.enable_plague { "Space Plague: ON" } else { "Space Plague: OFF" },
                        cfg.enable_plague,
                        ConfigEdit::TogglePlague,
                        "ON: Visitors can carry contagious Space Plague.",
                    ),
                    (
                        if cfg.enable_distress_and_rep { "Distress/Rep: ON" } else { "Distress/Rep: OFF" },
                        cfg.enable_distress_and_rep,
                        ConfigEdit::ToggleDistressAndRep,
                        "ON: Radio Distress Call missions & Reputation rating.",
                    ),
                    (
                        if cfg.enable_huge_tier { "Huge Tier: ON" } else { "Huge Tier: OFF" },
                        cfg.enable_huge_tier,
                        ConfigEdit::ToggleHugeTier,
                        "ON: Unlocks 4th (Huge) building tier & Huge Patents.",
                    ),
                    (
                        if cfg.enable_picky_visitors { "Picky Guests: ON" } else { "Picky Guests: OFF" },
                        cfg.enable_picky_visitors,
                        ConfigEdit::TogglePickyVisitors,
                        "ON: Some visitors demand tables & 1-exit quiet dormitories.",
                    ),
                    (
                        if cfg.enable_bot_tether { "Bot Tether: ON" } else { "Bot Tether: OFF" },
                        cfg.enable_bot_tether,
                        ConfigEdit::ToggleBotTether,
                        "ON: Idle outdoor bots stay near Airlocks within set range.",
                    ),
                ];

                let half_w = (col_w - 8) / 2;
                for (idx, (lbl, highlight, edit, desc)) in toggles.iter().enumerate() {
                    let tx = rx + (idx as i32 % 2) * (half_w + 8);
                    let ty = ry + (idx as i32 / 2) * 26;
                    let col = if *highlight { pal::GOOD } else { pal::UI_MUTED };
                    draw_button(
                        r,
                        Rect::new(tx, ty, half_w, 22),
                        lbl,
                        10,
                        *highlight,
                        col,
                        mouse,
                        UiAction::ConfigAction(*edit),
                        Some(HoverInfo {
                            title: (*lbl).to_string(),
                            title_color: col,
                            lines: vec![((*desc).to_string(), pal::UI_TEXT)],
                        }),
                        buttons,
                        ui_hover,
                    );
                }
            }
        }
        ConfigTab::CrewAndBots => {
            let mut ly = y;
            r.draw_text_clipped(lx, ly, col_w, "Starting Human Crew (1 to 24 Colonists)", 13, pal::WARN);
            ly += 24;
            r.draw_text_clipped(lx, ly + 4, col_w - 180, "Initial Human Colonists:", 11, pal::UI_TEXT);
            draw_stepper(
                r,
                lx + col_w - 170,
                ly,
                170,
                &format!("{} Colonist(s)", cfg.initial_crew),
                pal::GOOD,
                mouse,
                UiAction::ConfigAction(ConfigEdit::AdjustCrew(-1)),
                UiAction::ConfigAction(ConfigEdit::AdjustCrew(1)),
                buttons,
                ui_hover,
            );
            ly += 34;

            let counts = cfg.crew_pct.compute_counts(cfg.initial_crew);
            let sum_pm = cfg.crew_pct.total_pm();
            r.draw_text_clipped(
                lx,
                ly,
                col_w,
                &format!(
                    "Role Weights (Sum {}.{}% -> Exact Starting Roster):",
                    sum_pm / 10,
                    sum_pm % 10
                ),
                11,
                pal::UI_MUTED,
            );
            ly += 22;

            let role_pms = [
                cfg.crew_pct.worker_pm,
                cfg.crew_pct.biologist_pm,
                cfg.crew_pct.engineer_pm,
                cfg.crew_pct.medic_pm,
                cfg.crew_pct.guard_pm,
            ];
            for (i, role) in ColonistRole::ALL.iter().enumerate() {
                r.draw_text_clipped(
                    lx + 4,
                    ly + 4,
                    col_w - 200,
                    &format!("{}  ->  {}", role.name(), counts[i]),
                    12,
                    role.color(),
                );
                draw_fine_stepper(
                    r,
                    lx + col_w - 190,
                    ly,
                    190,
                    &fmt_pm(role_pms[i]),
                    role.color(),
                    mouse,
                    UiAction::ConfigAction(ConfigEdit::AdjustRolePm(i, -100)),
                    UiAction::ConfigAction(ConfigEdit::AdjustRolePm(i, -10)),
                    UiAction::ConfigAction(ConfigEdit::AdjustRolePm(i, 10)),
                    UiAction::ConfigAction(ConfigEdit::AdjustRolePm(i, 100)),
                    buttons,
                    ui_hover,
                );
                ly += 32;
            }

            let mut ry = y;
            let ext = cfg.effective_extended_bots();
            r.draw_text_clipped(
                rx,
                ry,
                col_w,
                &format!(
                    "Exact Starting Robots ({} — Total: {})",
                    if ext { "All 5 Roles" } else { "PB1 Core 3 Only" },
                    cfg.starter_bots.total()
                ),
                13,
                pal::WARN,
            );
            ry += 26;

            let bot_rows = [
                (
                    0usize,
                    "Worker Bots",
                    "Smelt, refine, mine, haul & man consoles (Extended)",
                    cfg.starter_bots.worker,
                    Color::rgb(242, 224, 112),
                    ext,
                ),
                (
                    1,
                    "Carrier Bots",
                    "High-speed logistics & crate storage (PB1 Core)",
                    cfg.starter_bots.carrier,
                    Color::rgb(246, 174, 82),
                    true,
                ),
                (
                    2,
                    "Constructor Bots",
                    "Rapid construction & life-support repairs (PB1 Core)",
                    cfg.starter_bots.constructor,
                    Color::rgb(138, 198, 255),
                    true,
                ),
                (
                    3,
                    "Driller Bots",
                    "1.65x speed safe Ore Mine extraction (PB1 Core)",
                    cfg.starter_bots.driller,
                    Color::rgb(228, 146, 108),
                    true,
                ),
                (
                    4,
                    "Guard Bots",
                    "Integrated laser turret — anti-raider unit (Extended)",
                    cfg.starter_bots.guard,
                    Color::rgb(174, 134, 255),
                    ext,
                ),
            ];
            for (idx, name, desc, val, col, allowed) in bot_rows {
                let eff_col = if allowed { col } else { pal::UI_MUTED.dim(0.5) };
                r.draw_text_clipped(rx + 4, ry + 2, col_w - 144, name, 12, eff_col);
                r.draw_text_clipped(
                    rx + 4,
                    ry + 18,
                    col_w - 144,
                    if allowed { desc } else { "Disabled (PB1-only bots active)" },
                    10,
                    pal::UI_MUTED,
                );
                let val_lbl = if allowed {
                    format!("{} Unit(s)", val)
                } else {
                    "OFF (PB1)".to_string()
                };
                draw_stepper(
                    r,
                    rx + col_w - 134,
                    ry + 4,
                    134,
                    &val_lbl,
                    eff_col,
                    mouse,
                    UiAction::ConfigAction(ConfigEdit::AdjustBotRole(idx, -1)),
                    UiAction::ConfigAction(ConfigEdit::AdjustBotRole(idx, 1)),
                    buttons,
                    ui_hover,
                );
                ry += 44;
            }
        }
        ConfigTab::CargoAndCrates => {
            let mut ly = y;
            r.draw_text_clipped(lx, ly, col_w, "Initial Lander Cargo", 13, pal::WARN);
            ly += 24;
            let stretchers_on = cfg.effective_stretchers();
            let cargo_rows = [
                (0usize, "Metal", cfg.resources.metal as u16, ResourceKind::Metal.color(), true),
                (1, "Bioplastic", cfg.resources.bioplastic as u16, ResourceKind::Bioplastic.color(), true),
                (2, "Prepared Meals", cfg.resources.meals as u16, ResourceKind::Meal.color(), true),
                (3, "Spare Parts", cfg.resources.spares as u16, ResourceKind::Spares.color(), true),
                (4, "Medical Supplies", cfg.resources.med_supplies as u16, ResourceKind::MedicalSupplies.color(), true),
                (5, "Semiconductors", cfg.resources.semiconductors as u16, ResourceKind::Semiconductors.color(), true),
                (6, "Medical Stretchers", cfg.resources.stretchers as u16, ResourceKind::Stretcher.color(), stretchers_on),
                (7, "Coins (1 Combined Crate)", cfg.resources.credits, ResourceKind::Credit.color(), true),
            ];
            for (idx, name, val, col, enabled) in cargo_rows {
                let ecol = if enabled { col } else { pal::UI_MUTED.dim(0.5) };
                r.draw_text_clipped(lx + 4, ly + 4, col_w - 196, name, 12, ecol);
                let val_str = if !enabled {
                    "OFF (PB1)".to_string()
                } else if idx == 7 {
                    format!("¢{}", val)
                } else {
                    format!("{}", val)
                };
                draw_fine_stepper(
                    r,
                    lx + col_w - 188,
                    ly,
                    188,
                    &val_str,
                    ecol,
                    mouse,
                    UiAction::ConfigAction(ConfigEdit::AdjustRes(idx, -5)),
                    UiAction::ConfigAction(ConfigEdit::AdjustRes(idx, -1)),
                    UiAction::ConfigAction(ConfigEdit::AdjustRes(idx, 1)),
                    UiAction::ConfigAction(ConfigEdit::AdjustRes(idx, 5)),
                    buttons,
                    ui_hover,
                );
                ly += 31;
            }

            let mut ry = y;
            r.draw_text_clipped(rx, ry, col_w, "Resource Crate Durability (Days)", 13, pal::WARN);
            ry += 26;
            let cw = 190;
            let rcx = rx + col_w - cw;
            r.draw_text_clipped(rx, ry + 4, col_w - cw - 6, "Crafted Crate Base Days:", 11, pal::UI_TEXT);
            draw_fine_stepper(
                r,
                rcx,
                ry,
                cw,
                &fmt_tenths(cfg.crafted_crate_days_tenths, "d"),
                if cfg.is_ironman() { pal::UI_MUTED } else { pal::WARN },
                mouse,
                UiAction::ConfigAction(ConfigEdit::AdjustCraftedDays(-10)),
                UiAction::ConfigAction(ConfigEdit::AdjustCraftedDays(-5)),
                UiAction::ConfigAction(ConfigEdit::AdjustCraftedDays(5)),
                UiAction::ConfigAction(ConfigEdit::AdjustCraftedDays(10)),
                buttons,
                ui_hover,
            );
            ry += 32;

            r.draw_text_clipped(rx, ry + 4, col_w - cw - 6, "Primary Crate Multiplier:", 11, pal::UI_TEXT);
            let pm_lbl = if cfg.is_ironman() {
                "1.5x (2i Lock)".to_string()
            } else {
                fmt_tenths(cfg.primary_crate_mult_tenths, "x")
            };
            draw_fine_stepper(
                r,
                rcx,
                ry,
                cw,
                &pm_lbl,
                if cfg.is_ironman() { pal::UI_MUTED } else { pal::UI_ACCENT },
                mouse,
                UiAction::ConfigAction(ConfigEdit::AdjustPrimaryMult(-10)),
                UiAction::ConfigAction(ConfigEdit::AdjustPrimaryMult(-5)),
                UiAction::ConfigAction(ConfigEdit::AdjustPrimaryMult(5)),
                UiAction::ConfigAction(ConfigEdit::AdjustPrimaryMult(10)),
                buttons,
                ui_hover,
            );
            ry += 38;

            let eff_crafted = cfg.crafted_crate_days();
            let eff_primary = eff_crafted * cfg.primary_crate_mult();
            let dbox = Rect::new(rx, ry, col_w, 128);
            r.fill_rect(dbox, Color::rgb(16, 20, 28));
            r.stroke_rect(dbox, pal::UI_BORDER);
            r.draw_text_clipped(
                rx + 10,
                ry + 8,
                col_w - 20,
                &format!(
                    "Planet Harshness Divisor: {:.2}x (from Storm & Meteor rates)",
                    cfg.harshness_factor()
                ),
                11,
                pal::UI_ACCENT,
            );
            r.draw_text_clipped(
                rx + 10,
                ry + 28,
                col_w - 20,
                &format!("Effective Outdoor Crafted Crate Lifetime: {:.1} days", eff_crafted),
                11,
                pal::WARN,
            );
            r.draw_text_clipped(
                rx + 10,
                ry + 46,
                col_w - 20,
                &format!("Effective Outdoor Primary Crate Lifetime: {:.1} days", eff_primary),
                11,
                pal::GOOD,
            );
            r.draw_text_clipped(
                rx + 10,
                ry + 68,
                col_w - 20,
                "• Storage Domes hold 2 crates/interior floor tile & halt decay.",
                10,
                pal::UI_TEXT,
            );
            r.draw_text_clipped(
                rx + 10,
                ry + 84,
                col_w - 20,
                "• All ¢1 Coins combine into 1 single Coin Crate (¢1 trade unit).",
                10,
                Color::rgb(248, 212, 82),
            );
            r.draw_text_clipped(
                rx + 10,
                ry + 100,
                col_w - 20,
                "• In 2i Ironman, durability sliders are locked to PB1 defaults.",
                10,
                pal::DANGER,
            );
        }
        ConfigTab::PlanetAndRisks => {
            let mut ly = y;
            r.draw_text_clipped(lx, ly, col_w, "Solar, Wind, Storms & Meteors (Up to 400%!)", 13, pal::WARN);
            ly += 22;
            let sw_w = 188;
            let sx = lx + col_w - sw_w;

            r.draw_text_clipped(lx, ly + 4, col_w - sw_w - 6, "Day / Night Cycle:", 11, pal::UI_TEXT);
            draw_button(
                r,
                Rect::new(sx, ly, sw_w, 22),
                if cfg.day_night_enabled {
                    "ENABLED (Night = 0 Solar)"
                } else {
                    "DISABLED (Always Day)"
                },
                10,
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
            ly += 27;

            r.draw_text_clipped(lx, ly + 4, col_w - sw_w - 6, "Dust & Electric Storms:", 11, pal::UI_TEXT);
            draw_button(
                r,
                Rect::new(sx, ly, sw_w, 22),
                if cfg.storms_enabled { "ENABLED" } else { "DISABLED" },
                10,
                cfg.storms_enabled,
                if cfg.storms_enabled { pal::WARN } else { pal::UI_MUTED },
                mouse,
                UiAction::ConfigAction(ConfigEdit::ToggleStorms),
                None,
                buttons,
                ui_hover,
            );
            ly += 27;

            let left_sliders: [(&str, u16, Color, fn(i16) -> ConfigEdit); 7] = [
                ("Solar Energy:", cfg.solar_level_pm, Color::rgb(248, 212, 92), ConfigEdit::AdjustSolarPm),
                ("Base Wind (0%=Vacuum):", cfg.wind_level_pm, Color::rgb(138, 222, 248), ConfigEdit::AdjustWindPm),
                ("Wind Variability:", cfg.wind_variability_pm, Color::rgb(138, 222, 248), ConfigEdit::AdjustWindVarPm),
                ("Gas Giant Eclipses:", cfg.eclipse_rate_pm, Color::rgb(184, 152, 248), ConfigEdit::AdjustEclipsePm),
                ("Storm Frequency:", cfg.storm_rate_pm, pal::WARN, ConfigEdit::AdjustStormPm),
                ("Electric Storm Share:", cfg.electric_storm_share_pm, Color::rgb(112, 228, 255), ConfigEdit::AdjustElectricSharePm),
                ("Meteor Frequency:", cfg.meteor_rate_pm, pal::DANGER, ConfigEdit::AdjustMeteorPm),
            ];
            for (lbl, pm, col, make_edit) in left_sliders {
                r.draw_text_clipped(lx, ly + 4, col_w - sw_w - 6, lbl, 11, pal::UI_TEXT);
                draw_fine_stepper(
                    r,
                    sx,
                    ly,
                    sw_w,
                    &fmt_pm(pm),
                    col,
                    mouse,
                    UiAction::ConfigAction(make_edit(-100)),
                    UiAction::ConfigAction(make_edit(-10)),
                    UiAction::ConfigAction(make_edit(10)),
                    UiAction::ConfigAction(make_edit(100)),
                    buttons,
                    ui_hover,
                );
                ly += 27;
            }

            let mut ry = y;
            r.draw_text_clipped(rx, ry, col_w, "Visitors, Traders, Reputation & Raiders", 13, pal::WARN);
            ry += 22;
            let r_sx = rx + col_w - sw_w;
            let rep_allowed = cfg.effective_distress_and_rep();
            let plague_allowed = cfg.effective_plague();

            r.draw_text_clipped(rx, ry + 4, col_w - sw_w - 6, "Reputation System:", 11, pal::UI_TEXT);
            draw_button(
                r,
                Rect::new(r_sx, ry, sw_w, 22),
                if !rep_allowed {
                    "OFF (Disabled in Mode)"
                } else if cfg.reputation_enabled {
                    "ENABLED"
                } else {
                    "DISABLED"
                },
                10,
                cfg.effective_reputation(),
                if cfg.effective_reputation() {
                    pal::GOOD
                } else {
                    pal::UI_MUTED
                },
                mouse,
                UiAction::ConfigAction(ConfigEdit::ToggleReputation),
                None,
                buttons,
                ui_hover,
            );
            ry += 26;

            r.draw_text_clipped(rx, ry + 4, col_w - sw_w - 6, "Rep -> Raid Direction:", 11, pal::UI_TEXT);
            draw_button(
                r,
                Rect::new(r_sx, ry, sw_w, 22),
                if !cfg.effective_reputation() {
                    "N/A (Reputation OFF)"
                } else if cfg.rep_raid_inverted {
                    "INVERTED (High Rep = Challenge)"
                } else {
                    "NORMAL (Low Rep = More Raids)"
                },
                9,
                cfg.effective_reputation() && cfg.rep_raid_inverted,
                if !cfg.effective_reputation() {
                    pal::UI_MUTED.dim(0.6)
                } else if cfg.rep_raid_inverted {
                    pal::WARN
                } else {
                    pal::UI_ACCENT
                },
                mouse,
                UiAction::ConfigAction(ConfigEdit::ToggleRepRaidInverted),
                None,
                buttons,
                ui_hover,
            );
            ry += 26;

            r.draw_text_clipped(rx, ry + 4, col_w - sw_w - 6, "Endgame Raider Bands:", 11, pal::UI_TEXT);
            draw_button(
                r,
                Rect::new(r_sx, ry, sw_w, 22),
                if cfg.dynamic_raiders {
                    "SCALES WITH WEALTH"
                } else {
                    "FIXED SMALL BANDS"
                },
                10,
                cfg.dynamic_raiders,
                if cfg.dynamic_raiders { pal::DANGER } else { pal::UI_MUTED },
                mouse,
                UiAction::ConfigAction(ConfigEdit::ToggleDynamicRaiders),
                None,
                buttons,
                ui_hover,
            );
            ry += 26;

            let right_sliders: [(&str, u16, Color, fn(i16) -> ConfigEdit, bool); 7] = [
                ("Visitor Ship Rate:", cfg.visitor_rate_pm, pal::GOOD, ConfigEdit::AdjustVisitorPm, true),
                ("Trader Ship Rate:", cfg.trader_rate_pm, Color::rgb(248, 212, 82), ConfigEdit::AdjustTraderPm, true),
                ("Intruder Risk:", cfg.intruder_risk_pm, pal::DANGER, ConfigEdit::AdjustIntruderPm, true),
                ("Visitor Plague Risk:", cfg.plague_risk_pm, Color::rgb(142, 248, 92), ConfigEdit::AdjustPlaguePm, plague_allowed),
                ("Low-Rep Morale Drain:", cfg.rep_morale_penalty_pm, pal::WARN, ConfigEdit::AdjustRepMoralePm, cfg.effective_reputation()),
                ("Rep Raid Effect Scale:", cfg.rep_raid_effect_pm, pal::DANGER, ConfigEdit::AdjustRepRaidPm, cfg.effective_reputation()),
                ("Wealth Raider Scaling:", cfg.raider_scaling_pm, pal::DANGER, ConfigEdit::AdjustRaiderScalePm, true),
            ];
            for (lbl, pm, col, make_edit, active) in right_sliders {
                let ecol = if active { col } else { pal::UI_MUTED.dim(0.5) };
                r.draw_text_clipped(
                    rx,
                    ry + 4,
                    col_w - sw_w - 6,
                    lbl,
                    11,
                    if active { pal::UI_TEXT } else { pal::UI_MUTED.dim(0.6) },
                );
                let val_txt = if active { fmt_pm(pm) } else { "OFF".to_string() };
                draw_fine_stepper(
                    r,
                    r_sx,
                    ry,
                    sw_w,
                    &val_txt,
                    ecol,
                    mouse,
                    UiAction::ConfigAction(make_edit(-100)),
                    UiAction::ConfigAction(make_edit(-10)),
                    UiAction::ConfigAction(make_edit(10)),
                    UiAction::ConfigAction(make_edit(100)),
                    buttons,
                    ui_hover,
                );
                ry += 26;
            }
        }
    }

    let foot_y = py + ph - 44;
    r.draw_hline(x0, foot_y - 8, inner_w, pal::UI_BORDER);
    draw_button(
        r,
        Rect::new(x0, foot_y, 170, 30),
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
        Rect::new(px + pw - 256, foot_y, 240, 30),
        if cfg.is_ironman() {
            "▶ LAUNCH 2i IRONMAN (PB1)"
        } else {
            "▶ LAUNCH NEW COLONY"
        },
        13,
        true,
        if cfg.is_ironman() { pal::DANGER } else { pal::GOOD },
        mouse,
        UiAction::StartConfiguredGame,
        None,
        buttons,
        ui_hover,
    );
}

