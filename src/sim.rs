use std::collections::{HashMap, HashSet, VecDeque};

use crate::config::{GameConfig, RecruitmentPolicy, StartMode};
use crate::sound::Sfx;
use crate::types::{
    pal, ActiveDistressMission, Agent, AgentKind, AgentTask, BotKind, Building, BuildingKind,
    BuildingTier, ColonistRole, ColonyStats, Color, Component, ComponentKind, DistressAidKind,
    DistressCall, EclipsePhase, EnvironmentState, HistorySample, IncomingMeteor, ItemEntity,
    PatentKind, Pos, ResourceKind, Selection, ShuttleKind, StormKind, StormPhase, Terrain,
    TraderOffer, VisitorShuttle, VisualEffect, World, CRAFTED_CRATE_DURABILITY, DAY_LENGTH_SECS,
    LINK_RADIUS, PRIMARY_CRATE_DURABILITY,
};

const COLONIST_NAMES: &[&str] = &[
    "Alex", "Rhea", "Lin", "Tarek", "Vera", "Milo", "Sora", "Kael", "Nadia", "Orin", "Zara",
    "Dax", "Elena", "Juno", "Theo", "Maya", "Cyrus", "Nora", "Ivo", "Lyra", "Sven", "Amina",
    "Ronan", "Tessa", "Kira", "Devon", "Hana", "Leo", "Freya", "Omar", "Yuki", "Bram",
];

const TRADER_NAMES: &[&str] = &[
    "Vega Free-Haulers",
    "Kepler Guild",
    "Helios Salvage Co.",
    "Ceres Bulk Freight",
    "Orion Syndicate",
    "Titan Mineral Exchange",
    "Nova Frontier Traders",
];

const VESSEL_NAMES: &[&str] = &[
    "SS Albatross",
    "ISV Meridian",
    "CSV Horizon",
    "MV Prospector",
    "SS Borealis",
    "ISV Halcyon",
];

pub fn create_world(config: GameConfig) -> World {
    let seed = 0x5EED_BA5E_1337_CAFEu64
        ^ ((config.initial_crew as u64) << 16)
        ^ ((config.solar_level_pm as u64) << 8)
        ^ (config.wind_level_pm as u64);

    let storm_timer = config
        .storm_interval_secs()
        .map(|s| s * 0.75)
        .unwrap_or(9999.0);
    let meteor_timer = config
        .meteor_interval_secs()
        .map(|s| s * 0.85)
        .unwrap_or(9999.0);
    let eclipse_timer = config
        .eclipse_interval_secs()
        .map(|s| s * 0.70)
        .unwrap_or(9999.0);
    let visitor_timer = config
        .visitor_interval_secs()
        .map(|s| s * 0.55)
        .unwrap_or(9999.0);
    let trader_timer = config
        .trader_interval_secs()
        .map(|s| s * 0.60)
        .unwrap_or(9999.0);

    let mut world = World {
        config: config.clone(),
        recruitment: RecruitmentPolicy::default(),
        world_seed: seed,
        chunks: HashMap::new(),
        buildings: Vec::new(),
        components: Vec::new(),
        items: Vec::new(),
        agents: Vec::new(),
        shuttles: Vec::new(),
        meteors: Vec::new(),
        unlocked_patents: Vec::new(),
        active_trader: None,
        pending_distress: None,
        active_distress: None,
        reputation: 50.0,
        history: Vec::with_capacity(256),
        history_timer: 0.0,
        effects: Vec::new(),
        pending_sfx: Vec::new(),
        links: Vec::new(),
        env: EnvironmentState {
            day_time: 0.16,
            day_count: 1,
            wind_phase: 0.4,
            current_wind_factor: config.wind_multiplier(),
            storm_phase: StormPhase::Clear,
            next_storm_timer: storm_timer,
            lightning_timer: 3.0,
            eclipse_phase: EclipsePhase::None,
            next_eclipse_timer: eclipse_timer,
            next_meteor_timer: meteor_timer,
        },
        stats: ColonyStats::default(),
        logs: Vec::new(),
        sim_time: 0.0,
        sim_speed: 1.0,
        paused: false,
        next_id: 1,
        rng_state: seed ^ 0x9E37_79B9_7F4A_7C15,
        bot_counter: 1,
        visitor_timer,
        trader_timer,
        distress_timer: 42.0,
        grid_dirty: true,
        network_timer: 0.0,
    };

    world.ensure_chunks_in_rect(-36, -36, 36, 36);

    match config.start_mode {
        StartMode::FreshLanding => setup_fresh_landing(&mut world),
        StartMode::StarterOutpost => setup_starter_outpost(&mut world),
    }

    rebuild_grid_and_networks(&mut world);
    world.stats.power_stored = world.stats.power_cap * 0.80;
    refresh_counts(&mut world);
    record_history_sample(&mut world);

    if config.ironman {
        world.push_log(
            "IRONMAN ACTIVE: Manual Save/Load disabled. Encrypted save writes only on quit & deletes on load.",
            pal::DANGER,
        );
    }
    if config.is_classic() {
        world.push_log(
            "CLASSIC STRICT MODE: Connect external structures with Connector Cables; Meals/Meds/Spares strictly required.",
            pal::WARN,
        );
    }

    match config.start_mode {
        StartMode::FreshLanding => {
            world.push_log(
                "Colony Lander touchdown! Primary crates last 5x longer than Crafted crates (store crafted crates indoors).",
                pal::UI_ACCENT,
            );
        }
        StartMode::StarterOutpost => {
            world.push_log(
                "Starter Outpost online. Build a Landing Pad for settlers/traders & a Radio Console for distress calls.",
                pal::UI_ACCENT,
            );
        }
    }

    world
}

pub fn post_load_init(world: &mut World) {
    world.chunks.clear();
    world.effects.clear();
    world.pending_sfx.clear();
    world.ensure_chunks_in_rect(-36, -36, 36, 36);
    let b_origins: Vec<(Pos, (i32, i32))> =
        world.buildings.iter().map(|b| (b.origin, b.size())).collect();
    for (o, (w, h)) in b_origins {
        world.ensure_chunks_in_rect(o.x - 8, o.y - 8, o.x + w + 8, o.y + h + 8);
    }
    let a_pos: Vec<Pos> = world.agents.iter().map(|a| a.pos).collect();
    for p in a_pos {
        world.ensure_chunks_in_rect(p.x - 8, p.y - 8, p.x + 8, p.y + 8);
    }
    world.grid_dirty = true;
    rebuild_grid_and_networks(world);
    refresh_counts(world);
}

fn setup_fresh_landing(world: &mut World) {
    add_prebuilt_building(
        world,
        BuildingKind::ColonyShip,
        BuildingTier::Small,
        Pos::new(-1, -1),
    );

    let cargo_ring = [
        Pos::new(-2, 1),
        Pos::new(-2, 2),
        Pos::new(-1, 2),
        Pos::new(1, 2),
        Pos::new(2, 2),
        Pos::new(2, 1),
        Pos::new(2, 0),
        Pos::new(2, -1),
        Pos::new(-2, 0),
        Pos::new(-2, -1),
        Pos::new(-1, -2),
        Pos::new(0, -2),
        Pos::new(1, -2),
        Pos::new(0, 3),
        Pos::new(-1, 3),
        Pos::new(1, 3),
    ];
    let res = world.config.resources;
    let initial_cargo = [
        (ResourceKind::Metal, res.metal as u16),
        (ResourceKind::Bioplastic, res.bioplastic as u16),
        (ResourceKind::Meal, res.meals as u16),
        (ResourceKind::Spares, res.spares as u16),
        (ResourceKind::MedicalSupplies, res.med_supplies as u16),
        (ResourceKind::Semiconductors, res.semiconductors as u16),
        (ResourceKind::Credit, res.credits),
    ];
    let mut slot = 0usize;
    for (kind, count) in initial_cargo {
        for _ in 0..count {
            let p = cargo_ring[slot % cargo_ring.len()];
            // Primary Lander crates have 5x durability
            spawn_item(world, kind, p, true);
            slot += 1;
        }
    }

    let crew_spawns = [
        Pos::new(0, 2),
        Pos::new(-1, 2),
        Pos::new(1, 2),
        Pos::new(0, 0),
        Pos::new(-2, 2),
        Pos::new(2, 2),
        Pos::new(0, 3),
        Pos::new(-1, 3),
        Pos::new(1, 3),
        Pos::new(-2, 1),
        Pos::new(2, 1),
        Pos::new(-2, 0),
    ];
    spawn_configured_crew(world, &crew_spawns);
}

fn setup_starter_outpost(world: &mut World) {
    add_prebuilt_building(
        world,
        BuildingKind::OxygenGenerator,
        BuildingTier::Small,
        Pos::new(-1, -1),
    );
    add_prebuilt_building(
        world,
        BuildingKind::Corridor,
        BuildingTier::Small,
        Pos::new(-2, 0),
    );
    add_prebuilt_building(
        world,
        BuildingKind::Corridor,
        BuildingTier::Small,
        Pos::new(0, -2),
    );
    add_prebuilt_building(
        world,
        BuildingKind::Corridor,
        BuildingTier::Small,
        Pos::new(0, 2),
    );
    add_prebuilt_building(
        world,
        BuildingKind::Corridor,
        BuildingTier::Small,
        Pos::new(2, 0),
    );
    add_prebuilt_building(
        world,
        BuildingKind::Airlock,
        BuildingTier::Small,
        Pos::new(3, 0),
    );

    let canteen = add_prebuilt_building(
        world,
        BuildingKind::Canteen,
        BuildingTier::Small,
        Pos::new(-7, -2),
    );
    let biodome = add_prebuilt_building(
        world,
        BuildingKind::BioDome,
        BuildingTier::Small,
        Pos::new(-2, -7),
    );
    let dorm = add_prebuilt_building(
        world,
        BuildingKind::Dormitory,
        BuildingTier::Small,
        Pos::new(-2, 3),
    );
    add_prebuilt_building(
        world,
        BuildingKind::Storage,
        BuildingTier::Small,
        Pos::new(-7, 3),
    );

    add_prebuilt_building(
        world,
        BuildingKind::SolarPanel,
        BuildingTier::Small,
        Pos::new(5, -6),
    );
    add_prebuilt_building(
        world,
        BuildingKind::WaterExtractor,
        BuildingTier::Small,
        Pos::new(5, 3),
    );
    add_prebuilt_building(
        world,
        BuildingKind::PowerCollector,
        BuildingTier::Small,
        Pos::new(6, -1),
    );
    add_prebuilt_building(
        world,
        BuildingKind::WindTurbine,
        BuildingTier::Small,
        Pos::new(9, -4),
    );

    if world.config.is_classic() {
        for p in [
            Pos::new(4, 0),
            Pos::new(5, 0),
            Pos::new(6, -2),
            Pos::new(6, -3),
            Pos::new(8, -4),
            Pos::new(6, 1),
            Pos::new(6, 2),
        ] {
            add_prebuilt_building(world, BuildingKind::PowerCable, BuildingTier::Small, p);
        }
    }

    add_prebuilt_component(world, ComponentKind::MealMaker, canteen, Pos::new(-6, -1));
    add_prebuilt_component(world, ComponentKind::WaterFountain, canteen, Pos::new(-4, -1));
    add_prebuilt_component(world, ComponentKind::Table, canteen, Pos::new(-5, 1));

    add_prebuilt_component(world, ComponentKind::VegPad, biodome, Pos::new(-1, -6));
    add_prebuilt_component(world, ComponentKind::VegPad, biodome, Pos::new(1, -6));
    add_prebuilt_component(world, ComponentKind::StarchPad, biodome, Pos::new(-1, -4));

    add_prebuilt_component(world, ComponentKind::Bunk, dorm, Pos::new(-1, 4));
    add_prebuilt_component(world, ComponentKind::Bunk, dorm, Pos::new(1, 4));
    add_prebuilt_component(world, ComponentKind::Bunk, dorm, Pos::new(-1, 6));
    add_prebuilt_component(world, ComponentKind::Bunk, dorm, Pos::new(1, 6));

    let storage_slots = [
        Pos::new(-6, 4),
        Pos::new(-5, 4),
        Pos::new(-4, 4),
        Pos::new(-6, 5),
        Pos::new(-5, 5),
        Pos::new(-4, 5),
        Pos::new(-6, 6),
        Pos::new(-5, 6),
        Pos::new(-4, 6),
    ];
    let res = world.config.resources;
    let starter_items = [
        (ResourceKind::Metal, res.metal as u16),
        (ResourceKind::Bioplastic, res.bioplastic as u16),
        (ResourceKind::Spares, res.spares as u16),
        (ResourceKind::MedicalSupplies, res.med_supplies as u16),
        (ResourceKind::Semiconductors, res.semiconductors as u16),
        (ResourceKind::Credit, res.credits),
        (ResourceKind::Vegetables, 2),
    ];
    let mut slot = 0usize;
    for (kind, count) in starter_items {
        for _ in 0..count {
            spawn_item(world, kind, storage_slots[slot % storage_slots.len()], true);
            slot += 1;
        }
    }

    let canteen_slots = [
        Pos::new(-6, 0),
        Pos::new(-5, 0),
        Pos::new(-4, 0),
        Pos::new(-6, 1),
    ];
    for i in 0..res.meals as usize {
        spawn_item(
            world,
            ResourceKind::Meal,
            canteen_slots[i % canteen_slots.len()],
            true,
        );
    }

    let crew_spawns = [
        Pos::new(0, 0),
        Pos::new(-5, 0),
        Pos::new(0, -5),
        Pos::new(0, 5),
        Pos::new(-5, 5),
        Pos::new(1, -5),
        Pos::new(-4, 0),
        Pos::new(0, 4),
    ];
    spawn_configured_crew(world, &crew_spawns);
}

