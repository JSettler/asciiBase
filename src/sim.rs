use std::collections::{HashMap, HashSet, VecDeque};

use crate::config::{GameConfig, RecruitmentPolicy, StartMode};
use crate::types::{
    pal, Agent, AgentKind, AgentTask, BotKind, Building, BuildingKind, ColonistRole, ColonyStats,
    Component, ComponentKind, EclipsePhase, EnvironmentState, IncomingMeteor, ItemEntity, Pos,
    ResourceKind, Selection, StormKind, StormPhase, Terrain, VisitorShuttle, VisualEffect, World,
    DAY_LENGTH_SECS, LINK_RADIUS,
};

const COLONIST_NAMES: &[&str] = &[
    "Alex", "Rhea", "Lin", "Tarek", "Vera", "Milo", "Sora", "Kael", "Nadia", "Orin", "Zara",
    "Dax", "Elena", "Juno", "Theo", "Maya", "Cyrus", "Nora", "Ivo", "Lyra", "Sven", "Amina",
    "Ronan", "Tessa", "Kira", "Devon", "Hana", "Leo", "Freya", "Omar", "Yuki", "Bram",
];

pub fn create_world(config: GameConfig) -> World {
    let seed = 0x5EED_BA5E_1337_CAFEu64
        ^ ((config.initial_crew as u64) << 16)
        ^ ((config.solar_level as u64) << 8)
        ^ (config.wind_level as u64);

    let storm_timer = config
        .danger_level
        .storm_interval_secs()
        .map(|s| s * 0.75)
        .unwrap_or(9999.0);
    let meteor_timer = config
        .danger_level
        .meteor_interval_secs()
        .map(|s| s * 0.85)
        .unwrap_or(9999.0);
    let eclipse_timer = config
        .eclipse_level
        .interval_secs()
        .map(|s| s * 0.70)
        .unwrap_or(9999.0);
    let visitor_timer = config
        .visitor_rate
        .interval_secs()
        .map(|s| s * 0.50)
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
        effects: Vec::new(),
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
        grid_dirty: true,
        network_timer: 0.0,
    };

    // Pre-generate central chunks around the landing basin
    world.ensure_chunks_in_rect(-36, -36, 36, 36);

    match config.start_mode {
        StartMode::FreshLanding => setup_fresh_landing(&mut world),
        StartMode::StarterOutpost => setup_starter_outpost(&mut world),
    }

    rebuild_grid_and_networks(&mut world);
    world.stats.power_stored = world.stats.power_cap * 0.80;
    refresh_counts(&mut world);

    match config.start_mode {
        StartMode::FreshLanding => {
            world.push_log(
                "Colony Lander touchdown! Build an Airlock + O2 Generator, Power, Water, and Canteen first.",
                pal::UI_ACCENT,
            );
            world.push_log(
                "Tip: The Lander provides emergency O2 & shelter. Demolish it later for extra Metal & Bioplastic.",
                pal::GOOD,
            );
        }
        StartMode::StarterOutpost => {
            world.push_log(
                "Starter Outpost online. Build a Landing Pad to recruit settlers & a Control Center for defenses.",
                pal::UI_ACCENT,
            );
        }
    }

    world
}

