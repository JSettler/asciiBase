use crate::render::Renderer;
use crate::types::{pal, Color, HelpTab, HoverInfo, Rect, UiAction, UiButton};
use crate::ui::draw_button;

struct HelpSection {
    heading: &'static str,
    heading_color: Color,
    bullets: &'static [&'static str],
}

pub fn draw_help_modal(
    r: &mut Renderer,
    tab: HelpTab,
    mouse: (i32, i32),
    buttons: &mut Vec<UiButton>,
    rects: &mut Vec<Rect>,
    ui_hover: &mut Option<HoverInfo>,
) {
    let sw = r.width();
    let sh = r.height();
    r.fill_rect_alpha(Rect::new(0, 0, sw, sh), Color::rgb(6, 8, 12), 0.78);
    let pw = 900.min(sw - 24);
    let ph = 620.min(sh - 24);
    let px = (sw - pw) / 2;
    let py = (sh - ph) / 2;
    let panel = Rect::new(px, py, pw, ph);
    r.fill_rect(panel, pal::UI_BG);
    r.stroke_rect(panel, pal::UI_ACCENT);
    rects.push(panel);

    let x0 = px + 16;
    let inner_w = pw - 32;
    let mut y = py + 12;
    r.draw_text_clipped(
        x0,
        y,
        inner_w - 36,
        "asciiBase v0.5 (PB1 Edition) — Field Manual & Colony Reference",
        16,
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
    y += 28;

    let tab_w = (inner_w - 18) / 4;
    for (i, t) in HelpTab::ALL.iter().enumerate() {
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
            UiAction::SelectHelpTab(*t),
            None,
            buttons,
            ui_hover,
        );
    }
    y += 34;
    r.draw_hline(x0, y, inner_w, pal::UI_BORDER);
    y += 10;

    let content_bottom = py + ph - 48;
    let col_gap = 20;
    let col_w = (inner_w - col_gap) / 2;
    let lx = x0;
    let rx = x0 + col_w + col_gap;
    let (left_sections, right_sections) = sections_for_tab(tab);
    draw_section_column(r, lx, y, col_w, content_bottom, left_sections);
    draw_section_column(r, rx, y, col_w, content_bottom, right_sections);

    let foot_y = py + ph - 40;
    r.draw_hline(x0, foot_y - 6, inner_w, pal::UI_BORDER);
    r.draw_text_clipped(
        x0,
        foot_y + 7,
        inner_w - 140,
        "Hover over any building, item, colonist, or HUD pill for live tooltips. Press F1 anytime to open Help.",
        11,
        pal::UI_MUTED,
    );
    draw_button(
        r,
        Rect::new(px + pw - 132, foot_y, 116, 28),
        "Close Manual",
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

fn draw_section_column(
    r: &mut Renderer,
    x: i32,
    mut y: i32,
    w: i32,
    max_y: i32,
    sections: &[HelpSection],
) {
    for sec in sections {
        if y + 20 > max_y {
            break;
        }
        r.draw_text_clipped(x, y, w, sec.heading, 13, sec.heading_color);
        y += 18;
        r.draw_hline(x, y, w, Color::rgb(42, 52, 68));
        y += 6;
        for &bullet in sec.bullets {
            y = draw_wrapped_line(r, x + 4, y, w - 8, max_y, bullet, 11, pal::UI_TEXT);
            y += 4;
            if y >= max_y {
                return;
            }
        }
        y += 8;
    }
}

fn draw_wrapped_line(
    r: &mut Renderer,
    x: i32,
    mut y: i32,
    max_w: i32,
    max_y: i32,
    text: &str,
    size: u16,
    color: Color,
) -> i32 {
    let mut line = String::new();
    let mut first = true;
    for word in text.split_whitespace() {
        let candidate = if line.is_empty() {
            if first {
                format!("• {}", word)
            } else {
                format!("  {}", word)
            }
        } else {
            format!("{} {}", line, word)
        };
        if r.measure_text(&candidate, size) <= max_w || line.is_empty() {
            line = candidate;
        } else {
            if y + 14 > max_y {
                return max_y;
            }
            r.draw_text_clipped(x, y, max_w, &line, size, color);
            y += 14;
            first = false;
            line = format!("  {}", word);
        }
    }
    if !line.is_empty() && y + 14 <= max_y {
        r.draw_text_clipped(x, y, max_w, &line, size, color);
        y += 14;
    }
    y
}

fn sections_for_tab(tab: HelpTab) -> (&'static [HelpSection], &'static [HelpSection]) {
    match tab {
        HelpTab::Controls => (CONTROLS_LEFT, CONTROLS_RIGHT),
        HelpTab::Survival => (SURVIVAL_LEFT, SURVIVAL_RIGHT),
        HelpTab::CrewAndTrade => (CREW_LEFT, CREW_RIGHT),
        HelpTab::Tips => (TIPS_LEFT, TIPS_RIGHT),
    }
}

const CONTROLS_LEFT: &[HelpSection] = &[
    HelpSection {
        heading: "Mouse & Camera Controls",
        heading_color: pal::UI_ACCENT,
        bullets: &[
            "Scroll Wheel: Smooth zoom toward cursor (also zooms Time scale inside Statistics).",
            "Right-Click + Drag: Pan camera across the planet (W/A/S/D or Arrow keys also pan).",
            "Left-Click: Select units/buildings, queue blueprints, or place interior dome components.",
            "Right-Click (tap) or Esc: Cancel active tool, close dialogs, or open Quit menu.",
            "Home Key: Re-center camera on the landing zone.",
        ],
    },
    HelpSection {
        heading: "Speed, Alerts & Pause Rules",
        heading_color: pal::WARN,
        bullets: &[
            "Keys 1 / 2 / 3: Switch simulation speed between 1x, 2x, and 4x.",
            "P or <Pause> Key (Modes 1n, 2n, 3n): Toggle tactical Pause to plan blueprints.",
            "Mode 2i (PB1 Ironman): Unmodded PB1 pause rules — NO tactical pause! Only Esc/Quit, Settings, Help (F1), New Game, Game Over, and Trading (unless Live-Trade was selected in PGC) pause time.",
            "Pause on Trade: Default ON in all 4 modes (authentic PB1). Toggleable in PGC and inside the Trade dialog for 1n/2n/3n (locked after start in 2i).",
            "Base Alerts (A:0 / A:Y / A:R): Build a powered Control Center to trigger Yellow Alert (evacuate indoors) and Red Alert (evacuate + mobilize Guards).",
            "F11: Toggle Borderless Fullscreen | F1: Open or close this Field Manual.",
        ],
    },
];

const CONTROLS_RIGHT: &[HelpSection] = &[
    HelpSection {
        heading: "Camera Tracking Modes",
        heading_color: pal::GOOD,
        bullets: &[
            "Follow Unit: Select any colonist or robot and click 'Follow' in the Inspector to track them.",
            "Worst-Stats Focus (1n, 2n, 3n): Toggle 'Foc' in the top bar to automatically follow whichever colonist currently has the lowest vital stats.",
            "Panning manually with Right-Drag or WASD cancels single-unit Follow immediately.",
        ],
    },
    HelpSection {
        heading: "Top HUD Menus",
        heading_color: pal::UI_ACCENT,
        bullets: &[
            "Pol (Policy): Set accepted settler roles, population cap, Manufacture Limits, and (when enabled) Idle Bot Airlock Tether.",
            "Prio (Mode 3n): Fine-tune exact job priorities for every colonist & robot role, including Engineer Telescope Console priority (Scpe).",
            "Stat (Statistics): Zoomable historical graphs for Power, Battery, Water, H2O Reserves, O2, Weather, Crew & every Resource.",
            "Set (Settings): Adjust synthesized SFX Volume, Max FPS cap, Brightness, and Gamma.",
        ],
    },
];

const SURVIVAL_LEFT: &[HelpSection] = &[
    HelpSection {
        heading: "The 4 Game Modes (1n, 2n, 2i, 3n)",
        heading_color: pal::DANGER,
        bullets: &[
            "1n (Standard / Casual): Automatic wireless links, emergency repairs, raw veggies edible, passive HP regen, shelter Lander, unlimited maps optional, pause anytime.",
            "2n (Classic PB1 Strict): Defaults to authentic PB1 rules (salvage-only Lander, manual Alerts, PB1 3 bots, no Bot-on-Bot repair, manual Cables), with QoL toggles available in PGC, unlimited maps optional, custom seeds, and non-predestined save-scum RNG (default ON).",
            "2i (Classic Ironman — Maximum PB1 Fidelity): Pure PB1 rules locked, fixed-size valley map, MOB cap 2-4 (default 3), encrypted exit-only save deleted on load, secret random seed with PRECOMPUTED events, and PB1 pause rules.",
            "3n (Classic+ Custom/Prio): Classic strict economy + Custom Priorities ('Prio') + all QoL extras ON by default and individually toggleable in PGC!",
        ],
    },
    HelpSection {
        heading: "Telescopes & Anti-Meteor Lasers (PB1 Rules)",
        heading_color: pal::UI_ACCENT,
        bullets: &[
            "In Modes 2n, 2i & 3n, Telescope Consoles MUST be manned exclusively by human Engineers (robots & other roles cannot operate them).",
            "Each active Telescope + Engineer-manned Console pair increases meteor detection & laser shootdown probability: 1 pair = 60%, scaling up to 99% with 5 pairs!",
            "Powered Anti-Meteor Lasers protect a large 28-tile radius around themselves (roughly double a Lightning Rod's 14.5-tile shield).",
        ],
    },
];

const SURVIVAL_RIGHT: &[HelpSection] = &[
    HelpSection {
        heading: "Walk-Inside Ore Mines, Robots & Repairs",
        heading_color: pal::WARN,
        bullets: &[
            "Walk-Inside Ore Mines: Workers and Driller Bots walk inside the mine shaft, extract Ore, and take time to walk back out to drop the Ore crate outside.",
            "Mine Hazards: Human Workers lose extra rest & risk injury inside Ore Mines — build Driller Bots for safe, fast mining!",
            "Bot Mortality & Repairs: Robots permanently break down at 0% Integrity! In 2i (and 2n default), ONLY human Engineers or Auto-Repair Pods can repair robots; in 3n (or 2n if toggled ON), Constructor Bots can also repair other bots.",
            "5-Hop Oxygen & Water Tanks: O2 reaches 5 connected dome hops; Water Tanks buffer outages; Power Collectors have finite charge/discharge rates; Storage holds 2 crates/tile.",
        ],
    },
    HelpSection {
        heading: "Medical Care & Crate Storage",
        heading_color: pal::GOOD,
        bullets: &[
            "In Classic modes, Medical Supplies require 1 Medicinal Herb + 1 Bioplastic. Medical Cabinets inside Sick Bay physically store up to 4 Med Supplies for instant Medic access.",
            "Coins pack up to ¢50 per Coin Crate to save Storage Dome slots.",
        ],
    },
];

const CREW_LEFT: &[HelpSection] = &[
    HelpSection {
        heading: "Human Roles",
        heading_color: pal::GOOD,
        bullets: &[
            "Workers: Walk into Ore Mines, smelt Metal, refine Bioplastic, haul cargo, and man Radio Consoles.",
            "Biologists: Tend Vegetables, Starch, Medicinal Herbs, and Lab Meat synthesizers.",
            "Engineers: Construct & repair structures, repair damaged Robots, man Telescope Consoles (exclusive in 2n/2i/3n!), and craft Spares, Semiconductors, Guns & Bots.",
            "Medics: Heal patients in Sick Bay using Medical Cabinets, craft Medical Supplies (and Stretchers when enabled).",
            "Guards: Man Security Consoles, arm themselves with Laser Pistols from an Armory, and neutralize intruders (start unarmed on Fresh Landing in 2n/2i!).",
        ],
    },
    HelpSection {
        heading: "Automated Robots",
        heading_color: pal::UI_ACCENT,
        bullets: &[
            "PB1 Core Trio (all modes): Carrier Bot (fast logistics), Constructor Bot (rapid exterior builds & structural repairs), Driller Bot (fast, injury-free Ore Mining).",
            "Extended Bots (optional in 1n/2n/3n): Worker Bot and Guard Bot.",
            "Robots break down permanently at 0% Integrity — keep Auto-Repair Pods online or let Engineers service them!",
        ],
    },
];

const CREW_RIGHT: &[HelpSection] = &[
    HelpSection {
        heading: "Landing Pads, Traders & Patents",
        heading_color: Color::rgb(248, 212, 82),
        bullets: &[
            "Traders require a powered Landing Pad (Small or Large). Opening the Trade menu pauses time by default (like PB1), or runs live if Live-Trade is toggled.",
            "Click 'Dismiss Trader' to send a merchant away early and free the pad.",
            "Visitors (Settlers/Tourists) require a powered Pad plus colony Life Support (powered Airlock + O2 Gen + Water).",
            "Disguised Intruders arrive on Tourist shuttles and reveal themselves inside the base — raise Red Alert at your Control Center!",
        ],
    },
    HelpSection {
        heading: "Control Center & Base Alerts",
        heading_color: pal::WARN,
        bullets: &[
            "In PB1 Manual Alert mode (2i, 2n default), evacuations are NOT automatic — build a powered Control Center to enable Yellow and Red Alert buttons in the top HUD.",
            "Yellow Alert recalls everyone indoors and seals Airlocks against exits during storms or meteor showers.",
            "Red Alert recalls civilians indoors while keeping Guards mobilized to intercept armed intruders.",
        ],
    },
];

const TIPS_LEFT: &[HelpSection] = &[
    HelpSection {
        heading: "First-Day PB1 Survival Checklist (2n / 2i)",
        heading_color: pal::GOOD,
        bullets: &[
            "With PB1 Lander enabled, the Colony Lander is NOT enterable and supplies 0 O2 and 0 Power! Build Solar + Water + O2 Gen + Airlock + Connector Cables immediately on touchdown.",
            "Once your first dome is pressurized, salvage the Colony Lander to recover extra Metal and Bioplastic.",
            "Build a Spares Workshop early — if Spares run out, Engineers cannot repair degrading Solar Panels, Water Extractors, or storm-damaged structures in Classic mode!",
        ],
    },
    HelpSection {
        heading: "Power, Water & Weather Planning",
        heading_color: pal::UI_ACCENT,
        bullets: &[
            "Add Water Tanks alongside Water Extractors so a night blackout won't shut down your Oxygen Generators and Bio-Domes.",
            "Each Power Collector has a finite discharge rate — build multiple Collectors as your colony grows so batteries handle full night demand.",
            "Wind Turbines produce 0% power on 0%-wind vacuum moons; pair Solar with extra Power Collectors there.",
        ],
    },
];

const TIPS_RIGHT: &[HelpSection] = &[
    HelpSection {
        heading: "Meteor Defense Strategy (PB1 Rules)",
        heading_color: pal::WARN,
        bullets: &[
            "Build a Telescope outdoors AND a Telescope Console inside a Control Center — make sure you have enough Engineers to staff the Console while others build and repair!",
            "1 manned Telescope pair catches ~60% of meteors; scale up to 5 Telescopes + 5 Consoles for 99% detection & Laser shootdown coverage!",
            "Place Anti-Meteor Lasers strategically so their 28-tile defense radius covers all your domes and power grids.",
        ],
    },
    HelpSection {
        heading: "Growing Safely",
        heading_color: Color::rgb(248, 212, 82),
        bullets: &[
            "Before building your first Landing Pad in 2n/2i, craft Laser Pistols in a Factory and install an Armory in your Control Center so your Guards can arm themselves.",
            "Place extra Oxygen Generators in distant wings of large colonies — Oxygen only travels 5 connected dome hops!",
        ],
    },
];