fn spawn_configured_crew(world: &mut World, spawns: &[Pos]) {
    let counts = world.config.crew_pct.compute_counts(world.config.initial_crew);
    let roles = ColonistRole::ALL;
    let mut name_idx = 0usize;
    let mut spawn_idx = 0usize;

    for (r_idx, &count) in counts.iter().enumerate() {
        let role = roles[r_idx];
        for _ in 0..count {
            let name = COLONIST_NAMES[name_idx % COLONIST_NAMES.len()].to_string();
            name_idx += 1;
            let pos = spawns[spawn_idx % spawns.len()];
            spawn_idx += 1;
            let id = spawn_agent(world, name, AgentKind::Human(role), pos, false, false);
            if role == ColonistRole::Guard {
                if let Some(a) = world.agent_mut(id) {
                    a.armed = true;
                }
            }
        }
    }

    let bots = world.config.starter_bots;
    let bot_specs = [
        (BotKind::Worker, bots.worker),
        (BotKind::Carrier, bots.carrier),
        (BotKind::Constructor, bots.constructor),
        (BotKind::Driller, bots.driller),
    ];
    for (bkind, qty) in bot_specs {
        for _ in 0..qty {
            let pos = spawns[spawn_idx % spawns.len()];
            spawn_idx += 1;
            spawn_bot_silent(world, bkind, pos);
        }
    }
}

fn add_prebuilt_building(
    world: &mut World,
    kind: BuildingKind,
    tier: BuildingTier,
    origin: Pos,
) -> u32 {
    let id = world.alloc_id();
    let cost = kind.cost_for(tier, world.config.is_classic());
    world.buildings.push(Building {
        id,
        kind,
        tier,
        origin,
        built: true,
        delivered: cost,
        build_progress: kind.build_work_for(tier),
        condition: 100.0,
        powered: true,
        watered: true,
        pressurized: kind.is_interior() || kind == BuildingKind::ColonyShip,
        enabled: true,
        work_timer: 0.0,
        laser_cooldown: 0.0,
    });
    id
}

fn add_prebuilt_component(
    world: &mut World,
    kind: ComponentKind,
    building_id: u32,
    pos: Pos,
) -> u32 {
    let id = world.alloc_id();
    let cost = kind.cost_for(world.config.is_classic());
    world.components.push(Component {
        id,
        kind,
        building_id,
        pos,
        built: true,
        delivered: cost,
        build_progress: kind.build_work(),
        work_progress: 0.0,
        loaded_inputs: Vec::new(),
        occupied_by: None,
        bot_recipe: BotKind::Worker,
    });
    id
}

pub fn spawn_agent(
    world: &mut World,
    name: String,
    kind: AgentKind,
    pos: Pos,
    hostile: bool,
    disguised: bool,
) -> u32 {
    let id = world.alloc_id();
    let tile = world.tile_at(pos);
    let in_suit = !tile.is_interior && kind.is_human();
    let nutrition = 86.0 + (world.next_rand() % 14) as f32;
    let hydration = 84.0 + (world.next_rand() % 16) as f32;
    let sleep = 84.0 + (world.next_rand() % 16) as f32;
    world.agents.push(Agent {
        id,
        name,
        kind,
        pos,
        render_x: pos.x as f32,
        render_y: pos.y as f32,
        move_timer: 0.0,
        in_suit,
        hostile,
        disguised,
        armed: hostile,
        attack_cooldown: 0.0,
        is_tourist: false,
        is_distress_guest: false,
        home_pad_id: None,
        stay_timer: 0.0,
        infected: false,
        infection_timer: 0.0,
        health: 100.0,
        oxygen: 100.0,
        nutrition,
        hydration,
        sleep,
        morale: 85.0,
        integrity: 100.0,
        carrying: None,
        path: Vec::new(),
        task: if hostile {
            AgentTask::IntruderRampage
        } else {
            AgentTask::Idle
        },
        status_text: if hostile && !disguised {
            "Hostile Intruder!".to_string()
        } else if hostile {
            "Sightseeing".to_string()
        } else {
            "Ready".to_string()
        },
        idle_cooldown: 0.0,
    });
    id
}

fn spawn_bot_silent(world: &mut World, kind: BotKind, pos: Pos) -> u32 {
    let prefix = match kind {
        BotKind::Worker => "W",
        BotKind::Carrier => "C",
        BotKind::Constructor => "B",
        BotKind::Driller => "D",
    };
    let num = world.bot_counter;
    world.bot_counter += 1;
    let name = format!("Bot-{}{}", prefix, num);
    spawn_agent(world, name, AgentKind::Bot(kind), pos, false, false)
}

pub fn spawn_bot(world: &mut World, kind: BotKind, pos: Pos) -> u32 {
    let id = spawn_bot_silent(world, kind, pos);
    let name = world
        .agent(id)
        .map(|a| a.name.clone())
        .unwrap_or_else(|| "Bot".to_string());
    world.play_sfx(Sfx::BuildComplete);
    world.push_log(format!("Assembled {} ({})", name, kind.name()), pal::GOOD);
    id
}

/// Computes outdoor crate durability in seconds:
/// Default = 5 in-game days (600s) for Crafted crates, 5x (25 days = 3000s) for Primary crates.
/// Harsher planets (higher storm & meteor frequencies) shorten crate durability.
fn crate_durability_secs(world: &World, is_primary: bool) -> f32 {
    let _ = (PRIMARY_CRATE_DURABILITY, CRAFTED_CRATE_DURABILITY);
    let storm_h = if world.config.storms_enabled {
        world.config.storm_rate_pm as f32 / 1000.0
    } else {
        0.0
    };
    let meteor_h = world.config.meteor_rate_pm as f32 / 1000.0;
    let avg_hazard = (storm_h + meteor_h) * 0.5;
    let harsh_div = (0.75 + 0.25 * avg_hazard).clamp(0.70, 2.25);
    let crafted_secs = (5.0 * DAY_LENGTH_SECS) / harsh_div;
    if is_primary {
        crafted_secs * 5.0
    } else {
        crafted_secs
    }
}

pub fn spawn_item(world: &mut World, kind: ResourceKind, pos: Pos, is_primary: bool) -> u32 {
    let id = world.alloc_id();
    let effective_primary = is_primary || kind == ResourceKind::Credit;
    let max_dur = crate_durability_secs(world, effective_primary);
    world.items.push(ItemEntity {
        id,
        kind,
        pos,
        reserved_by: None,
        carried_by: None,
        is_primary: effective_primary,
        durability: max_dur,
        max_durability: max_dur,
    });
    id
}

pub fn remove_item(world: &mut World, item_id: u32) {
    world.items.retain(|i| i.id != item_id);
    for a in &mut world.agents {
        if a.carrying == Some(item_id) {
            a.carrying = None;
        }
    }
}

pub fn adjust_reputation(world: &mut World, delta: f32) {
    if !world.config.reputation_enabled {
        return;
    }
    world.reputation = (world.reputation + delta).clamp(0.0, 100.0);
}

pub fn mark_distress_aid_fulfilled(world: &mut World, aid: DistressAidKind) {
    let newly_done = if let Some(ref mut m) = world.active_distress {
        if m.needs.contains(&aid) && !m.fulfilled.contains(&aid) {
            m.fulfilled.push(aid);
            true
        } else {
            false
        }
    } else {
        false
    };
    if newly_done {
        world.play_sfx(Sfx::UiToggle);
        world.push_log(
            format!("Distress Aid completed: {} (+¢{})", aid.name(), aid.payout()),
            pal::GOOD,
        );
    }
}

pub fn centered_origin(kind: BuildingKind, tier: BuildingTier, center: Pos) -> Pos {
    let (w, h) = kind.tiered_size(tier);
    Pos::new(center.x - w / 2, center.y - h / 2)
}

pub fn can_place_building(
    world: &World,
    kind: BuildingKind,
    tier: BuildingTier,
    origin: Pos,
) -> Result<(), &'static str> {
    if !world.is_tier_unlocked(kind, tier) {
        return Err("Blueprint Patent required (buy from Trader)");
    }
    let (w, h) = kind.tiered_size(tier);
    let mut has_ore = false;

    for dy in 0..h {
        for dx in 0..w {
            let p = Pos::new(origin.x + dx, origin.y + dy);
            if !world.in_bounds(p) {
                return Err("Out of map bounds");
            }
            let tile = world.tile_at(p);
            if let Some(existing_id) = tile.building_id {
                let is_cable = world
                    .building(existing_id)
                    .map(|b| b.kind == BuildingKind::PowerCable)
                    .unwrap_or(false);
                if is_cable {
                    return Err("Cannot build over a Connector Cable");
                }
                return Err("Space already occupied");
            }
            if kind.needs_ore_vein() {
                if tile.terrain == Terrain::Mountain {
                    return Err("Blocked by basalt ridge");
                }
                if tile.terrain == Terrain::OreVein {
                    has_ore = true;
                }
            } else if !tile.terrain.is_buildable() {
                return if tile.terrain == Terrain::OreVein {
                    Err("Reserved for Ore Mines (Ore Vein)")
                } else {
                    Err("Blocked by impassable rock")
                };
            }
        }
    }

    if kind.needs_ore_vein() && !has_ore {
        return Err("Ore Mine must be placed over an Ore Vein");
    }

    Ok(())
}

pub fn place_building(
    world: &mut World,
    kind: BuildingKind,
    tier: BuildingTier,
    origin: Pos,
) -> Result<u32, &'static str> {
    let eff_tier = if kind.is_scalable() {
        tier
    } else {
        BuildingTier::Small
    };
    let (w, h) = kind.tiered_size(eff_tier);
    world.ensure_chunks_in_rect(origin.x - 4, origin.y - 4, origin.x + w + 4, origin.y + h + 4);
    can_place_building(world, kind, eff_tier, origin)?;
    let id = world.alloc_id();
    world.buildings.push(Building {
        id,
        kind,
        tier: eff_tier,
        origin,
        built: false,
        delivered: Vec::new(),
        build_progress: 0.0,
        condition: 100.0,
        powered: false,
        watered: false,
        pressurized: false,
        enabled: true,
        work_timer: 0.0,
        laser_cooldown: 0.0,
    });
    world.grid_dirty = true;
    rebuild_grid_and_networks(world);
    world.push_log(
        format!("Queued blueprint: {}", kind.tiered_name(eff_tier)),
        pal::UI_ACCENT,
    );
    Ok(id)
}

pub fn can_place_component(
    world: &World,
    kind: ComponentKind,
    pos: Pos,
) -> Result<(), &'static str> {
    if !world.in_bounds(pos) {
        return Err("Out of map bounds");
    }
    let tile = world.tile_at(pos);
    let Some(bid) = tile.building_id else {
        return Err("Must be placed inside a built dome");
    };
    let Some(b) = world.building(bid) else {
        return Err("Invalid host building");
    };
    if !b.built {
        return Err("Wait until the dome finishes construction");
    }
    if b.kind != kind.host_building() {
        return Err("Requires a different dome type");
    }
    if !b.is_interior_floor(pos) {
        return Err("Place on interior floor (not walls)");
    }
    if tile.component_id.is_some() {
        return Err("Tile already occupied by a component");
    }
    Ok(())
}