pub fn post_load_init(world: &mut World) {
    world.chunks.clear();
    world.effects.clear();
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
    // 3x3 Colony Lander centered at (0, 0) -> tiles (-1..=1, -1..=1)
    // Center (0, 0) is pressurized emergency cabin; (0, 1) is airlock hatch.
    add_prebuilt_building(world, BuildingKind::ColonyShip, Pos::new(-1, -1));

    // Unpack initial ship supplies around the Lander perimeter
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
        (ResourceKind::Metal, res.metal),
        (ResourceKind::Bioplastic, res.bioplastic),
        (ResourceKind::Meal, res.meals),
        (ResourceKind::Spares, res.spares),
        (ResourceKind::MedicalSupplies, res.med_supplies),
        (ResourceKind::Semiconductors, res.semiconductors),
    ];
    let mut slot = 0usize;
    for (kind, count) in initial_cargo {
        for _ in 0..count {
            let p = cargo_ring[slot % cargo_ring.len()];
            spawn_item(world, kind, p);
            slot += 1;
        }
    }

    // Spawn configured starting crew near the Lander hatch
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
    // Pressurized core & living layout centered around (0, 0)
    add_prebuilt_building(world, BuildingKind::OxygenGenerator, Pos::new(-1, -1));
    add_prebuilt_building(world, BuildingKind::Corridor, Pos::new(-2, 0));
    add_prebuilt_building(world, BuildingKind::Corridor, Pos::new(0, -2));
    add_prebuilt_building(world, BuildingKind::Corridor, Pos::new(0, 2));
    add_prebuilt_building(world, BuildingKind::Corridor, Pos::new(2, 0));
    add_prebuilt_building(world, BuildingKind::Airlock, Pos::new(3, 0));

    let canteen = add_prebuilt_building(world, BuildingKind::Canteen, Pos::new(-7, -2));
    let biodome = add_prebuilt_building(world, BuildingKind::BioDome, Pos::new(-2, -7));
    let dorm = add_prebuilt_building(world, BuildingKind::Dormitory, Pos::new(-2, 3));
    add_prebuilt_building(world, BuildingKind::Storage, Pos::new(-7, 3));

    // Exterior power & water infrastructure
    add_prebuilt_building(world, BuildingKind::SolarPanel, Pos::new(5, -6));
    add_prebuilt_building(world, BuildingKind::WaterExtractor, Pos::new(5, 3));
    add_prebuilt_building(world, BuildingKind::PowerCollector, Pos::new(6, -1));
    add_prebuilt_building(world, BuildingKind::WindTurbine, Pos::new(9, -4));

    // Starter interior components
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

    // Initial supplies inside Storage Dome (-6..=-4, 4..=6)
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
        (ResourceKind::Metal, res.metal),
        (ResourceKind::Bioplastic, res.bioplastic),
        (ResourceKind::Spares, res.spares),
        (ResourceKind::MedicalSupplies, res.med_supplies),
        (ResourceKind::Semiconductors, res.semiconductors),
        (ResourceKind::Vegetables, 2),
    ];
    let mut slot = 0usize;
    for (kind, count) in starter_items {
        for _ in 0..count {
            spawn_item(world, kind, storage_slots[slot % storage_slots.len()]);
            slot += 1;
        }
    }

    // Meals in Canteen
    let canteen_slots = [
        Pos::new(-6, 0),
        Pos::new(-5, 0),
        Pos::new(-4, 0),
        Pos::new(-6, 1),
    ];
    for i in 0..res.meals as usize {
        spawn_item(world, ResourceKind::Meal, canteen_slots[i % canteen_slots.len()]);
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
            // Starter Guards land equipped with a sidearm
            if role == ColonistRole::Guard {
                if let Some(a) = world.agent_mut(id) {
                    a.armed = true;
                }
            }
        }
    }

    let bot_order = [
        BotKind::Carrier,
        BotKind::Worker,
        BotKind::Constructor,
        BotKind::Driller,
    ];
    for i in 0..world.config.starter_bots as usize {
        let bkind = bot_order[i % bot_order.len()];
        let pos = spawns[spawn_idx % spawns.len()];
        spawn_idx += 1;
        spawn_bot_silent(world, bkind, pos);
    }
}

