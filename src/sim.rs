use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{SystemTime, UNIX_EPOCH};
use crate::config::{
    GameConfig, GameOverCondition, ManufactureLimits, RecruitmentPolicy, RolePriorities,
    StartMode, StartingBlueprints,
};
use crate::sound::Sfx;
use crate::types::{
    pal, ActiveDistressMission, Agent, AgentKind, AgentTask, BaseAlertLevel, BotKind, Building,
    BuildingKind, BuildingTier, ColonistRole, ColonyStats, Color, Component, ComponentKind,
    DistressAidKind, DistressCall, EclipsePhase, EnvironmentState, GameOverSummary, HistorySample,
    IncomingMeteor, ItemEntity, PatentKind, PendingTrade, Pos, ResourceKind, Selection,
    ShuttleKind, StormKind, StormPhase, Terrain, TraderOffer, VisitorShuttle, VisualEffect, World,
    COIN_CRATE_MAX, DAY_LENGTH_SECS, LASER_DEFENSE_RADIUS, LINK_RADIUS, OXYGEN_MAX_HOPS,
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

const PRECOMPUTED_EVENT_ROLLS: usize = 4096;

fn fresh_entropy_seed() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0xA5A5_5A5A_1234_5678);
    let stack_addr = (&nanos as *const u64) as u64;
    let mut z = nanos ^ stack_addr.rotate_left(17) ^ 0x9E37_79B9_7F4A_7C15;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    (z ^ (z >> 31)).max(1)
}

fn generate_event_table(seed: u64, count: usize) -> (Vec<u64>, u64) {
    let mut x = (seed ^ 0xD1B5_4A32_D192_ED03).max(1);
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        out.push(x);
    }
    (out, x)
}

/// Re-randomizes the event stream on save reload when `free_savescum_rng` is active (2n default).
pub fn reseed_for_savescum(world: &mut World) {
    let fresh = fresh_entropy_seed() ^ (world.sim_time.to_bits() as u64).rotate_left(11);
    let (table, next_state) = generate_event_table(fresh, PRECOMPUTED_EVENT_ROLLS);
    world.event_rands = table;
    world.event_rng_state = next_state;
    world.event_rand_cursor = 0;
    world.rng_state = (fresh ^ 0x517C_C1B7_2722_0A95).max(1);
}