pub fn place_component(
    world: &mut World,
    kind: ComponentKind,
    pos: Pos,
) -> Result<u32, &'static str> {
    can_place_component(world, kind, pos)?;
    let bid = world.tile_at(pos).building_id.unwrap();
    let id = world.alloc_id();
    world.components.push(Component {
        id,
        kind,
        building_id: bid,
        pos,
        built: false,
        delivered: Vec::new(),
        build_progress: 0.0,
        work_progress: 0.0,
        loaded_inputs: Vec::new(),
        occupied_by: None,
        bot_recipe: BotKind::Worker,
    });
    world.grid_dirty = true;
    rebuild_grid_and_networks(world);
    world.push_log(format!("Queued component: {}", kind.name()), pal::UI_ACCENT);
    Ok(id)
}

pub fn toggle_building_enabled(world: &mut World, id: u32) {
    if let Some(b) = world.building_mut(id) {
        b.enabled = !b.enabled;
        let state = if b.enabled { "enabled" } else { "powered down" };
        let name = b.kind.tiered_name(b.tier);
        world.push_log(format!("{} {}", name, state), pal::WARN);
        world.grid_dirty = true;
        rebuild_grid_and_networks(world);
    }
}

pub fn cycle_bot_recipe(world: &mut World, comp_id: u32) {
    if let Some(c) = world.component_mut(comp_id) {
        if c.kind == ComponentKind::BotWorkbench {
            c.bot_recipe = c.bot_recipe.next();
            let recipe_name = c.bot_recipe.name();
            world.push_log(
                format!("Bot Workbench set to build {}", recipe_name),
                pal::UI_ACCENT,
            );
        }
    }
}

pub fn select_at(world: &World, pos: Pos) -> Selection {
    if !world.in_bounds(pos) {
        return Selection::None;
    }
    if let Some(a) = world.agents.iter().find(|a| a.pos == pos) {
        return Selection::Agent(a.id);
    }
    let tile = world.tile_at(pos);
    if let Some(cid) = tile.component_id {
        return Selection::Component(cid);
    }
    if let Some(bid) = tile.building_id {
        return Selection::Building(bid);
    }
    Selection::None
}

pub fn demolish_at(world: &mut World, pos: Pos) -> bool {
    if !world.in_bounds(pos) {
        return false;
    }
    let tile = world.tile_at(pos);
    if let Some(cid) = tile.component_id {
        return demolish_component(world, cid);
    }
    if let Some(bid) = tile.building_id {
        return demolish_building(world, bid);
    }
    false
}

pub fn demolish_component(world: &mut World, comp_id: u32) -> bool {
    let Some(idx) = world.components.iter().position(|c| c.id == comp_id) else {
        return false;
    };
    let comp = world.components.remove(idx);
    clear_tasks_for_component(world, comp_id);

    let drop_pos = comp.pos;
    if !comp.built {
        for (res, count) in comp.delivered {
            for _ in 0..count {
                spawn_item(world, res, drop_pos, false);
            }
        }
    } else if let Some(&(res, _)) = comp.kind.cost_for(world.config.is_classic()).first() {
        spawn_item(world, res, drop_pos, false);
    }
    for res in comp.loaded_inputs {
        spawn_item(world, res, drop_pos, false);
    }

    world.grid_dirty = true;
    rebuild_grid_and_networks(world);
    world.push_log(format!("Demolished {}", comp.kind.name()), pal::WARN);
    true
}

pub fn demolish_building(world: &mut World, building_id: u32) -> bool {
    let Some(idx) = world.buildings.iter().position(|b| b.id == building_id) else {
        return false;
    };

    let comp_ids: Vec<u32> = world
        .components
        .iter()
        .filter(|c| c.building_id == building_id)
        .map(|c| c.id)
        .collect();
    for cid in comp_ids {
        demolish_component(world, cid);
    }

    let b = world.buildings.remove(idx);
    world.shuttles.retain(|s| s.pad_id != building_id);
    if world
        .active_trader
        .as_ref()
        .map(|t| t.pad_id == building_id)
        .unwrap_or(false)
    {
        world.active_trader = None;
    }
    if world
        .active_distress
        .as_ref()
        .map(|m| m.pad_id == building_id)
        .unwrap_or(false)
    {
        world.active_distress = None;
    }
    clear_tasks_for_building(world, building_id);

    world.grid_dirty = true;
    rebuild_grid_and_networks(world);

    let drop_pos = find_drop_pos(world, b.center_pos(), false);
    if !b.built {
        for (res, count) in b.delivered {
            for _ in 0..count {
                spawn_item(world, res, drop_pos, false);
            }
        }
    } else if b.kind == BuildingKind::ColonyShip {
        // In Ironman mode, dismantling the starting Colony Ship drops secondary (less durable) crates!
        let salvage_primary = !world.config.ironman;
        let qty = if world.config.is_classic() { 5 } else { 4 };
        for _ in 0..qty {
            spawn_item(world, ResourceKind::Metal, drop_pos, salvage_primary);
            spawn_item(world, ResourceKind::Bioplastic, drop_pos, salvage_primary);
        }
        world.push_log(
            format!(
                "Salvaged Colony Lander for {} Metal & {} Bioplastic ({} crates)!",
                qty,
                qty,
                if salvage_primary {
                    "Primary durable"
                } else {
                    "Ironman secondary — store indoors"
                }
            ),
            pal::GOOD,
        );
        return true;
    } else if let Some(&(res, _)) = b.kind.cost_for(b.tier, world.config.is_classic()).first() {
        spawn_item(world, res, drop_pos, false);
    }

    world.push_log(
        format!("Demolished {}", b.kind.tiered_name(b.tier)),
        pal::WARN,
    );
    true
}

fn clear_tasks_for_component(world: &mut World, comp_id: u32) {
    let mut dropped_items = Vec::new();
    for a in &mut world.agents {
        let cancel = match a.task {
            AgentTask::Drink { comp_id: c }
            | AgentTask::Sleep { comp_id: c }
            | AgentTask::Relax { comp_id: c, .. }
            | AgentTask::SeekHeal { comp_id: c }
            | AgentTask::RechargeBot { comp_id: c }
            | AgentTask::DeliverToComponent { comp_id: c, .. }
            | AgentTask::BuildComponent { comp_id: c }
            | AgentTask::OperateComponent { comp_id: c }
            | AgentTask::ManConsole { comp_id: c, .. } => c == comp_id,
            AgentTask::TreatPatient { bed_comp, .. } => bed_comp == comp_id,
            _ => false,
        };
        if cancel {
            if let Some(item_id) = a.carrying.take() {
                dropped_items.push((item_id, a.pos));
            }
            a.task = AgentTask::Idle;
            a.path.clear();
            a.status_text = "Idle".to_string();
        }
    }
    for (iid, pos) in dropped_items {
        if let Some(it) = world.item_mut(iid) {
            it.carried_by = None;
            it.reserved_by = None;
            it.pos = pos;
        }
    }
}

fn clear_tasks_for_building(world: &mut World, building_id: u32) {
    let mut dropped_items = Vec::new();
    for a in &mut world.agents {
        let cancel = match a.task {
            AgentTask::DeliverToBuilding { building_id: b, .. }
            | AgentTask::BuildBuilding { building_id: b }
            | AgentTask::RepairBuilding { building_id: b, .. }
            | AgentTask::RepairDistressShip { pad_id: b, .. }
            | AgentTask::DepartToPad { pad_id: b }
            | AgentTask::MineOre { building_id: b } => b == building_id,
            _ => false,
        };
        if cancel {
            if let Some(item_id) = a.carrying.take() {
                dropped_items.push((item_id, a.pos));
            }
            a.task = AgentTask::Idle;
            a.path.clear();
            a.status_text = "Idle".to_string();
        }
    }
    for (iid, pos) in dropped_items {
        if let Some(it) = world.item_mut(iid) {
            it.carried_by = None;
            it.reserved_by = None;
            it.pos = pos;
        }
    }
}

pub fn find_drop_pos(world: &World, near: Pos, prefer_interior: bool) -> Pos {
    if world.in_bounds(near) {
        let t = world.tile_at(near);
        if t.walkable && (!prefer_interior || t.is_interior) {
            return near;
        }
    }
    for radius in 1i32..=10 {
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                if dx.abs() != radius && dy.abs() != radius {
                    continue;
                }
                let p = Pos::new(near.x + dx, near.y + dy);
                if world.in_bounds(p) {
                    let t = world.tile_at(p);
                    if t.walkable && (!prefer_interior || t.is_interior) {
                        return p;
                    }
                }
            }
        }
    }
    if prefer_interior {
        return find_drop_pos(world, near, false);
    }
    near
}

pub fn eject_trapped_agents(world: &mut World) {
    let moves: Vec<(u32, Pos)> = world
        .agents
        .iter()
        .filter_map(|a| {
            let ok = world.in_bounds(a.pos) && world.tile_at(a.pos).walkable;
            if !ok {
                Some((a.id, find_drop_pos(world, a.pos, false)))
            } else {
                None
            }
        })
        .collect();

    for (aid, dest) in moves {
        if let Some(a) = world.agent_mut(aid) {
            a.pos = dest;
            a.render_x = dest.x as f32;
            a.render_y = dest.y as f32;
            a.path.clear();
        }
    }
}

// ============================================================================
// Trader Barter API
// ============================================================================

pub fn trade_adjust_buy(world: &mut World, idx: usize, delta: i8) {
    if idx >= 12 {
        return;
    }
    if let Some(ref mut tr) = world.active_trader {
        let max_stock = tr.stock[idx] as i32;
        let next = (tr.buy_cart[idx] as i32 + delta as i32).clamp(0, max_stock);
        tr.buy_cart[idx] = next as u8;
    }
}

pub fn trade_adjust_sell(world: &mut World, idx: usize, delta: i8) {
    if idx >= 12 {
        return;
    }
    let kind = ResourceKind::TRADEABLE[idx];
    let avail = world.available_resource_count(kind) as i32;
    if let Some(ref mut tr) = world.active_trader {
        let next = (tr.sell_cart[idx] as i32 + delta as i32).clamp(0, avail.min(99));
        tr.sell_cart[idx] = next as u8;
    }
}

pub fn trade_toggle_patent(world: &mut World, pat: PatentKind) {
    if world.unlocked_patents.contains(&pat) {
        return;
    }
    if let Some(ref mut tr) = world.active_trader {
        if let Some(pos) = tr.selected_patents.iter().position(|&p| p == pat) {
            tr.selected_patents.remove(pos);
        } else if tr.patents.contains(&pat) {
            tr.selected_patents.push(pat);
        }
    }
}

pub fn trade_clear_cart(world: &mut World) {
    if let Some(ref mut tr) = world.active_trader {
        tr.buy_cart = [0; 12];
        tr.sell_cart = [0; 12];
        tr.selected_patents.clear();
    }
}

pub fn trade_execute(world: &mut World) -> Result<String, &'static str> {
    let Some(tr) = world.active_trader.clone() else {
        return Err("No Trader ship currently docked");
    };
    let mult = tr.effective_price_mult(world);

    let any_activity = tr.buy_cart.iter().any(|&v| v > 0)
        || tr.sell_cart.iter().any(|&v| v > 0)
        || !tr.selected_patents.is_empty();
    if !any_activity {
        return Err("Select items or Patents to trade first");
    }

    for (idx, &kind) in ResourceKind::TRADEABLE.iter().enumerate() {
        let qty = tr.sell_cart[idx] as usize;
        if qty > world.available_resource_count(kind) {
            return Err("Not enough unreserved items in colony to sell");
        }
        if tr.buy_cart[idx] > tr.stock[idx] {
            return Err("Trader does not have enough stock");
        }
    }

    let net_gc = tr.net_credit_delta(mult);
    if net_gc < 0 {
        let needed = (-net_gc) as usize;
        if world.available_resource_count(ResourceKind::Credit) < needed {
            return Err("Not enough GalCreds (¢) — sell goods to barter!");
        }
    }

    for (idx, &kind) in ResourceKind::TRADEABLE.iter().enumerate() {
        let qty = tr.sell_cart[idx] as usize;
        consume_colony_items(world, kind, qty);
    }

    let pad_center = world
        .building(tr.pad_id)
        .map(|b| b.center_pos())
        .unwrap_or(Pos::new(0, 0));
    let drop_pos = find_drop_pos(world, pad_center, false);

    if net_gc < 0 {
        consume_colony_items(world, ResourceKind::Credit, (-net_gc) as usize);
    } else if net_gc > 0 {
        let gc_dest = preferred_storage_tile(world).unwrap_or(drop_pos);
        for _ in 0..(net_gc as usize) {
            spawn_item(world, ResourceKind::Credit, gc_dest, true);
        }
    }

    for (idx, &kind) in ResourceKind::TRADEABLE.iter().enumerate() {
        let qty = tr.buy_cart[idx] as usize;
        for _ in 0..qty {
            spawn_item(world, kind, drop_pos, false);
        }
    }

    let mut unlocked_names = Vec::new();
    for &pat in &tr.selected_patents {
        if !world.unlocked_patents.contains(&pat) {
            world.unlocked_patents.push(pat);
            unlocked_names.push(pat.name());
        }
    }

    if let Some(ref mut active) = world.active_trader {
        for idx in 0..12 {
            active.stock[idx] = active.stock[idx].saturating_sub(tr.buy_cart[idx]);
            active.stock[idx] = active.stock[idx].saturating_add(tr.sell_cart[idx]);
        }
        active.buy_cart = [0; 12];
        active.sell_cart = [0; 12];
        active.selected_patents.clear();
    }

    refresh_counts(world);

    let msg = if !unlocked_names.is_empty() {
        format!("Trade complete! Unlocked: {}", unlocked_names.join(", "))
    } else if net_gc > 0 {
        format!("Trade complete! Earned +¢{} GalCreds", net_gc)
    } else if net_gc < 0 {
        format!("Trade complete! Paid ¢{} GalCreds", -net_gc)
    } else {
        "Even barter trade complete!".to_string()
    };
    world.push_log(msg.clone(), pal::GOOD);
    Ok(msg)
}

