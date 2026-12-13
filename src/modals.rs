use crate::config::{fmt_pm, GameConfig, GameMode, PlanetPreset};
use crate::render::Renderer;
use crate::types::{
    pal, AgentKind, ColonistRole, Color, ConfigEdit, ConfigTab, HoverInfo, Rect, ResourceKind,
    StatsSeries, StatsViewState, UiAction, UiButton, World,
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

    let pw = 480;
    let ph = if world.config.ironman { 188 } else { 158 };
    let px = (sw - pw) / 2;
    let py = (sh - ph) / 2;
    let panel = Rect::new(px, py, pw, ph);
    r.fill_rect(panel, pal::UI_BG);
    r.stroke_rect(
        panel,
        if world.config.ironman {
            pal::DANGER
        } else {
            pal::WARN
        },
    );
    rects.push(panel);

    let x = px + 16;
    let inner_w = pw - 32;

    r.draw_text(
        x,
        py + 14,
        if world.config.ironman {
            "Quit Ironman Campaign?"
        } else {
            "Quit asciiBase?"
        },
        16,
        if world.config.ironman {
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

    if world.config.ironman {
        r.draw_text(
            x,
            py + 50,
            "Save & Quit writes an ENCRYPTED Ironman save (asciiBase_ironman.dat).",
            11,
            pal::UI_TEXT,
        );
        r.draw_text(
            x,
            py + 68,
            "When you restart, that save is loaded and IMMEDIATELY DELETED.",
            11,
            pal::WARN,
        );
        r.draw_text(
            x,
            py + 86,
            "Choosing 'Abandon (No Save)' permanently erases this Ironman run!",
            11,
            pal::DANGER,
        );
    } else {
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
        if world.config.ironman {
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

pub fn draw_recruitment_modal(
    r: &mut Renderer,
    world: &World,
    mouse: (i32, i32),
    buttons: &mut Vec<UiButton>,
    rects: &mut Vec<Rect>,
    ui_hover: &mut Option<HoverInfo>,
) {
    let pw = 416;
    let ph = 398;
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
        "this range of an Airlock (0 = return inside base when idle).",
        10,
        pal::UI_MUTED,
    );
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
    let pw = 860.min(sw - 36);
    let ph = 520.min(sh - 150).max(360);
    let px = (sw - pw) / 2;
    let py = TOP_BAR_H + 18;
    let panel = Rect::new(px, py, pw, ph);

    r.fill_rect_alpha(panel, pal::UI_BG, 0.97);
    r.stroke_rect(panel, pal::UI_ACCENT);
    rects.push(panel);

    let x0 = px + 14;
    let inner_w = pw - 28;
    let mut y = py + 12;

    r.draw_text(x0, y, "Colony Resource & Utility Statistics", 15, pal::UI_ACCENT);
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

    // Time-Axis & Y-Axis Zoom controls on top-right
    let mut zx = px + pw - 46;
    zx -= 126;
    draw_stepper(
        r,
        zx,
        py + 8,
        126,
        &format!("Y: {}", view.y_scale_label()),
        pal::WARN,
        mouse,
        UiAction::StatsStepYZoom(-1),
        UiAction::StatsStepYZoom(1),
        buttons,
        ui_hover,
    );
    zx -= 142;
    draw_stepper(
        r,
        zx,
        py + 8,
        136,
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

    // Left Sidebar: Selectable Series List (Utilities + all 13 resources incl. GalCreds)
    let list_w = 178;
    let series_all = StatsSeries::ALL;
    let row_h = ((ph - 76) / (series_all.len() as i32)).clamp(18, 23);
    let mut sy = y;
    for &ser in &series_all {
        let rect = Rect::new(x0, sy, list_w, row_h - 2);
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
        sy += row_h;
    }

    // Right Area: Line Chart Canvas
    let gx = x0 + list_w + 14;
    let gy = y;
    let gw = inner_w - list_w - 14;
    let gh = ph - (gy - py) - 36;
    let chart = Rect::new(gx, gy, gw, gh);
    r.fill_rect(chart, Color::rgb(13, 17, 24));
    r.stroke_rect(chart, pal::UI_BORDER);

    let plot_x = gx + 48;
    let plot_y = gy + 24;
    let plot_w = (gw - 62).max(60);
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

    // Apply Y-axis zoom multiplier around baseline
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

    // Chart title & summary stats
    let cur_v = slice.last().map(|s| s.value_for(ser)).unwrap_or(0.0);
    let peak_v = slice
        .iter()
        .map(|s| s.value_for(ser))
        .fold(f32::NEG_INFINITY, f32::max);
    let summary = if slice.is_empty() {
        format!("{} — Collecting samples...", ser.name())
    } else {
        format!(
            "{}  |  Now: {:.1}  |  Peak (window): {:.1}  |  Samples: {}",
            ser.name(),
            cur_v,
            peak_v,
            slice.len()
        )
    };
    r.draw_text(gx + 10, gy + 6, &summary, 12, col);

    // Horizontal gridlines + Y labels
    for i in 0..=4 {
        let frac = i as f32 / 4.0;
        let ly = plot_y + plot_h - ((plot_h as f32) * frac).round() as i32;
        let val = min_v + span * frac;
        r.draw_hline(plot_x, ly, plot_w, Color::rgb(28, 36, 48));
        r.draw_text(gx + 6, ly - 5, &format!("{:.0}", val), 10, pal::UI_MUTED);
    }

    // Zero baseline if chart goes negative (PowerNet / WaterNet)
    if min_v < 0.0 && max_v > 0.0 {
        let zero_frac = (0.0 - min_v) / span;
        let zy = plot_y + plot_h - ((plot_h as f32) * zero_frac).round() as i32;
        r.draw_hline(plot_x, zy, plot_w, Color::rgb(98, 108, 126));
    }

    // Draw line graph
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

        // Time axis labels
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
        r.draw_text(
            plot_x + plot_w - ew,
            plot_y + plot_h + 6,
            &end_lbl,
            10,
            pal::UI_MUTED,
        );
    } else {
        r.draw_text(
            plot_x + 20,
            plot_y + plot_h / 2,
            "Samples are recorded every 4 seconds of colony time...",
            11,
            pal::UI_MUTED,
        );
    }

    r.draw_text(
        gx,
        py + ph - 24,
        "Tip: Use Scroll-Wheel or Time/Y controls above to zoom time range and vertical scale.",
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

    let pw = 840.min(sw - 28);
    let ph = 560.min(sh - 40);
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
    r.draw_text(
        x0,
        y,
        &format!(
            "¢ Orbital Merchant: {} ({}, {:.0}s left)",
            tr.name,
            tr.price_tier_label(),
            tr.time_left.max(0.0)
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
    y += 24;
    r.draw_text(
        x0,
        y,
        &format!(
            "Colony GalCreds: ¢{}  |  Trader Price Modifier: {:.0}%  |  Barter resources & ¢1 items freely!",
            colony_gc,
            tr.effective_price_mult(world) * 100.0
        ),
        11,
        pal::UI_MUTED,
    );
    y += 18;
    r.draw_hline(x0, y, inner_w, pal::UI_BORDER);
    y += 8;

    let left_w = (inner_w * 58) / 100;
    let right_x = x0 + left_w + 14;
    let right_w = inner_w - left_w - 14;

    // LEFT COLUMN: Tradeable Commodities (12 non-credit items)
    r.draw_text(x0, y, "Resource", 11, pal::UI_ACCENT);
    r.draw_text(x0 + 112, y, "You", 11, pal::UI_MUTED);
    r.draw_text(x0 + 146, y, "Sell (¢)", 11, pal::GOOD);
    r.draw_text(x0 + 276, y, "Ship", 11, pal::UI_MUTED);
    r.draw_text(x0 + 314, y, "Buy (¢)", 11, pal::WARN);
    let mut ly = y + 18;

    let mult = tr.effective_price_mult(world);
    for (idx, &kind) in ResourceKind::TRADEABLE.iter().enumerate() {
        let own = world.available_resource_count(kind);
        let ship_qty = tr.stock[idx];
        let sell_p = tr.sell_price(kind, mult);
        let buy_p = tr.buy_price(kind, mult);
        let sell_sel = tr.sell_cart[idx];
        let buy_sel = tr.buy_cart[idx];

        r.draw_text(
            x0,
            ly + 4,
            &format!("{} {}", kind.glyph(), kind.short_name()),
            11,
            kind.color(),
        );
        r.draw_text(x0 + 112, ly + 4, &format!("{}", own), 11, pal::UI_TEXT);
        draw_stepper(
            r,
            x0 + 142,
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
        r.draw_text(x0 + 276, ly + 4, &format!("{}", ship_qty), 11, pal::UI_TEXT);
        draw_stepper(
            r,
            x0 + 308,
            ly,
            (left_w - 308).max(116),
            &format!("{} (¢{})", buy_sel, buy_p),
            if buy_sel > 0 { pal::WARN } else { pal::UI_MUTED },
            mouse,
            UiAction::TradeAdjustBuy(idx, -1),
            UiAction::TradeAdjustBuy(idx, 1),
            buttons,
            ui_hover,
        );
        ly += 26;
    }

    // RIGHT COLUMN: Blueprint Patents (Medium / Large / Huge tiers)
    let mut ry = y;
    r.draw_text(right_x, ry, "Blueprint Patents For Sale:", 12, pal::WARN);
    ry += 20;

    if tr.patents.is_empty() {
        r.draw_text(
            right_x,
            ry,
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
                format!("✓ {}  [¢{}]", pat.name(), price)
            } else {
                format!("{}  [¢{}]", pat.name(), price)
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

    // Footer: Net GalCreds Balance + Clear + Confirm Trade
    let foot_y = py + ph - 52;
    r.draw_hline(x0, foot_y - 8, inner_w, pal::UI_BORDER);

    let net_gc = tr.net_credit_delta(mult);
    let balance_txt = if net_gc > 0 {
        format!("Trade Balance: You RECEIVE +¢{} GalCreds", net_gc)
    } else if net_gc < 0 {
        let cost = -net_gc;
        if colony_gc >= cost {
            format!("Trade Balance: You PAY -¢{} GalCreds (Have ¢{})", cost, colony_gc)
        } else {
            format!(
                "Trade Balance: Need ¢{} GalCreds (Only have ¢{} — sell items to barter!)",
                cost, colony_gc
            )
        }
    } else {
        "Trade Balance: Even Barter (¢0)".to_string()
    };
    let bal_col = if net_gc < 0 && colony_gc < -net_gc {
        pal::DANGER
    } else if net_gc > 0 {
        pal::GOOD
    } else {
        Color::rgb(248, 212, 82)
    };
    r.draw_text(x0, foot_y - 2, &balance_txt, 12, bal_col);

    draw_button(
        r,
        Rect::new(x0, foot_y + 18, 110, 26),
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
        Rect::new(px + pw - 214, foot_y + 14, 200, 30),
        "¢ EXECUTE TRADE",
        13,
        true,
        pal::GOOD,
        mouse,
        UiAction::TradeExecute,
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

    let pw = 520;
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

    r.draw_text(
        x,
        y,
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

    r.draw_text(
        x,
        y,
        &format!(
            "A crippled vessel requests docking ({} crew). Signal expires in {:.0}s.",
            call.survivors,
            call.expires_in.max(0.0)
        ),
        12,
        pal::UI_TEXT,
    );
    y += 22;

    r.draw_text(x, y, "Requested Colony Assistance:", 12, pal::UI_ACCENT);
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
        r.draw_text(x + 8, y, &status, 11, col);
        y += 18;
    }

    y += 10;
    r.draw_text(
        x,
        y,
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
    if world.config.reputation_enabled {
        r.draw_text(
            x,
            y,
            "Accepting & aiding boosts Reputation (+Rep). Rejecting lowers Reputation (-8).",
            11,
            pal::UI_MUTED,
        );
        y += 16;
    }
    if world.config.plague_risk_pm > 0 {
        r.draw_text(
            x,
            y,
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
    r.fill_rect_alpha(Rect::new(0, 0, sw, sh), Color::rgb(6, 8, 12), 0.78);

    let pw = 920.min(sw - 24);
    let ph = 640.min(sh - 24);
    let px = (sw - pw) / 2;
    let py = (sh - ph) / 2;
    let panel = Rect::new(px, py, pw, ph);
    r.fill_rect(panel, pal::UI_BG);
    r.stroke_rect(panel, if cfg.ironman { pal::DANGER } else { pal::UI_ACCENT });
    rects.push(panel);

    let x0 = px + 16;
    let inner_w = pw - 32;
    let mut y = py + 12;

    r.draw_text(
        x0,
        y,
        "Pre-Game Configurator (v0.3) — Hold SHIFT + Click ‹/› for 0.1% Micro-Steps",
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

    // Quick Presets Row
    r.draw_text(x0, y + 4, "Presets:", 11, pal::UI_MUTED);
    let presets = [
        ("Desert", PlanetPreset::DesertWorld, Color::rgb(236, 174, 88)),
        ("Storm World", PlanetPreset::StormWorld, Color::rgb(112, 206, 255)),
        ("Gas Moon", PlanetPreset::GasGiantMoon, Color::rgb(176, 146, 248)),
        ("ULTRA Nightmare", PlanetPreset::NightmareUltra, pal::DANGER),
        ("Sandbox", PlanetPreset::PeacefulSandbox, pal::GOOD),
    ];
    let mut pre_x = x0 + 62;
    for (lbl, preset, col) in presets {
        let bw = 128;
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
    y += 30;

    // 3 Configuration Tabs
    let tab_w = (inner_w - 12) / 3;
    for (i, t) in ConfigTab::ALL.iter().enumerate() {
        let rect = Rect::new(x0 + (i as i32) * (tab_w + 6), y, tab_w, 26);
        let active = tab == *t;
        draw_button(
            r,
            rect,
            t.name(),
            12,
            active,
            if active { pal::WARN } else { pal::UI_TEXT },
            mouse,
            UiAction::SelectConfigTab(*t),
            None,
            buttons,
            ui_hover,
        );
    }
    y += 34;
    r.draw_hline(x0, y, inner_w, pal::UI_BORDER);
    y += 10;

    let col_gap = 20;
    let col_w = (inner_w - col_gap) / 2;
    let lx = x0;
    let rx = x0 + col_w + col_gap;

    match tab {
        ConfigTab::ModeAndCrew => {
            // LEFT: Game Modes, Ironman & Map
            let mut ly = y;
            r.draw_text(lx, ly, "Game Mode, Ironman & World", 13, pal::WARN);
            ly += 22;

            r.draw_text(lx, ly + 4, "Main Game Mode:", 11, pal::UI_TEXT);
            draw_stepper(
                r,
                lx + col_w - 208,
                ly,
                208,
                cfg.game_mode.name(),
                if cfg.is_classic() { pal::WARN } else { pal::UI_ACCENT },
                mouse,
                UiAction::ConfigAction(ConfigEdit::ToggleGameMode),
                UiAction::ConfigAction(ConfigEdit::ToggleGameMode),
                buttons,
                ui_hover,
            );
            ly += 28;

            // Classic mode explanation box
            let mode_box = Rect::new(lx, ly, col_w, 96);
            r.fill_rect(mode_box, Color::rgb(16, 20, 28));
            r.stroke_rect(
                mode_box,
                if cfg.is_classic() {
                    pal::WARN
                } else {
                    pal::UI_BORDER
                },
            );
            if cfg.game_mode == GameMode::ClassicStrict {
                r.draw_text(lx + 8, ly + 6, "CLASSIC (PB1 STRICT) RULES ACTIVE:", 11, pal::WARN);
                r.draw_text(lx + 8, ly + 23, "• Spares are ALWAYS required to repair structures.", 10, pal::UI_TEXT);
                r.draw_text(lx + 8, ly + 38, "• No passive HP regen; Med Supplies mandatory for healing.", 10, pal::UI_TEXT);
                r.draw_text(lx + 8, ly + 53, "• Colonists eat Prepared Meals ONLY (no raw vegetables).", 10, pal::UI_TEXT);
                r.draw_text(lx + 8, ly + 68, "• Manual External Power/Water Cables + authentic PB1 costs.", 10, pal::UI_TEXT);
            } else {
                r.draw_text(lx + 8, ly + 6, "STANDARD (STREAMLINED) RULES:", 11, pal::UI_ACCENT);
                r.draw_text(lx + 8, ly + 24, "• Automatic wireless utility conduits within 11 tiles.", 10, pal::UI_TEXT);
                r.draw_text(lx + 8, ly + 40, "• Lower starter building costs & emergency field repairs.", 10, pal::UI_TEXT);
                r.draw_text(lx + 8, ly + 56, "• Colonists can eat raw Vegetables in emergencies.", 10, pal::UI_TEXT);
                r.draw_text(lx + 8, ly + 72, "• Gentle passive HP regeneration when well fed & rested.", 10, pal::UI_TEXT);
            }
            ly += 106;

            r.draw_text(lx, ly + 4, "Ironman Mode:", 11, pal::UI_TEXT);
            draw_button(
                r,
                Rect::new(lx + col_w - 208, ly, 208, 24),
                if cfg.ironman {
                    "IRONMAN ON (No Save-Scum)"
                } else {
                    "Ironman OFF (Normal Saves)"
                },
                11,
                cfg.ironman,
                if cfg.ironman { pal::DANGER } else { pal::UI_MUTED },
                mouse,
                UiAction::ConfigAction(ConfigEdit::ToggleIronman),
                None,
                buttons,
                ui_hover,
            );
            ly += 30;

            if cfg.ironman {
                let ibox = Rect::new(lx, ly, col_w, 72);
                r.fill_rect(ibox, Color::rgb(46, 16, 18));
                r.stroke_rect(ibox, pal::DANGER);
                r.draw_text(lx + 8, ly + 6, "IRONMAN CONSEQUENCES:", 11, pal::DANGER);
                r.draw_text(lx + 8, ly + 22, "• Manual Save & Load buttons are permanently DISABLED.", 10, pal::UI_TEXT);
                r.draw_text(lx + 8, ly + 37, "• Encrypted save is written ONLY when quitting the GUI.", 10, pal::UI_TEXT);
                r.draw_text(lx + 8, ly + 52, "• Save file is IMMEDIATELY DELETED upon loading!", 10, pal::WARN);
                ly += 80;
            } else {
                ly += 12;
            }

            r.draw_text(lx, ly + 4, "Start Scenario:", 11, pal::UI_TEXT);
            draw_stepper(
                r,
                lx + col_w - 208,
                ly,
                208,
                cfg.start_mode.name(),
                pal::UI_ACCENT,
                mouse,
                UiAction::ConfigAction(ConfigEdit::ToggleStartMode),
                UiAction::ConfigAction(ConfigEdit::ToggleStartMode),
                buttons,
                ui_hover,
            );
            ly += 28;

            r.draw_text(lx, ly + 4, "World Map Size:", 11, pal::UI_TEXT);
            draw_stepper(
                r,
                lx + col_w - 208,
                ly,
                208,
                cfg.map_size.name(),
                pal::GOOD,
                mouse,
                UiAction::ConfigAction(ConfigEdit::StepMapSize(-1)),
                UiAction::ConfigAction(ConfigEdit::StepMapSize(1)),
                buttons,
                ui_hover,
            );

            // RIGHT: Exact Starting Crew (1..=24) & Fine Role Weights
            let mut ry = y;
            r.draw_text(rx, ry, "Starting Crew (1 to 24 Colonists)", 13, pal::WARN);
            ry += 22;

            r.draw_text(rx, ry + 4, "Initial Human Colonists:", 11, pal::UI_TEXT);
            draw_stepper(
                r,
                rx + col_w - 170,
                ry,
                170,
                &format!("{} Colonist(s)", cfg.initial_crew),
                pal::GOOD,
                mouse,
                UiAction::ConfigAction(ConfigEdit::AdjustCrew(-1)),
                UiAction::ConfigAction(ConfigEdit::AdjustCrew(1)),
                buttons,
                ui_hover,
            );
            ry += 32;

            let counts = cfg.crew_pct.compute_counts(cfg.initial_crew);
            let sum_pm = cfg.crew_pct.total_pm();
            r.draw_text(
                rx,
                ry,
                &format!(
                    "Role Weights (Sum {}.{}% -> Exact Starting Roster):",
                    sum_pm / 10,
                    sum_pm % 10
                ),
                11,
                pal::UI_MUTED,
            );
            ry += 20;

            let role_pms = [
                cfg.crew_pct.worker_pm,
                cfg.crew_pct.biologist_pm,
                cfg.crew_pct.engineer_pm,
                cfg.crew_pct.medic_pm,
                cfg.crew_pct.guard_pm,
            ];
            for (i, role) in ColonistRole::ALL.iter().enumerate() {
                r.draw_text(
                    rx + 4,
                    ry + 4,
                    &format!("{}  ->  {}", role.name(), counts[i]),
                    12,
                    role.color(),
                );
                draw_fine_stepper(
                    r,
                    rx + col_w - 186,
                    ry,
                    186,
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
                ry += 30;
            }

            ry += 14;
            r.draw_text(
                rx,
                ry,
                "Tip: You can now challenge yourself with 1, 2, or 3 colonists!",
                11,
                pal::UI_ACCENT,
            );
            r.draw_text(
                rx,
                ry + 16,
                "Configure exact starter robots per role on Tab 2 (Cargo & Bots).",
                11,
                pal::UI_MUTED,
            );
        }
        ConfigTab::CargoAndBots => {
            // LEFT: Initial Ship Cargo (Primary Durable Crates)
            let mut ly = y;
            r.draw_text(lx, ly, "Initial Lander Cargo (Primary Durable Crates)", 13, pal::WARN);
            ly += 24;

            let cargo_rows = [
                (0usize, "Metal", cfg.resources.metal as u16, ResourceKind::Metal.color()),
                (1, "Bioplastic", cfg.resources.bioplastic as u16, ResourceKind::Bioplastic.color()),
                (2, "Prepared Meals", cfg.resources.meals as u16, ResourceKind::Meal.color()),
                (3, "Spare Parts", cfg.resources.spares as u16, ResourceKind::Spares.color()),
                (4, "Medical Supplies", cfg.resources.med_supplies as u16, ResourceKind::MedicalSupplies.color()),
                (5, "Semiconductors", cfg.resources.semiconductors as u16, ResourceKind::Semiconductors.color()),
                (6, "GalCreds (¢1 items)", cfg.resources.credits, ResourceKind::Credit.color()),
            ];

            for (idx, name, val, col) in cargo_rows {
                r.draw_text(lx + 4, ly + 4, name, 12, col);
                let step_big = if idx == 6 { 5 } else { 5 };
                draw_fine_stepper(
                    r,
                    lx + col_w - 186,
                    ly,
                    186,
                    &if idx == 6 {
                        format!("¢{}", val)
                    } else {
                        format!("{}", val)
                    },
                    col,
                    mouse,
                    UiAction::ConfigAction(ConfigEdit::AdjustRes(idx, -step_big)),
                    UiAction::ConfigAction(ConfigEdit::AdjustRes(idx, -1)),
                    UiAction::ConfigAction(ConfigEdit::AdjustRes(idx, 1)),
                    UiAction::ConfigAction(ConfigEdit::AdjustRes(idx, step_big)),
                    buttons,
                    ui_hover,
                );
                ly += 32;
            }

            ly += 10;
            r.draw_text(
                lx,
                ly,
                "Primary crates from the Lander last almost indefinitely outdoors.",
                11,
                pal::UI_MUTED,
            );
            r.draw_text(
                lx,
                ly + 16,
                "Crafted crates decay fast unless hauled into a Storage Dome!",
                11,
                pal::WARN,
            );

            // RIGHT: Exact Starting Robots by Role
            let mut ry = y;
            r.draw_text(
                rx,
                ry,
                &format!(
                    "Exact Starting Robots by Role (Total: {})",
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
                    "Smelt, refine, mine, haul & man consoles",
                    cfg.starter_bots.worker,
                    Color::rgb(242, 224, 112),
                ),
                (
                    1,
                    "Carrier Bots",
                    "High-speed hauling & deliveries",
                    cfg.starter_bots.carrier,
                    Color::rgb(246, 174, 82),
                ),
                (
                    2,
                    "Constructor Bots",
                    "Fast construction & exterior repairs",
                    cfg.starter_bots.constructor,
                    Color::rgb(138, 198, 255),
                ),
                (
                    3,
                    "Driller Bots",
                    "1.65x speed Ore Mine extraction",
                    cfg.starter_bots.driller,
                    Color::rgb(228, 146, 108),
                ),
            ];

            for (idx, name, desc, val, col) in bot_rows {
                r.draw_text(rx + 4, ry + 2, name, 12, col);
                r.draw_text(rx + 4, ry + 18, desc, 10, pal::UI_MUTED);
                draw_stepper(
                    r,
                    rx + col_w - 134,
                    ry + 4,
                    134,
                    &format!("{} Unit(s)", val),
                    col,
                    mouse,
                    UiAction::ConfigAction(ConfigEdit::AdjustBotRole(idx, -1)),
                    UiAction::ConfigAction(ConfigEdit::AdjustBotRole(idx, 1)),
                    buttons,
                    ui_hover,
                );
                ry += 44;
            }
        }
        ConfigTab::EnvironmentAndRisks => {
            // LEFT: Weather, Day/Night, Solar, Wind, Eclipses & Meteors
            let mut ly = y;
            r.draw_text(lx, ly, "Solar, Wind, Storms & Meteors (Up to 400%!)", 13, pal::WARN);
            ly += 22;

            let sw_w = 188;
            let sx = lx + col_w - sw_w;

            r.draw_text(lx, ly + 4, "Day / Night Cycle:", 11, pal::UI_TEXT);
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
            ly += 28;

            r.draw_text(lx, ly + 4, "Dust & Electric Storms:", 11, pal::UI_TEXT);
            draw_button(
                r,
                Rect::new(sx, ly, sw_w, 22),
                if cfg.storms_enabled {
                    "ENABLED"
                } else {
                    "DISABLED"
                },
                10,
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
            ly += 28;

            let left_sliders: [(&str, u16, Color, fn(i16) -> ConfigEdit); 7] = [
                ("Solar Energy:", cfg.solar_level_pm, Color::rgb(248, 212, 92), ConfigEdit::AdjustSolarPm),
                ("Base Wind Strength:", cfg.wind_level_pm, Color::rgb(138, 222, 248), ConfigEdit::AdjustWindPm),
                ("Wind Variability:", cfg.wind_variability_pm, Color::rgb(138, 222, 248), ConfigEdit::AdjustWindVarPm),
                ("Gas Giant Eclipses:", cfg.eclipse_rate_pm, Color::rgb(184, 152, 248), ConfigEdit::AdjustEclipsePm),
                ("Storm Frequency:", cfg.storm_rate_pm, pal::WARN, ConfigEdit::AdjustStormPm),
                ("Electric Storm Share:", cfg.electric_storm_share_pm, Color::rgb(112, 228, 255), ConfigEdit::AdjustElectricSharePm),
                ("Meteor Frequency:", cfg.meteor_rate_pm, pal::DANGER, ConfigEdit::AdjustMeteorPm),
            ];
            for (lbl, pm, col, make_edit) in left_sliders {
                r.draw_text(lx, ly + 4, lbl, 11, pal::UI_TEXT);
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
                ly += 28;
            }

            // RIGHT: Visitors, Traders, Plagues, Intruders, Reputation & Endgame Raiders
            let mut ry = y;
            r.draw_text(rx, ry, "Visitors, Traders, Plagues & Raiders", 13, pal::WARN);
            ry += 22;

            let r_sx = rx + col_w - sw_w;

            r.draw_text(rx, ry + 4, "Reputation System:", 11, pal::UI_TEXT);
            draw_button(
                r,
                Rect::new(r_sx, ry, sw_w, 22),
                if cfg.reputation_enabled {
                    "ENABLED (Distress & Deals)"
                } else {
                    "DISABLED"
                },
                10,
                cfg.reputation_enabled,
                if cfg.reputation_enabled {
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
            ry += 28;

            r.draw_text(rx, ry + 4, "Endgame Raider Bands:", 11, pal::UI_TEXT);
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
                if cfg.dynamic_raiders {
                    pal::DANGER
                } else {
                    pal::UI_MUTED
                },
                mouse,
                UiAction::ConfigAction(ConfigEdit::ToggleDynamicRaiders),
                None,
                buttons,
                ui_hover,
            );
            ry += 28;

            let right_sliders: [(&str, u16, Color, fn(i16) -> ConfigEdit); 5] = [
                ("Visitor Ship Rate:", cfg.visitor_rate_pm, pal::GOOD, ConfigEdit::AdjustVisitorPm),
                ("Trader Ship Rate:", cfg.trader_rate_pm, Color::rgb(248, 212, 82), ConfigEdit::AdjustTraderPm),
                ("Intruder Risk:", cfg.intruder_risk_pm, pal::DANGER, ConfigEdit::AdjustIntruderPm),
                ("Visitor Plague Risk:", cfg.plague_risk_pm, Color::rgb(142, 248, 92), ConfigEdit::AdjustPlaguePm),
                ("Raider Band Scaling:", cfg.raider_scaling_pm, pal::DANGER, ConfigEdit::AdjustRaiderScalePm),
            ];
            for (lbl, pm, col, make_edit) in right_sliders {
                r.draw_text(rx, ry + 4, lbl, 11, pal::UI_TEXT);
                draw_fine_stepper(
                    r,
                    r_sx,
                    ry,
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
                ry += 28;
            }

            ry += 12;
            r.draw_text(
                rx,
                ry,
                "• Intruders are ALWAYS disguised as Tourists until they attack!",
                10,
                pal::WARN,
            );
            r.draw_text(
                rx,
                ry + 16,
                "• Flourishing colonies attract larger Raider Bands if scaling is ON.",
                10,
                pal::UI_MUTED,
            );
            r.draw_text(
                rx,
                ry + 32,
                "• Hold SHIFT while clicking ‹ or › for sub-1% (±0.1%) precision.",
                10,
                pal::UI_ACCENT,
            );
        }
    }

    // Footer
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
        Rect::new(px + pw - 246, foot_y, 230, 30),
        if cfg.ironman {
            "▶ LAUNCH IRONMAN COLONY"
        } else {
            "▶ LAUNCH NEW COLONY"
        },
        13,
        true,
        if cfg.ironman { pal::DANGER } else { pal::GOOD },
        mouse,
        UiAction::StartConfiguredGame,
        None,
        buttons,
        ui_hover,
    );
}