pub fn create_world(mut config: GameConfig) -> World {
    config.enforce_mode_rules();

    let base_seed = if !config.is_ironman() && config.custom_seed > 0 {
        let mut s = config.custom_seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        s = (s ^ (s >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        (s ^ (s >> 31)).max(1)
    } else {
        fresh_entropy_seed()
    };

    let (event_rands, event_rng_state) = generate_event_table(base_seed, PRECOMPUTED_EVENT_ROLLS);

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

    let unlocked_patents =
        initial_patents_for(config.starting_blueprints, config.effective_huge_tier());
    let init_wind = if config.wind_level_pm == 0 {
        0.0
    } else {
        config.wind_multiplier()
    };

    let mut world = World {
        config: config.clone(),
        recruitment: RecruitmentPolicy::default(),
        manufacture_limits: ManufactureLimits::default(),
        role_priorities: RolePriorities::default(),
        alert_level: BaseAlertLevel::None,
        world_seed: base_seed,
        chunks: HashMap::new(),
        buildings: Vec::new(),
        components: Vec::new(),
        items: Vec::new(),
        agents: Vec::new(),
        shuttles: Vec::new(),
        meteors: Vec::new(),
        unlocked_patents,
        active_trader: None,
        pending_distress: None,
        active_distress: None,
        reputation: 50.0,
        history: Vec::with_capacity(256),
        history_timer: 0.0,
        day_sunshine_accum: 0.0,
        day_sunshine_samples: 0,
        day_meteors: 0,
        day_storms: 0,
        peak_colonists: config.initial_crew as usize,
        meteors_intercepted: 0,
        raiders_defeated: 0,
        rescues_completed: 0,
        game_over: None,
        auto_pause_reason: None,
        effects: Vec::new(),
        pending_sfx: Vec::new(),
        links: Vec::new(),
        env: EnvironmentState {
            day_time: 0.16,
            day_count: 1,
            wind_phase: 0.4,
            current_wind_factor: init_wind,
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
        rng_state: (base_seed ^ 0x9E37_79B9_7F4A_7C15).max(1),
        event_rng_state,
        event_rands,
        event_rand_cursor: 0,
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
    world.stats.water_stored = world.stats.water_cap * 0.80;
    refresh_counts(&mut world);
    record_history_sample(&mut world);

    if config.is_ironman() {
        world.push_log(
            "2i IRONMAN (PB1 STRICT): Secret precomputed RNG, PB1 pause rules, encrypted exit-only save.",
            pal::DANGER,
        );
    } else if config.is_pure_pb1() {
        world.push_log(
            "2n CLASSIC (PB1): Manual Cables, PB1 Engineer Telescopes & customizable QoL options.",
            pal::WARN,
        );
    } else if config.has_custom_priorities() {
        world.push_log(
            "3n CLASSIC+: Strict economy + Custom Priorities ('Prio') + PB1 Engineer Telescopes.",
            pal::GOOD,
        );
    }

    match config.start_mode {
        StartMode::FreshLanding => {
            if config.has_pb1_lander() {
                world.push_log(
                    "Touchdown! PB1 Lander has 0 O2/Power — build Airlock + O2 Gen + Solar + Water + Cables fast!",
                    pal::WARN,
                );
            } else {
                world.push_log(
                    "Colony Lander touchdown! Press F1 anytime for the Field Manual & tips.",
                    pal::UI_ACCENT,
                );
            }
        }
        StartMode::StarterOutpost => {
            world.push_log(
                "Starter Outpost online. Build a Control Center for Base Alerts & Telescope Consoles (F1 for Manual).",
                pal::UI_ACCENT,
            );
        }
    }
    world
}

fn initial_patents_for(bp: StartingBlueprints, allow_huge: bool) -> Vec<PatentKind> {
    let raw = match bp {
        StartingBlueprints::SmallOnly => Vec::new(),
        StartingBlueprints::SmallMedium => vec![
            PatentKind::MediumPower,
            PatentKind::MediumLifeSupport,
            PatentKind::MediumDomes,
        ],
        StartingBlueprints::SmallMediumLarge => vec![
            PatentKind::MediumPower,
            PatentKind::MediumLifeSupport,
            PatentKind::MediumDomes,
            PatentKind::LargePower,
            PatentKind::LargeLifeSupport,
            PatentKind::LargeDomes,
        ],
        StartingBlueprints::Everything => PatentKind::ALL.to_vec(),
    };
    raw.into_iter()
        .filter(|p| allow_huge || !p.is_huge())
        .collect()
}

pub fn post_load_init(world: &mut World) {
    world.chunks.clear();
    world.effects.clear();
    world.pending_sfx.clear();
    world.auto_pause_reason = None;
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
    let stretchers = if world.config.effective_stretchers() {
        res.stretchers as u16
    } else {
        0
    };
    let initial_cargo = [
        (ResourceKind::Metal, res.metal as u16),
        (ResourceKind::Bioplastic, res.bioplastic as u16),
        (ResourceKind::Meal, res.meals as u16),
        (ResourceKind::Spares, res.spares as u16),
        (ResourceKind::MedicalSupplies, res.med_supplies as u16),
        (ResourceKind::Semiconductors, res.semiconductors as u16),
        (ResourceKind::Stretcher, stretchers),
    ];
    let mut slot = 0usize;
    for (kind, count) in initial_cargo {
        for _ in 0..count {
            let p = cargo_ring[slot % cargo_ring.len()];
            spawn_item(world, kind, p, true);
            slot += 1;
        }
    }
    if res.credits > 0 {
        spawn_coins(world, res.credits, cargo_ring[slot % cargo_ring.len()]);
    }

    let crew_spawns = [
        Pos::new(0, 2),
        Pos::new(-1, 2),
        Pos::new(1, 2),
        Pos::new(-2, 2),
        Pos::new(2, 2),
        Pos::new(0, 3),
        Pos::new(-1, 3),
        Pos::new(1, 3),
        Pos::new(-2, 1),
        Pos::new(2, 1),
        Pos::new(-2, 0),
        Pos::new(2, 0),
    ];
    spawn_configured_crew(world, &crew_spawns, true);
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
        BuildingKind::WaterStorage,
        BuildingTier::Small,
        Pos::new(9, 3),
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

    if world.config.uses_manual_cables() {
        for p in [
            Pos::new(4, 0),
            Pos::new(5, 0),
            Pos::new(6, -2),
            Pos::new(6, -3),
            Pos::new(8, -4),
            Pos::new(6, 1),
            Pos::new(6, 2),
            Pos::new(8, 4),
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
    let stretchers = if world.config.effective_stretchers() {
        res.stretchers as u16
    } else {
        0
    };
    let starter_items = [
        (ResourceKind::Metal, res.metal as u16),
        (ResourceKind::Bioplastic, res.bioplastic as u16),
        (ResourceKind::Spares, res.spares as u16),
        (ResourceKind::MedicalSupplies, res.med_supplies as u16),
        (ResourceKind::Semiconductors, res.semiconductors as u16),
        (ResourceKind::Stretcher, stretchers),
        (ResourceKind::Vegetables, 2),
    ];
    let mut slot = 0usize;
    for (kind, count) in starter_items {
        for _ in 0..count {
            spawn_item(world, kind, storage_slots[slot % storage_slots.len()], true);
            slot += 1;
        }
    }
    if res.credits > 0 {
        spawn_coins(world, res.credits, storage_slots[slot % storage_slots.len()]);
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
    spawn_configured_crew(world, &crew_spawns, false);
}

fn spawn_configured_crew(world: &mut World, spawns: &[Pos], fresh_landing: bool) {
    let counts = world.config.crew_pct.compute_counts(world.config.initial_crew);
    let roles = ColonistRole::ALL;
    let pure_pb1 = world.config.is_pure_pb1();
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
            if role == ColonistRole::Guard && !(pure_pb1 && fresh_landing) {
                if let Some(a) = world.agent_mut(id) {
                    a.armed = true;
                }
            }
        }
    }

    let bots = world.config.starter_bots;
    let ext = world.config.effective_extended_bots();
    let bot_specs = [
        (BotKind::Worker, if ext { bots.worker } else { 0 }),
        (BotKind::Carrier, bots.carrier),
        (BotKind::Constructor, bots.constructor),
        (BotKind::Driller, bots.driller),
        (BotKind::Guard, if ext { bots.guard } else { 0 }),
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
    let pb1_lander = world.config.has_pb1_lander();
    world.buildings.push(Building {
        id,
        kind,
        tier,
        origin,
        built: true,
        delivered: cost,
        build_progress: kind.build_work_for(tier),
        condition: 100.0,
        powered: !(kind == BuildingKind::ColonyShip && pb1_lander),
        watered: true,
        pressurized: kind.is_interior() || (kind == BuildingKind::ColonyShip && !pb1_lander),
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
        bot_recipe: BotKind::Carrier,
        priority: 3,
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
    let armed = hostile || matches!(kind, AgentKind::Bot(BotKind::Guard));
    world.agents.push(Agent {
        id,
        name,
        kind,
        pos,
        render_x: pos.x as f32,
        render_y: pos.y as f32,
        move_timer: 0.0,
        airlock_timer: 0.0,
        inside_mine: None,
        mine_work_timer: 0.0,
        mine_has_ore: false,
        in_suit,
        hostile,
        disguised,
        armed,
        attack_cooldown: 0.0,
        is_tourist: false,
        is_distress_guest: false,
        home_pad_id: None,
        stay_timer: 0.0,
        infected: false,
        infection_timer: 0.0,
        downed: false,
        carried_by_rescue: false,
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
        BotKind::Guard => "G",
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

fn crate_durability_secs(world: &World, is_primary: bool) -> f32 {
    let crafted_secs = world.config.crafted_crate_days() * DAY_LENGTH_SECS;
    if is_primary {
        crafted_secs * world.config.primary_crate_mult()
    } else {
        crafted_secs
    }
}

pub fn spawn_item(world: &mut World, kind: ResourceKind, pos: Pos, is_primary: bool) -> u32 {
    if kind == ResourceKind::Credit {
        return spawn_coins(world, 1, pos);
    }
    let id = world.alloc_id();
    let max_dur = crate_durability_secs(world, is_primary);
    world.items.push(ItemEntity {
        id,
        kind,
        pos,
        amount: 1,
        reserved_by: None,
        carried_by: None,
        is_primary,
        durability: max_dur,
        max_durability: max_dur,
    });
    id
}

/// Combines all Coins dropped at a location (or inside any Storage Dome) into 1 single Coin Crate.
pub fn spawn_coins(world: &mut World, mut total: u16, pos: Pos) -> u32 {
    if total == 0 {
        return 0;
    }
    let storage_bid = world.tile_at(pos).building_id.filter(|&bid| {
        world
            .building(bid)
            .map(|b| b.built && b.kind == BuildingKind::Storage)
            .unwrap_or(false)
    });
    let pay_crate = world
        .active_trader
        .as_ref()
        .and_then(|t| t.pending_trade.as_ref())
        .and_then(|pt| pt.payment_coin_crate);

    for i in 0..world.items.len() {
        let it = &world.items[i];
        if it.kind != ResourceKind::Credit
            || it.carried_by.is_some()
            || it.reserved_by.is_some()
            || Some(it.id) == pay_crate
            || it.amount >= COIN_CRATE_MAX
        {
            continue;
        }
        let same_spot = it.pos == pos
            || (storage_bid.is_some() && world.tile_at(it.pos).building_id == storage_bid);
        if same_spot {
            let room = COIN_CRATE_MAX - world.items[i].amount;
            let add = total.min(room);
            world.items[i].amount += add;
            total -= add;
            if total == 0 {
                return world.items[i].id;
            }
        }
    }

    let id = world.alloc_id();
    let max_dur = crate_durability_secs(world, true);
    world.items.push(ItemEntity {
        id,
        kind: ResourceKind::Credit,
        pos,
        amount: total,
        reserved_by: None,
        carried_by: None,
        is_primary: true,
        durability: max_dur,
        max_durability: max_dur,
    });
    id
}

/// Merges a dropped Coin Crate into an existing unreserved Coin Crate on the same tile or
/// inside the same Storage Dome so Coins always combine into 1 single crate.
pub fn consolidate_coin_crate_at(world: &mut World, item_id: u32) {
    let Some((pos, amt)) = world
        .item(item_id)
        .filter(|i| i.kind == ResourceKind::Credit && i.carried_by.is_none())
        .map(|i| (i.pos, i.amount))
    else {
        return;
    };
    let pay_crate = world
        .active_trader
        .as_ref()
        .and_then(|t| t.pending_trade.as_ref())
        .and_then(|pt| pt.payment_coin_crate);
    if Some(item_id) == pay_crate {
        return;
    }
    let storage_bid = world.tile_at(pos).building_id.filter(|&bid| {
        world
            .building(bid)
            .map(|b| b.built && b.kind == BuildingKind::Storage)
            .unwrap_or(false)
    });
    let target_id = world
        .items
        .iter()
        .find(|other| {
            other.id != item_id
                && other.kind == ResourceKind::Credit
                && other.carried_by.is_none()
                && other.reserved_by.is_none()
                && Some(other.id) != pay_crate
                && other.amount <= COIN_CRATE_MAX.saturating_sub(amt)
                && (other.pos == pos
                    || (storage_bid.is_some()
                        && world.tile_at(other.pos).building_id == storage_bid))
        })
        .map(|o| o.id);
    if let Some(tid) = target_id {
        if let Some(t) = world.item_mut(tid) {
            t.amount = t.amount.saturating_add(amt);
        }
        remove_item(world, item_id);
    }
}

pub fn remove_item(world: &mut World, item_id: u32) {
    world.items.retain(|i| i.id != item_id);
    for a in &mut world.agents {
        if a.carrying == Some(item_id) {
            a.carrying = None;
        }
    }
}

pub fn set_alert_level(world: &mut World, level: BaseAlertLevel) -> Result<String, &'static str> {
    if level != BaseAlertLevel::None && !world.has_operational_control_center() {
        return Err("Requires a built, powered Control Center to raise Base Alerts!");
    }
    world.alert_level = level;
    let msg = match level {
        BaseAlertLevel::None => "Base Alert cleared — Normal exterior operations resumed.".to_string(),
        BaseAlertLevel::Yellow => "YELLOW ALERT — All colonists & bots recalled indoors!".to_string(),
        BaseAlertLevel::Red => "RED ALERT — Civilians sheltered indoors; Guards mobilized!".to_string(),
    };
    world.push_log(msg.clone(), level.color());
    Ok(msg)
}

pub fn dismiss_trader(world: &mut World) -> bool {
    let Some(tr) = world.active_trader.take() else {
        return false;
    };
    if let Some(ref pt) = tr.pending_trade {
        refund_pending_trade(world, tr.pad_id, pt);
    }
    world.shuttles.retain(|s| s.id != tr.shuttle_id);
    world.push_log(
        format!("Dismissed merchant '{}' — Landing Pad cleared.", tr.name),
        pal::WARN,
    );
    true
}

pub fn adjust_reputation(world: &mut World, delta: f32) {
    if !world.config.effective_reputation() {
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

pub fn find_worst_colonist_id(world: &World) -> Option<u32> {
    world
        .agents
        .iter()
        .filter(|a| a.kind.is_human() && !a.hostile && !a.is_tourist && !a.is_distress_guest)
        .min_by(|a, b| {
            let score = |x: &Agent| -> f32 {
                let mut s = x
                    .health
                    .min(x.oxygen)
                    .min(x.nutrition)
                    .min(x.hydration)
                    .min(x.sleep)
                    .min(x.morale);
                if x.downed {
                    s -= 500.0;
                }
                if x.infected {
                    s -= 40.0;
                }
                s
            };
            score(a)
                .partial_cmp(&score(b))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|a| a.id)
}

pub fn centered_origin(kind: BuildingKind, tier: BuildingTier, center: Pos) -> Pos {
    let (w, h) = kind.tiered_size(tier);
    Pos::new(center.x - w / 2, center.y - h / 2)
}

fn is_enclosed_dome_corner(kind: BuildingKind, origin: Pos, w: i32, h: i32, p: Pos) -> bool {
    if !kind.is_interior() || kind == BuildingKind::Corridor {
        return false;
    }
    let on_x = p.x == origin.x || p.x == origin.x + w - 1;
    let on_y = p.y == origin.y || p.y == origin.y + h - 1;
    on_x && on_y
}

fn connects_to_existing_interior(
    world: &World,
    kind: BuildingKind,
    tier: BuildingTier,
    origin: Pos,
) -> bool {
    let (w, h) = kind.tiered_size(tier);
    for dy in 0..h {
        for dx in 0..w {
            let p = Pos::new(origin.x + dx, origin.y + dy);
            let on_edge = dx == 0 || dx == w - 1 || dy == 0 || dy == h - 1;
            if !on_edge || is_enclosed_dome_corner(kind, origin, w, h, p) {
                continue;
            }
            for nb in p.neighbors4() {
                if nb.x >= origin.x && nb.x < origin.x + w && nb.y >= origin.y && nb.y < origin.y + h
                {
                    continue;
                }
                if !world.in_bounds(nb) {
                    continue;
                }
                if let Some(other_id) = world.tile_at(nb).building_id {
                    if let Some(other) = world.building(other_id) {
                        if other.kind.is_exterior() {
                            continue;
                        }
                        let (ow, oh) = other.size();
                        if !is_enclosed_dome_corner(other.kind, other.origin, ow, oh, nb) {
                            return true;
                        }
                    }
                }
            }
        }
    }
    false
}

pub fn can_place_building(
    world: &World,
    kind: BuildingKind,
    tier: BuildingTier,
    origin: Pos,
) -> Result<(), &'static str> {
    if kind == BuildingKind::PowerCable && !world.config.uses_manual_cables() {
        return Err("Mode 1n uses automatic wireless utility links");
    }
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
    if !kind.is_exterior() {
        let has_any_interior = world.buildings.iter().any(|b| !b.kind.is_exterior());
        if has_any_interior && !connects_to_existing_interior(world, kind, tier, origin) {
            return Err("Must connect next to an existing dome wall, corridor, or airlock");
        }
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
    if kind == ComponentKind::StretcherBench && !world.config.effective_stretchers() {
        return Err("Medical Stretchers are disabled in this game mode");
    }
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
        bot_recipe: BotKind::Carrier,
        priority: 3,
    });
    world.grid_dirty = true;
    rebuild_grid_and_networks(world);
    world.push_log(format!("Queued component: {}", kind.name()), pal::UI_ACCENT);
    Ok(id)
}

pub fn toggle_building_enabled(world: &mut World, id: u32) {
    let pb1_lander = world.config.has_pb1_lander();
    if let Some(b) = world.building_mut(id) {
        if b.kind == BuildingKind::ColonyShip && pb1_lander {
            return;
        }
        b.enabled = !b.enabled;
        let state = if b.enabled { "enabled" } else { "powered down" };
        let name = b.kind.tiered_name(b.tier);
        world.push_log(format!("{} {}", name, state), pal::WARN);
        world.grid_dirty = true;
        rebuild_grid_and_networks(world);
    }
}

pub fn cycle_bot_recipe(world: &mut World, comp_id: u32) {
    let ext = world.config.effective_extended_bots();
    if let Some(c) = world.component_mut(comp_id) {
        if c.kind == ComponentKind::BotWorkbench {
            c.bot_recipe = c.bot_recipe.next_for(ext);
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
    if let Some(a) = world
        .agents
        .iter()
        .find(|a| a.inside_mine.is_none() && a.pos == pos)
    {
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

fn spawn_proportional_salvage(world: &mut World, cost: &[(ResourceKind, u8)], drop_pos: Pos) {
    let total_cost: usize = cost.iter().map(|&(_, q)| q as usize).sum();
    let mut spawned = 0usize;
    for &(res, qty) in cost {
        let half = (qty / 2) as usize;
        for _ in 0..half {
            spawn_item(world, res, drop_pos, false);
            spawned += 1;
        }
    }
    if spawned == 0 && total_cost >= 2 {
        if let Some(&(res, _)) = cost.first() {
            spawn_item(world, res, drop_pos, false);
        }
    }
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
    } else {
        let cost = comp.kind.cost_for(world.config.is_classic());
        spawn_proportional_salvage(world, &cost, drop_pos);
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
        if let Some(tr) = world.active_trader.take() {
            if let Some(ref pt) = tr.pending_trade {
                refund_pending_trade(world, tr.pad_id, pt);
            }
        }
    }
    if world
        .active_distress
        .as_ref()
        .map(|m| m.pad_id == building_id)
        .unwrap_or(false)
    {
        world.active_distress = None;
    }
    let mine_exit = find_drop_pos(world, b.center_pos(), false);
    for a in &mut world.agents {
        if a.inside_mine == Some(building_id) {
            a.inside_mine = None;
            a.mine_work_timer = 0.0;
            a.mine_has_ore = false;
            a.pos = mine_exit;
            a.render_x = mine_exit.x as f32;
            a.render_y = mine_exit.y as f32;
        }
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
        let salvage_primary = !world.config.is_ironman() && !world.config.has_pb1_lander();
        let qty = if world.config.is_classic() { 5 } else { 4 };
        for _ in 0..qty {
            spawn_item(world, ResourceKind::Metal, drop_pos, salvage_primary);
            spawn_item(world, ResourceKind::Bioplastic, drop_pos, salvage_primary);
        }
        world.push_log(
            format!(
                "Salvaged Colony Lander for {} Metal & {} Bioplastic!",
                qty, qty
            ),
            pal::GOOD,
        );
        return true;
    } else {
        let cost = b.kind.cost_for(b.tier, world.config.is_classic());
        spawn_proportional_salvage(world, &cost, drop_pos);
    }
    world.push_log(
        format!("Demolished {} (~50% salvage refunded)", b.kind.tiered_name(b.tier)),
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
            AgentTask::StretcherRescueLead { dest_bed, .. } => dest_bed == Some(comp_id),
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
            | AgentTask::DeliverToTrader { pad_id: b, .. }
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
        .filter(|a| a.inside_mine.is_none())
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
// Physical Trader Barter API (1-Crate Coins + Pad Hauling & Departure Drop)
// ============================================================================

pub fn trade_adjust_buy(world: &mut World, idx: usize, delta: i8) {
    if idx >= ResourceKind::TRADEABLE.len() {
        return;
    }
    if let Some(ref mut tr) = world.active_trader {
        if tr.pending_trade.is_some() {
            return;
        }
        let max_stock = tr.stock[idx] as i32;
        let next = (tr.buy_cart[idx] as i32 + delta as i32).clamp(0, max_stock);
        tr.buy_cart[idx] = next as u8;
    }
}

pub fn trade_adjust_sell(world: &mut World, idx: usize, delta: i8) {
    if idx >= ResourceKind::TRADEABLE.len() {
        return;
    }
    let kind = ResourceKind::TRADEABLE[idx];
    let avail = world.available_resource_count(kind) as i32;
    if let Some(ref mut tr) = world.active_trader {
        if tr.pending_trade.is_some() {
            return;
        }
        let next = (tr.sell_cart[idx] as i32 + delta as i32).clamp(0, avail.min(99));
        tr.sell_cart[idx] = next as u8;
    }
}

pub fn trade_toggle_patent(world: &mut World, pat: PatentKind) {
    if world.unlocked_patents.contains(&pat) {
        return;
    }
    if let Some(ref mut tr) = world.active_trader {
        if tr.pending_trade.is_some() {
            return;
        }
        if let Some(pos) = tr.selected_patents.iter().position(|&p| p == pat) {
            tr.selected_patents.remove(pos);
        } else if tr.patents.contains(&pat) {
            tr.selected_patents.push(pat);
        }
    }
}

pub fn trade_clear_cart(world: &mut World) {
    if let Some(ref mut tr) = world.active_trader {
        if tr.pending_trade.is_some() {
            return;
        }
        tr.buy_cart = [0; 13];
        tr.sell_cart = [0; 13];
        tr.selected_patents.clear();
    }
}

pub fn trade_execute(world: &mut World) -> Result<String, &'static str> {
    let Some(tr) = world.active_trader.clone() else {
        return Err("No Trader ship currently docked");
    };
    if tr.pending_trade.is_some() {
        return Err("Trade already ordered — crew/bots are hauling crates to the Landing Pad!");
    }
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
            return Err("Not enough Coins (¢) — sell goods to barter!");
        }
    }

    let mut outbound_items: Vec<(ResourceKind, u8)> = Vec::new();
    let mut inbound_items: Vec<(ResourceKind, u8)> = Vec::new();
    for (idx, &kind) in ResourceKind::TRADEABLE.iter().enumerate() {
        if tr.sell_cart[idx] > 0 {
            outbound_items.push((kind, tr.sell_cart[idx]));
        }
        if tr.buy_cart[idx] > 0 {
            inbound_items.push((kind, tr.buy_cart[idx]));
        }
    }

    let payment_coin_crate = if net_gc < 0 {
        split_payment_coin_crate(world, (-net_gc) as u16)
    } else {
        None
    };
    let payout_coins = if net_gc > 0 { net_gc as u16 } else { 0 };
    let immediate = outbound_items.is_empty() && payment_coin_crate.is_none();

    if let Some(ref mut active) = world.active_trader {
        for idx in 0..13 {
            active.stock[idx] = active.stock[idx].saturating_sub(tr.buy_cart[idx]);
            active.stock[idx] = active.stock[idx].saturating_add(tr.sell_cart[idx]);
        }
        active.buy_cart = [0; 13];
        active.sell_cart = [0; 13];
        active.selected_patents.clear();
        active.time_left = active.time_left.max(180.0);
        active.pending_trade = Some(PendingTrade {
            outbound_items,
            payment_coin_crate,
            inbound_items,
            payout_coins,
            patents: tr.selected_patents.clone(),
            delivered_items: Vec::new(),
            delivered_coins: 0,
        });
    }

    if immediate {
        complete_pending_trade(world);
        return Ok("Trade complete! Merchant departed and left cargo on Landing Pad.".to_string());
    }

    refresh_counts(world);
    let msg = "Trade ordered! Crew/Bots hauling crates to Landing Pad — Merchant will leave crates upon departure.".to_string();
    world.push_log(msg.clone(), pal::GOOD);
    Ok(msg)
}

/// Called by AI when a colonist/bot delivers an outbound trade crate onto/adjacent to the Landing Pad.
pub fn deliver_item_to_trader(world: &mut World, pad_id: u32, item_id: u32) -> bool {
    let Some((item_kind, item_amt)) = world.item(item_id).map(|i| (i.kind, i.amount)) else {
        return false;
    };
    let mut accepted = false;
    let mut finished = false;
    if let Some(ref mut tr) = world.active_trader {
        if tr.pad_id == pad_id {
            if let Some(ref mut pt) = tr.pending_trade {
                if pt.payment_coin_crate == Some(item_id) {
                    pt.payment_coin_crate = None;
                    pt.delivered_coins = pt.delivered_coins.saturating_add(item_amt);
                    accepted = true;
                } else if let Some(slot) = pt
                    .outbound_items
                    .iter_mut()
                    .find(|(k, q)| *k == item_kind && *q > 0)
                {
                    slot.1 -= 1;
                    pt.delivered_items.push(item_kind);
                    pt.outbound_items.retain(|&(_, q)| q > 0);
                    accepted = true;
                }
                if accepted && pt.outbound_items.is_empty() && pt.payment_coin_crate.is_none() {
                    finished = true;
                }
            }
        }
    }
    if !accepted {
        return false;
    }
    remove_item(world, item_id);
    if finished {
        complete_pending_trade(world);
    }
    true
}

fn complete_pending_trade(world: &mut World) {
    let Some(tr) = world.active_trader.take() else {
        return;
    };
    let Some(pt) = tr.pending_trade else {
        return;
    };
    // Merchant departs and leaves all purchased crates & Coin payout on/near the Landing Pad
    world.shuttles.retain(|s| s.id != tr.shuttle_id);

    let mut unlocked_names = Vec::new();
    for &pat in &pt.patents {
        if !world.unlocked_patents.contains(&pat) {
            world.unlocked_patents.push(pat);
            unlocked_names.push(pat.name());
        }
    }

    let drop_tiles = pad_drop_tiles(world, tr.pad_id);
    let mut slot = 0usize;
    for &(kind, qty) in &pt.inbound_items {
        for _ in 0..qty {
            let p = drop_tiles[slot % drop_tiles.len()];
            spawn_item(world, kind, p, false);
            slot += 1;
        }
    }
    if pt.payout_coins > 0 {
        let p = drop_tiles[slot % drop_tiles.len()];
        spawn_coins(world, pt.payout_coins, p);
    }

    refresh_counts(world);
    world.play_sfx(Sfx::TradeDeal);
    let msg = if !unlocked_names.is_empty() {
        format!(
            "Merchant '{}' departed — Unlocked {} & left crates on Landing Pad!",
            tr.name,
            unlocked_names.join(", ")
        )
    } else if pt.payout_coins > 0 {
        format!(
            "Merchant '{}' departed — Left +¢{} Coin Crate & cargo on Landing Pad!",
            tr.name, pt.payout_coins
        )
    } else {
        format!(
            "Merchant '{}' departed — Left traded crates on Landing Pad!",
            tr.name
        )
    };
    world.push_log(msg, pal::GOOD);
}

fn refund_pending_trade(world: &mut World, pad_id: u32, pt: &PendingTrade) {
    let drop_tiles = pad_drop_tiles(world, pad_id);
    let mut slot = 0usize;
    for &kind in &pt.delivered_items {
        let p = drop_tiles[slot % drop_tiles.len()];
        spawn_item(world, kind, p, false);
        slot += 1;
    }
    if pt.delivered_coins > 0 {
        let p = drop_tiles[slot % drop_tiles.len()];
        spawn_coins(world, pt.delivered_coins, p);
    }
    if let Some(pay_id) = pt.payment_coin_crate {
        consolidate_coin_crate_at(world, pay_id);
    }
}

fn pad_drop_tiles(world: &World, pad_id: u32) -> Vec<Pos> {
    if let Some(b) = world.building(pad_id) {
        let tiles: Vec<Pos> = b
            .all_tiles()
            .into_iter()
            .filter(|&p| world.in_bounds(p) && world.tile_at(p).walkable)
            .collect();
        if !tiles.is_empty() {
            return tiles;
        }
        return vec![find_drop_pos(world, b.center_pos(), false)];
    }
    vec![find_drop_pos(world, Pos::new(0, 0), false)]
}

fn split_payment_coin_crate(world: &mut World, mut needed: u16) -> Option<u32> {
    if needed == 0 {
        return None;
    }
    // If an existing unreserved Coin Crate already holds the exact amount, reuse it directly
    if let Some(exact_id) = world
        .items
        .iter()
        .find(|i| {
            i.kind == ResourceKind::Credit
                && i.carried_by.is_none()
                && i.reserved_by.is_none()
                && i.amount == needed
        })
        .map(|i| i.id)
    {
        return Some(exact_id);
    }

    let total = needed;
    let mut spawn_pos: Option<Pos> = None;
    let mut remove_ids = Vec::new();
    for it in &mut world.items {
        if needed == 0 {
            break;
        }
        if it.kind == ResourceKind::Credit && it.carried_by.is_none() && it.reserved_by.is_none() {
            if spawn_pos.is_none() {
                spawn_pos = Some(it.pos);
            }
            if it.amount <= needed {
                needed -= it.amount;
                it.amount = 0;
                remove_ids.push(it.id);
            } else {
                it.amount -= needed;
                needed = 0;
            }
        }
    }
    for id in remove_ids {
        remove_item(world, id);
    }
    let pos = spawn_pos.unwrap_or_else(|| find_drop_pos(world, Pos::new(0, 0), false));
    let id = world.alloc_id();
    let max_dur = crate_durability_secs(world, true);
    world.items.push(ItemEntity {
        id,
        kind: ResourceKind::Credit,
        pos,
        amount: total,
        reserved_by: None,
        carried_by: None,
        is_primary: true,
        durability: max_dur,
        max_durability: max_dur,
    });
    Some(id)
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
    if !world.visitors_base_ready() {
        return Err("Need colony Life-Support (powered Airlock + O2 Gen + Water)");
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
// Grid, Power (Throughput), Water (Tanks), 5-Hop Oxygen & Connector Cables
// ============================================================================

pub fn rebuild_grid_and_networks(world: &mut World) {
    let pb1_lander = world.config.has_pb1_lander();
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
                // PB1 Parity: both Landing Pads & Connector Cables are fully walkable!
                if matches!(
                    kind,
                    BuildingKind::PowerCable
                        | BuildingKind::LandingPad
                        | BuildingKind::LargeLandingPad
                ) {
                    tile.walkable = true;
                } else if kind == BuildingKind::ColonyShip {
                    if pb1_lander {
                        tile.is_wall = true;
                        tile.walkable = false;
                    } else if dx == 1 && dy == 1 {
                        tile.is_interior = true;
                        tile.walkable = true;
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
                } else if kind.is_interior() {
                    let wall = dx == 0 || dx == bw - 1 || dy == 0 || dy == bh - 1;
                    if wall {
                        tile.is_wall = true;
                        tile.walkable = false;
                    } else {
                        tile.is_interior = true;
                        tile.walkable = true;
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
    }

    let c_snapshot: Vec<(u32, Pos)> = world.components.iter().map(|c| (c.id, c.pos)).collect();
    for (cid, pos) in c_snapshot {
        if world.in_bounds(pos) {
            world.tile_mut(pos).component_id = Some(cid);
        }
    }

    let manual_cables = world.config.uses_manual_cables();
    let n = world.buildings.len();
    let mut raw_edges: Vec<(f32, usize, usize)> = Vec::new();
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    for i in 0..n {
        let (ax, ay) = world.buildings[i].center_f32();
        for j in (i + 1)..n {
            let touching = buildings_touch(&world.buildings[i], &world.buildings[j]);
            if manual_cables {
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
    if !manual_cables {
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
    let wind_factor = world.env.effective_wind_factor(&world.config);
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
    let mut total_p_rate = 0.0f32;
    let mut total_w_gen = 0.0f32;
    let mut total_w_use = 0.0f32;
    let mut total_w_cap = 0.0f32;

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
        let mut p_rate = 0.0f32;
        for &idx in &cluster {
            let b = &world.buildings[idx];
            if !b.enabled || b.condition <= 5.0 {
                continue;
            }
            let pd =
                effective_building_power(b.kind, b.tier, pb1_lander, solar_factor, wind_factor);
            if pd > 0.0 {
                p_gen += pd;
            } else if pd < 0.0 {
                p_use += -pd;
            }
            p_use += comp_power_by_building.get(&b.id).copied().unwrap_or(0.0);
            p_cap += b.power_storage(pb1_lander);
            p_rate += b.power_throughput(pb1_lander);
        }

        let battery_supply = if p_cap > 0.0 && world.stats.power_stored > 0.5 {
            p_rate
        } else {
            0.0
        };
        let total_p_avail = p_gen + battery_supply;

        if (total_p_avail >= p_use && total_p_avail > 0.0) || (p_use <= 0.01 && p_gen > 0.0) {
            for &idx in &cluster {
                let b = &mut world.buildings[idx];
                if b.enabled && b.condition > 5.0 {
                    b.powered = true;
                }
            }
        } else if total_p_avail > 0.0 {
            let mut order = cluster.clone();
            order.sort_by_key(|&i| match world.buildings[i].kind {
                BuildingKind::PowerCable | BuildingKind::WaterStorage => 0,
                BuildingKind::OxygenGenerator | BuildingKind::ColonyShip => 1,
                BuildingKind::WaterExtractor => 2,
                BuildingKind::Airlock | BuildingKind::Corridor => 3,
                BuildingKind::Laser | BuildingKind::Telescope | BuildingKind::ControlCenter => 4,
                BuildingKind::Canteen | BuildingKind::BioDome => 5,
                _ => 6,
            });
            let mut budget = total_p_avail;
            for idx in order {
                let b = &mut world.buildings[idx];
                if !b.enabled || b.condition <= 5.0 {
                    continue;
                }
                let demand = (-b.power_delta(pb1_lander)).max(0.0)
                    + comp_power_by_building.get(&b.id).copied().unwrap_or(0.0);
                if demand <= 0.0 || budget + 0.01 >= demand {
                    b.powered = true;
                    budget -= demand;
                }
            }
        }

        let mut w_gen = 0.0f32;
        let mut w_use = 0.0f32;
        let mut w_cap = 0.0f32;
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
            w_cap += b.water_storage();
        }

        let has_water_tank_backup = w_cap > 0.0 && world.stats.water_stored > 0.5;
        if (w_gen >= w_use && w_gen > 0.0) || has_water_tank_backup {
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
        total_p_rate += p_rate;
        total_w_gen += w_gen;
        total_w_use += w_use;
        total_w_cap += w_cap;
    }

    let airlock_states: Vec<(Pos, bool)> = world
        .buildings
        .iter()
        .filter(|b| b.built)
        .filter_map(|b| match b.kind {
            BuildingKind::Airlock => Some((b.origin, b.is_operational())),
            BuildingKind::ColonyShip if !pb1_lander => {
                Some((Pos::new(b.origin.x + 1, b.origin.y + 2), b.is_operational()))
            }
            _ => None,
        })
        .collect();
    for (p, operational) in airlock_states {
        if world.in_bounds(p) {
            world.tile_mut(p).walkable = operational;
        }
    }

    let mut int_adj: HashMap<u32, Vec<u32>> = HashMap::new();
    let interior_indices: Vec<usize> = world
        .buildings
        .iter()
        .enumerate()
        .filter(|(_, b)| {
            b.built && (b.kind.is_interior() || (!pb1_lander && b.kind == BuildingKind::ColonyShip))
        })
        .map(|(i, _)| i)
        .collect();

    for &i in &interior_indices {
        let bid_i = world.buildings[i].id;
        int_adj.entry(bid_i).or_default();
        for &j in &interior_indices {
            if i >= j {
                continue;
            }
            let bi = &world.buildings[i];
            let bj = &world.buildings[j];
            if bi.kind == BuildingKind::ColonyShip || bj.kind == BuildingKind::ColonyShip {
                continue;
            }
            if buildings_connected_by_interior(world, bi, bj) {
                int_adj.entry(bi.id).or_default().push(bj.id);
                int_adj.entry(bj.id).or_default().push(bi.id);
            }
        }
    }

    let mut visited_bld: HashSet<u32> = HashSet::new();
    let mut total_o2_cap = 0.0f32;
    let mut total_o2_use = 0.0f32;

    for &i in &interior_indices {
        let start_id = world.buildings[i].id;
        if visited_bld.contains(&start_id) {
            continue;
        }
        let mut comp_ids = Vec::new();
        let mut q = VecDeque::new();
        visited_bld.insert(start_id);
        q.push_back(start_id);
        while let Some(u) = q.pop_front() {
            comp_ids.push(u);
            if let Some(nbs) = int_adj.get(&u) {
                for &v in nbs {
                    if !visited_bld.contains(&v) {
                        visited_bld.insert(v);
                        q.push_back(v);
                    }
                }
            }
        }

        let mut hops: HashMap<u32, u8> = HashMap::new();
        let mut bq: VecDeque<(u32, u8)> = VecDeque::new();
        let mut o2_cap = 0.0f32;
        let mut o2_use = 0.0f32;

        for &bid in &comp_ids {
            if let Some(b) = world.building(bid) {
                if b.enabled {
                    o2_use += b.oxygen_use();
                    if b.is_operational() && b.oxygen_capacity(pb1_lander) > 0.0 {
                        o2_cap += b.oxygen_capacity(pb1_lander);
                        hops.insert(bid, 0);
                        bq.push_back((bid, 0));
                    }
                }
            }
        }
        total_o2_cap += o2_cap;
        total_o2_use += o2_use;

        while let Some((u, h)) = bq.pop_front() {
            if let Some(nbs) = int_adj.get(&u) {
                for &v in nbs {
                    let is_corr = world
                        .building(v)
                        .map(|b| b.kind == BuildingKind::Corridor)
                        .unwrap_or(false);
                    let nh = if is_corr { h } else { h.saturating_add(1) };
                    if nh <= OXYGEN_MAX_HOPS {
                        let prev = hops.get(&v).copied().unwrap_or(u8::MAX);
                        if nh < prev {
                            hops.insert(v, nh);
                            bq.push_back((v, nh));
                        }
                    }
                }
            }
        }

        if o2_cap > 0.0 {
            let mut reachable: Vec<(u8, u32)> = comp_ids
                .iter()
                .filter_map(|&bid| hops.get(&bid).map(|&h| (h, bid)))
                .collect();
            reachable.sort_by_key(|&(h, bid)| {
                let kind_p = world
                    .building(bid)
                    .map(|b| match b.kind {
                        BuildingKind::OxygenGenerator | BuildingKind::ColonyShip => 0,
                        BuildingKind::Corridor => 1,
                        _ => 2,
                    })
                    .unwrap_or(3);
                (h, kind_p, bid)
            });

            let mut remaining_o2 = o2_cap;
            for (_, bid) in reachable {
                let Some((req, tiles)) = world.building(bid).map(|b| {
                    let ts = if b.kind == BuildingKind::ColonyShip {
                        vec![b.center_pos()]
                    } else {
                        b.all_tiles()
                    };
                    (b.oxygen_use(), ts)
                }) else {
                    continue;
                };
                if req <= 0.0 || remaining_o2 + 0.01 >= req {
                    if let Some(b) = world.building_mut(bid) {
                        b.pressurized = true;
                    }
                    remaining_o2 -= req;
                    for p in tiles {
                        if world.in_bounds(p) && world.tile_at(p).is_interior {
                            world.tile_mut(p).is_pressurized = true;
                        }
                    }
                }
            }
        }
    }

    world.stats.power_gen = total_p_gen;
    world.stats.power_use = total_p_use;
    world.stats.power_cap = total_p_cap;
    world.stats.power_throughput = total_p_rate;
    world.stats.power_stored = world.stats.power_stored.clamp(0.0, total_p_cap);
    world.stats.water_gen = total_w_gen;
    world.stats.water_use = total_w_use;
    world.stats.water_cap = total_w_cap;
    world.stats.water_stored = world.stats.water_stored.clamp(0.0, total_w_cap);
    world.stats.oxygen_cap = total_o2_cap;
    world.stats.oxygen_use = total_o2_use;
    world.grid_dirty = false;
}

fn buildings_connected_by_interior(world: &World, a: &Building, b: &Building) -> bool {
    if !buildings_touch(a, b) {
        return false;
    }
    for p in a.all_tiles() {
        if !world.in_bounds(p) || !world.tile_at(p).is_interior {
            continue;
        }
        for nb in p.neighbors4() {
            if b.contains(nb) && world.in_bounds(nb) && world.tile_at(nb).is_interior {
                return true;
            }
        }
    }
    false
}

pub fn effective_building_power(
    kind: BuildingKind,
    tier: BuildingTier,
    pb1_lander: bool,
    solar_factor: f32,
    wind_factor: f32,
) -> f32 {
    let base = kind.power_delta_for(tier, pb1_lander);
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

    for fx in &mut world.effects {
        match fx {
            VisualEffect::LaserBeam { ttl, .. }
            | VisualEffect::LightningBolt { ttl, .. }
            | VisualEffect::MeteorImpact { ttl, .. }
            | VisualEffect::GunShot { ttl, .. }
            | VisualEffect::FieldHeal { ttl, .. } => *ttl -= dt,
        }
    }
    world.effects.retain(|fx| match fx {
        VisualEffect::LaserBeam { ttl, .. }
        | VisualEffect::LightningBolt { ttl, .. }
        | VisualEffect::MeteorImpact { ttl, .. }
        | VisualEffect::GunShot { ttl, .. }
        | VisualEffect::FieldHeal { ttl, .. } => *ttl > 0.0,
    });

    step_environment(world, dt);

    let cur_solar = world.env.effective_solar_factor(&world.config);
    world.day_sunshine_accum += cur_solar;
    world.day_sunshine_samples += 1;

    if world.stats.power_cap > 0.0 {
        let raw_net = world.stats.power_gen - world.stats.power_use;
        let max_rate = world.stats.power_throughput.max(0.0);
        let clamped_net = raw_net.clamp(-max_rate, max_rate);
        let prev_empty = world.stats.power_stored <= 0.5;
        world.stats.power_stored =
            (world.stats.power_stored + clamped_net * dt).clamp(0.0, world.stats.power_cap);
        let now_empty = world.stats.power_stored <= 0.5;
        if prev_empty != now_empty {
            world.grid_dirty = true;
        }
    }

    if world.stats.water_cap > 0.0 {
        let w_net = world.stats.water_gen - world.stats.water_use;
        let prev_empty = world.stats.water_stored <= 0.5;
        world.stats.water_stored =
            (world.stats.water_stored + w_net * dt).clamp(0.0, world.stats.water_cap);
        let now_empty = world.stats.water_stored <= 0.5;
        if prev_empty != now_empty {
            world.grid_dirty = true;
        }
    }

    world.network_timer += dt;
    if world.network_timer >= 0.35 {
        world.network_timer = 0.0;
        rebuild_grid_and_networks(world);
    }

    if world.alert_level != BaseAlertLevel::None && !world.has_operational_control_center() {
        world.alert_level = BaseAlertLevel::None;
        world.push_log(
            "Control Center offline — Base Alert cancelled!",
            pal::DANGER,
        );
    }

    let pure_pb1 = world.config.is_pure_pb1();
    let storm_wear = match world.env.storm_phase {
        StormPhase::Active { intensity, .. } => 0.35 * intensity,
        _ => 0.0,
    };
    for b in &mut world.buildings {
        if b.laser_cooldown > 0.0 {
            b.laser_cooldown = (b.laser_cooldown - dt).max(0.0);
        }
        if b.built && b.enabled && b.kind.degrades_in_mode(pure_pb1) && b.condition > 0.0 {
            let prev_broken = b.condition <= 5.0;
            let extra = if b.kind.is_exterior() || b.kind == BuildingKind::Airlock {
                storm_wear
            } else {
                0.0
            };
            let base_wear = if b.kind == BuildingKind::Airlock {
                0.10
            } else {
                0.16
            };
            b.condition = (b.condition - (base_wear + extra) * dt).max(0.0);
            if !prev_broken && b.condition <= 5.0 {
                world.grid_dirty = true;
            }
        }
    }

    step_item_durability(world, dt);

    if world.config.effective_reputation() && world.reputation < 30.0 {
        let scale = (world.config.rep_morale_penalty_pm as f32) / 1000.0;
        if scale > 0.0 {
            let severity = (30.0 - world.reputation) / 30.0;
            let morale_loss = 0.45 * severity * scale * dt;
            for a in &mut world.agents {
                if a.kind.is_human() && !a.hostile && !a.is_tourist && !a.is_distress_guest {
                    a.morale = (a.morale - morale_loss).max(0.0);
                }
            }
        }
    }

    step_visitors_and_traders(world, dt);
    step_distress_calls(world, dt);
    step_plague(world, dt);
    step_components_passive(world, dt);
    crate::ai::step_agents(world, dt);

    refresh_counts(world);
    check_game_over(world);
    world.history_timer += dt;
    if world.history_timer >= 4.0 {
        world.history_timer = 0.0;
        record_history_sample(world);
    }
}

fn check_game_over(world: &mut World) {
    if world.game_over.is_some() {
        return;
    }
    let lost = match world.config.effective_game_over() {
        GameOverCondition::LastHumanDies => world.stats.colonist_count == 0,
        GameOverCondition::AllUnitsLost => {
            world.stats.colonist_count == 0 && world.stats.bot_count == 0
        }
    };
    if lost {
        let reason = match world.config.effective_game_over() {
            GameOverCondition::LastHumanDies => "All human colonists have perished.".to_string(),
            GameOverCondition::AllUnitsLost => {
                "All colonists and autonomous robots have been lost.".to_string()
            }
        };
        world.game_over = Some(GameOverSummary {
            reason: reason.clone(),
            days_survived: world.env.day_count,
            peak_colonists: world.peak_colonists,
            meteors_intercepted: world.meteors_intercepted,
            raiders_defeated: world.raiders_defeated,
            rescues_completed: world.rescues_completed,
        });
        world.paused = true;
        world.play_sfx(Sfx::GameOver);
        world.push_log(format!("GAME OVER: {}", reason), pal::DANGER);
    }
}

fn record_history_sample(world: &mut World) {
    let mut res = [0u16; 14];
    for i in 0..14 {
        res[i] = world.stats.resource_counts[i].min(u16::MAX as usize) as u16;
    }
    world.history.push(HistorySample {
        time_secs: world.sim_time,
        power_net: world.stats.power_gen - world.stats.power_use,
        power_stored: world.stats.power_stored,
        water_net: world.stats.water_gen - world.stats.water_use,
        water_stored: world.stats.water_stored,
        oxygen_cap: world.stats.oxygen_cap,
        sunshine_pct: world.day_sunshine_avg_pct(),
        wind_pct: world.env.effective_wind_factor(&world.config) * 100.0,
        meteors_day: world.day_meteors,
        storms_day: world.day_storms,
        colonists: world.stats.colonist_count.min(u16::MAX as usize) as u16,
        bots: world.stats.bot_count.min(u16::MAX as usize) as u16,
        avg_morale: world.stats.avg_morale,
        avg_health: world.stats.avg_health,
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
        let in_med_cabinet = kind == ResourceKind::MedicalSupplies
            && tile
                .component_id
                .and_then(|cid| world.component(cid))
                .map(|c| c.built && c.kind == ComponentKind::MedicalCabinet)
                .unwrap_or(false);
        let in_sickbay_stretcher = kind == ResourceKind::Stretcher
            && tile
                .building_id
                .and_then(|bid| world.building(bid))
                .map(|b| b.built && b.kind == BuildingKind::SickBay)
                .unwrap_or(false);
        let in_canteen = kind == ResourceKind::Meal
            && tile
                .building_id
                .and_then(|bid| world.building(bid))
                .map(|b| b.built && b.kind == BuildingKind::Canteen)
                .unwrap_or(false);
        if in_storage || in_armory || in_med_cabinet || in_sickbay_stretcher {
            continue;
        }
        let decay = if !tile.is_interior {
            if storm_active { 2.2 } else { 1.0 }
        } else if in_canteen {
            0.03
        } else {
            0.22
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
                "A {} crate decayed! Store crates in a Storage Dome.",
                kind.name()
            ),
            pal::WARN,
        );
    }
}

fn step_plague(world: &mut World, dt: f32) {
    if !world.config.effective_plague() {
        return;
    }
    let mut newly_infected: Vec<(u32, String)> = Vec::new();
    for i in 0..world.agents.len() {
        if !world.agents[i].infected || !world.agents[i].kind.is_human() {
            continue;
        }
        let pos = world.agents[i].pos;
        let is_int = world.tile_at(pos).is_interior;
        world.agents[i].infection_timer += dt;
        if !world.agents[i].hostile {
            world.agents[i].health = (world.agents[i].health - 1.15 * dt).max(0.0);
        }
        if world.agents[i].infection_timer >= 2.8 {
            world.agents[i].infection_timer = 0.0;
            for j in 0..world.agents.len() {
                if i == j || world.agents[j].infected || !world.agents[j].kind.is_human() {
                    continue;
                }
                let opos = world.agents[j].pos;
                if opos.manhattan(pos) <= 2 && world.tile_at(opos).is_interior == is_int {
                    let spread_roll = world.event_rand_f32();
                    if spread_roll < 0.22 {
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
    world.env.day_time += dt / DAY_LENGTH_SECS;
    if world.env.day_time >= 1.0 {
        world.env.day_time -= 1.0;
        world.env.day_count += 1;
        world.day_sunshine_accum = 0.0;
        world.day_sunshine_samples = 0;
        world.day_meteors = 0;
        world.day_storms = 0;
    }

    if world.config.wind_level_pm == 0 {
        world.env.current_wind_factor = 0.0;
    } else {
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
    }

    if let Some(interval) = world.config.eclipse_interval_secs() {
        match world.env.eclipse_phase {
            EclipsePhase::None => {
                world.env.next_eclipse_timer -= dt;
                if world.env.next_eclipse_timer <= 0.0 {
                    let is_day = !world.config.day_night_enabled
                        || world.env.daylight_curve(&world.config) > 0.35;
                    if is_day {
                        let dur = 22.0 + world.event_rand_f32() * 16.0;
                        world.env.eclipse_phase = EclipsePhase::Active {
                            time_left: dur,
                            duration: dur,
                        };
                        world.env.next_eclipse_timer =
                            interval * (0.75 + 0.50 * world.event_rand_f32());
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
                    let kind = if world.event_rand_f32() < world.config.electric_storm_chance() {
                        StormKind::Electric
                    } else {
                        StormKind::Dust
                    };
                    let intensity = 0.15 + 0.85 * world.event_rand_f32();
                    let warn_time = if world.stats.radio_manned { 24.0 } else { 15.0 };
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
                    let evac_msg = if world.config.effective_auto_evac() {
                        "Evacuating indoors automatically!"
                    } else {
                        "Raise Yellow Alert (A:Y) at Control Center to evacuate!"
                    };
                    world.push_log(
                        format!(
                            "WARNING: {} {} in {:.0}s — {}",
                            sev,
                            kind.name(),
                            warn_time,
                            evac_msg
                        ),
                        pal::WARN,
                    );
                    if world.config.effective_auto_pause() {
                        world.paused = true;
                        world.auto_pause_reason = Some(format!("{} approaching!", kind.name()));
                    }
                }
            }
            StormPhase::Warning {
                kind,
                intensity,
                mut time_left,
            } => {
                time_left -= dt;
                if time_left <= 0.0 {
                    let dur = 28.0 + 22.0 * world.event_rand_f32();
                    world.env.storm_phase = StormPhase::Active {
                        kind,
                        intensity,
                        time_left: dur,
                    };
                    world.env.lightning_timer = 2.5;
                    world.day_storms = world.day_storms.saturating_add(1);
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
                let human_dps = 1.6 + 2.2 * intensity;
                let bot_dps = 2.0 + 2.2 * intensity;
                for i in 0..world.agents.len() {
                    if world.agents[i].inside_mine.is_some() {
                        continue;
                    }
                    let pos = world.agents[i].pos;
                    let t = world.tile_at(pos);
                    if !t.is_interior && !t.is_airlock {
                        let a = &mut world.agents[i];
                        if a.kind.is_human() {
                            a.health = (a.health - human_dps * dt).max(0.0);
                        } else {
                            a.integrity = (a.integrity - bot_dps * dt).max(0.0);
                        }
                    }
                }
                if kind == StormKind::Electric {
                    world.env.lightning_timer -= dt;
                    if world.env.lightning_timer <= 0.0 {
                        world.env.lightning_timer =
                            (4.8 - 2.2 * intensity) + world.event_rand_f32() * 2.2;
                        trigger_lightning_strike(world);
                    }
                }
                if time_left <= 0.0 {
                    world.env.storm_phase = StormPhase::Clear;
                    world.env.next_storm_timer = interval * (0.72 + 0.56 * world.event_rand_f32());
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
            world.env.next_meteor_timer = interval * (0.65 + 0.70 * world.event_rand_f32());
            spawn_incoming_meteor(world);
        }
    }
    step_meteors(world, dt);
}

fn trigger_lightning_strike(world: &mut World) {
    let target = if !world.buildings.is_empty() {
        let idx = world.event_rand_range(world.buildings.len());
        let c = world.buildings[idx].center_pos();
        let ox = (world.event_rand_range(17) as i32) - 8;
        let oy = (world.event_rand_range(17) as i32) - 8;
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
            world.stats.power_stored =
                (world.stats.power_stored + 140.0).min(world.stats.power_cap);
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
        if world.agents[i].inside_mine.is_some() {
            continue;
        }
        let pos = world.agents[i].pos;
        let t = world.tile_at(pos);
        if !t.is_interior && !t.is_airlock && pos.manhattan(target) <= 2 {
            let a = &mut world.agents[i];
            if a.kind.is_human() {
                a.health = (a.health - 28.0).max(0.0);
            } else {
                a.integrity = (a.integrity - 32.0).max(0.0);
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
        let idx = world.event_rand_range(world.buildings.len());
        let c = world.buildings[idx].center_pos();
        let ox = (world.event_rand_range(13) as i32) - 6;
        let oy = (world.event_rand_range(13) as i32) - 6;
        let cand = Pos::new(c.x + ox, c.y + oy);
        if world.in_bounds(cand) {
            cand
        } else {
            c
        }
    } else {
        Pos::new(0, 0)
    };

    let (detected, lead, checked_pairs) = if world.config.uses_pb1_telescopes() {
        let pairs = world.stats.telescope_effective_pairs;
        let prob = World::pb1_detection_prob_for_pairs(pairs);
        let det = prob > 0.0 && world.event_rand_f32() < prob;
        let lead_t = if det { 13.5 } else { 5.5 };
        (det, lead_t, pairs)
    } else {
        let has_scope = world.stats.telescope_count > 0;
        let det = if has_scope && world.stats.telescope_manned {
            true
        } else if has_scope {
            world.event_rand_f32() < 0.65
        } else {
            false
        };
        let lead_t = if det && world.stats.telescope_manned {
            13.5
        } else if det {
            9.0
        } else {
            5.5
        };
        (det, lead_t, 0)
    };

    let id = world.alloc_id();
    world.meteors.push(IncomingMeteor {
        id,
        target,
        time_to_impact: lead,
        max_time: lead,
        detected,
        checked_pairs,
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
        if world.config.effective_auto_pause() {
            world.paused = true;
            world.auto_pause_reason = Some(format!(
                "Meteor detected heading for ({}, {})!",
                target.x, target.y
            ));
        }
    }
}

fn step_meteors(world: &mut World, dt: f32) {
    if world.meteors.is_empty() {
        return;
    }
    let pb1_scopes = world.config.uses_pb1_telescopes();
    let has_scope = world.stats.telescope_count > 0;
    let manned_scope = world.stats.telescope_manned;
    let current_pairs = world.stats.telescope_effective_pairs;
    let laser_range = if pb1_scopes {
        LASER_DEFENSE_RADIUS
    } else if manned_scope {
        48.0
    } else {
        30.0
    };

    let mut newly_detected: Vec<(u32, Pos)> = Vec::new();
    if pb1_scopes {
        let len = world.meteors.len();
        for i in 0..len {
            if !world.meteors[i].detected && current_pairs > world.meteors[i].checked_pairs {
                let p_old = World::pb1_detection_prob_for_pairs(world.meteors[i].checked_pairs);
                let p_new = World::pb1_detection_prob_for_pairs(current_pairs);
                let cond_p = ((p_new - p_old) / (1.0 - p_old).max(0.01)).clamp(0.0, 1.0);
                world.meteors[i].checked_pairs = current_pairs;
                if world.event_rand_f32() < cond_p {
                    world.meteors[i].detected = true;
                    newly_detected.push((world.meteors[i].id, world.meteors[i].target));
                }
            }
        }
    }

    let mut intercepted_ids = HashSet::new();
    let mut impacts: Vec<Pos> = Vec::new();
    let mut laser_logs: Vec<String> = Vec::new();
    let mut fired_laser = false;
    let mut intercepted_count = 0u32;

    for (_, pos) in newly_detected {
        laser_logs.push(format!(
            "Engineer on Telescope Console spotted incoming meteor toward ({}, {})!",
            pos.x, pos.y
        ));
    }

    for m in &mut world.meteors {
        m.time_to_impact -= dt;
        if !pb1_scopes && !m.detected && has_scope && manned_scope {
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
                intercepted_count += 1;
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
    world.meteors_intercepted += intercepted_count;
    if fired_laser {
        world.play_sfx(Sfx::LaserFire);
    }
    for msg in laser_logs {
        world.push_log(msg, pal::UI_ACCENT);
    }

    for pos in impacts {
        world.day_meteors = world.day_meteors.saturating_add(1);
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
            if a.inside_mine.is_some() {
                continue;
            }
            if a.pos.manhattan(pos) <= 2 {
                if a.kind.is_human() {
                    a.health = (a.health - 45.0).max(0.0);
                } else {
                    a.integrity = (a.integrity - 55.0).max(0.0);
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
// Visitors, Traders & Distress Calls (Event RNG Stream)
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

fn check_picky_visitor_requirements(world: &mut World, incoming: usize) -> Result<(), &'static str> {
    if !world.config.effective_picky_visitors() {
        return Ok(());
    }
    if world.event_rand_range(100) < 55 {
        return Ok(());
    }
    let (canteen_fountain, canteen_table, total_bunks, quiet_dorm) = world.visitor_amenity_summary();
    let need_tables = world.event_rand_range(100) < 55;
    let need_dorm = world.event_rand_range(100) < 70;
    let need_quiet_dorm = need_dorm && world.event_rand_range(100) < 38;
    if !canteen_fountain {
        return Err("powered Canteen with Water Fountain");
    }
    if need_tables && !canteen_table {
        return Err("Canteen Dining Tables");
    }
    if need_dorm && total_bunks < world.stats.colonist_count + incoming {
        return Err("Dormitory with enough Bunks");
    }
    if need_quiet_dorm && !quiet_dorm {
        return Err("quiet 1-exit Dormitory");
    }
    Ok(())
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
        if let Some(tr) = world.active_trader.take() {
            if let Some(ref pt) = tr.pending_trade {
                refund_pending_trade(world, tr.pad_id, pt);
            }
        }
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
        let plague_prob = world.config.plague_probability();
        let plague_roll = plague_prob > 0.0 && world.event_rand_f32() < plague_prob;

        match skind {
            ShuttleKind::Tourist if is_hostile => {
                let idx = world.event_rand_range(COLONIST_NAMES.len());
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
                let idx = world.event_rand_range(COLONIST_NAMES.len());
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
                let idx = world.event_rand_range(COLONIST_NAMES.len());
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
                    let idx = world.event_rand_range(COLONIST_NAMES.len());
                    let num = 1 + world.event_rand_range(9);
                    let name = format!("{}-{}", COLONIST_NAMES[idx], num);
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

    if !matches!(world.env.storm_phase, StormPhase::Clear) {
        return;
    }

    let radio_boost = if world.stats.radio_manned { 1.35 } else { 1.0 };
    let rep_boost = if world.config.effective_reputation() {
        0.65 + (world.reputation / 100.0) * 0.70
    } else {
        1.0
    };

    if world.active_trader.is_none() {
        if let Some(base_trader_int) = world.config.trader_interval_secs() {
            if let Some((pad_id, is_large)) = find_free_pad(world, true) {
                world.trader_timer -= dt * radio_boost * rep_boost;
                if world.trader_timer <= 0.0 {
                    world.trader_timer = base_trader_int * (0.75 + 0.50 * world.event_rand_f32());
                    spawn_trader_ship(world, pad_id, is_large);
                }
            }
        }
    }

    if world.recruitment.allow_visitors && world.visitors_base_ready() {
        if let Some(base_interval) = world.config.visitor_interval_secs() {
            if let Some((pad_id, is_large)) = find_free_pad(world, true) {
                world.visitor_timer -= dt * radio_boost * rep_boost;
                if world.visitor_timer <= 0.0 {
                    world.visitor_timer = base_interval * (0.75 + 0.50 * world.event_rand_f32());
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
                    let rep_raid_scale = (world.config.rep_raid_effect_pm as f32) / 1000.0;
                    let rep_raid_mod =
                        if world.config.effective_reputation() && rep_raid_scale > 0.0 {
                            if world.config.rep_raid_inverted {
                                ((world.reputation - 50.0) / 50.0 * 0.22 * rep_raid_scale)
                                    .clamp(-0.08, 0.35)
                            } else {
                                ((50.0 - world.reputation) / 50.0 * 0.22 * rep_raid_scale)
                                    .clamp(-0.08, 0.35)
                            }
                        } else {
                            0.0
                        };
                    let hostile_prob = (world.config.intruder_probability()
                        + wealth_risk_bonus
                        + rep_raid_mod)
                        .clamp(0.0, 0.95);
                    let hostile_roll = world.config.intruder_risk_pm > 0
                        && world.event_rand_f32() < hostile_prob;

                    if hostile_roll {
                        let base_band = if is_large { 2 } else { 1 };
                        let wealth_extra = if world.config.dynamic_raiders {
                            ((wealth / 95.0) * scale).floor() as u8
                        } else {
                            0
                        };
                        let fame_extra = if world.config.effective_reputation()
                            && world.config.rep_raid_inverted
                            && world.reputation >= 75.0
                        {
                            1
                        } else {
                            0
                        };
                        let max_band = if is_large { 8 } else { 4 };
                        let band_size = (base_band
                            + wealth_extra
                            + fame_extra
                            + (world.event_rand_range(2) as u8))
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
                    } else if can_accept_settlers && world.event_rand_f32() < 0.78 {
                        let cap = if is_large { 4 } else { 2 };
                        let room = (world.recruitment.max_colonists as usize)
                            .saturating_sub(world.stats.colonist_count)
                            .min(cap) as u8;
                        let count = room.max(1);
                        match check_picky_visitor_requirements(world, count as usize) {
                            Ok(()) => {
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
                            }
                            Err(missing) => {
                                world.push_log(
                                    format!(
                                        "Picky settler shuttle bypassed orbit (wanted {}).",
                                        missing
                                    ),
                                    pal::UI_MUTED,
                                );
                            }
                        }
                    } else {
                        let count = if is_large {
                            3
                        } else {
                            1 + (world.event_rand_range(2) as u8)
                        };
                        match check_picky_visitor_requirements(world, count as usize) {
                            Ok(()) => {
                                let sid = world.alloc_id();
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
                                let fee = (count as u16) * 3;
                                let dest = preferred_storage_tile(world).unwrap_or_else(|| {
                                    find_drop_pos(world, Pos::new(0, 0), false)
                                });
                                spawn_coins(world, fee, dest);
                                world.push_log(
                                    format!("Tourist shuttle docked (+¢{} landing fee).", fee),
                                    pal::UI_ACCENT,
                                );
                            }
                            Err(missing) => {
                                world.push_log(
                                    format!(
                                        "Picky tourists skipped landing (wanted {}).",
                                        missing
                                    ),
                                    pal::UI_MUTED,
                                );
                            }
                        }
                    }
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

    let rep_shift = if world.config.effective_reputation() {
        ((world.reputation - 50.0) * 0.55) as i32
    } else {
        0
    };
    let tier_roll = (world.event_rand_range(100) as i32 - rep_shift).clamp(0, 99);
    let base_price_mult = if tier_roll < 30 {
        0.70 + world.event_rand_f32() * 0.14
    } else if tier_roll < 70 {
        0.94 + world.event_rand_f32() * 0.16
    } else {
        1.22 + world.event_rand_f32() * 0.24
    };

    let mut stock = [0u8; 13];
    let mult = if is_large { 2 } else { 1 };
    let allow_stretchers = world.config.effective_stretchers();
    for idx in 0..13 {
        let kind = ResourceKind::TRADEABLE[idx];
        if kind == ResourceKind::Stretcher && !allow_stretchers {
            stock[idx] = 0;
            continue;
        }
        let base_max = match kind {
            ResourceKind::Metal | ResourceKind::Bioplastic | ResourceKind::Meal => 8,
            ResourceKind::Ore | ResourceKind::Starch | ResourceKind::Vegetables => 6,
            ResourceKind::Stretcher => 2,
            _ => 4,
        };
        stock[idx] = ((world.event_rand_range(base_max) + 1) * mult) as u8;
    }

    let allow_huge = world.config.effective_huge_tier();
    let mut avail_patents: Vec<PatentKind> = PatentKind::ALL
        .iter()
        .copied()
        .filter(|p| (allow_huge || !p.is_huge()) && !world.unlocked_patents.contains(p))
        .collect();
    let mut offered = Vec::new();
    let want_patents = if is_large { 4 } else { 2 };
    for _ in 0..want_patents {
        if avail_patents.is_empty() {
            break;
        }
        let i = world.event_rand_range(avail_patents.len());
        offered.push(avail_patents.remove(i));
    }

    let name_idx = world.event_rand_range(TRADER_NAMES.len());
    let name = TRADER_NAMES[name_idx].to_string();
    let offer = TraderOffer {
        shuttle_id,
        pad_id,
        name: name.clone(),
        base_price_mult,
        time_left: stay,
        stock,
        sell_cart: [0; 13],
        buy_cart: [0; 13],
        patents: offered,
        selected_patents: Vec::new(),
        pending_trade: None,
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
    if !world.config.effective_distress_and_rep() {
        return;
    }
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
        spawn_coins(world, payout, drop_pos);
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
                "Distress vessel {} departed! Aided {}/{} needs -> +¢{} Coins & +{:.0} Rep!",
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
        || !world.visitors_base_ready()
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
    world.distress_timer = 75.0 + world.event_rand_f32() * 55.0;
    let mut pool = DistressAidKind::ALL.to_vec();
    let need_count = 2 + world.event_rand_range(3);
    let mut needs = Vec::with_capacity(need_count);
    for _ in 0..need_count {
        let i = world.event_rand_range(pool.len());
        needs.push(pool.remove(i));
    }
    let vidx = world.event_rand_range(VESSEL_NAMES.len());
    let survivors = (1 + world.event_rand_range(3)) as u8;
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
    let mut roll = world.event_rand_range(total as usize) as u32;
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
    let veg_cap = world.manufacture_limits.get(ManufactureLimits::IDX_VEG);
    let starch_cap = world.manufacture_limits.get(ManufactureLimits::IDX_STARCH);
    let herb_cap = world.manufacture_limits.get(ManufactureLimits::IDX_HERB);
    let meal_cap = world.manufacture_limits.get(ManufactureLimits::IDX_MEAL);
    let op_map: HashMap<u32, bool> = world
        .buildings
        .iter()
        .map(|b| (b.id, b.is_operational()))
        .collect();

    for c in &mut world.components {
        if !c.built || c.priority == 0 {
            continue;
        }
        let host_ok = op_map.get(&c.building_id).copied().unwrap_or(false);
        if !host_ok {
            continue;
        }
        if c.kind == ComponentKind::MealMaker
            && !c.loaded_inputs.is_empty()
            && meal_count < meal_cap
        {
            c.work_progress += dt;
            if c.work_progress >= c.kind.work_time() {
                c.work_progress = 0.0;
                c.loaded_inputs.clear();
                spawns.push((ResourceKind::Meal, c.pos));
            }
        }
        if c.kind.is_crop_pad() {
            let under_cap = match c.kind {
                ComponentKind::VegPad => veg_count < veg_cap,
                ComponentKind::StarchPad => starch_count < starch_cap,
                ComponentKind::MedicinalPad => herb_count < herb_cap,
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
    let mut col_count = 0usize;
    let mut morale_sum = 0.0f32;
    let mut health_sum = 0.0f32;
    let mut downed = 0usize;
    for a in &world.agents {
        if a.kind.is_human() && !a.hostile && !a.is_tourist && !a.is_distress_guest {
            col_count += 1;
            morale_sum += a.morale;
            health_sum += a.health;
        }
        if a.downed && !a.hostile {
            downed += 1;
        }
    }
    world.stats.colonist_count = col_count;
    if col_count > world.peak_colonists {
        world.peak_colonists = col_count;
    }
    world.stats.avg_morale = if col_count > 0 {
        morale_sum / col_count as f32
    } else {
        0.0
    };
    world.stats.avg_health = if col_count > 0 {
        health_sum / col_count as f32
    } else {
        0.0
    };
    world.stats.downed_count = downed;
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

    world.stats.resource_counts = [0; 14];
    for item in &world.items {
        world.stats.resource_counts[item.kind.idx()] += item.amount as usize;
    }

    world.stats.has_control_center = world.has_operational_control_center();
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

    let pb1_scopes = world.config.uses_pb1_telescopes();
    let count_manned = |kind: ComponentKind, engineer_only: bool| -> usize {
        world
            .components
            .iter()
            .filter(|c| {
                c.built
                    && c.kind == kind
                    && c.occupied_by
                        .and_then(|aid| world.agent(aid))
                        .map(|a| {
                            a.pos == c.pos
                                && (!engineer_only
                                    || a.kind == AgentKind::Human(ColonistRole::Engineer))
                        })
                        .unwrap_or(false)
                    && world
                        .building(c.building_id)
                        .map(|b| b.is_operational())
                        .unwrap_or(false)
            })
            .count()
    };

    let sec_cnt = count_manned(ComponentKind::SecurityConsole, false);
    let scope_cnt = count_manned(ComponentKind::TelescopeConsole, pb1_scopes);
    let radio_cnt = count_manned(ComponentKind::RadioConsole, false);

    world.stats.security_manned = sec_cnt > 0;
    world.stats.telescope_manned_count = scope_cnt;
    world.stats.telescope_effective_pairs = world.stats.telescope_count.min(scope_cnt);
    world.stats.telescope_manned = scope_cnt > 0;
    world.stats.radio_manned = radio_cnt > 0;
}