fn consume_colony_items(world: &mut World, kind: ResourceKind, mut count: usize) {
    if count == 0 {
        return;
    }
    let mut remove_ids = Vec::with_capacity(count);
    for it in &world.items {
        if count == 0 {
            break;
        }
        if it.kind == kind && it.carried_by.is_none() && it.reserved_by.is_none() {
            remove_ids.push(it.id);
            count -= 1;
        }
    }
    for id in remove_ids {
        remove_item(world, id);
    }
}

fn preferred_storage_tile(world: &World) -> Option<Pos> {
    world
        .buildings
        .iter()
        .find(|b| b.built && b.kind == BuildingKind::Storage)
        .and_then(|b| b.interior_tiles().into_iter().next())
}

// ============================================================================
// Distress Call Acceptance / Rejection
// ============================================================================

pub fn respond_distress(world: &mut World, accept: bool) -> Result<String, &'static str> {
    let Some(call) = world.pending_distress.clone() else {
        return Err("Distress signal expired");
    };

    if !accept {
        world.pending_distress = None;
        adjust_reputation(world, -8.0);
        world.push_log(
            format!(
                "Rejected distress call from {}. Reputation decreased.",
                call.vessel_name
            ),
            pal::WARN,
        );
        return Ok("Distress call rejected".to_string());
    }

    if !world.has_active_airlock() {
        return Err("Need a connected & powered Airlock before accepting distress ships");
    }

    let free_pad = find_free_pad(world, call.survivors >= 3);
    let Some((pad_id, is_large)) = free_pad else {
        return Err("No free powered Landing Pad available right now");
    };

    world.pending_distress = None;
    let shuttle_id = world.alloc_id();
    world.shuttles.push(VisitorShuttle {
        id: shuttle_id,
        pad_id,
        kind: ShuttleKind::DistressAid,
        large: is_large,
        stay_timer: 75.0,
        is_hostile: false,
        passengers_left: call.survivors,
        spawn_timer: 1.0,
    });

    world.active_distress = Some(ActiveDistressMission {
        shuttle_id,
        pad_id,
        vessel_name: call.vessel_name.clone(),
        needs: call.needs.clone(),
        fulfilled: Vec::new(),
        time_left: 72.0,
        repair_progress: 0.0,
    });

    world.play_sfx(Sfx::ShuttleLand);
    let msg = format!(
        "Accepted distress vessel {}! Survivors disembarking for aid.",
        call.vessel_name
    );
    world.push_log(msg.clone(), pal::GOOD);
    Ok(msg)
}

// ============================================================================
// Grid, Power, Water, Oxygen & Manual Cable Network Solver
// ============================================================================

pub fn rebuild_grid_and_networks(world: &mut World) {
    for chunk in world.chunks.values_mut() {
        for tile in &mut chunk.tiles {
            tile.building_id = None;
            tile.component_id = None;
            tile.is_wall = false;
            tile.is_door = false;
            tile.is_airlock = false;
            tile.is_interior = false;
            tile.is_pressurized = false;
            tile.walkable = tile.terrain.is_walkable();
        }
    }

    let b_snapshot: Vec<(u32, BuildingKind, BuildingTier, Pos, bool)> = world
        .buildings
        .iter()
        .map(|b| (b.id, b.kind, b.tier, b.origin, b.built))
        .collect();

    let mut interior_seed_tiles: Vec<Pos> = Vec::new();

    for &(bid, kind, tier, origin, built) in &b_snapshot {
        let (bw, bh) = kind.tiered_size(tier);
        for dy in 0..bh {
            for dx in 0..bw {
                let p = Pos::new(origin.x + dx, origin.y + dy);
                if !world.in_bounds(p) {
                    continue;
                }
                let tile = world.tile_mut(p);
                tile.building_id = Some(bid);
                if !built {
                    continue;
                }
                if kind == BuildingKind::PowerCable {
                    tile.walkable = true;
                } else if kind == BuildingKind::ColonyShip {
                    if dx == 1 && dy == 1 {
                        tile.is_interior = true;
                        tile.walkable = true;
                        interior_seed_tiles.push(p);
                    } else if dx == 1 && dy == 2 {
                        tile.is_airlock = true;
                        tile.walkable = true;
                    } else {
                        tile.is_wall = true;
                        tile.walkable = false;
                    }
                } else if kind == BuildingKind::Airlock {
                    tile.is_airlock = true;
                    tile.walkable = true;
                } else if kind == BuildingKind::Corridor {
                    tile.is_interior = true;
                    tile.walkable = true;
                    interior_seed_tiles.push(p);
                } else if kind.is_interior() {
                    let wall = dx == 0 || dx == bw - 1 || dy == 0 || dy == bh - 1;
                    if wall {
                        tile.is_wall = true;
                        tile.walkable = false;
                    } else {
                        tile.is_interior = true;
                        tile.walkable = true;
                        interior_seed_tiles.push(p);
                    }
                } else {
                    tile.walkable = false;
                }
            }
        }
    }

    let mut door_tiles = Vec::new();
    for b in &world.buildings {
        if !b.built || !b.kind.is_interior() || b.kind == BuildingKind::Corridor {
            continue;
        }
        for p in b.all_tiles() {
            if !b.is_wall_tile(p) || b.is_corner_tile(p) {
                continue;
            }
            let mut connects = false;
            for n in p.neighbors4() {
                if !world.in_bounds(n) || b.contains(n) {
                    continue;
                }
                if let Some(other_id) = world.tile_at(n).building_id {
                    if let Some(other) = world.building(other_id) {
                        if !other.built || other.kind == BuildingKind::ColonyShip {
                            continue;
                        }
                        let valid_conn = other.kind == BuildingKind::Corridor
                            || other.kind == BuildingKind::Airlock
                            || (other.kind.is_interior()
                                && other.is_wall_tile(n)
                                && !other.is_corner_tile(n));
                        if valid_conn {
                            connects = true;
                            break;
                        }
                    }
                }
            }
            if connects {
                door_tiles.push(p);
            }
        }
    }
    for p in door_tiles {
        let tile = world.tile_mut(p);
        tile.is_door = true;
        tile.is_interior = true;
        tile.walkable = true;
        interior_seed_tiles.push(p);
    }

    let c_snapshot: Vec<(u32, Pos)> = world.components.iter().map(|c| (c.id, c.pos)).collect();
    for (cid, pos) in c_snapshot {
        if world.in_bounds(pos) {
            world.tile_mut(pos).component_id = Some(cid);
        }
    }

    let classic = world.config.is_classic();
    let n = world.buildings.len();
    let mut raw_edges: Vec<(f32, usize, usize)> = Vec::new();
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];

    for i in 0..n {
        let (ax, ay) = world.buildings[i].center_f32();
        for j in (i + 1)..n {
            let touching = buildings_touch(&world.buildings[i], &world.buildings[j]);
            if classic {
                if touching {
                    adj[i].push(j);
                    adj[j].push(i);
                }
            } else {
                let (bx, by) = world.buildings[j].center_f32();
                let d = ((ax - bx).powi(2) + (ay - by).powi(2)).sqrt();
                if d <= LINK_RADIUS || touching {
                    raw_edges.push((d, i, j));
                    adj[i].push(j);
                    adj[j].push(i);
                }
            }
        }
    }

    world.links.clear();
    if !classic {
        raw_edges.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut parent: Vec<usize> = (0..n).collect();
        for (_, u, v) in raw_edges {
            let ru = dsu_find(&mut parent, u);
            let rv = dsu_find(&mut parent, v);
            if ru != rv {
                parent[ru] = rv;
                if !buildings_touch(&world.buildings[u], &world.buildings[v]) {
                    world.links.push((world.buildings[u].id, world.buildings[v].id));
                }
            }
        }
    }

    let solar_factor = world.env.effective_solar_factor(&world.config);
    let wind_factor = world.env.effective_wind_factor();

    let mut comp_power_by_building: HashMap<u32, f32> = HashMap::new();
    for c in &world.components {
        if c.built {
            *comp_power_by_building.entry(c.building_id).or_insert(0.0) += c.kind.power_draw();
        }
    }

    for b in &mut world.buildings {
        b.powered = false;
        b.watered = false;
        b.pressurized = false;
    }

    let mut visited = vec![false; n];
    let mut total_p_gen = 0.0f32;
    let mut total_p_use = 0.0f32;
    let mut total_p_cap = 0.0f32;
    let mut total_w_gen = 0.0f32;
    let mut total_w_use = 0.0f32;

    for start in 0..n {
        if visited[start] || !world.buildings[start].built {
            continue;
        }
        let mut cluster = Vec::new();
        let mut q = VecDeque::new();
        visited[start] = true;
        q.push_back(start);
        while let Some(u) = q.pop_front() {
            cluster.push(u);
            for &v in &adj[u] {
                if !visited[v] && world.buildings[v].built {
                    visited[v] = true;
                    q.push_back(v);
                }
            }
        }

        let mut p_gen = 0.0f32;
        let mut p_use = 0.0f32;
        let mut p_cap = 0.0f32;
        for &idx in &cluster {
            let b = &world.buildings[idx];
            if !b.enabled || b.condition <= 5.0 {
                continue;
            }
            let pd = effective_building_power(b.kind, b.tier, solar_factor, wind_factor);
            if pd > 0.0 {
                p_gen += pd;
            } else if pd < 0.0 {
                p_use += -pd;
            }
            p_use += comp_power_by_building.get(&b.id).copied().unwrap_or(0.0);
            p_cap += b.power_storage();
        }

        let has_battery_backup = p_cap > 0.0 && world.stats.power_stored > 0.5;
        if (p_gen >= p_use && p_gen > 0.0) || has_battery_backup || (p_use <= 0.01 && p_gen > 0.0) {
            for &idx in &cluster {
                let b = &mut world.buildings[idx];
                if b.enabled && b.condition > 5.0 {
                    b.powered = true;
                }
            }
        } else if p_gen > 0.0 {
            let mut order = cluster.clone();
            order.sort_by_key(|&i| match world.buildings[i].kind {
                BuildingKind::PowerCable => 0,
                BuildingKind::OxygenGenerator | BuildingKind::ColonyShip => 1,
                BuildingKind::WaterExtractor => 2,
                BuildingKind::Airlock | BuildingKind::Corridor => 3,
                BuildingKind::Laser | BuildingKind::Telescope | BuildingKind::ControlCenter => 4,
                BuildingKind::Canteen | BuildingKind::BioDome => 5,
                _ => 6,
            });
            let mut budget = p_gen;
            for idx in order {
                let b = &mut world.buildings[idx];
                if !b.enabled || b.condition <= 5.0 {
                    continue;
                }
                let demand = (-b.power_delta()).max(0.0)
                    + comp_power_by_building.get(&b.id).copied().unwrap_or(0.0);
                if demand <= 0.0 || budget + 0.01 >= demand {
                    b.powered = true;
                    budget -= demand;
                }
            }
        }

        let mut w_gen = 0.0f32;
        let mut w_use = 0.0f32;
        for &idx in &cluster {
            let b = &world.buildings[idx];
            if !b.enabled || b.condition <= 5.0 {
                continue;
            }
            let wd = b.water_delta();
            if wd > 0.0 && b.powered {
                w_gen += wd;
            } else if wd < 0.0 {
                w_use += -wd;
            }
        }

        if w_gen >= w_use && w_gen > 0.0 {
            for &idx in &cluster {
                let b = &mut world.buildings[idx];
                if b.enabled && b.condition > 5.0 {
                    b.watered = true;
                }
            }
        } else if w_gen > 0.0 {
            let mut order = cluster.clone();
            order.sort_by_key(|&i| match world.buildings[i].kind {
                BuildingKind::OxygenGenerator => 0,
                BuildingKind::Canteen => 1,
                BuildingKind::BioDome => 2,
                _ => 3,
            });
            let mut budget = w_gen;
            for idx in order {
                let b = &mut world.buildings[idx];
                if !b.enabled || b.condition <= 5.0 {
                    continue;
                }
                let demand = (-b.water_delta()).max(0.0);
                if demand <= 0.0 || budget + 0.01 >= demand {
                    b.watered = true;
                    budget -= demand;
                }
            }
        }

        total_p_gen += p_gen;
        total_p_use += p_use;
        total_p_cap += p_cap;
        total_w_gen += w_gen;
        total_w_use += w_use;
    }

    let mut tile_vis: HashSet<Pos> = HashSet::new();
    let mut total_o2_cap = 0.0f32;
    let mut total_o2_use = 0.0f32;

    for start in interior_seed_tiles {
        if tile_vis.contains(&start) || !world.tile_at(start).is_interior {
            continue;
        }

        let mut zone_tiles = Vec::new();
        let mut zone_buildings = HashSet::new();
        let mut q = VecDeque::new();
        tile_vis.insert(start);
        q.push_back(start);

        while let Some(p) = q.pop_front() {
            zone_tiles.push(p);
            if let Some(bid) = world.tile_at(p).building_id {
                zone_buildings.insert(bid);
            }
            for nb in p.neighbors4() {
                if !world.in_bounds(nb) || tile_vis.contains(&nb) {
                    continue;
                }
                if world.tile_at(nb).is_interior {
                    tile_vis.insert(nb);
                    q.push_back(nb);
                }
            }
        }

        let mut o2_cap = 0.0f32;
        let mut o2_use = 0.0f32;
        let mut o2_sources: Vec<Pos> = Vec::new();
        for &bid in &zone_buildings {
            if let Some(b) = world.building(bid) {
                if b.built && b.enabled {
                    o2_use += b.oxygen_use();
                    if b.is_operational() && b.oxygen_capacity() > 0.0 {
                        o2_cap += b.oxygen_capacity();
                        o2_sources.push(b.center_pos());
                    }
                }
            }
        }
        total_o2_cap += o2_cap;
        total_o2_use += o2_use;

        if o2_cap > 0.0 {
            let mut sorted_bids: Vec<u32> = zone_buildings.into_iter().collect();
            sorted_bids.sort_by_key(|&bid| {
                let b = world.building(bid).unwrap();
                let c = b.center_pos();
                let min_d = o2_sources
                    .iter()
                    .map(|&s| c.manhattan(s))
                    .min()
                    .unwrap_or(999);
                let prio = if b.kind == BuildingKind::OxygenGenerator
                    || b.kind == BuildingKind::ColonyShip
                {
                    0
                } else if b.kind == BuildingKind::Corridor {
                    1
                } else {
                    2
                };
                (prio, min_d)
            });

            let mut remaining_o2 = o2_cap;
            let mut pressurized_ids = HashSet::new();
            for bid in sorted_bids {
                if let Some(b) = world.building_mut(bid) {
                    let req = b.oxygen_use();
                    if req <= 0.0 || remaining_o2 + 0.01 >= req {
                        b.pressurized = true;
                        remaining_o2 -= req;
                        pressurized_ids.insert(bid);
                    }
                }
            }
            for p in zone_tiles {
                if let Some(bid) = world.tile_at(p).building_id {
                    if pressurized_ids.contains(&bid) {
                        world.tile_mut(p).is_pressurized = true;
                    }
                }
            }
        }
    }

    world.stats.power_gen = total_p_gen;
    world.stats.power_use = total_p_use;
    world.stats.power_cap = total_p_cap;
    world.stats.power_stored = world.stats.power_stored.clamp(0.0, total_p_cap);
    world.stats.water_gen = total_w_gen;
    world.stats.water_use = total_w_use;
    world.stats.oxygen_cap = total_o2_cap;
    world.stats.oxygen_use = total_o2_use;
    world.grid_dirty = false;
}