fn add_prebuilt_building(world: &mut World, kind: BuildingKind, origin: Pos) -> u32 {
    let id = world.alloc_id();
    world.buildings.push(Building {
        id,
        kind,
        origin,
        built: true,
        delivered: kind.cost().to_vec(),
        build_progress: kind.build_work(),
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
    world.components.push(Component {
        id,
        kind,
        building_id,
        pos,
        built: true,
        delivered: kind.cost().to_vec(),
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
    world.push_log(format!("Assembled {} ({})", name, kind.name()), pal::GOOD);
    id
}

pub fn spawn_item(world: &mut World, kind: ResourceKind, pos: Pos) -> u32 {
    let id = world.alloc_id();
    world.items.push(ItemEntity {
        id,
        kind,
        pos,
        reserved_by: None,
        carried_by: None,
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

pub fn centered_origin(kind: BuildingKind, center: Pos) -> Pos {
    let (w, h) = kind.size();
    Pos::new(center.x - w / 2, center.y - h / 2)
}

pub fn can_place_building(
    world: &World,
    kind: BuildingKind,
    origin: Pos,
) -> Result<(), &'static str> {
    let (w, h) = kind.size();
    let mut has_ore = false;

    for dy in 0..h {
        for dx in 0..w {
            let p = Pos::new(origin.x + dx, origin.y + dy);
            if !world.in_bounds(p) {
                return Err("Out of map bounds");
            }
            let tile = world.tile_at(p);
            if tile.building_id.is_some() {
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
    origin: Pos,
) -> Result<u32, &'static str> {
    let (w, h) = kind.size();
    world.ensure_chunks_in_rect(origin.x - 4, origin.y - 4, origin.x + w + 4, origin.y + h + 4);
    can_place_building(world, kind, origin)?;
    let id = world.alloc_id();
    world.buildings.push(Building {
        id,
        kind,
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
    world.push_log(format!("Queued blueprint: {}", kind.name()), pal::UI_ACCENT);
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
        let name = b.kind.name();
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
                spawn_item(world, res, drop_pos);
            }
        }
    } else if let Some(&(res, _)) = comp.kind.cost().first() {
        spawn_item(world, res, drop_pos);
    }
    for res in comp.loaded_inputs {
        spawn_item(world, res, drop_pos);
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
    clear_tasks_for_building(world, building_id);

    world.grid_dirty = true;
    rebuild_grid_and_networks(world);

    let drop_pos = find_drop_pos(world, b.center_pos(), false);
    if !b.built {
        for (res, count) in b.delivered {
            for _ in 0..count {
                spawn_item(world, res, drop_pos);
            }
        }
    } else if b.kind == BuildingKind::ColonyShip {
        // Recycling the Colony Lander yields generous salvage just like PB1
        for _ in 0..4 {
            spawn_item(world, ResourceKind::Metal, drop_pos);
            spawn_item(world, ResourceKind::Bioplastic, drop_pos);
        }
        world.push_log(
            "Salvaged Colony Lander for 4 Metal & 4 Bioplastic!",
            pal::GOOD,
        );
        return true;
    } else if let Some(&(res, _)) = b.kind.cost().first() {
        spawn_item(world, res, drop_pos);
    }

    world.push_log(format!("Demolished {}", b.kind.name()), pal::WARN);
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

pub fn rebuild_grid_and_networks(world: &mut World) {
    // 1) Reset tile overlay metadata across all loaded chunks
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

    // 2) Stamp buildings onto tiles
    let b_snapshot: Vec<(u32, BuildingKind, Pos, bool)> = world
        .buildings
        .iter()
        .map(|b| (b.id, b.kind, b.origin, b.built))
        .collect();

    let mut interior_seed_tiles: Vec<Pos> = Vec::new();

    for &(bid, kind, origin, built) in &b_snapshot {
        let (bw, bh) = kind.size();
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
                if kind == BuildingKind::ColonyShip {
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
                    // Solid built exterior equipment
                    tile.walkable = false;
                }
            }
        }
    }

    // 3) Automatically punch doors between connected built domes, corridors, and airlocks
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

    // 4) Stamp interior components
    let c_snapshot: Vec<(u32, Pos)> = world.components.iter().map(|c| (c.id, c.pos)).collect();
    for (cid, pos) in c_snapshot {
        if world.in_bounds(pos) {
            world.tile_mut(pos).component_id = Some(cid);
        }
    }

    // 5) Build utility network links (Kruskal MST per cluster)
    let n = world.buildings.len();
    let mut raw_edges: Vec<(f32, usize, usize)> = Vec::new();
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];

    for i in 0..n {
        let (ax, ay) = world.buildings[i].center_f32();
        for j in (i + 1)..n {
            let (bx, by) = world.buildings[j].center_f32();
            let d = ((ax - bx).powi(2) + (ay - by).powi(2)).sqrt();
            let touching = buildings_touch(&world.buildings[i], &world.buildings[j]);
            if d <= LINK_RADIUS || touching {
                raw_edges.push((d, i, j));
                adj[i].push(j);
                adj[j].push(i);
            }
        }
    }
    raw_edges.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

    let mut parent: Vec<usize> = (0..n).collect();
    world.links.clear();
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

    // 6) Power & Water distribution per connected cluster (with live Solar & Wind scaling)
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
            let pd = effective_building_power(b.kind, solar_factor, wind_factor);
            if pd > 0.0 {
                p_gen += pd;
            } else if pd < 0.0 {
                p_use += -pd;
            }
            p_use += comp_power_by_building.get(&b.id).copied().unwrap_or(0.0);
            p_cap += b.kind.power_storage();
        }

        let has_battery_backup = p_cap > 0.0 && world.stats.power_stored > 0.5;
        if p_gen >= p_use || has_battery_backup {
            for &idx in &cluster {
                let b = &mut world.buildings[idx];
                if b.enabled && b.condition > 5.0 {
                    b.powered = true;
                }
            }
        } else {
            let mut order = cluster.clone();
            order.sort_by_key(|&i| match world.buildings[i].kind {
                BuildingKind::OxygenGenerator | BuildingKind::ColonyShip => 0,
                BuildingKind::WaterExtractor => 1,
                BuildingKind::Airlock | BuildingKind::Corridor => 2,
                BuildingKind::Laser | BuildingKind::Telescope | BuildingKind::ControlCenter => 3,
                BuildingKind::Canteen | BuildingKind::BioDome => 4,
                _ => 5,
            });
            let mut budget = p_gen;
            for idx in order {
                let b = &mut world.buildings[idx];
                if !b.enabled || b.condition <= 5.0 {
                    continue;
                }
                let demand = (-b.kind.power_delta()).max(0.0)
                    + comp_power_by_building.get(&b.id).copied().unwrap_or(0.0);
                if demand <= 0.0 || budget + 0.01 >= demand {
                    b.powered = true;
                    budget -= demand;
                }
            }
        }

        // Water distribution within the same cluster
        let mut w_gen = 0.0f32;
        let mut w_use = 0.0f32;
        for &idx in &cluster {
            let b = &world.buildings[idx];
            if !b.enabled || b.condition <= 5.0 {
                continue;
            }
            let wd = b.kind.water_delta();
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
                let demand = (-b.kind.water_delta()).max(0.0);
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

    // 7) Pressurized Oxygen flood-fill across physically connected interior tiles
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
                    o2_use += b.kind.oxygen_use();
                    if b.is_operational() && b.kind.oxygen_capacity() > 0.0 {
                        o2_cap += b.kind.oxygen_capacity();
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
                    let req = b.kind.oxygen_use();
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

pub fn effective_building_power(kind: BuildingKind, solar_factor: f32, wind_factor: f32) -> f32 {
    match kind {
        BuildingKind::SolarPanel => kind.power_delta() * solar_factor,
        BuildingKind::WindTurbine => kind.power_delta() * wind_factor,
        _ => kind.power_delta(),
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

pub fn step_world(world: &mut World, dt: f32) {
    world.sim_time += dt;

    if world.grid_dirty {
        rebuild_grid_and_networks(world);
        eject_trapped_agents(world);
    }

    // 1) Update visual effects decay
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

    // 3) Charge or drain Power Collectors based on live surplus/deficit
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

    // 4) Periodic infrastructure recalculation (reflects live solar/wind curves)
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

    // 6) Visitors, Landing Pads & Disguised Intruder detection
    step_visitors(world, dt);

    // 7) Automatic Meal Makers & passive Bio-Dome crop growth
    step_components_passive(world, dt);

    // 8) Step Colonists, Bots & Intruders
    crate::ai::step_agents(world, dt);

    // 9) Refresh live HUD stats & console statuses
    refresh_counts(world);
}

fn step_environment(world: &mut World, dt: f32) {
    // Day/Night progression
    if world.config.day_night_enabled {
        world.env.day_time += dt / DAY_LENGTH_SECS;
        if world.env.day_time >= 1.0 {
            world.env.day_time -= 1.0;
            world.env.day_count += 1;
        }
    }

    // Variable Wind calculation
    world.env.wind_phase += dt * 0.24;
    let wp = world.env.wind_phase;
    let wave = 0.65 * wp.sin() + 0.35 * (wp * 2.37 + 1.1).sin();
    let amp = world.config.wind_variability.amplitude();
    let base_wind = world.config.wind_multiplier() * (1.0 + wave * amp).max(0.15);

    world.env.current_wind_factor = match world.env.storm_phase {
        StormPhase::Clear => base_wind,
        StormPhase::Warning { intensity, .. } => base_wind * (1.25 + 0.35 * intensity),
        StormPhase::Active { intensity, .. } => {
            // Heavier storms yield significantly more wind turbine power (1.9x to 3.4x)
            let surge = 1.9 + 1.5 * intensity;
            (base_wind * surge).max(world.config.wind_multiplier() * (1.7 + 1.4 * intensity))
        }
    };

    // Gas Giant Eclipses
    if let Some(interval) = world.config.eclipse_level.interval_secs() {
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
                        world.push_log(
                            "GAS GIANT ECLIPSE: Planetary shadow blocking solar power!",
                            pal::WARN,
                        );
                    } else {
                        // Wait briefly until daylight for a noticeable eclipse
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

    // Storms (Dust & Electric)
    if world.config.storms_enabled {
        if let Some(interval) = world.config.danger_level.storm_interval_secs() {
            match world.env.storm_phase {
                StormPhase::Clear => {
                    world.env.next_storm_timer -= dt;
                    if world.env.next_storm_timer <= 0.0 {
                        let kind =
                            if world.rand_f32() < world.config.danger_level.electric_storm_chance()
                            {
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
                    // Outdoor exposure hazard to both colonists and robots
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

                    // Electric Storm Lightning Bolts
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
    }

    // Meteors & Telescope/Laser Interception
    if let Some(interval) = world.config.danger_level.meteor_interval_secs() {
        world.env.next_meteor_timer -= dt;
        if world.env.next_meteor_timer <= 0.0 {
            world.env.next_meteor_timer = interval * (0.65 + 0.70 * world.rand_f32());
            spawn_incoming_meteor(world);
        }
    }

    step_meteors(world, dt);
}

fn trigger_lightning_strike(world: &mut World) {
    // Pick a target near one of the colony's buildings (or near origin)
    let target = if !world.buildings.is_empty() {
        let idx = world.rand_range(world.buildings.len());
        let c = world.buildings[idx].center_pos();
        let ox = (world.rand_range(17) as i32) - 8;
        let oy = (world.rand_range(17) as i32) - 8;
        Pos::new(c.x + ox, c.y + oy)
    } else {
        Pos::new(0, 0)
    };

    // Check if an operational Lightning Rod protects & captures this bolt (radius 14)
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

    // Unshielded lightning strike!
    let hit_f = (target.x as f32 + 0.5, target.y as f32 + 0.5);
    world.effects.push(VisualEffect::LightningBolt {
        target: hit_f,
        captured: false,
        ttl: 0.55,
    });

    let mut damaged_name: Option<&'static str> = None;
    for b in &mut world.buildings {
        if b.built && b.center_pos().manhattan(target) <= 3 {
            b.condition = (b.condition - 24.0).max(0.0);
            damaged_name = Some(b.kind.name());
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

    for m in &mut world.meteors {
        m.time_to_impact -= dt;

        // Live detection if a Telescope Console becomes manned while meteor is inbound
        if !m.detected && has_scope && manned_scope {
            m.detected = true;
            laser_logs.push(format!(
                "Telescope spotted incoming meteor toward ({}, {})!",
                m.target.x, m.target.y
            ));
        }

        // Anti-Meteor Laser interception for detected meteors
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

    for msg in laser_logs {
        world.push_log(msg, pal::UI_ACCENT);
    }

    for pos in impacts {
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

fn step_visitors(world: &mut World, dt: f32) {
    // 1) If Security Console is actively manned, immediately expose any disguised intruders
    if world.stats.security_manned {
        let mut exposed = Vec::new();
        for a in &mut world.agents {
            if a.hostile && a.disguised {
                a.disguised = false;
                a.status_text = "EXPOSED INTRUDER!".to_string();
                exposed.push(a.name.clone());
            }
        }
        for name in exposed {
            world.push_log(
                format!("SECURITY ALERT: Guard console exposed armed intruder {}!", name),
                pal::DANGER,
            );
        }
    }

    // 2) Step docked shuttles disembarking passengers
    let mut spawns: Vec<(u32, bool)> = Vec::new();
    for s in &mut world.shuttles {
        s.stay_timer -= dt;
        if s.passengers_left > 0 {
            s.spawn_timer -= dt;
            if s.spawn_timer <= 0.0 {
                s.passengers_left -= 1;
                s.spawn_timer = 1.6;
                spawns.push((s.pad_id, s.is_hostile));
                if s.is_hostile && world.stats.security_manned {
                    s.revealed_hostile = true;
                }
            }
        }
    }
    world
        .shuttles
        .retain(|s| s.stay_timer > 0.0 || s.passengers_left > 0);

    for (pad_id, is_hostile) in spawns {
        let Some(pad_center) = world.building(pad_id).map(|b| b.center_pos()) else {
            continue;
        };
        let pos = find_drop_pos(world, pad_center, false);
        if is_hostile {
            let detected = world.stats.security_manned;
            let name = format!("Raider-{}", 10 + (world.next_rand() % 89));
            spawn_agent(
                world,
                name.clone(),
                AgentKind::Human(ColonistRole::Worker),
                pos,
                true,
                !detected,
            );
            if detected {
                world.push_log(
                    format!("SECURITY ALERT: Armed intruder {} detected on Landing Pad!", name),
                    pal::DANGER,
                );
            }
        } else if let Some(role) = pick_recruited_role(world) {
            let idx = world.rand_range(COLONIST_NAMES.len());
            let name = format!("{}-{}", COLONIST_NAMES[idx], 1 + (world.next_rand() % 9));
            spawn_agent(world, name.clone(), AgentKind::Human(role), pos, false, false);
            world.push_log(
                format!("New settler arrived: {} ({})", name, role.name()),
                pal::GOOD,
            );
        }
    }

    // 3) Schedule incoming visitor shuttles if a Landing Pad is available
    let Some(base_interval) = world.config.visitor_rate.interval_secs() else {
        return;
    };
    if !world.recruitment.allow_visitors
        || !matches!(world.env.storm_phase, StormPhase::Clear)
    {
        return;
    }

    let free_pad = world
        .buildings
        .iter()
        .find(|b| {
            b.kind == BuildingKind::LandingPad
                && b.is_operational()
                && !world.shuttles.iter().any(|s| s.pad_id == b.id)
        })
        .map(|b| b.id);

    let Some(pad_id) = free_pad else {
        return;
    };

    let radio_boost = if world.stats.radio_manned { 1.35 } else { 1.0 };
    world.visitor_timer -= dt * radio_boost;
    if world.visitor_timer > 0.0 {
        return;
    }
    world.visitor_timer = base_interval * (0.75 + 0.50 * world.rand_f32());

    let can_accept_settlers = world.stats.colonist_count < world.recruitment.max_colonists as usize
        && world.recruitment.total_weight() > 0;
    let hostile_roll = world.rand_f32() < world.config.intruder_risk.probability();

    if !can_accept_settlers && !hostile_roll {
        return;
    }

    let is_hostile = hostile_roll;
    let passengers = if is_hostile {
        1 + (world.rand_range(2) as u8)
    } else {
        let room = (world.recruitment.max_colonists as usize)
            .saturating_sub(world.stats.colonist_count)
            .min(2) as u8;
        room.max(1)
    };

    let id = world.alloc_id();
    let detected_now = is_hostile && world.stats.security_manned;
    world.shuttles.push(VisitorShuttle {
        id,
        pad_id,
        stay_timer: 10.0,
        is_hostile,
        revealed_hostile: detected_now,
        passengers_left: passengers,
        spawn_timer: 1.5,
    });

    if detected_now {
        world.push_log(
            "SECURITY ALERT: Hostile raider ship touched down on Landing Pad!",
            pal::DANGER,
        );
    } else {
        world.push_log("Visitor shuttle touched down on Landing Pad.", pal::UI_ACCENT);
    }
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

        if c.kind == ComponentKind::MealMaker && !c.loaded_inputs.is_empty() && meal_count < 28 {
            c.work_progress += dt;
            if c.work_progress >= c.kind.work_time() {
                c.work_progress = 0.0;
                c.loaded_inputs.clear();
                spawns.push((ResourceKind::Meal, c.pos));
            }
        }

        if c.kind.is_crop_pad() {
            let under_cap = match c.kind {
                ComponentKind::VegPad => veg_count < 22,
                ComponentKind::StarchPad => starch_count < 20,
                ComponentKind::MedicinalPad => herb_count < 14,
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
        spawn_item(world, res, pos);
    }
}

pub fn refresh_counts(world: &mut World) {
    world.stats.colonist_count = world
        .agents
        .iter()
        .filter(|a| a.kind.is_human() && !a.hostile)
        .count();
    world.stats.bot_count = world.agents.iter().filter(|a| a.kind.is_bot()).count();
    world.stats.hostile_count = world
        .agents
        .iter()
        .filter(|a| a.hostile && !a.disguised)
        .count();

    world.stats.resource_counts = [0; 12];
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