pub fn effective_building_power(
    kind: BuildingKind,
    tier: BuildingTier,
    solar_factor: f32,
    wind_factor: f32,
) -> f32 {
    let base = kind.power_delta_for(tier);
    match kind {
        BuildingKind::SolarPanel => base * solar_factor,
        BuildingKind::WindTurbine => base * wind_factor,
        _ => base,
    }
}

fn buildings_touch(a: &Building, b: &Building) -> bool {
    let (aw, ah) = a.size();
    let (bw, bh) = b.size();
    let ax1 = a.origin.x + aw;
    let ay1 = a.origin.y + ah;
    let bx1 = b.origin.x + bw;
    let by1 = b.origin.y + bh;

    let x_overlap = a.origin.x < bx1 && b.origin.x < ax1;
    let y_overlap = a.origin.y < by1 && b.origin.y < ay1;
    let x_touch = a.origin.x == bx1 || b.origin.x == ax1;
    let y_touch = a.origin.y == by1 || b.origin.y == ay1;

    (x_overlap && y_touch) || (y_overlap && x_touch)
}

fn dsu_find(parent: &mut [usize], mut x: usize) -> usize {
    while parent[x] != x {
        parent[x] = parent[parent[x]];
        x = parent[x];
    }
    x
}

// ============================================================================
// Main Simulation Step
// ============================================================================

pub fn step_world(world: &mut World, dt: f32) {
    world.sim_time += dt;

    if world.grid_dirty {
        rebuild_grid_and_networks(world);
        eject_trapped_agents(world);
    }

    // 1) Visual effects decay
    for fx in &mut world.effects {
        match fx {
            VisualEffect::LaserBeam { ttl, .. }
            | VisualEffect::LightningBolt { ttl, .. }
            | VisualEffect::MeteorImpact { ttl, .. }
            | VisualEffect::GunShot { ttl, .. } => *ttl -= dt,
        }
    }
    world.effects.retain(|fx| match fx {
        VisualEffect::LaserBeam { ttl, .. }
        | VisualEffect::LightningBolt { ttl, .. }
        | VisualEffect::MeteorImpact { ttl, .. }
        | VisualEffect::GunShot { ttl, .. } => *ttl > 0.0,
    });

    // 2) Day/Night, Variable Wind, Eclipses, Storms, Lightning & Meteors
    step_environment(world, dt);

    // 3) Charge or drain Power Collectors
    if world.stats.power_cap > 0.0 {
        let net = world.stats.power_gen - world.stats.power_use;
        let prev_empty = world.stats.power_stored <= 0.5;
        world.stats.power_stored =
            (world.stats.power_stored + net * dt).clamp(0.0, world.stats.power_cap);
        let now_empty = world.stats.power_stored <= 0.5;
        if prev_empty != now_empty {
            world.grid_dirty = true;
        }
    }

    // 4) Periodic infrastructure recalculation
    world.network_timer += dt;
    if world.network_timer >= 0.35 {
        world.network_timer = 0.0;
        rebuild_grid_and_networks(world);
    }

    // 5) Equipment wear & laser cooldowns
    let storm_wear = match world.env.storm_phase {
        StormPhase::Active { intensity, .. } => 0.35 * intensity,
        _ => 0.0,
    };
    for b in &mut world.buildings {
        if b.laser_cooldown > 0.0 {
            b.laser_cooldown = (b.laser_cooldown - dt).max(0.0);
        }
        if b.built && b.enabled && b.kind.degrades() && b.condition > 0.0 {
            let prev_broken = b.condition <= 5.0;
            let extra = if b.kind.is_exterior() { storm_wear } else { 0.0 };
            b.condition = (b.condition - (0.16 + extra) * dt).max(0.0);
            if !prev_broken && b.condition <= 5.0 {
                world.grid_dirty = true;
            }
        }
    }

    // 6) Primary vs Crafted Crate Durability Decay
    step_item_durability(world, dt);

    // 7) Very low reputation lowers colonist morale
    if world.config.reputation_enabled && world.reputation < 30.0 {
        let severity = (30.0 - world.reputation) / 30.0;
        let morale_loss = 0.45 * severity * dt;
        for a in &mut world.agents {
            if a.kind.is_human() && !a.hostile && !a.is_tourist && !a.is_distress_guest {
                a.morale = (a.morale - morale_loss).max(0.0);
            }
        }
    }

    // 8) Visitors, Traders, Shuttles & Radio Distress Calls
    step_visitors_and_traders(world, dt);
    step_distress_calls(world, dt);

    // 9) Space Plague contagion & damage
    step_plague(world, dt);

    // 10) Automatic Meal Makers & passive Bio-Dome crop growth
    step_components_passive(world, dt);

    // 11) Step Colonists, Bots, Tourists, Guests & Intruders
    crate::ai::step_agents(world, dt);

    // 12) Refresh live stats & record historical telemetry
    refresh_counts(world);

    world.history_timer += dt;
    if world.history_timer >= 4.0 {
        world.history_timer = 0.0;
        record_history_sample(world);
    }
}

fn record_history_sample(world: &mut World) {
    let mut res = [0u16; 13];
    for i in 0..13 {
        res[i] = world.stats.resource_counts[i].min(u16::MAX as usize) as u16;
    }
    world.history.push(HistorySample {
        time_secs: world.sim_time,
        power_net: world.stats.power_gen - world.stats.power_use,
        power_stored: world.stats.power_stored,
        water_net: world.stats.water_gen - world.stats.water_use,
        oxygen_cap: world.stats.oxygen_cap,
        colonists: world.stats.colonist_count.min(u16::MAX as usize) as u16,
        reputation: world.reputation,
        resources: res,
    });
    if world.history.len() > 1800 {
        world.history.remove(0);
    }
}

fn step_item_durability(world: &mut World, dt: f32) {
    let storm_active = matches!(world.env.storm_phase, StormPhase::Active { .. });
    let mut expired: Vec<(u32, ResourceKind)> = Vec::new();

    for i in 0..world.items.len() {
        if world.items[i].carried_by.is_some() || world.items[i].kind == ResourceKind::Credit {
            continue;
        }
        let pos = world.items[i].pos;
        let kind = world.items[i].kind;
        let tile = world.tile_at(pos);

        let in_storage = tile
            .building_id
            .and_then(|bid| world.building(bid))
            .map(|b| b.built && b.kind == BuildingKind::Storage)
            .unwrap_or(false);
        let in_armory = kind == ResourceKind::Gun
            && tile
                .component_id
                .and_then(|cid| world.component(cid))
                .map(|c| c.built && c.kind == ComponentKind::Armory)
                .unwrap_or(false);
        let in_canteen = kind == ResourceKind::Meal
            && tile
                .building_id
                .and_then(|bid| world.building(bid))
                .map(|b| b.built && b.kind == BuildingKind::Canteen)
                .unwrap_or(false);

        if in_storage || in_armory {
            continue;
        }

        // Crafted crates last ~5 in-game days outdoors (Primary = 5x = ~25 days);
        // Active storms weather exposed crates faster; indoor non-storage decays gently.
        let decay = if !tile.is_interior {
            if storm_active { 2.2 } else { 1.0 }
        } else if in_canteen {
            0.03
        } else {
            0.25
        };

        let it = &mut world.items[i];
        it.durability = (it.durability - decay * dt).max(0.0);
        if it.durability <= 0.0 {
            expired.push((it.id, it.kind));
        }
    }

    for (iid, kind) in expired {
        remove_item(world, iid);
        world.push_log(
            format!(
                "A {} crate decayed! Store crafted crates in a Storage Dome.",
                kind.name()
            ),
            pal::WARN,
        );
    }
}

fn step_plague(world: &mut World, dt: f32) {
    let mut newly_infected: Vec<(u32, String)> = Vec::new();

    for i in 0..world.agents.len() {
        if !world.agents[i].infected || !world.agents[i].kind.is_human() {
            continue;
        }
        let pos = world.agents[i].pos;
        let is_int = world.tile_at(pos).is_interior;
        world.agents[i].infection_timer += dt;

        if !world.agents[i].hostile {
            world.agents[i].health = (world.agents[i].health - 1.35 * dt).max(0.0);
        }

        if world.agents[i].infection_timer >= 2.5 {
            world.agents[i].infection_timer = 0.0;
            for j in 0..world.agents.len() {
                if i == j || world.agents[j].infected || !world.agents[j].kind.is_human() {
                    continue;
                }
                let opos = world.agents[j].pos;
                if opos.manhattan(pos) <= 2 && world.tile_at(opos).is_interior == is_int {
                    let spread_roll = world.rand_f32();
                    if spread_roll < 0.24 {
                        newly_infected.push((world.agents[j].id, world.agents[j].name.clone()));
                    }
                }
            }
        }
    }

    for (aid, name) in newly_infected {
        let mut alerted = false;
        if let Some(a) = world.agent_mut(aid) {
            if !a.infected {
                a.infected = true;
                a.infection_timer = 0.0;
                alerted = !a.hostile;
            }
        }
        if alerted {
            world.play_sfx(Sfx::PlagueAlert);
            world.push_log(
                format!(
                    "BIOHAZARD: {} contracted Space Plague! Treat with Med Supplies in Sick Bay!",
                    name
                ),
                Color::rgb(142, 248, 92),
            );
        }
    }
}

fn step_environment(world: &mut World, dt: f32) {
    if world.config.day_night_enabled {
        world.env.day_time += dt / DAY_LENGTH_SECS;
        if world.env.day_time >= 1.0 {
            world.env.day_time -= 1.0;
            world.env.day_count += 1;
        }
    }

    world.env.wind_phase += dt * 0.24;
    let wp = world.env.wind_phase;
    let wave = 0.65 * wp.sin() + 0.35 * (wp * 2.37 + 1.1).sin();
    let amp = world.config.wind_variability_amp();
    let base_wind = world.config.wind_multiplier() * (1.0 + wave * amp).max(0.10);

    world.env.current_wind_factor = match world.env.storm_phase {
        StormPhase::Clear => base_wind,
        StormPhase::Warning { intensity, .. } => base_wind * (1.25 + 0.35 * intensity),
        StormPhase::Active { intensity, .. } => {
            let surge = 1.9 + 1.5 * intensity;
            (base_wind * surge).max(world.config.wind_multiplier() * (1.7 + 1.4 * intensity))
        }
    };

    if let Some(interval) = world.config.eclipse_interval_secs() {
        match world.env.eclipse_phase {
            EclipsePhase::None => {
                world.env.next_eclipse_timer -= dt;
                if world.env.next_eclipse_timer <= 0.0 {
                    let is_day = !world.config.day_night_enabled
                        || world.env.daylight_curve(&world.config) > 0.35;
                    if is_day {
                        let dur = 22.0 + world.rand_f32() * 16.0;
                        world.env.eclipse_phase = EclipsePhase::Active {
                            time_left: dur,
                            duration: dur,
                        };
                        world.env.next_eclipse_timer = interval * (0.75 + 0.50 * world.rand_f32());
                        world.play_sfx(Sfx::AlertWarn);
                        world.push_log(
                            "GAS GIANT ECLIPSE: Planetary shadow blocking solar power!",
                            pal::WARN,
                        );
                    } else {
                        world.env.next_eclipse_timer = 12.0;
                    }
                }
            }
            EclipsePhase::Active {
                mut time_left,
                duration,
            } => {
                time_left -= dt;
                if time_left <= 0.0 {
                    world.env.eclipse_phase = EclipsePhase::None;
                    world.push_log("Eclipse ended — solar illumination returning.", pal::UI_ACCENT);
                } else {
                    world.env.eclipse_phase = EclipsePhase::Active {
                        time_left,
                        duration,
                    };
                }
            }
        }
    }

    if let Some(interval) = world.config.storm_interval_secs() {
        match world.env.storm_phase {
            StormPhase::Clear => {
                world.env.next_storm_timer -= dt;
                if world.env.next_storm_timer <= 0.0 {
                    let kind = if world.rand_f32() < world.config.electric_storm_chance() {
                        StormKind::Electric
                    } else {
                        StormKind::Dust
                    };
                    let intensity = 0.15 + 0.85 * world.rand_f32();
                    let warn_time = if world.stats.radio_manned { 24.0 } else { 14.0 };
                    world.env.storm_phase = StormPhase::Warning {
                        kind,
                        intensity,
                        time_left: warn_time,
                    };
                    world.play_sfx(Sfx::AlertWarn);
                    let sev = if intensity > 0.72 {
                        "SEVERE"
                    } else if intensity > 0.42 {
                        "HEAVY"
                    } else {
                        "MODERATE"
                    };
                    world.push_log(
                        format!(
                            "WARNING: {} {} approaching in {:.0}s — Evacuate indoors!",
                            sev,
                            kind.name(),
                            warn_time
                        ),
                        pal::WARN,
                    );
                }
            }
            StormPhase::Warning {
                kind,
                intensity,
                mut time_left,
            } => {
                time_left -= dt;
                if time_left <= 0.0 {
                    let dur = 28.0 + 22.0 * world.rand_f32();
                    world.env.storm_phase = StormPhase::Active {
                        kind,
                        intensity,
                        time_left: dur,
                    };
                    world.env.lightning_timer = 2.5;
                    world.play_sfx(Sfx::StormStart);
                    let msg = match kind {
                        StormKind::Dust => format!(
                            "DUST STORM ACTIVE ({:.0}% solar drop, wind power surging!)",
                            (50.0 + 20.0 * intensity)
                        ),
                        StormKind::Electric => {
                            "ELECTRIC STORM ACTIVE! Lightning Rods harvesting power; stay indoors!"
                                .to_string()
                        }
                    };
                    world.push_log(msg, pal::DANGER);
                } else {
                    world.env.storm_phase = StormPhase::Warning {
                        kind,
                        intensity,
                        time_left,
                    };
                }
            }
            StormPhase::Active {
                kind,
                intensity,
                mut time_left,
            } => {
                time_left -= dt;
                let human_dps = 2.0 + 2.6 * intensity;
                let bot_dps = 2.2 + 2.4 * intensity;
                for i in 0..world.agents.len() {
                    let pos = world.agents[i].pos;
                    let t = world.tile_at(pos);
                    if !t.is_interior && !t.is_airlock {
                        let a = &mut world.agents[i];
                        if a.kind.is_human() {
                            a.health = (a.health - human_dps * dt).max(0.0);
                        } else {
                            a.integrity = (a.integrity - bot_dps * dt).max(10.0);
                        }
                    }
                }

                if kind == StormKind::Electric {
                    world.env.lightning_timer -= dt;
                    if world.env.lightning_timer <= 0.0 {
                        world.env.lightning_timer =
                            (4.8 - 2.2 * intensity) + world.rand_f32() * 2.2;
                        trigger_lightning_strike(world);
                    }
                }

                if time_left <= 0.0 {
                    world.env.storm_phase = StormPhase::Clear;
                    world.env.next_storm_timer = interval * (0.72 + 0.56 * world.rand_f32());
                    world.push_log(
                        format!("{} has passed. Exterior operations safe.", kind.name()),
                        pal::GOOD,
                    );
                } else {
                    world.env.storm_phase = StormPhase::Active {
                        kind,
                        intensity,
                        time_left,
                    };
                }
            }
        }
    }

    if let Some(interval) = world.config.meteor_interval_secs() {
        world.env.next_meteor_timer -= dt;
        if world.env.next_meteor_timer <= 0.0 {
            world.env.next_meteor_timer = interval * (0.65 + 0.70 * world.rand_f32());
            spawn_incoming_meteor(world);
        }
    }

    step_meteors(world, dt);
}

fn trigger_lightning_strike(world: &mut World) {
    let target = if !world.buildings.is_empty() {
        let idx = world.rand_range(world.buildings.len());
        let c = world.buildings[idx].center_pos();
        let ox = (world.rand_range(17) as i32) - 8;
        let oy = (world.rand_range(17) as i32) - 8;
        Pos::new(c.x + ox, c.y + oy)
    } else {
        Pos::new(0, 0)
    };

    let rod = world
        .buildings
        .iter()
        .filter(|b| b.kind == BuildingKind::LightningRod && b.is_operational())
        .map(|b| {
            let c = b.center_f32();
            let d = ((c.0 - target.x as f32).powi(2) + (c.1 - target.y as f32).powi(2)).sqrt();
            (b.id, c, d)
        })
        .filter(|(_, _, d)| *d <= 14.5)
        .min_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal));

    world.play_sfx(Sfx::Lightning);

    if let Some((_, rod_center, _)) = rod {
        world.effects.push(VisualEffect::LightningBolt {
            target: rod_center,
            captured: true,
            ttl: 0.55,
        });
        if world.stats.power_cap > 0.0 {
            let before = world.stats.power_stored;
            world.stats.power_stored = (world.stats.power_stored + 140.0).min(world.stats.power_cap);
            let gained = world.stats.power_stored - before;
            if gained > 5.0 {
                world.push_log(
                    format!("Lightning Rod captured bolt: +{:.0} stored Power!", gained),
                    pal::UI_ACCENT,
                );
            }
        }
        return;
    }

    let hit_f = (target.x as f32 + 0.5, target.y as f32 + 0.5);
    world.effects.push(VisualEffect::LightningBolt {
        target: hit_f,
        captured: false,
        ttl: 0.55,
    });

    let mut damaged_name: Option<String> = None;
    for b in &mut world.buildings {
        if b.built && b.center_pos().manhattan(target) <= 3 {
            b.condition = (b.condition - 24.0).max(0.0);
            damaged_name = Some(b.kind.tiered_name(b.tier));
            if b.condition <= 5.0 {
                world.grid_dirty = true;
            }
            break;
        }
    }
    for i in 0..world.agents.len() {
        let pos = world.agents[i].pos;
        let t = world.tile_at(pos);
        if !t.is_interior && pos.manhattan(target) <= 2 {
            let a = &mut world.agents[i];
            if a.kind.is_human() {
                a.health = (a.health - 28.0).max(0.0);
            } else {
                a.integrity = (a.integrity - 28.0).max(10.0);
            }
        }
    }

    if let Some(name) = damaged_name {
        world.push_log(
            format!("Lightning struck {}! Build a Lightning Rod to shield & harvest bolts.", name),
            pal::DANGER,
        );
    }
}

fn spawn_incoming_meteor(world: &mut World) {
    let target = if !world.buildings.is_empty() {
        let idx = world.rand_range(world.buildings.len());
        let c = world.buildings[idx].center_pos();
        let ox = (world.rand_range(13) as i32) - 6;
        let oy = (world.rand_range(13) as i32) - 6;
        let cand = Pos::new(c.x + ox, c.y + oy);
        if world.in_bounds(cand) {
            cand
        } else {
            c
        }
    } else {
        Pos::new(0, 0)
    };

    let has_scope = world.stats.telescope_count > 0;
    let detected = if has_scope && world.stats.telescope_manned {
        true
    } else if has_scope {
        world.rand_f32() < 0.65
    } else {
        false
    };

    let lead = if detected && world.stats.telescope_manned {
        13.5
    } else if detected {
        9.0
    } else {
        5.5
    };

    let id = world.alloc_id();
    world.meteors.push(IncomingMeteor {
        id,
        target,
        time_to_impact: lead,
        max_time: lead,
        detected,
    });

    if detected {
        world.play_sfx(Sfx::AlertDanger);
        world.push_log(
            format!(
                "METEOR DETECTED heading for ({}, {}) — Impact in {:.0}s!",
                target.x, target.y, lead
            ),
            pal::DANGER,
        );
    }
}

fn step_meteors(world: &mut World, dt: f32) {
    if world.meteors.is_empty() {
        return;
    }

    let has_scope = world.stats.telescope_count > 0;
    let manned_scope = world.stats.telescope_manned;
    let laser_range = if manned_scope { 48.0 } else { 30.0 };

    let mut intercepted_ids = HashSet::new();
    let mut impacts: Vec<Pos> = Vec::new();
    let mut laser_logs: Vec<String> = Vec::new();
    let mut fired_laser = false;

    for m in &mut world.meteors {
        m.time_to_impact -= dt;

        if !m.detected && has_scope && manned_scope {
            m.detected = true;
            laser_logs.push(format!(
                "Telescope spotted incoming meteor toward ({}, {})!",
                m.target.x, m.target.y
            ));
        }

        if m.detected && m.time_to_impact > 0.25 {
            let mut fired_from: Option<(f32, f32)> = None;
            for b in &mut world.buildings {
                if b.kind == BuildingKind::Laser && b.is_operational() && b.laser_cooldown <= 0.0 {
                    let c = b.center_f32();
                    let dist = ((c.0 - m.target.x as f32).powi(2)
                        + (c.1 - m.target.y as f32).powi(2))
                    .sqrt();
                    if dist <= laser_range {
                        b.laser_cooldown = if manned_scope { 3.0 } else { 5.5 };
                        fired_from = Some(c);
                        break;
                    }
                }
            }
            if let Some(from) = fired_from {
                let to = (m.target.x as f32 + 0.5, m.target.y as f32 + 0.5);
                world.effects.push(VisualEffect::LaserBeam { from, to, ttl: 0.45 });
                world.effects.push(VisualEffect::MeteorImpact {
                    pos: to,
                    intercepted: true,
                    ttl: 0.65,
                });
                if world.stats.power_stored >= 10.0 {
                    world.stats.power_stored -= 10.0;
                }
                intercepted_ids.insert(m.id);
                fired_laser = true;
                laser_logs.push("Anti-Meteor Laser intercepted incoming meteor!".to_string());
                continue;
            }
        }

        if m.time_to_impact <= 0.0 {
            impacts.push(m.target);
        }
    }

    world
        .meteors
        .retain(|m| m.time_to_impact > 0.0 && !intercepted_ids.contains(&m.id));

    if fired_laser {
        world.play_sfx(Sfx::LaserFire);
    }
    for msg in laser_logs {
        world.push_log(msg, pal::UI_ACCENT);
    }

    for pos in impacts {
        world.play_sfx(Sfx::MeteorImpact);
        world.effects.push(VisualEffect::MeteorImpact {
            pos: (pos.x as f32 + 0.5, pos.y as f32 + 0.5),
            intercepted: false,
            ttl: 0.9,
        });
        let mut hit_any = false;
        for b in &mut world.buildings {
            if b.built && b.center_pos().manhattan(pos) <= 3 {
                b.condition = (b.condition - 48.0).max(0.0);
                hit_any = true;
                if b.condition <= 5.0 {
                    world.grid_dirty = true;
                }
            }
        }
        for a in &mut world.agents {
            if a.pos.manhattan(pos) <= 2 {
                if a.kind.is_human() {
                    a.health = (a.health - 45.0).max(0.0);
                } else {
                    a.integrity = (a.integrity - 45.0).max(10.0);
                }
            }
        }
        if hit_any {
            world.push_log(
                format!("METEOR IMPACT at ({}, {}) damaged colony structures!", pos.x, pos.y),
                pal::DANGER,
            );
        } else {
            world.push_log(
                format!("Meteor struck surface at ({}, {}).", pos.x, pos.y),
                pal::WARN,
            );
        }
    }
}

// ============================================================================
// Visitors, Traders, Shuttles & Distress Calls
// ============================================================================

fn find_free_pad(world: &World, prefer_large: bool) -> Option<(u32, bool)> {
    let mut pads: Vec<(u32, bool)> = world
        .buildings
        .iter()
        .filter(|b| {
            matches!(b.kind, BuildingKind::LandingPad | BuildingKind::LargeLandingPad)
                && b.is_operational()
                && !world.shuttles.iter().any(|s| s.pad_id == b.id)
        })
        .map(|b| (b.id, b.kind == BuildingKind::LargeLandingPad))
        .collect();

    if pads.is_empty() {
        return None;
    }
    pads.sort_by_key(|&(_, is_large)| if prefer_large { !is_large } else { is_large });
    Some(pads[0])
}

fn step_visitors_and_traders(world: &mut World, dt: f32) {
    let mut trader_departed_shuttle: Option<u32> = None;
    if let Some(ref mut tr) = world.active_trader {
        tr.time_left -= dt;
        if tr.time_left <= 0.0 {
            trader_departed_shuttle = Some(tr.shuttle_id);
        }
    }
    if let Some(sid) = trader_departed_shuttle {
        world.active_trader = None;
        world.shuttles.retain(|s| s.id != sid);
        world.push_log("Merchant Trader ship departed orbit.", pal::UI_MUTED);
    }

    let mut spawns: Vec<(u32, ShuttleKind, bool)> = Vec::new();
    for s in &mut world.shuttles {
        if s.kind != ShuttleKind::Trader && s.kind != ShuttleKind::DistressAid {
            s.stay_timer -= dt;
        }
        if s.passengers_left > 0 {
            s.spawn_timer -= dt;
            if s.spawn_timer <= 0.0 {
                s.passengers_left -= 1;
                s.spawn_timer = 1.4;
                spawns.push((s.pad_id, s.kind, s.is_hostile));
            }
        }
    }
    world.shuttles.retain(|s| {
        if s.kind == ShuttleKind::Trader {
            world
                .active_trader
                .as_ref()
                .map(|t| t.shuttle_id == s.id)
                .unwrap_or(false)
        } else if s.kind == ShuttleKind::DistressAid {
            world
                .active_distress
                .as_ref()
                .map(|m| m.shuttle_id == s.id)
                .unwrap_or(false)
        } else {
            s.stay_timer > 0.0 || s.passengers_left > 0
        }
    });

    for (pad_id, skind, is_hostile) in spawns {
        let Some(pad_center) = world.building(pad_id).map(|b| b.center_pos()) else {
            continue;
        };
        let pos = find_drop_pos(world, pad_center, false);
        let plague_roll = world.rand_f32() < world.config.plague_probability();

        match skind {
            ShuttleKind::Tourist if is_hostile => {
                let idx = world.rand_range(COLONIST_NAMES.len());
                let name = format!("Visitor-{}", COLONIST_NAMES[idx]);
                spawn_agent(
                    world,
                    name,
                    AgentKind::Human(ColonistRole::Worker),
                    pos,
                    true,
                    true,
                );
            }
            ShuttleKind::Tourist => {
                let idx = world.rand_range(COLONIST_NAMES.len());
                let name = format!("Visitor-{}", COLONIST_NAMES[idx]);
                let aid = spawn_agent(
                    world,
                    name,
                    AgentKind::Human(ColonistRole::Worker),
                    pos,
                    false,
                    false,
                );
                if let Some(a) = world.agent_mut(aid) {
                    a.is_tourist = true;
                    a.home_pad_id = Some(pad_id);
                    a.stay_timer = 38.0;
                    a.infected = plague_roll;
                    a.task = AgentTask::TouristSightsee {
                        target: None,
                        timer: 38.0,
                    };
                    a.status_text = "Sightseeing".to_string();
                }
            }
            ShuttleKind::DistressAid => {
                let idx = world.rand_range(COLONIST_NAMES.len());
                let name = format!("Survivor-{}", COLONIST_NAMES[idx]);
                let aid = spawn_agent(
                    world,
                    name,
                    AgentKind::Human(ColonistRole::Worker),
                    pos,
                    false,
                    false,
                );
                let needs = world
                    .active_distress
                    .as_ref()
                    .map(|m| m.needs.clone())
                    .unwrap_or_default();
                if let Some(a) = world.agent_mut(aid) {
                    a.is_distress_guest = true;
                    a.home_pad_id = Some(pad_id);
                    a.stay_timer = 64.0;
                    a.infected = plague_roll;
                    if needs.contains(&DistressAidKind::Medical) {
                        a.health = 52.0;
                    }
                    if needs.contains(&DistressAidKind::Food) {
                        a.nutrition = 28.0;
                    }
                    if needs.contains(&DistressAidKind::Water) {
                        a.hydration = 28.0;
                    }
                    if needs.contains(&DistressAidKind::Sleep) {
                        a.sleep = 26.0;
                    }
                    if needs.contains(&DistressAidKind::Recreation) {
                        a.morale = 28.0;
                    }
                    a.status_text = "Seeking Colony Aid".to_string();
                }
            }
            ShuttleKind::Colonist => {
                if let Some(role) = pick_recruited_role(world) {
                    let idx = world.rand_range(COLONIST_NAMES.len());
                    let name = format!("{}-{}", COLONIST_NAMES[idx], 1 + (world.next_rand() % 9));
                    let aid =
                        spawn_agent(world, name.clone(), AgentKind::Human(role), pos, false, false);
                    if plague_roll {
                        if let Some(a) = world.agent_mut(aid) {
                            a.infected = true;
                        }
                        world.play_sfx(Sfx::PlagueAlert);
                        world.push_log(
                            format!(
                                "BIOHAZARD: Newly arrived settler {} carries Space Plague!",
                                name
                            ),
                            Color::rgb(142, 248, 92),
                        );
                    } else {
                        world.push_log(
                            format!("New settler arrived: {} ({})", name, role.name()),
                            pal::GOOD,
                        );
                    }
                }
            }
            ShuttleKind::Trader => {}
        }
    }

    if !matches!(world.env.storm_phase, StormPhase::Clear) || !world.has_active_airlock() {
        return;
    }

    let radio_boost = if world.stats.radio_manned { 1.35 } else { 1.0 };
    let rep_boost = if world.config.reputation_enabled {
        0.65 + (world.reputation / 100.0) * 0.70
    } else {
        1.0
    };

    if world.recruitment.allow_visitors {
        if let Some(base_interval) = world.config.visitor_interval_secs() {
            if let Some((pad_id, is_large)) = find_free_pad(world, true) {
                world.visitor_timer -= dt * radio_boost * rep_boost;
                if world.visitor_timer <= 0.0 {
                    world.visitor_timer = base_interval * (0.75 + 0.50 * world.rand_f32());

                    let can_accept_settlers =
                        world.stats.colonist_count < world.recruitment.max_colonists as usize
                            && world.recruitment.total_weight() > 0;

                    let wealth = world.colony_wealth_score();
                    let scale = world.config.raider_scaling_factor();
                    let wealth_risk_bonus = if world.config.dynamic_raiders && wealth > 80.0 {
                        ((wealth - 80.0) / 600.0 * scale).min(0.22)
                    } else {
                        0.0
                    };
                    // Lower reputation attracts more frequent bandit raids
                    let rep_raid_mod = if world.config.reputation_enabled {
                        ((50.0 - world.reputation) / 50.0 * 0.18).clamp(-0.06, 0.18)
                    } else {
                        0.0
                    };
                    let hostile_prob = (world.config.intruder_probability()
                        + wealth_risk_bonus
                        + rep_raid_mod)
                        .clamp(0.0, 0.95);
                    let hostile_roll = world.config.intruder_risk_pm > 0
                        && world.rand_f32() < hostile_prob;

                    if hostile_roll {
                        let base_band = if is_large { 2 } else { 1 };
                        let wealth_extra = if world.config.dynamic_raiders {
                            ((wealth / 95.0) * scale).floor() as u8
                        } else {
                            0
                        };
                        let max_band = if is_large { 8 } else { 4 };
                        let band_size = (base_band + wealth_extra + (world.rand_range(2) as u8))
                            .clamp(1, max_band);

                        let sid = world.alloc_id();
                        world.shuttles.push(VisitorShuttle {
                            id: sid,
                            pad_id,
                            kind: ShuttleKind::Tourist,
                            large: is_large,
                            stay_timer: 14.0 + band_size as f32 * 1.5,
                            is_hostile: true,
                            passengers_left: band_size,
                            spawn_timer: 1.4,
                        });
                        world.play_sfx(Sfx::ShuttleLand);
                        world.push_log(
                            if is_large {
                                "Large Tourist Liner touched down on Large Landing Pad."
                            } else {
                                "Tourist Shuttle touched down on Landing Pad."
                            },
                            pal::UI_ACCENT,
                        );
                    } else if can_accept_settlers && world.rand_f32() < 0.78 {
                        let cap = if is_large { 4 } else { 2 };
                        let room = (world.recruitment.max_colonists as usize)
                            .saturating_sub(world.stats.colonist_count)
                            .min(cap) as u8;
                        let count = room.max(1);
                        let sid = world.alloc_id();
                        world.shuttles.push(VisitorShuttle {
                            id: sid,
                            pad_id,
                            kind: ShuttleKind::Colonist,
                            large: is_large,
                            stay_timer: 12.0,
                            is_hostile: false,
                            passengers_left: count,
                            spawn_timer: 1.4,
                        });
                        world.play_sfx(Sfx::ShuttleLand);
                        world.push_log(
                            if is_large {
                                "Large Colonist Transport landed!"
                            } else {
                                "Colonist Shuttle touched down on Landing Pad."
                            },
                            pal::GOOD,
                        );
                    } else {
                        let sid = world.alloc_id();
                        let count = if is_large {
                            3
                        } else {
                            1 + (world.rand_range(2) as u8)
                        };
                        world.shuttles.push(VisitorShuttle {
                            id: sid,
                            pad_id,
                            kind: ShuttleKind::Tourist,
                            large: is_large,
                            stay_timer: 45.0,
                            is_hostile: false,
                            passengers_left: count,
                            spawn_timer: 1.4,
                        });
                        world.play_sfx(Sfx::ShuttleLand);
                        let fee = count as usize * 3;
                        let dest = preferred_storage_tile(world)
                            .unwrap_or_else(|| find_drop_pos(world, Pos::new(0, 0), false));
                        for _ in 0..fee {
                            spawn_item(world, ResourceKind::Credit, dest, true);
                        }
                        world.push_log(
                            format!("Tourist shuttle docked (+¢{} landing fee).", fee),
                            pal::UI_ACCENT,
                        );
                    }
                }
            }
        }
    }

    if world.active_trader.is_none() {
        if let Some(base_trader_int) = world.config.trader_interval_secs() {
            if let Some((pad_id, is_large)) = find_free_pad(world, true) {
                world.trader_timer -= dt * radio_boost * rep_boost;
                if world.trader_timer <= 0.0 {
                    world.trader_timer = base_trader_int * (0.75 + 0.50 * world.rand_f32());
                    spawn_trader_ship(world, pad_id, is_large);
                }
            }
        }
    }
}

fn spawn_trader_ship(world: &mut World, pad_id: u32, is_large: bool) {
    let shuttle_id = world.alloc_id();
    let stay = if is_large { 95.0 } else { 75.0 };

    world.shuttles.push(VisitorShuttle {
        id: shuttle_id,
        pad_id,
        kind: ShuttleKind::Trader,
        large: is_large,
        stay_timer: stay,
        is_hostile: false,
        passengers_left: 0,
        spawn_timer: 0.0,
    });

    // Higher colony reputation biases wandering traders toward cheaper/better prices!
    let rep_shift = if world.config.reputation_enabled {
        ((world.reputation - 50.0) * 0.45) as i32
    } else {
        0
    };
    let tier_roll = (world.rand_range(100) as i32 - rep_shift).clamp(0, 99);
    let base_price_mult = if tier_roll < 30 {
        0.70 + world.rand_f32() * 0.14
    } else if tier_roll < 70 {
        0.94 + world.rand_f32() * 0.16
    } else {
        1.22 + world.rand_f32() * 0.24
    };

    let mut stock = [0u8; 12];
    let mult = if is_large { 2 } else { 1 };
    for idx in 0..12 {
        let base_max = match ResourceKind::TRADEABLE[idx] {
            ResourceKind::Metal | ResourceKind::Bioplastic | ResourceKind::Meal => 8,
            ResourceKind::Ore | ResourceKind::Starch | ResourceKind::Vegetables => 6,
            _ => 4,
        };
        stock[idx] = ((world.rand_range(base_max) + 1) * mult) as u8;
    }

    let mut avail_patents: Vec<PatentKind> = PatentKind::ALL
        .iter()
        .copied()
        .filter(|p| !world.unlocked_patents.contains(p))
        .collect();
    let mut offered = Vec::new();
    let want_patents = if is_large { 4 } else { 2 };
    for _ in 0..want_patents {
        if avail_patents.is_empty() {
            break;
        }
        let i = world.rand_range(avail_patents.len());
        offered.push(avail_patents.remove(i));
    }

    let name_idx = world.rand_range(TRADER_NAMES.len());
    let name = TRADER_NAMES[name_idx].to_string();

    let offer = TraderOffer {
        shuttle_id,
        pad_id,
        name: name.clone(),
        base_price_mult,
        time_left: stay,
        stock,
        sell_cart: [0; 12],
        buy_cart: [0; 12],
        patents: offered,
        selected_patents: Vec::new(),
    };
    let lbl = offer.price_tier_label();
    world.active_trader = Some(offer);
    world.play_sfx(Sfx::ShuttleLand);
    world.push_log(
        format!(
            "¢ {} Trader '{}' docked ({}) — click banner or pad to trade!",
            if is_large { "Heavy Freighter" } else { "Merchant" },
            name,
            lbl
        ),
        Color::rgb(248, 212, 82),
    );
}

fn step_distress_calls(world: &mut World, dt: f32) {
    let mut expired_call = None;
    if let Some(ref mut call) = world.pending_distress {
        call.expires_in -= dt;
        if call.expires_in <= 0.0 {
            expired_call = Some(call.vessel_name.clone());
        }
    }
    if let Some(vname) = expired_call {
        world.pending_distress = None;
        adjust_reputation(world, -5.0);
        world.push_log(
            format!("Distress call from {} went unanswered (-Reputation).", vname),
            pal::WARN,
        );
    }

    let mut finish_mission: Option<ActiveDistressMission> = None;
    if let Some(ref mut m) = world.active_distress {
        m.time_left -= dt;
        if m.time_left <= 0.0 || m.fulfilled.len() >= m.needs.len() {
            finish_mission = Some(m.clone());
        }
    }
    if let Some(m) = finish_mission {
        world.active_distress = None;
        let mut payout: u16 = m.fulfilled.iter().map(|a| a.payout()).sum();
        if m.fulfilled.len() == m.needs.len() && !m.needs.is_empty() {
            payout += 10;
        }

        let drop_pos = preferred_storage_tile(world).unwrap_or_else(|| {
            world
                .building(m.pad_id)
                .map(|b| find_drop_pos(world, b.center_pos(), false))
                .unwrap_or(Pos::new(0, 0))
        });
        for _ in 0..payout {
            spawn_item(world, ResourceKind::Credit, drop_pos, true);
        }

        let rep_gain = if m.fulfilled.is_empty() {
            2.0
        } else {
            4.0 + (m.fulfilled.len() as f32) * 3.5
        };
        adjust_reputation(world, rep_gain);

        for a in &mut world.agents {
            if a.is_distress_guest && a.home_pad_id == Some(m.pad_id) {
                a.task = AgentTask::DepartToPad { pad_id: m.pad_id };
                a.status_text = "Returning to vessel".to_string();
            }
        }
        world.shuttles.retain(|s| s.id != m.shuttle_id);
        world.play_sfx(Sfx::TradeDeal);
        world.push_log(
            format!(
                "Distress vessel {} departed! Aided {}/{} needs -> +¢{} GalCreds & +{:.0} Rep!",
                m.vessel_name,
                m.fulfilled.len(),
                m.needs.len(),
                payout,
                rep_gain
            ),
            pal::GOOD,
        );
    }

    if world.pending_distress.is_some()
        || world.active_distress.is_some()
        || !matches!(world.env.storm_phase, StormPhase::Clear)
        || !world.has_active_airlock()
    {
        return;
    }

    let has_radio = world.components.iter().any(|c| {
        c.built
            && c.kind == ComponentKind::RadioConsole
            && world
                .building(c.building_id)
                .map(|b| b.is_operational())
                .unwrap_or(false)
    });
    if !has_radio || find_free_pad(world, false).is_none() {
        return;
    }

    let speed_mult = if world.stats.radio_manned { 1.35 } else { 0.65 };
    world.distress_timer -= dt * speed_mult;
    if world.distress_timer > 0.0 {
        return;
    }
    world.distress_timer = 75.0 + world.rand_f32() * 55.0;

    let mut pool = DistressAidKind::ALL.to_vec();
    let need_count = 2 + world.rand_range(3);
    let mut needs = Vec::with_capacity(need_count);
    for _ in 0..need_count {
        let i = world.rand_range(pool.len());
        needs.push(pool.remove(i));
    }

    let vidx = world.rand_range(VESSEL_NAMES.len());
    let survivors = (1 + world.rand_range(3)) as u8;
    let id = world.alloc_id();
    world.pending_distress = Some(DistressCall {
        id,
        vessel_name: VESSEL_NAMES[vidx].to_string(),
        survivors,
        needs,
        expires_in: 38.0,
    });
    world.play_sfx(Sfx::DistressCall);
    world.push_log(
        format!(
            "♫ RADIO DISTRESS CALL from {}! Click the green banner to respond.",
            VESSEL_NAMES[vidx]
        ),
        pal::GOOD,
    );
}

fn pick_recruited_role(world: &mut World) -> Option<ColonistRole> {
    let total = world.recruitment.total_weight();
    if total == 0 {
        return None;
    }
    let mut roll = world.rand_range(total as usize) as u32;
    for (idx, &w) in world.recruitment.role_weights.iter().enumerate() {
        let wu = w as u32;
        if roll < wu {
            return Some(ColonistRole::ALL[idx]);
        }
        roll -= wu;
    }
    Some(ColonistRole::Worker)
}

fn step_components_passive(world: &mut World, dt: f32) {
    let mut spawns: Vec<(ResourceKind, Pos)> = Vec::new();
    let veg_count = world.stats.resource_counts[ResourceKind::Vegetables.idx()];
    let starch_count = world.stats.resource_counts[ResourceKind::Starch.idx()];
    let herb_count = world.stats.resource_counts[ResourceKind::MedicinalPlant.idx()];
    let meal_count = world.stats.resource_counts[ResourceKind::Meal.idx()];

    let op_map: HashMap<u32, bool> = world
        .buildings
        .iter()
        .map(|b| (b.id, b.is_operational()))
        .collect();

    for c in &mut world.components {
        if !c.built {
            continue;
        }
        let host_ok = op_map.get(&c.building_id).copied().unwrap_or(false);
        if !host_ok {
            continue;
        }

        if c.kind == ComponentKind::MealMaker && !c.loaded_inputs.is_empty() && meal_count < 32 {
            c.work_progress += dt;
            if c.work_progress >= c.kind.work_time() {
                c.work_progress = 0.0;
                c.loaded_inputs.clear();
                spawns.push((ResourceKind::Meal, c.pos));
            }
        }

        if c.kind.is_crop_pad() {
            let under_cap = match c.kind {
                ComponentKind::VegPad => veg_count < 24,
                ComponentKind::StarchPad => starch_count < 22,
                ComponentKind::MedicinalPad => herb_count < 16,
                _ => false,
            };
            if under_cap {
                c.work_progress += 0.16 * dt;
                if c.work_progress >= c.kind.work_time() {
                    c.work_progress = 0.0;
                    if let Some(out) = c.kind.output() {
                        spawns.push((out, c.pos));
                    }
                }
            }
        }
    }

    for (res, pos) in spawns {
        spawn_item(world, res, pos, false);
    }
}

pub fn refresh_counts(world: &mut World) {
    world.stats.colonist_count = world
        .agents
        .iter()
        .filter(|a| a.kind.is_human() && !a.hostile && !a.is_tourist && !a.is_distress_guest)
        .count();
    world.stats.bot_count = world.agents.iter().filter(|a| a.kind.is_bot()).count();
    world.stats.hostile_count = world
        .agents
        .iter()
        .filter(|a| a.hostile && !a.disguised)
        .count();
    world.stats.infected_count = world
        .agents
        .iter()
        .filter(|a| a.infected && !a.hostile)
        .count();
    world.stats.guest_count = world
        .agents
        .iter()
        .filter(|a| a.is_tourist || a.is_distress_guest || (a.hostile && a.disguised))
        .count();

    world.stats.resource_counts = [0; 13];
    for item in &world.items {
        world.stats.resource_counts[item.kind.idx()] += 1;
    }

    world.stats.telescope_count = world
        .buildings
        .iter()
        .filter(|b| b.kind == BuildingKind::Telescope && b.is_operational())
        .count();
    world.stats.laser_count = world
        .buildings
        .iter()
        .filter(|b| b.kind == BuildingKind::Laser && b.is_operational())
        .count();

    let (sec_manned, scope_manned, radio_manned) = {
        let is_manned = |kind: ComponentKind| -> bool {
            world.components.iter().any(|c| {
                c.built
                    && c.kind == kind
                    && c.occupied_by
                        .and_then(|aid| world.agent(aid))
                        .map(|a| a.pos == c.pos)
                        .unwrap_or(false)
                    && world
                        .building(c.building_id)
                        .map(|b| b.is_operational())
                        .unwrap_or(false)
            })
        };
        (
            is_manned(ComponentKind::SecurityConsole),
            is_manned(ComponentKind::TelescopeConsole),
            is_manned(ComponentKind::RadioConsole),
        )
    };

    world.stats.security_manned = sec_manned;
    world.stats.telescope_manned = scope_manned;
    world.stats.radio_manned = radio_manned;
}

