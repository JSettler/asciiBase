use std::cmp::{Ordering, Reverse};
use std::collections::{BinaryHeap, HashMap, HashSet, VecDeque};
use crate::config::{JobCategory, ManufactureLimits};
use crate::sim;
use crate::sound::Sfx;
use crate::types::{
    add_delivered, pal, AgentKind, AgentTask, BotKind, Building, BuildingKind, ColonistRole,
    ComponentKind, DistressAidKind, Pos, ResourceKind, VisualEffect, World, AIRLOCK_CYCLE_SECS,
    MED_CABINET_CAP, STORAGE_CRATES_PER_TILE,
};

pub fn step_agents(world: &mut World, dt: f32) {
    reconcile_reservations(world);

    // During active evacuations, process agents strictly in Airlock Priority order
    // (Medics first -> other Humans -> Bots -> Carrier Bots last)
    let mut agent_ids: Vec<u32> = world.agents.iter().map(|a| a.id).collect();
    if world.active_evacuation() {
        agent_ids.sort_by_key(|&id| {
            world
                .agent(id)
                .map(|a| {
                    let prio = if a.hostile { 99 } else { a.kind.airlock_priority() };
                    (prio, a.id)
                })
                .unwrap_or((99, id))
        });
    }

    for id in agent_ids {
        if world.agent(id).is_none() {
            continue;
        }
        update_needs(world, id, dt);
        if world
            .agent(id)
            .map(|a| {
                (a.kind.is_human() && a.health <= 0.0) || (a.kind.is_bot() && a.integrity <= 0.0)
            })
            .unwrap_or(false)
        {
            continue;
        }
        check_urgent_interrupt(world, id);
        step_agent_task(world, id, dt);
        smooth_render_pos(world, id, dt);
    }

    // Handle defeated intruders, perished colonists, and broken-down bots (0% integrity)
    let dead: Vec<(u32, String, Pos, Option<u32>, bool, bool, bool)> = world
        .agents
        .iter()
        .filter(|a| {
            (a.kind.is_human() && a.health <= 0.0) || (a.kind.is_bot() && a.integrity <= 0.0)
        })
        .map(|a| {
            (
                a.id,
                a.name.clone(),
                a.pos,
                a.carrying,
                a.hostile,
                a.is_tourist || a.is_distress_guest,
                a.kind.is_bot(),
            )
        })
        .collect();

    for (aid, name, pos, carried, hostile, is_guest, is_bot) in dead {
        if let Some(iid) = carried {
            if let Some(it) = world.item_mut(iid) {
                it.carried_by = None;
                it.reserved_by = None;
                it.pos = pos;
            }
            sim::consolidate_coin_crate_at(world, iid);
        }
        world.agents.retain(|a| a.id != aid);
        if is_bot {
            world.play_sfx(Sfx::Demolish);
            world.push_log(
                format!(
                    "ALERT: {} broke down permanently (0% integrity)! Build Auto-Repair Pods.",
                    name
                ),
                pal::DANGER,
            );
        } else if hostile {
            world.raiders_defeated += 1;
            world.push_log(format!("Armed intruder {} neutralized!", name), pal::GOOD);
        } else if is_guest {
            sim::adjust_reputation(world, -6.0);
            world.play_sfx(Sfx::AlertDanger);
            world.push_log(
                format!("ALERT: Colony visitor {} perished!", name),
                pal::DANGER,
            );
        } else {
            world.play_sfx(Sfx::AlertDanger);
            world.push_log(format!("ALERT: Colonist {} has perished!", name), pal::DANGER);
        }
    }

    reconcile_reservations(world);
}

fn reconcile_reservations(world: &mut World) {
    let mut active_items: HashSet<(u32, u32)> = HashSet::new();
    let mut active_carried: HashSet<(u32, u32)> = HashSet::new();
    let mut active_comps: HashSet<(u32, u32)> = HashSet::new();
    let mut active_carried_patients: HashSet<u32> = HashSet::new();

    for a in &world.agents {
        if let Some(iid) = a.carrying {
            active_items.insert((iid, a.id));
            active_carried.insert((iid, a.id));
        }
        match a.task {
            AgentTask::Eat { item_id, .. }
            | AgentTask::DeliverToBuilding { item_id, .. }
            | AgentTask::DeliverToComponent { item_id, .. }
            | AgentTask::DeliverToTrader { item_id, .. }
            | AgentTask::HaulToStorage { item_id, .. }
            | AgentTask::EquipGun { item_id } => {
                active_items.insert((item_id, a.id));
            }
            AgentTask::TreatPatient { med_item, .. }
            | AgentTask::FieldEmergencyTreat { med_item, .. } => {
                if let Some(iid) = med_item {
                    active_items.insert((iid, a.id));
                }
            }
            AgentTask::StretcherRescueLead {
                patient_id,
                stretcher_item,
                loaded,
                dest_bed,
                ..
            } => {
                active_items.insert((stretcher_item, a.id));
                if loaded {
                    active_carried_patients.insert(patient_id);
                }
                if let Some(bed_id) = dest_bed {
                    active_comps.insert((bed_id, a.id));
                }
            }
            AgentTask::RepairBuilding { spares_item, .. }
            | AgentTask::RepairBot { spares_item, .. }
            | AgentTask::RepairDistressShip { spares_item, .. } => {
                if let Some(iid) = spares_item {
                    active_items.insert((iid, a.id));
                }
            }
            _ => {}
        }
        match a.task {
            AgentTask::Drink { comp_id }
            | AgentTask::Sleep { comp_id }
            | AgentTask::Relax { comp_id, .. }
            | AgentTask::SeekHeal { comp_id }
            | AgentTask::RechargeBot { comp_id }
            | AgentTask::OperateComponent { comp_id }
            | AgentTask::ManConsole { comp_id, .. } => {
                active_comps.insert((comp_id, a.id));
            }
            _ => {}
        }
    }

    for it in &mut world.items {
        if let Some(aid) = it.reserved_by {
            if !active_items.contains(&(it.id, aid)) {
                it.reserved_by = None;
            }
        }
        if let Some(aid) = it.carried_by {
            if !active_carried.contains(&(it.id, aid)) {
                it.carried_by = None;
            }
        }
    }
    for c in &mut world.components {
        if let Some(aid) = c.occupied_by {
            if !active_comps.contains(&(c.id, aid)) {
                c.occupied_by = None;
            }
        }
    }
    for a in &mut world.agents {
        if a.carried_by_rescue && !active_carried_patients.contains(&a.id) {
            a.carried_by_rescue = false;
        }
    }
}

fn update_needs(world: &mut World, agent_id: u32, dt: f32) {
    let classic = world.config.is_classic();
    let allow_stretchers = world.config.effective_stretchers();
    let Some((pos, hostile)) = world.agent(agent_id).map(|a| (a.pos, a.hostile)) else {
        return;
    };
    let tile = world.tile_at(pos);
    let (is_interior, is_airlock, is_pressurized, tile_walkable) = (
        tile.is_interior,
        tile.is_airlock,
        tile.is_pressurized,
        tile.walkable,
    );
    let mut newly_downed_name: Option<String> = None;

    {
        let Some(a) = world.agent_mut(agent_id) else {
            return;
        };
        // Always tick airlock cycling timer regardless of task state so units never freeze
        if a.airlock_timer > 0.0 {
            a.airlock_timer = (a.airlock_timer - dt).max(0.0);
        }
        if a.attack_cooldown > 0.0 {
            a.attack_cooldown = (a.attack_cooldown - dt).max(0.0);
        }
        if (a.is_tourist || a.is_distress_guest) && a.stay_timer > 0.0 {
            a.stay_timer = (a.stay_timer - dt).max(0.0);
        }

        match a.kind {
            AgentKind::Human(_) => {
                if is_interior && a.inside_mine.is_none() {
                    a.in_suit = false;
                } else if !is_airlock {
                    a.in_suit = true;
                }
                if hostile {
                    if is_pressurized {
                        a.oxygen = (a.oxygen + 24.0 * dt).min(100.0);
                    } else if !is_airlock {
                        a.oxygen = (a.oxygen - 1.0 * dt).max(0.0);
                        if a.oxygen <= 0.1 {
                            a.health = (a.health - 4.0 * dt).max(0.0);
                        }
                    }
                    return;
                }
                if is_pressurized && a.inside_mine.is_none() {
                    a.oxygen = (a.oxygen + 30.0 * dt).min(100.0);
                } else if is_airlock && tile_walkable {
                    // Functional Airlock chamber prevents O2 suffocation while cycling
                    a.oxygen = (a.oxygen + 4.0 * dt).min(100.0);
                } else if is_interior && a.inside_mine.is_none() {
                    a.oxygen = (a.oxygen - 3.8 * dt).max(0.0);
                } else if a.carried_by_rescue {
                    a.oxygen = (a.oxygen - 0.35 * dt).max(0.0);
                } else {
                    a.oxygen = (a.oxygen - 1.55 * dt).max(0.0);
                }

                let sleeping = matches!(a.task, AgentTask::Sleep { .. }) || a.downed;
                a.nutrition = (a.nutrition - (if sleeping { 0.22 } else { 0.42 }) * dt).max(0.0);
                a.hydration = (a.hydration - (if sleeping { 0.28 } else { 0.52 }) * dt).max(0.0);
                if !sleeping {
                    a.sleep = (a.sleep - 0.36 * dt).max(0.0);
                }
                if !matches!(a.task, AgentTask::Relax { .. }) {
                    let morale_drain = if a.nutrition < 25.0 || a.hydration < 25.0 || a.sleep < 20.0
                    {
                        0.68
                    } else {
                        0.20
                    };
                    a.morale = (a.morale - morale_drain * dt).max(0.0);
                }

                if a.oxygen <= 0.1 {
                    let rate = if a.carried_by_rescue { 0.6 } else { 3.5 };
                    a.health = (a.health - rate * dt).max(0.0);
                }
                if a.nutrition <= 0.1 {
                    a.health = (a.health - 1.0 * dt).max(0.0);
                }
                if a.hydration <= 0.1 {
                    a.health = (a.health - 1.2 * dt).max(0.0);
                }
                if a.sleep <= 0.1 {
                    a.health = (a.health - 0.25 * dt).max(0.0);
                }

                // Downed outdoor rescue state (only when Stretchers are enabled)
                if allow_stretchers
                    && !a.downed
                    && !is_interior
                    && a.inside_mine.is_none()
                    && a.health > 0.0
                    && (a.health <= 22.0 || (a.oxygen <= 10.0 && a.health <= 44.0))
                {
                    a.downed = true;
                    newly_downed_name = Some(a.name.clone());
                }
                if a.downed
                    && is_pressurized
                    && !a.carried_by_rescue
                    && a.health >= 28.0
                    && a.oxygen >= 45.0
                {
                    a.downed = false;
                }

                if !classic
                    && !a.infected
                    && !a.downed
                    && a.oxygen > 60.0
                    && a.nutrition > 40.0
                    && a.hydration > 40.0
                    && a.health > 65.0
                {
                    a.health = (a.health + 0.38 * dt).min(100.0);
                }
            }
            AgentKind::Bot(_) => {
                a.in_suit = false;
                let drain = if matches!(a.task, AgentTask::Idle | AgentTask::RechargeBot { .. }) {
                    0.04
                } else {
                    0.24
                };
                if !matches!(a.task, AgentTask::RechargeBot { .. }) {
                    a.integrity = (a.integrity - drain * dt).max(0.0);
                }
            }
        }
    }

    if let Some(name) = newly_downed_name {
        abort_task(world, agent_id);
        // Never allow a collapsed colonist to stay jammed inside an Airlock tile:
        // stumble them onto an adjacent interior floor tile (or exterior tile) immediately!
        if is_airlock {
            let safe_nudge = pos
                .neighbors4()
                .into_iter()
                .find(|&n| {
                    world.in_bounds(n) && world.tile_at(n).is_interior && world.tile_at(n).walkable
                })
                .or_else(|| {
                    pos.neighbors4().into_iter().find(|&n| {
                        world.in_bounds(n)
                            && !world.tile_at(n).is_airlock
                            && world.tile_at(n).walkable
                    })
                });
            if let Some(np) = safe_nudge {
                let landed_inside = world.tile_at(np).is_interior;
                if let Some(a) = world.agent_mut(agent_id) {
                    a.pos = np;
                    a.render_x = np.x as f32;
                    a.render_y = np.y as f32;
                    if landed_inside {
                        a.in_suit = false;
                        a.downed = false;
                        a.task = AgentTask::Idle;
                        a.status_text = "Stumbled indoors — needs Sick Bay!".to_string();
                        world.push_log(
                            format!("{} barely stumbled through the Airlock indoors!", name),
                            pal::WARN,
                        );
                        return;
                    }
                }
            }
        }
        if let Some(a) = world.agent_mut(agent_id) {
            a.task = AgentTask::Downed;
            a.status_text = "DOWNED — Needs Field Med / Stretcher!".to_string();
        }
        world.play_sfx(Sfx::MedRescue);
        world.push_log(
            format!(
                "EMERGENCY: {} collapsed outdoors! Dispatching Medic & 2-unit Stretcher rescue!",
                name
            ),
            pal::DANGER,
        );
    }
}

fn check_urgent_interrupt(world: &mut World, agent_id: u32) {
    let Some((
        kind,
        pos,
        hostile,
        downed,
        inside_mine,
        infected,
        o2,
        hp,
        nutr,
        hydr,
        slp,
        task,
    )) = world.agent(agent_id).map(|a| {
        (
            a.kind,
            a.pos,
            a.hostile,
            a.downed,
            a.inside_mine,
            a.infected,
            a.oxygen,
            a.health,
            a.nutrition,
            a.hydration,
            a.sleep,
            a.task.clone(),
        )
    })
    else {
        return;
    };

    if hostile || downed || inside_mine.is_some() {
        return;
    }

    let tile = world.tile_at(pos);
    let evac = world.active_evacuation();
    let doing_rescue = matches!(
        task,
        AgentTask::FieldEmergencyTreat { .. }
            | AgentTask::StretcherRescueLead { .. }
            | AgentTask::StretcherRescueAssist { .. }
    );

    // 1) Guard Bots & Human Guards immediately intercept revealed intruders
    let is_combatant = matches!(
        kind,
        AgentKind::Human(ColonistRole::Guard) | AgentKind::Bot(BotKind::Guard)
    );
    if is_combatant
        && (!kind.is_human() || (hp >= 40.0 && o2 >= 48.0))
        && !matches!(task, AgentTask::FightIntruder { .. } | AgentTask::SeekOxygen)
    {
        if let Some(target_id) = find_nearest_revealed_hostile(world, pos) {
            abort_task(world, agent_id);
            if let Some(a_mut) = world.agent_mut(agent_id) {
                a_mut.task = AgentTask::FightIntruder { target_id };
                a_mut.status_text = "Intercepting Intruder!".to_string();
            }
            return;
        }
    }

    // 2) Active Evacuation (Manual Yellow/Red Alert OR Auto-Evac)
    if evac
        && !tile.is_interior
        && !matches!(
            task,
            AgentTask::SeekShelter
                | AgentTask::SeekOxygen
                | AgentTask::FightIntruder { .. }
                | AgentTask::StretcherRescueLead { loaded: true, .. }
                | AgentTask::StretcherRescueAssist { .. }
        )
    {
        abort_task(world, agent_id);
        if let Some(a_mut) = world.agent_mut(agent_id) {
            a_mut.task = AgentTask::SeekShelter;
            a_mut.status_text = "Evacuating indoors!".to_string();
        }
        return;
    }

    if !kind.is_human() {
        return;
    }

    // 3) Proactive oxygen return before it ever gets critical
    let o2_threshold = if doing_rescue { 32.0 } else { 52.0 };
    if o2 < o2_threshold
        && !tile.is_pressurized
        && !matches!(task, AgentTask::SeekOxygen | AgentTask::SeekShelter)
    {
        abort_task(world, agent_id);
        if let Some(a_mut) = world.agent_mut(agent_id) {
            a_mut.task = AgentTask::SeekOxygen;
            a_mut.status_text = "Seeking Oxygen!".to_string();
        }
        return;
    }

    // Don't interrupt a unit mid-airlock for non-critical hunger/sleep needs — let them step clear first!
    if tile.is_airlock
        || doing_rescue
        || matches!(
            task,
            AgentTask::SeekOxygen
                | AgentTask::SeekShelter
                | AgentTask::Eat { .. }
                | AgentTask::Drink { .. }
                | AgentTask::Sleep { .. }
                | AgentTask::SeekHeal { .. }
                | AgentTask::FightIntruder { .. }
                | AgentTask::DepartToPad { .. }
        )
    {
        return;
    }

    if hp < 54.0 || (infected && hp < 86.0) {
        if let Some(bed_id) = find_available_component(world, pos, ComponentKind::MedicalBed) {
            abort_task(world, agent_id);
            assign_seek_heal(world, agent_id, bed_id);
            return;
        }
    }
    if hydr < 26.0 {
        if let Some(fid) = find_available_component(world, pos, ComponentKind::WaterFountain) {
            abort_task(world, agent_id);
            assign_drink(world, agent_id, fid);
            return;
        }
    }
    if nutr < 26.0 && assign_eat(world, agent_id) {
        return;
    }
    if slp < 20.0 {
        if let Some(bid) = find_available_component(world, pos, ComponentKind::Bunk) {
            abort_task(world, agent_id);
            assign_sleep(world, agent_id, bid);
        }
    }
}

fn abort_task(world: &mut World, agent_id: u32) {
    let old_task = world.agent(agent_id).map(|a| a.task.clone());
    let mut dropped: Option<(u32, Pos)> = None;
    if let Some(a) = world.agent_mut(agent_id) {
        if let Some(iid) = a.carrying.take() {
            dropped = Some((iid, a.pos));
        }
        a.inside_mine = None;
        a.mine_work_timer = 0.0;
        a.mine_has_ore = false;
        a.task = if a.downed {
            AgentTask::Downed
        } else {
            AgentTask::Idle
        };
        a.path.clear();
        a.status_text = if a.downed {
            "DOWNED — Awaiting Rescue!".to_string()
        } else {
            "Idle".to_string()
        };
    }
    if let Some((iid, pos)) = dropped {
        if let Some(it) = world.item_mut(iid) {
            it.carried_by = None;
            it.reserved_by = None;
            it.pos = pos;
        }
        sim::consolidate_coin_crate_at(world, iid);
    }
    if let Some(AgentTask::StretcherRescueLead {
        patient_id,
        partner_id,
        ..
    }) = old_task
    {
        if let Some(p) = world.agent_mut(patient_id) {
            p.carried_by_rescue = false;
        }
        if let Some(partner) = world.agent_mut(partner_id) {
            if matches!(partner.task, AgentTask::StretcherRescueAssist { lead_id, .. } if lead_id == agent_id)
            {
                partner.task = AgentTask::Idle;
                partner.path.clear();
                partner.status_text = "Idle".to_string();
            }
        }
    }
    for c in &mut world.components {
        if c.occupied_by == Some(agent_id) {
            c.occupied_by = None;
        }
    }
}

fn smooth_render_pos(world: &mut World, agent_id: u32, dt: f32) {
    if let Some(a) = world.agent_mut(agent_id) {
        let tx = a.pos.x as f32;
        let ty = a.pos.y as f32;
        let blend = (14.0 * dt).min(1.0);
        a.render_x += (tx - a.render_x) * blend;
        a.render_y += (ty - a.render_y) * blend;
        if (tx - a.render_x).abs() < 0.01 {
            a.render_x = tx;
        }
        if (ty - a.render_y).abs() < 0.01 {
            a.render_y = ty;
        }
    }
}

fn step_agent_task(world: &mut World, agent_id: u32, dt: f32) {
    let Some(task) = world.agent(agent_id).map(|a| a.task.clone()) else {
        return;
    };
    let classic = world.config.is_classic();

    match task {
        AgentTask::Downed => {
            if let Some(a) = world.agent_mut(agent_id) {
                if !a.downed {
                    a.task = AgentTask::Idle;
                    a.status_text = "Recovered".to_string();
                } else {
                    a.status_text = if a.carried_by_rescue {
                        "Being evacuated on Stretcher".to_string()
                    } else {
                        "DOWNED — Awaiting Rescue!".to_string()
                    };
                }
            }
        }
        AgentTask::Idle => {
            // Never park idle inside an Airlock tile — clear the chamber immediately!
            let (pos, al_timer) = {
                let a = world.agent(agent_id).unwrap();
                (a.pos, a.airlock_timer)
            };
            if world.tile_at(pos).is_airlock {
                if al_timer > 0.0 {
                    if let Some(a) = world.agent_mut(agent_id) {
                        a.status_text = "Cycling Airlock".to_string();
                    }
                    return;
                }
                if step_clear_of_airlock(world, agent_id) {
                    return;
                }
            }
            if let Some(a) = world.agent_mut(agent_id) {
                if a.idle_cooldown > 0.0 {
                    a.idle_cooldown -= dt;
                    return;
                }
            }
            pick_new_task(world, agent_id);
        }
        AgentTask::Wander { target } => {
            let (pos, is_bot) = {
                let a = world.agent(agent_id).unwrap();
                (a.pos, a.kind.is_bot())
            };
            if is_bot && world.config.effective_bot_tether() && !world.tile_at(target).is_interior {
                let max_r = world.recruitment.bot_airlock_range as i32;
                let airlocks = airlock_positions(world);
                let out_of_range = if max_r == 0 {
                    !airlocks.is_empty()
                } else {
                    nearest_airlock_dist(&airlocks, target)
                        .map(|(_, d)| d > max_r)
                        .unwrap_or(false)
                };
                if out_of_range {
                    finish_task(world, agent_id, 0.1);
                    return;
                }
            }
            if pos == target {
                finish_task(world, agent_id, 0.8);
                return;
            }
            if !follow_path_to(world, agent_id, &[target], dt, 1.0) {
                finish_task(world, agent_id, 0.6);
            }
        }
        AgentTask::SeekOxygen => {
            let (pos, o2) = {
                let a = world.agent(agent_id).unwrap();
                (a.pos, a.oxygen)
            };
            if world.tile_at(pos).is_pressurized {
                if let Some(a) = world.agent_mut(agent_id) {
                    a.path.clear();
                    a.status_text = "Refilling Oxygen".to_string();
                }
                if o2 >= 95.0 {
                    finish_task(world, agent_id, 0.1);
                }
                return;
            }
            let targets = nearest_pressurized_tiles(world, pos, 8);
            if targets.is_empty() || !follow_path_to(world, agent_id, &targets, dt, 1.0) {
                finish_task(world, agent_id, 0.8);
            }
        }
        AgentTask::SeekShelter => {
            let pos = world.agent(agent_id).unwrap().pos;
            if world.tile_at(pos).is_interior {
                finish_task(world, agent_id, 0.25);
                return;
            }
            if !world.active_evacuation() {
                finish_task(world, agent_id, 0.2);
                return;
            }
            let targets = nearest_shelter_tiles(world, pos, 8);
            if targets.is_empty() || !follow_path_to(world, agent_id, &targets, dt, 1.0) {
                finish_task(world, agent_id, 0.8);
            }
        }
        AgentTask::Eat { item_id, table_pos } => {
            let (pos, carrying, is_distress) = {
                let a = world.agent(agent_id).unwrap();
                (a.pos, a.carrying, a.is_distress_guest)
            };
            if carrying != Some(item_id) {
                let Some(item_pos) = world
                    .item(item_id)
                    .filter(|i| i.carried_by.is_none())
                    .map(|i| i.pos)
                else {
                    finish_task(world, agent_id, 0.2);
                    return;
                };
                if pos == item_pos {
                    pickup_item(world, agent_id, item_id);
                } else if !follow_path_to(world, agent_id, &[item_pos], dt, 1.0) {
                    abort_task(world, agent_id);
                }
            } else {
                let dest = table_pos.unwrap_or(pos);
                if pos == dest {
                    let res_kind = world.item(item_id).map(|i| i.kind);
                    sim::remove_item(world, item_id);
                    if let Some(a) = world.agent_mut(agent_id) {
                        match res_kind {
                            Some(ResourceKind::Meal) => {
                                a.nutrition = (a.nutrition + 70.0).min(100.0);
                                a.morale = (a.morale
                                    + if table_pos.is_some() { 12.0 } else { 5.0 })
                                .min(100.0);
                            }
                            _ => {
                                a.nutrition = (a.nutrition + 38.0).min(100.0);
                                a.morale = (a.morale - 2.0).max(0.0);
                            }
                        }
                    }
                    if is_distress {
                        sim::mark_distress_aid_fulfilled(world, DistressAidKind::Food);
                    }
                    finish_task(world, agent_id, 0.2);
                } else if !follow_path_to(world, agent_id, &[dest], dt, 1.0) {
                    if let Some(a) = world.agent_mut(agent_id) {
                        a.task = AgentTask::Eat {
                            item_id,
                            table_pos: None,
                        };
                        a.path.clear();
                    }
                }
            }
        }
        AgentTask::Drink { comp_id } => {
            let Some((cpos, ok)) = component_operational_pos(world, comp_id) else {
                finish_task(world, agent_id, 0.3);
                return;
            };
            if !ok {
                finish_task(world, agent_id, 0.4);
                return;
            }
            let (pos, is_distress) = {
                let a = world.agent(agent_id).unwrap();
                (a.pos, a.is_distress_guest)
            };
            if pos == cpos {
                if let Some(c) = world.component_mut(comp_id) {
                    c.occupied_by = Some(agent_id);
                }
                let done = if let Some(a) = world.agent_mut(agent_id) {
                    a.hydration = (a.hydration + 34.0 * dt).min(100.0);
                    a.status_text = "Drinking Water".to_string();
                    a.hydration >= 99.0
                } else {
                    true
                };
                if done {
                    if is_distress {
                        sim::mark_distress_aid_fulfilled(world, DistressAidKind::Water);
                    }
                    finish_task(world, agent_id, 0.2);
                }
            } else if !follow_path_to(world, agent_id, &[cpos], dt, 1.0) {
                finish_task(world, agent_id, 0.4);
            }
        }
        AgentTask::Sleep { comp_id } => {
            let Some((cpos, _)) = component_operational_pos(world, comp_id) else {
                finish_task(world, agent_id, 0.3);
                return;
            };
            let (pos, is_distress) = {
                let a = world.agent(agent_id).unwrap();
                (a.pos, a.is_distress_guest)
            };
            if pos == cpos {
                if let Some(c) = world.component_mut(comp_id) {
                    c.occupied_by = Some(agent_id);
                }
                let goal = if is_distress { 86.0 } else { 98.0 };
                let done = if let Some(a) = world.agent_mut(agent_id) {
                    a.sleep = (a.sleep + 16.0 * dt).min(100.0);
                    a.morale = (a.morale + 1.8 * dt).min(100.0);
                    a.status_text = "Sleeping".to_string();
                    a.sleep >= goal
                } else {
                    true
                };
                if done {
                    if is_distress {
                        sim::mark_distress_aid_fulfilled(world, DistressAidKind::Sleep);
                    }
                    finish_task(world, agent_id, 0.2);
                }
            } else if !follow_path_to(world, agent_id, &[cpos], dt, 1.0) {
                finish_task(world, agent_id, 0.4);
            }
        }
        AgentTask::Relax { comp_id, mut timer } => {
            let Some((cpos, ok)) = component_operational_pos(world, comp_id) else {
                finish_task(world, agent_id, 0.3);
                return;
            };
            if !ok {
                finish_task(world, agent_id, 0.4);
                return;
            }
            let (pos, is_distress) = {
                let a = world.agent(agent_id).unwrap();
                (a.pos, a.is_distress_guest)
            };
            if pos == cpos {
                if let Some(c) = world.component_mut(comp_id) {
                    c.occupied_by = Some(agent_id);
                }
                timer -= dt;
                let done = if let Some(a) = world.agent_mut(agent_id) {
                    a.morale = (a.morale + 15.0 * dt).min(100.0);
                    a.status_text = "Relaxing".to_string();
                    a.task = AgentTask::Relax { comp_id, timer };
                    timer <= 0.0 || a.morale >= 96.0
                } else {
                    true
                };
                if done {
                    if is_distress {
                        sim::mark_distress_aid_fulfilled(world, DistressAidKind::Recreation);
                    }
                    finish_task(world, agent_id, 0.2);
                }
            } else if !follow_path_to(world, agent_id, &[cpos], dt, 1.0) {
                finish_task(world, agent_id, 0.4);
            }
        }
        AgentTask::SeekHeal { comp_id } => {
            let Some((cpos, _)) = component_operational_pos(world, comp_id) else {
                finish_task(world, agent_id, 0.3);
                return;
            };
            let (pos, is_distress) = {
                let a = world.agent(agent_id).unwrap();
                (a.pos, a.is_distress_guest)
            };
            if pos == cpos {
                if let Some(c) = world.component_mut(comp_id) {
                    c.occupied_by = Some(agent_id);
                }
                let done = if let Some(a) = world.agent_mut(agent_id) {
                    if !classic && !a.infected {
                        a.health = (a.health + 2.0 * dt).min(100.0);
                        a.status_text = "Resting in Sick Bay".to_string();
                    } else if a.infected {
                        a.status_text = "Quarantined — Awaiting Medic + Meds".to_string();
                    } else {
                        a.status_text = "Awaiting Medic + Med Supplies".to_string();
                    }
                    a.health >= 98.0 && !a.infected
                } else {
                    true
                };
                if done {
                    if is_distress {
                        sim::mark_distress_aid_fulfilled(world, DistressAidKind::Medical);
                    }
                    finish_task(world, agent_id, 0.2);
                }
            } else if !follow_path_to(world, agent_id, &[cpos], dt, 1.0) {
                finish_task(world, agent_id, 0.4);
            }
        }
        AgentTask::TreatPatient {
            patient_id,
            bed_comp,
            med_item,
        } => {
            let Some((pat_pos, pat_hp, pat_inf, pat_distress, pat_in_bed)) =
                world.agent(patient_id).map(|p| {
                    (
                        p.pos,
                        p.health,
                        p.infected,
                        p.is_distress_guest,
                        matches!(p.task, AgentTask::SeekHeal { comp_id } if comp_id == bed_comp),
                    )
                })
            else {
                abort_task(world, agent_id);
                return;
            };
            if !pat_in_bed || (pat_hp >= 99.0 && !pat_inf) {
                abort_task(world, agent_id);
                return;
            }
            let Some(bed_pos) = world.component(bed_comp).map(|c| c.pos) else {
                abort_task(world, agent_id);
                return;
            };
            let (pos, carrying) = {
                let a = world.agent(agent_id).unwrap();
                (a.pos, a.carrying)
            };
            let med_required = classic || pat_inf;
            if let Some(iid) = med_item {
                if carrying != Some(iid) {
                    if let Some(ipos) = world
                        .item(iid)
                        .filter(|i| i.carried_by.is_none())
                        .map(|i| i.pos)
                    {
                        if pos == ipos {
                            pickup_item(world, agent_id, iid);
                        } else if !follow_path_to(world, agent_id, &[ipos], dt, 1.0) {
                            if med_required {
                                abort_task(world, agent_id);
                            } else if let Some(a) = world.agent_mut(agent_id) {
                                a.task = AgentTask::TreatPatient {
                                    patient_id,
                                    bed_comp,
                                    med_item: None,
                                };
                            }
                        }
                        return;
                    } else if med_required {
                        abort_task(world, agent_id);
                        return;
                    } else if let Some(a) = world.agent_mut(agent_id) {
                        a.task = AgentTask::TreatPatient {
                            patient_id,
                            bed_comp,
                            med_item: None,
                        };
                    }
                }
            } else if med_required {
                abort_task(world, agent_id);
                return;
            }

            if pos.manhattan(bed_pos) <= 1 {
                if pat_pos != bed_pos {
                    if let Some(a) = world.agent_mut(agent_id) {
                        a.status_text = "Waiting for patient".to_string();
                    }
                    return;
                }
                let rate = if carrying.is_some() { 26.0 } else { 8.5 };
                if let Some(a) = world.agent_mut(agent_id) {
                    a.status_text = if pat_inf {
                        "Curing Space Plague".to_string()
                    } else {
                        "Treating patient".to_string()
                    };
                }
                let (healed, cured_name) = if let Some(p) = world.agent_mut(patient_id) {
                    p.health = (p.health + rate * dt).min(100.0);
                    let done = p.health >= 99.0;
                    let cured = if done && p.infected {
                        p.infected = false;
                        p.infection_timer = 0.0;
                        Some(p.name.clone())
                    } else {
                        None
                    };
                    (done, cured)
                } else {
                    (true, None)
                };
                if healed {
                    if let Some(iid) = carrying {
                        sim::remove_item(world, iid);
                    }
                    if let Some(name) = cured_name {
                        world.push_log(format!("Medic cured {} of Space Plague!", name), pal::GOOD);
                    }
                    if pat_distress {
                        sim::mark_distress_aid_fulfilled(world, DistressAidKind::Medical);
                    }
                    finish_task(world, agent_id, 0.2);
                }
            } else {
                let adj = walkable_adjacent_or_self(world, bed_pos);
                if !follow_path_to(world, agent_id, &adj, dt, 1.0) {
                    abort_task(world, agent_id);
                }
            }
        }
        AgentTask::FieldEmergencyTreat {
            patient_id,
            med_item,
        } => {
            let Some((ppos, php, po2, pdowned, pname)) = world
                .agent(patient_id)
                .map(|p| (p.pos, p.health, p.oxygen, p.downed, p.name.clone()))
            else {
                abort_task(world, agent_id);
                return;
            };
            if php <= 0.0 || (!pdowned && php >= 52.0 && po2 >= 58.0) {
                abort_task(world, agent_id);
                return;
            }
            let (pos, carrying) = {
                let a = world.agent(agent_id).unwrap();
                (a.pos, a.carrying)
            };
            if let Some(iid) = med_item {
                if carrying != Some(iid) {
                    if let Some(ipos) = world
                        .item(iid)
                        .filter(|i| i.carried_by.is_none())
                        .map(|i| i.pos)
                    {
                        if pos == ipos {
                            pickup_item(world, agent_id, iid);
                        } else if !follow_path_to(world, agent_id, &[ipos], dt, 1.0) {
                            if let Some(a) = world.agent_mut(agent_id) {
                                a.task = AgentTask::FieldEmergencyTreat {
                                    patient_id,
                                    med_item: None,
                                };
                            }
                        }
                        return;
                    } else if let Some(a) = world.agent_mut(agent_id) {
                        a.task = AgentTask::FieldEmergencyTreat {
                            patient_id,
                            med_item: None,
                        };
                    }
                }
            }
            if pos.manhattan(ppos) <= 1 {
                if let Some(a) = world.agent_mut(agent_id) {
                    a.path.clear();
                    a.status_text = format!("Field Emergency Aid: {}", pname);
                }
                let hp_rate = if carrying.is_some() { 18.0 } else { 7.0 };
                let done = if let Some(p) = world.agent_mut(patient_id) {
                    p.health = (p.health + hp_rate * dt).min(60.0);
                    p.oxygen = (p.oxygen + 35.0 * dt).min(80.0);
                    p.health >= 48.0 && p.oxygen >= 60.0
                } else {
                    true
                };
                if ((world.sim_time * 3.0) as i32) % 2 == 0 {
                    world.effects.push(VisualEffect::FieldHeal {
                        pos: (ppos.x as f32 + 0.5, ppos.y as f32 + 0.5),
                        ttl: 0.25,
                    });
                }
                if done {
                    if let Some(iid) = carrying {
                        sim::remove_item(world, iid);
                    }
                    if let Some(p) = world.agent_mut(patient_id) {
                        p.downed = false;
                        p.carried_by_rescue = false;
                        p.task = AgentTask::SeekOxygen;
                        p.status_text = "Stabilized — Returning Indoors".to_string();
                    }
                    world.rescues_completed += 1;
                    world.play_sfx(Sfx::MedRescue);
                    world.push_log(
                        format!("Medic stabilized {} in the field!", pname),
                        pal::GOOD,
                    );
                    finish_task(world, agent_id, 0.15);
                }
            } else {
                let adj = walkable_adjacent_or_self(world, ppos);
                if !follow_path_to(world, agent_id, &adj, dt, 1.0) {
                    abort_task(world, agent_id);
                }
            }
        }
        AgentTask::StretcherRescueLead {
            patient_id,
            stretcher_item,
            partner_id,
            loaded,
            dest_bed,
        } => {
            let Some((ppos, pdowned, pname)) =
                world.agent(patient_id).map(|p| (p.pos, p.downed, p.name.clone()))
            else {
                abort_task(world, agent_id);
                return;
            };
            let partner_ok = world
                .agent(partner_id)
                .map(|pa| {
                    !pa.downed
                        && matches!(
                            pa.task,
                            AgentTask::StretcherRescueAssist {
                                patient_id: pid,
                                lead_id
                            } if pid == patient_id && lead_id == agent_id
                        )
                })
                .unwrap_or(false);
            if !pdowned || !partner_ok {
                abort_task(world, agent_id);
                return;
            }
            let (pos, carrying) = {
                let a = world.agent(agent_id).unwrap();
                (a.pos, a.carrying)
            };
            if carrying != Some(stretcher_item) {
                let Some(spos) = world
                    .item(stretcher_item)
                    .filter(|i| i.carried_by.is_none())
                    .map(|i| i.pos)
                else {
                    abort_task(world, agent_id);
                    return;
                };
                if pos == spos {
                    pickup_item(world, agent_id, stretcher_item);
                } else if !follow_path_to(world, agent_id, &[spos], dt, 1.0) {
                    abort_task(world, agent_id);
                }
                return;
            }
            if !loaded {
                if pos.manhattan(ppos) <= 1 {
                    let partner_pos = world.agent(partner_id).unwrap().pos;
                    if partner_pos.manhattan(ppos) <= 2 {
                        let bed = dest_bed.or_else(|| {
                            find_available_component(world, pos, ComponentKind::MedicalBed)
                        });
                        if let Some(bid) = bed {
                            if let Some(c) = world.component_mut(bid) {
                                c.occupied_by = Some(agent_id);
                            }
                        }
                        if let Some(p) = world.agent_mut(patient_id) {
                            p.carried_by_rescue = true;
                            p.pos = pos;
                        }
                        if let Some(a) = world.agent_mut(agent_id) {
                            a.path.clear();
                            a.task = AgentTask::StretcherRescueLead {
                                patient_id,
                                stretcher_item,
                                partner_id,
                                loaded: true,
                                dest_bed: bed,
                            };
                            a.status_text = format!("Carrying {} (Stretcher)", pname);
                        }
                    } else if let Some(a) = world.agent_mut(agent_id) {
                        a.status_text = "Waiting for 2nd Stretcher Carrier".to_string();
                    }
                } else {
                    let adj = walkable_adjacent_or_self(world, ppos);
                    if !follow_path_to(world, agent_id, &adj, dt, 1.0) {
                        abort_task(world, agent_id);
                    }
                }
                return;
            }
            let targets = if let Some(bid) = dest_bed {
                world
                    .component(bid)
                    .map(|c| vec![c.pos])
                    .unwrap_or_else(|| nearest_pressurized_tiles(world, pos, 6))
            } else {
                nearest_pressurized_tiles(world, pos, 6)
            };
            if targets.is_empty() {
                abort_task(world, agent_id);
                return;
            }
            let arrived =
                targets.contains(&pos) || (dest_bed.is_none() && world.tile_at(pos).is_pressurized);
            if arrived {
                if let Some(a) = world.agent_mut(agent_id) {
                    a.carrying = None;
                }
                if let Some(it) = world.item_mut(stretcher_item) {
                    it.carried_by = None;
                    it.reserved_by = None;
                    it.pos = pos;
                }
                if let Some(p) = world.agent_mut(patient_id) {
                    p.pos = pos;
                    p.render_x = pos.x as f32;
                    p.render_y = pos.y as f32;
                    p.carried_by_rescue = false;
                    p.downed = false;
                    p.health = p.health.max(26.0);
                    p.oxygen = p.oxygen.max(45.0);
                    if let Some(bid) = dest_bed {
                        p.task = AgentTask::SeekHeal { comp_id: bid };
                        p.status_text = "Admitted to Sick Bay".to_string();
                    } else {
                        p.task = AgentTask::Idle;
                        p.status_text = "Evacuated Indoors".to_string();
                    }
                }
                if let Some(bid) = dest_bed {
                    if let Some(c) = world.component_mut(bid) {
                        c.occupied_by = Some(patient_id);
                    }
                }
                if let Some(partner) = world.agent_mut(partner_id) {
                    partner.task = AgentTask::Idle;
                    partner.path.clear();
                    partner.status_text = "Idle".to_string();
                }
                world.rescues_completed += 1;
                world.play_sfx(Sfx::MedRescue);
                world.push_log(
                    format!("2-unit Stretcher team evacuated {} safely indoors!", pname),
                    pal::GOOD,
                );
                finish_task(world, agent_id, 0.2);
            } else {
                if !follow_path_to(world, agent_id, &targets, dt, 0.55) {
                    abort_task(world, agent_id);
                    return;
                }
                let new_pos = world.agent(agent_id).unwrap().pos;
                if let Some(p) = world.agent_mut(patient_id) {
                    p.pos = new_pos;
                }
            }
        }
        AgentTask::StretcherRescueAssist {
            patient_id,
            lead_id,
        } => {
            let Some((lead_pos, loaded, ppos)) = world.agent(lead_id).and_then(|lead| {
                if let AgentTask::StretcherRescueLead {
                    patient_id: pid,
                    loaded,
                    ..
                } = lead.task
                {
                    if pid == patient_id {
                        let pp = world.agent(patient_id)?.pos;
                        return Some((lead.pos, loaded, pp));
                    }
                }
                None
            }) else {
                finish_task(world, agent_id, 0.2);
                return;
            };
            let pos = world.agent(agent_id).unwrap().pos;
            let anchor = if loaded { lead_pos } else { ppos };
            if pos.manhattan(anchor) <= 1 {
                if let Some(a) = world.agent_mut(agent_id) {
                    a.path.clear();
                    a.status_text = if loaded {
                        "Assisting Stretcher Carry".to_string()
                    } else {
                        "Ready at Patient (Stretcher)".to_string()
                    };
                }
            } else {
                let adj = walkable_adjacent_or_self(world, anchor);
                let spd = if loaded { 0.72 } else { 1.0 };
                let _ = follow_path_to(world, agent_id, &adj, dt, spd);
            }
        }
        AgentTask::RechargeBot { comp_id } => {
            let Some((cpos, ok)) = component_operational_pos(world, comp_id) else {
                finish_task(world, agent_id, 0.3);
                return;
            };
            if !ok {
                finish_task(world, agent_id, 0.5);
                return;
            }
            let pos = world.agent(agent_id).unwrap().pos;
            if pos == cpos {
                if let Some(c) = world.component_mut(comp_id) {
                    c.occupied_by = Some(agent_id);
                }
                let done = if let Some(a) = world.agent_mut(agent_id) {
                    a.integrity = (a.integrity + 22.0 * dt).min(100.0);
                    a.status_text = "Recharging in Pod".to_string();
                    a.integrity >= 99.0
                } else {
                    true
                };
                if done {
                    finish_task(world, agent_id, 0.2);
                }
            } else if !follow_path_to(world, agent_id, &[cpos], dt, 1.0) {
                finish_task(world, agent_id, 0.5);
            }
        }
        AgentTask::DeliverToBuilding {
            item_id,
            building_id,
        } => {
            let Some((built, missing, targets)) = world.building(building_id).map(|b| {
                (
                    b.built,
                    b.missing_materials(classic),
                    approach_tiles_for_building(world, b),
                )
            }) else {
                abort_task(world, agent_id);
                return;
            };
            let Some(item_kind) = world.item(item_id).map(|i| i.kind) else {
                abort_task(world, agent_id);
                return;
            };
            if built || !missing.iter().any(|(k, _)| *k == item_kind) {
                abort_task(world, agent_id);
                return;
            }
            let (pos, carrying) = {
                let a = world.agent(agent_id).unwrap();
                (a.pos, a.carrying)
            };
            if carrying != Some(item_id) {
                let Some(ipos) = world
                    .item(item_id)
                    .filter(|i| i.carried_by.is_none())
                    .map(|i| i.pos)
                else {
                    abort_task(world, agent_id);
                    return;
                };
                if pos == ipos {
                    pickup_item(world, agent_id, item_id);
                } else if !follow_path_to(world, agent_id, &[ipos], dt, 1.0) {
                    abort_task(world, agent_id);
                }
            } else if targets.contains(&pos) {
                sim::remove_item(world, item_id);
                if let Some(b) = world.building_mut(building_id) {
                    add_delivered(&mut b.delivered, item_kind);
                }
                finish_task(world, agent_id, 0.1);
            } else if targets.is_empty() || !follow_path_to(world, agent_id, &targets, dt, 1.0) {
                abort_task(world, agent_id);
            }
        }
        AgentTask::DeliverToComponent {
            item_id,
            comp_id,
            for_construction,
        } => {
            let Some((cpos, still_needs)) = world.component(comp_id).and_then(|c| {
                let item_kind = world.item(item_id)?.kind;
                let needs = if for_construction {
                    !c.built
                        && c.missing_materials(classic)
                            .iter()
                            .any(|(k, _)| *k == item_kind)
                } else {
                    c.built
                        && c.priority > 0
                        && c.missing_recipe_inputs(classic).contains(&item_kind)
                };
                Some((c.pos, needs))
            }) else {
                abort_task(world, agent_id);
                return;
            };
            if !still_needs {
                abort_task(world, agent_id);
                return;
            }
            let (pos, carrying) = {
                let a = world.agent(agent_id).unwrap();
                (a.pos, a.carrying)
            };
            if carrying != Some(item_id) {
                let Some(ipos) = world
                    .item(item_id)
                    .filter(|i| i.carried_by.is_none())
                    .map(|i| i.pos)
                else {
                    abort_task(world, agent_id);
                    return;
                };
                if pos == ipos {
                    pickup_item(world, agent_id, item_id);
                } else if !follow_path_to(world, agent_id, &[ipos], dt, 1.0) {
                    abort_task(world, agent_id);
                }
            } else if pos == cpos {
                let item_kind = world.item(item_id).unwrap().kind;
                sim::remove_item(world, item_id);
                if let Some(c) = world.component_mut(comp_id) {
                    if for_construction {
                        add_delivered(&mut c.delivered, item_kind);
                    } else {
                        c.loaded_inputs.push(item_kind);
                    }
                }
                finish_task(world, agent_id, 0.1);
            } else if !follow_path_to(world, agent_id, &[cpos], dt, 1.0) {
                abort_task(world, agent_id);
            }
        }
        AgentTask::DeliverToTrader { item_id, pad_id } => {
            let Some(item_kind) = world.item(item_id).map(|i| i.kind) else {
                abort_task(world, agent_id);
                return;
            };
            let still_wanted = world
                .active_trader
                .as_ref()
                .filter(|tr| tr.pad_id == pad_id)
                .and_then(|tr| tr.pending_trade.as_ref())
                .map(|pt| {
                    pt.payment_coin_crate == Some(item_id)
                        || pt.outbound_items.iter().any(|&(k, q)| k == item_kind && q > 0)
                })
                .unwrap_or(false);
            if !still_wanted {
                abort_task(world, agent_id);
                return;
            }
            let targets = pad_delivery_tiles(world, pad_id);
            let (pos, carrying) = {
                let a = world.agent(agent_id).unwrap();
                (a.pos, a.carrying)
            };
            if carrying != Some(item_id) {
                let Some(ipos) = world
                    .item(item_id)
                    .filter(|i| i.carried_by.is_none())
                    .map(|i| i.pos)
                else {
                    abort_task(world, agent_id);
                    return;
                };
                if pos == ipos {
                    pickup_item(world, agent_id, item_id);
                } else if !follow_path_to(world, agent_id, &[ipos], dt, 1.0) {
                    abort_task(world, agent_id);
                }
            } else if targets.contains(&pos) {
                if sim::deliver_item_to_trader(world, pad_id, item_id) {
                    finish_task(world, agent_id, 0.1);
                } else {
                    abort_task(world, agent_id);
                }
            } else if targets.is_empty() || !follow_path_to(world, agent_id, &targets, dt, 1.0) {
                abort_task(world, agent_id);
            }
        }
        AgentTask::HaulToStorage { item_id, dest } => {
            if world.item(item_id).is_none() {
                abort_task(world, agent_id);
                return;
            }
            let (pos, carrying) = {
                let a = world.agent(agent_id).unwrap();
                (a.pos, a.carrying)
            };
            if carrying != Some(item_id) {
                let Some(ipos) = world
                    .item(item_id)
                    .filter(|i| i.carried_by.is_none())
                    .map(|i| i.pos)
                else {
                    abort_task(world, agent_id);
                    return;
                };
                if pos == ipos {
                    pickup_item(world, agent_id, item_id);
                } else if !follow_path_to(world, agent_id, &[ipos], dt, 1.0) {
                    abort_task(world, agent_id);
                }
            } else if pos == dest {
                if let Some(a) = world.agent_mut(agent_id) {
                    a.carrying = None;
                }
                if let Some(it) = world.item_mut(item_id) {
                    it.carried_by = None;
                    it.reserved_by = None;
                    it.pos = dest;
                }
                // Merge dropped Coin Crate into existing Coin Crate so all Coins stay in 1 crate
                sim::consolidate_coin_crate_at(world, item_id);
                finish_task(world, agent_id, 0.15);
            } else if !follow_path_to(world, agent_id, &[dest], dt, 1.0) {
                abort_task(world, agent_id);
            }
        }
        AgentTask::BuildBuilding { building_id } => {
            let Some((built, ready, targets, bname)) = world.building(building_id).map(|b| {
                (
                    b.built,
                    b.all_materials_delivered(classic),
                    approach_tiles_for_building(world, b),
                    b.kind.tiered_name(b.tier),
                )
            }) else {
                finish_task(world, agent_id, 0.2);
                return;
            };
            if built || !ready {
                finish_task(world, agent_id, 0.15);
                return;
            }
            let (pos, is_bot) = {
                let a = world.agent(agent_id).unwrap();
                (a.pos, a.kind.is_bot())
            };
            if targets.contains(&pos) {
                if let Some(a) = world.agent_mut(agent_id) {
                    a.status_text = format!("Building {}", bname);
                }
                let rate = if is_bot { 1.55 } else { 1.0 };
                let completed = if let Some(b) = world.building_mut(building_id) {
                    b.build_progress += rate * dt;
                    let work_needed = b.build_work();
                    if b.build_progress >= work_needed {
                        b.built = true;
                        b.build_progress = work_needed;
                        b.condition = 100.0;
                        true
                    } else {
                        false
                    }
                } else {
                    false
                };
                if completed {
                    sim::rebuild_grid_and_networks(world);
                    rescue_enclosed_agents(world, building_id);
                    world.play_sfx(Sfx::BuildComplete);
                    world.push_log(format!("Completed construction: {}", bname), pal::GOOD);
                    finish_task(world, agent_id, 0.1);
                }
            } else if targets.is_empty() || !follow_path_to(world, agent_id, &targets, dt, 1.0) {
                finish_task(world, agent_id, 0.5);
            }
        }
        AgentTask::BuildComponent { comp_id } => {
            let Some((built, ready, cpos, cname)) = world.component(comp_id).map(|c| {
                (
                    c.built,
                    c.all_materials_delivered(classic),
                    c.pos,
                    c.kind.name(),
                )
            }) else {
                finish_task(world, agent_id, 0.2);
                return;
            };
            if built || !ready {
                finish_task(world, agent_id, 0.15);
                return;
            }
            let (pos, is_bot) = {
                let a = world.agent(agent_id).unwrap();
                (a.pos, a.kind.is_bot())
            };
            if pos == cpos {
                if let Some(a) = world.agent_mut(agent_id) {
                    a.status_text = format!("Installing {}", cname);
                }
                let rate = if is_bot { 1.5 } else { 1.0 };
                let completed = if let Some(c) = world.component_mut(comp_id) {
                    c.build_progress += rate * dt;
                    if c.build_progress >= c.kind.build_work() {
                        c.built = true;
                        c.build_progress = c.kind.build_work();
                        true
                    } else {
                        false
                    }
                } else {
                    false
                };
                if completed {
                    world.grid_dirty = true;
                    world.play_sfx(Sfx::BuildComplete);
                    world.push_log(format!("Installed component: {}", cname), pal::GOOD);
                    finish_task(world, agent_id, 0.1);
                }
            } else if !follow_path_to(world, agent_id, &[cpos], dt, 1.0) {
                finish_task(world, agent_id, 0.5);
            }
        }
        AgentTask::RepairBuilding {
            building_id,
            spares_item,
        } => {
            if classic && spares_item.is_none() {
                abort_task(world, agent_id);
                return;
            }
            let Some((built, cond, targets, bname)) = world.building(building_id).map(|b| {
                (
                    b.built,
                    b.condition,
                    approach_tiles_for_building(world, b),
                    b.kind.tiered_name(b.tier),
                )
            }) else {
                abort_task(world, agent_id);
                return;
            };
            let target_cond = if spares_item.is_some() { 99.5 } else { 60.0 };
            if !built || cond >= target_cond {
                abort_task(world, agent_id);
                return;
            }
            let (pos, carrying) = {
                let a = world.agent(agent_id).unwrap();
                (a.pos, a.carrying)
            };
            if let Some(iid) = spares_item {
                if carrying != Some(iid) {
                    if let Some(ipos) = world
                        .item(iid)
                        .filter(|i| i.carried_by.is_none())
                        .map(|i| i.pos)
                    {
                        if pos == ipos {
                            pickup_item(world, agent_id, iid);
                        } else if !follow_path_to(world, agent_id, &[ipos], dt, 1.0) {
                            abort_task(world, agent_id);
                        }
                        return;
                    } else {
                        abort_task(world, agent_id);
                        return;
                    }
                }
            }
            if targets.contains(&pos) {
                if let Some(a) = world.agent_mut(agent_id) {
                    a.status_text = format!("Repairing {}", bname);
                }
                let rate = if spares_item.is_some() { 34.0 } else { 8.5 };
                let (done, revived) = if let Some(b) = world.building_mut(building_id) {
                    let was_broken = b.condition <= 5.0;
                    b.condition = (b.condition + rate * dt).min(target_cond.ceil().min(100.0));
                    (b.condition >= target_cond, was_broken && b.condition > 5.0)
                } else {
                    (true, false)
                };
                if revived {
                    world.grid_dirty = true;
                }
                if done {
                    if let Some(iid) = carrying {
                        sim::remove_item(world, iid);
                    }
                    world.grid_dirty = true;
                    world.play_sfx(Sfx::BuildComplete);
                    world.push_log(format!("Repaired {}", bname), pal::GOOD);
                    finish_task(world, agent_id, 0.2);
                }
            } else if targets.is_empty() || !follow_path_to(world, agent_id, &targets, dt, 1.0) {
                abort_task(world, agent_id);
            }
        }
        AgentTask::RepairBot {
            bot_id,
            spares_item,
        } => {
            let (my_kind, pos, carrying) = {
                let a = world.agent(agent_id).unwrap();
                (a.kind, a.pos, a.carrying)
            };
            if my_kind.is_bot() && !world.config.effective_bot_repairs_bots() {
                abort_task(world, agent_id);
                return;
            }
            let Some((bpos, binteg, bname, b_in_mine)) = world
                .agent(bot_id)
                .filter(|b| b.kind.is_bot() && b.integrity > 0.0)
                .map(|b| (b.pos, b.integrity, b.name.clone(), b.inside_mine.is_some()))
            else {
                abort_task(world, agent_id);
                return;
            };
            if b_in_mine || binteg >= 98.0 {
                abort_task(world, agent_id);
                return;
            }
            if let Some(iid) = spares_item {
                if carrying != Some(iid) {
                    if let Some(ipos) = world
                        .item(iid)
                        .filter(|i| i.carried_by.is_none())
                        .map(|i| i.pos)
                    {
                        if pos == ipos {
                            pickup_item(world, agent_id, iid);
                        } else if !follow_path_to(world, agent_id, &[ipos], dt, 1.0) {
                            abort_task(world, agent_id);
                        }
                        return;
                    } else {
                        abort_task(world, agent_id);
                        return;
                    }
                }
            } else if classic {
                abort_task(world, agent_id);
                return;
            }

            if pos.manhattan(bpos) <= 1 {
                if let Some(a) = world.agent_mut(agent_id) {
                    a.path.clear();
                    a.status_text = format!("Repairing {}", bname);
                }
                let rate = if carrying.is_some() { 28.0 } else { 11.0 };
                let done = if let Some(b) = world.agent_mut(bot_id) {
                    b.integrity = (b.integrity + rate * dt).min(100.0);
                    b.integrity >= 99.0
                } else {
                    true
                };
                if done {
                    if let Some(iid) = carrying {
                        sim::remove_item(world, iid);
                    }
                    world.play_sfx(Sfx::BuildComplete);
                    world.push_log(format!("Serviced & repaired {}", bname), pal::GOOD);
                    finish_task(world, agent_id, 0.2);
                }
            } else {
                let adj = walkable_adjacent_or_self(world, bpos);
                if !follow_path_to(world, agent_id, &adj, dt, 1.0) {
                    abort_task(world, agent_id);
                }
            }
        }
        AgentTask::RepairDistressShip {
            pad_id,
            spares_item,
        } => {
            let still_needed = world
                .active_distress
                .as_ref()
                .map(|m| {
                    m.pad_id == pad_id
                        && m.needs.contains(&DistressAidKind::Repair)
                        && !m.fulfilled.contains(&DistressAidKind::Repair)
                })
                .unwrap_or(false);
            if !still_needed {
                abort_task(world, agent_id);
                return;
            }
            let targets = pad_delivery_tiles(world, pad_id);
            let (pos, carrying) = {
                let a = world.agent(agent_id).unwrap();
                (a.pos, a.carrying)
            };
            if let Some(iid) = spares_item {
                if carrying != Some(iid) {
                    if let Some(ipos) = world
                        .item(iid)
                        .filter(|i| i.carried_by.is_none())
                        .map(|i| i.pos)
                    {
                        if pos == ipos {
                            pickup_item(world, agent_id, iid);
                        } else if !follow_path_to(world, agent_id, &[ipos], dt, 1.0) {
                            abort_task(world, agent_id);
                        }
                        return;
                    } else {
                        abort_task(world, agent_id);
                        return;
                    }
                }
            }
            if targets.contains(&pos) {
                if let Some(a) = world.agent_mut(agent_id) {
                    a.status_text = "Repairing Distress Ship".to_string();
                }
                let rate = if spares_item.is_some() { 1.0 } else { 0.45 };
                let done = if let Some(ref mut m) = world.active_distress {
                    m.repair_progress += rate * dt;
                    m.repair_progress >= 5.5
                } else {
                    true
                };
                if done {
                    if let Some(iid) = carrying {
                        sim::remove_item(world, iid);
                    }
                    sim::mark_distress_aid_fulfilled(world, DistressAidKind::Repair);
                    finish_task(world, agent_id, 0.2);
                }
            } else if targets.is_empty() || !follow_path_to(world, agent_id, &targets, dt, 1.0) {
                abort_task(world, agent_id);
            }
        }
        AgentTask::MineOre { building_id } => {
            let (pos, kind, inside_mine, mine_timer, has_ore, o2) = {
                let a = world.agent(agent_id).unwrap();
                (
                    a.pos,
                    a.kind,
                    a.inside_mine,
                    a.mine_work_timer,
                    a.mine_has_ore,
                    a.oxygen,
                )
            };

            if inside_mine == Some(building_id) {
                let mine_ok = world
                    .building(building_id)
                    .map(|b| b.is_operational())
                    .unwrap_or(false);
                let must_evac = world.active_evacuation()
                    || (kind.is_human() && o2 < 46.0)
                    || !mine_ok;

                if mine_timer < 0.0 {
                    let next_t = mine_timer + dt;
                    if next_t >= 0.0 {
                        if let Some(a) = world.agent_mut(agent_id) {
                            a.inside_mine = None;
                            a.mine_work_timer = 0.0;
                            a.mine_has_ore = false;
                        }
                        if has_ore {
                            sim::spawn_item(world, ResourceKind::Ore, pos, false);
                        }
                        finish_task(world, agent_id, 0.15);
                    } else if let Some(a) = world.agent_mut(agent_id) {
                        a.mine_work_timer = next_t;
                        a.status_text = if has_ore {
                            "Exiting Mine with Ore".to_string()
                        } else {
                            "Exiting Mine Shaft".to_string()
                        };
                    }
                    return;
                }

                if must_evac {
                    let exit_secs = if matches!(kind, AgentKind::Bot(BotKind::Driller)) {
                        1.6
                    } else {
                        2.4
                    };
                    if let Some(a) = world.agent_mut(agent_id) {
                        a.mine_has_ore = false;
                        a.mine_work_timer = -exit_secs;
                        a.status_text = "Evacuating Mine Shaft!".to_string();
                    }
                    return;
                }

                if kind.is_human() {
                    if let Some(a) = world.agent_mut(agent_id) {
                        a.sleep = (a.sleep - 0.45 * dt).max(0.0);
                        a.morale = (a.morale - 0.25 * dt).max(0.0);
                        a.status_text = "Mining Ore (Inside Shaft)".to_string();
                    }
                } else if let Some(a) = world.agent_mut(agent_id) {
                    a.status_text = "Drilling Ore (Inside Shaft)".to_string();
                }

                let next_t = mine_timer - dt;
                if next_t <= 0.0 {
                    let exit_secs = match kind {
                        AgentKind::Bot(BotKind::Driller) => 1.7,
                        AgentKind::Bot(BotKind::Worker) => 2.1,
                        _ => 2.6,
                    };
                    let injured_name = if kind.is_human() && world.event_rand_f32() < 0.12 {
                        if let Some(a) = world.agent_mut(agent_id) {
                            a.health = (a.health - 26.0).max(5.0);
                            Some(a.name.clone())
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    if let Some(name) = injured_name {
                        world.play_sfx(Sfx::AlertWarn);
                        world.push_log(
                            format!(
                                "MINE ACCIDENT: {} was injured inside the Ore Mine! Driller Bots mine safely.",
                                name
                            ),
                            pal::WARN,
                        );
                    }
                    if let Some(a) = world.agent_mut(agent_id) {
                        a.mine_has_ore = true;
                        a.mine_work_timer = -exit_secs;
                        a.status_text = "Exiting Mine with Ore".to_string();
                    }
                } else if let Some(a) = world.agent_mut(agent_id) {
                    a.mine_work_timer = next_t;
                }
                return;
            }

            let ore_cap = world.manufacture_limits.get(ManufactureLimits::IDX_ORE);
            let Some((op, targets)) = world
                .building(building_id)
                .map(|b| (b.is_operational(), approach_tiles_for_building(world, b)))
            else {
                finish_task(world, agent_id, 0.3);
                return;
            };
            if !op || world.stats.resource_counts[ResourceKind::Ore.idx()] >= ore_cap {
                finish_task(world, agent_id, 0.3);
                return;
            }
            if targets.contains(&pos) {
                if world.miners_inside(building_id) >= 2 {
                    finish_task(world, agent_id, 0.5);
                    return;
                }
                let work_secs = match kind {
                    AgentKind::Bot(BotKind::Driller) => 4.2,
                    AgentKind::Bot(BotKind::Worker) => 5.4,
                    _ => 6.8,
                };
                if let Some(a) = world.agent_mut(agent_id) {
                    a.path.clear();
                    a.inside_mine = Some(building_id);
                    a.mine_has_ore = false;
                    a.mine_work_timer = work_secs;
                    a.status_text = "Entering Ore Mine".to_string();
                }
            } else if targets.is_empty() || !follow_path_to(world, agent_id, &targets, dt, 1.0) {
                finish_task(world, agent_id, 0.5);
            }
        }
        AgentTask::OperateComponent { comp_id } => {
            let Some((cpos, ckind, cprio, has_inputs, ok, bot_recipe)) =
                world.component(comp_id).map(|c| {
                    let host_ok = world
                        .building(c.building_id)
                        .map(|b| b.is_operational())
                        .unwrap_or(false);
                    (
                        c.pos,
                        c.kind,
                        c.priority,
                        c.has_all_recipe_inputs(classic),
                        c.built && host_ok,
                        c.bot_recipe,
                    )
                })
            else {
                finish_task(world, agent_id, 0.3);
                return;
            };
            if !ok || cprio == 0 || !has_inputs || !under_production_cap(world, ckind) {
                finish_task(world, agent_id, 0.3);
                return;
            }
            let (pos, is_worker_bot) = {
                let a = world.agent(agent_id).unwrap();
                (a.pos, matches!(a.kind, AgentKind::Bot(BotKind::Worker)))
            };
            if pos == cpos {
                if let Some(c) = world.component_mut(comp_id) {
                    c.occupied_by = Some(agent_id);
                }
                if let Some(a) = world.agent_mut(agent_id) {
                    a.status_text = format!("Operating {}", ckind.name());
                }
                let rate = if is_worker_bot { 1.15 } else { 1.0 };
                let finished = if let Some(c) = world.component_mut(comp_id) {
                    c.work_progress += rate * dt;
                    if c.work_progress >= c.kind.work_time() {
                        c.work_progress = 0.0;
                        c.loaded_inputs.clear();
                        true
                    } else {
                        false
                    }
                } else {
                    false
                };
                if finished {
                    if ckind == ComponentKind::BotWorkbench {
                        let actual_bot = if !world.config.effective_extended_bots()
                            && !bot_recipe.is_pb1_original()
                        {
                            BotKind::Carrier
                        } else {
                            bot_recipe
                        };
                        sim::spawn_bot(world, actual_bot, cpos);
                    } else if let Some(out) = ckind.output() {
                        sim::spawn_item(world, out, cpos, false);
                    }
                    finish_task(world, agent_id, 0.15);
                }
            } else if !follow_path_to(world, agent_id, &[cpos], dt, 1.0) {
                finish_task(world, agent_id, 0.4);
            }
        }
        AgentTask::ManConsole { comp_id, mut timer } => {
            let Some((cpos, ckind, cname, ok)) = world.component(comp_id).map(|c| {
                let host_ok = world
                    .building(c.building_id)
                    .map(|b| b.is_operational())
                    .unwrap_or(false);
                (c.pos, c.kind, c.kind.name(), c.built && host_ok)
            }) else {
                finish_task(world, agent_id, 0.3);
                return;
            };
            let my_kind = world.agent(agent_id).unwrap().kind;
            // Enforce PB1 rule: Telescope Console can ONLY be manned by Human Engineers in 2n/2i/3n!
            if ckind == ComponentKind::TelescopeConsole
                && world.config.uses_pb1_telescopes()
                && my_kind != AgentKind::Human(ColonistRole::Engineer)
            {
                finish_task(world, agent_id, 0.2);
                return;
            }
            if !ok {
                finish_task(world, agent_id, 0.4);
                return;
            }
            let pos = world.agent(agent_id).unwrap().pos;
            if pos == cpos {
                if let Some(c) = world.component_mut(comp_id) {
                    c.occupied_by = Some(agent_id);
                }
                timer -= dt;
                if let Some(a) = world.agent_mut(agent_id) {
                    a.status_text = format!("Manning {}", cname);
                    a.task = AgentTask::ManConsole { comp_id, timer };
                }
                if timer <= 0.0 {
                    finish_task(world, agent_id, 0.25);
                }
            } else if !follow_path_to(world, agent_id, &[cpos], dt, 1.0) {
                finish_task(world, agent_id, 0.5);
            }
        }
        AgentTask::EquipGun { item_id } => {
            let Some(ipos) = world
                .item(item_id)
                .filter(|i| i.kind == ResourceKind::Gun && i.carried_by.is_none())
                .map(|i| i.pos)
            else {
                finish_task(world, agent_id, 0.2);
                return;
            };
            let pos = world.agent(agent_id).unwrap().pos;
            if pos == ipos {
                sim::remove_item(world, item_id);
                let gname = if let Some(a) = world.agent_mut(agent_id) {
                    a.armed = true;
                    a.name.clone()
                } else {
                    "Guard".to_string()
                };
                world.push_log(
                    format!("Guard {} equipped a Laser Pistol.", gname),
                    pal::UI_ACCENT,
                );
                finish_task(world, agent_id, 0.1);
            } else if !follow_path_to(world, agent_id, &[ipos], dt, 1.0) {
                abort_task(world, agent_id);
            }
        }
        AgentTask::FightIntruder { target_id } => {
            let Some((tpos, talive)) = world
                .agent(target_id)
                .map(|t| (t.pos, t.hostile && !t.disguised && t.health > 0.0))
            else {
                finish_task(world, agent_id, 0.15);
                return;
            };
            if !talive {
                finish_task(world, agent_id, 0.15);
                return;
            }
            let (pos, kind, armed, cd) = {
                let a = world.agent(agent_id).unwrap();
                (a.pos, a.kind, a.armed, a.attack_cooldown)
            };
            let is_guard_bot = matches!(kind, AgentKind::Bot(BotKind::Guard));
            let range = if is_guard_bot {
                6
            } else if armed {
                5
            } else {
                1
            };
            let same_zone = world.tile_at(pos).is_interior == world.tile_at(tpos).is_interior
                || pos.manhattan(tpos) <= 2;
            if pos.manhattan(tpos) <= range && same_zone {
                if let Some(a) = world.agent_mut(agent_id) {
                    a.path.clear();
                    a.status_text = if is_guard_bot {
                        "Targeting Intruder (Laser)!".to_string()
                    } else if armed {
                        "Firing at Intruder!".to_string()
                    } else {
                        "Fighting Intruder!".to_string()
                    };
                }
                if cd <= 0.0 {
                    let (dmg, next_cd) = if is_guard_bot {
                        (36.0, 0.65)
                    } else if armed {
                        (25.0, 0.85)
                    } else {
                        (12.0, 1.10)
                    };
                    if let Some(a) = world.agent_mut(agent_id) {
                        a.attack_cooldown = next_cd;
                    }
                    if let Some(t) = world.agent_mut(target_id) {
                        t.health = (t.health - dmg).max(0.0);
                    }
                    if armed || is_guard_bot {
                        world.play_sfx(Sfx::GunShot);
                        world.effects.push(VisualEffect::GunShot {
                            from: (pos.x as f32 + 0.5, pos.y as f32 + 0.5),
                            to: (tpos.x as f32 + 0.5, tpos.y as f32 + 0.5),
                            ttl: 0.18,
                        });
                    }
                }
            } else {
                let adj = walkable_adjacent_or_self(world, tpos);
                if !follow_path_to(world, agent_id, &adj, dt, 1.0) {
                    finish_task(world, agent_id, 0.4);
                }
            }
        }
        AgentTask::IntruderRampage => {
            let (pos, disguised, armed, cd, name) = {
                let a = world.agent(agent_id).unwrap();
                (a.pos, a.disguised, a.armed, a.attack_cooldown, a.name.clone())
            };
            let victim = world
                .agents
                .iter()
                .filter(|v| {
                    !v.hostile && v.kind.is_human() && v.health > 0.0 && v.inside_mine.is_none()
                })
                .min_by_key(|v| v.pos.manhattan(pos))
                .map(|v| (v.id, v.pos));
            if disguised {
                let in_base = world.tile_at(pos).is_interior;
                let can_ambush = victim
                    .map(|(_, vpos)| {
                        pos.manhattan(vpos) <= 4
                            && world.tile_at(pos).is_interior == world.tile_at(vpos).is_interior
                    })
                    .unwrap_or(false);
                if in_base && can_ambush {
                    if let Some(a) = world.agent_mut(agent_id) {
                        a.disguised = false;
                        a.status_text = "Attacking Colony!".to_string();
                    }
                    world.play_sfx(Sfx::AlertDanger);
                    world.push_log(
                        format!(
                            "INTRUDER ALERT: Disguised visitor {} drew a weapon and opened fire!",
                            name
                        ),
                        pal::DANGER,
                    );
                } else {
                    if let Some(a) = world.agent_mut(agent_id) {
                        a.status_text = "Sightseeing".to_string();
                    }
                    if !in_base {
                        let targets = nearest_shelter_tiles(world, pos, 6);
                        if !targets.is_empty() && follow_path_to(world, agent_id, &targets, dt, 1.0)
                        {
                            return;
                        }
                    }
                    if let Some((_, vpos)) = victim {
                        let adj = walkable_adjacent_or_self(world, vpos);
                        let _ = follow_path_to(world, agent_id, &adj, dt, 1.0);
                    }
                    return;
                }
            }
            let Some((vid, vpos)) = victim else {
                return;
            };
            let range = if armed { 4 } else { 1 };
            let same_zone = world.tile_at(pos).is_interior == world.tile_at(vpos).is_interior
                || pos.manhattan(vpos) <= 2;
            if pos.manhattan(vpos) <= range && same_zone {
                if let Some(a) = world.agent_mut(agent_id) {
                    a.path.clear();
                    a.status_text = "Attacking Colonist!".to_string();
                }
                if cd <= 0.0 {
                    if let Some(a) = world.agent_mut(agent_id) {
                        a.attack_cooldown = 1.45;
                    }
                    if let Some(v) = world.agent_mut(vid) {
                        v.health = (v.health - 13.0).max(0.0);
                    }
                    world.play_sfx(Sfx::GunShot);
                    world.effects.push(VisualEffect::GunShot {
                        from: (pos.x as f32 + 0.5, pos.y as f32 + 0.5),
                        to: (vpos.x as f32 + 0.5, vpos.y as f32 + 0.5),
                        ttl: 0.18,
                    });
                }
            } else {
                let adj = walkable_adjacent_or_self(world, vpos);
                let _ = follow_path_to(world, agent_id, &adj, dt, 1.0);
            }
        }
        AgentTask::TouristSightsee { target, mut timer } => {
            let (pos, pad_opt) = {
                let a = world.agent(agent_id).unwrap();
                (a.pos, a.home_pad_id)
            };
            timer -= dt;
            if timer <= 0.0 {
                if let Some(pad_id) = pad_opt {
                    if let Some(a) = world.agent_mut(agent_id) {
                        a.task = AgentTask::DepartToPad { pad_id };
                        a.status_text = "Returning to Shuttle".to_string();
                    }
                } else {
                    world.agents.retain(|a| a.id != agent_id);
                }
                return;
            }
            if let Some(a) = world.agent_mut(agent_id) {
                a.status_text = "Sightseeing".to_string();
            }
            if let Some(dest) = target {
                if pos == dest || !follow_path_to(world, agent_id, &[dest], dt, 1.0) {
                    if let Some(a) = world.agent_mut(agent_id) {
                        a.task = AgentTask::TouristSightsee {
                            target: None,
                            timer,
                        };
                    }
                } else if let Some(a) = world.agent_mut(agent_id) {
                    a.task = AgentTask::TouristSightsee {
                        target: Some(dest),
                        timer,
                    };
                }
            } else {
                let next_t = nearest_pressurized_tiles(world, pos, 10);
                let pick = if !next_t.is_empty() {
                    let i = world.rand_range(next_t.len());
                    Some(next_t[i])
                } else {
                    pick_wander_tile(world, pos, false)
                };
                if let Some(a) = world.agent_mut(agent_id) {
                    a.task = AgentTask::TouristSightsee {
                        target: pick,
                        timer,
                    };
                }
            }
        }
        AgentTask::DepartToPad { pad_id } => {
            let pos = world.agent(agent_id).unwrap().pos;
            let targets = pad_delivery_tiles(world, pad_id);
            if targets.contains(&pos) || targets.is_empty() {
                world.agents.retain(|a| a.id != agent_id);
                return;
            }
            if !follow_path_to(world, agent_id, &targets, dt, 1.0) {
                if let Some(a) = world.agent_mut(agent_id) {
                    a.status_text = "Awaiting Shuttle Boarding".to_string();
                }
            }
        }
    }
}

/// Immediately moves an idle unit off an Airlock tile so chambers never get camped.
fn step_clear_of_airlock(world: &mut World, agent_id: u32) -> bool {
    let pos = world.agent(agent_id).unwrap().pos;
    let evac = world.active_evacuation();
    let best = pos
        .neighbors4()
        .into_iter()
        .filter(|&n| {
            world.in_bounds(n)
                && world.tile_at(n).walkable
                && !world.tile_at(n).is_airlock
                && (!evac || world.tile_at(n).is_interior)
        })
        .min_by_key(|&n| {
            let int_pref = if world.tile_at(n).is_interior { 0 } else { 1 };
            let occ = world
                .agents
                .iter()
                .filter(|a| a.id != agent_id && a.pos == n && !a.downed)
                .count();
            (int_pref, occ)
        });
    if let Some(dest) = best {
        if let Some(a) = world.agent_mut(agent_id) {
            a.pos = dest;
            a.path.clear();
            a.idle_cooldown = 0.0;
        }
        return true;
    }
    false
}

fn finish_task(world: &mut World, agent_id: u32, cooldown: f32) {
    for c in &mut world.components {
        if c.occupied_by == Some(agent_id) {
            c.occupied_by = None;
        }
    }
    let on_airlock = world
        .agent(agent_id)
        .map(|a| world.tile_at(a.pos).is_airlock)
        .unwrap_or(false);
    if let Some(a) = world.agent_mut(agent_id) {
        a.task = if a.downed {
            AgentTask::Downed
        } else {
            AgentTask::Idle
        };
        a.path.clear();
        a.status_text = if a.downed {
            "DOWNED — Awaiting Rescue!".to_string()
        } else {
            "Idle".to_string()
        };
        a.idle_cooldown = if on_airlock { 0.0 } else { cooldown };
    }
}

fn pickup_item(world: &mut World, agent_id: u32, item_id: u32) {
    if let Some(a) = world.agent_mut(agent_id) {
        a.carrying = Some(item_id);
        a.path.clear();
    }
    if let Some(it) = world.item_mut(item_id) {
        it.carried_by = Some(agent_id);
        it.reserved_by = Some(agent_id);
    }
}

fn can_human_go_outdoors(world: &World, agent_id: u32) -> bool {
    let Some(a) = world.agent(agent_id) else {
        return false;
    };
    if world.active_evacuation() {
        return false;
    }
    if !a.kind.is_human() {
        return true;
    }
    let any_pressurized = world.buildings.iter().any(|b| b.built && b.pressurized);
    if !any_pressurized {
        return a.oxygen >= 15.0 && a.health >= 25.0;
    }
    a.oxygen >= 72.0
        && a.health >= 55.0
        && a.nutrition >= 32.0
        && a.hydration >= 32.0
        && a.sleep >= 26.0
}

fn medic_allowed_outdoor_logistics(world: &World, medic_id: u32) -> bool {
    let any_pressurized = world.buildings.iter().any(|b| b.built && b.pressurized);
    if !any_pressurized {
        return true;
    }
    !world.agents.iter().any(|a| {
        a.id != medic_id
            && !a.hostile
            && !a.is_tourist
            && !a.is_distress_guest
            && !a.downed
            && !matches!(
                a.kind,
                AgentKind::Human(ColonistRole::Medic) | AgentKind::Bot(BotKind::Guard)
            )
    })
}

fn pick_new_task(world: &mut World, agent_id: u32) {
    let Some((
        kind,
        pos,
        hostile,
        downed,
        is_tourist,
        is_distress,
        home_pad,
        stay_timer,
        infected,
        armed,
        o2,
        hp,
        nutr,
        hydr,
        slp,
        mor,
        integ,
    )) = world.agent(agent_id).map(|a| {
        (
            a.kind,
            a.pos,
            a.hostile,
            a.downed,
            a.is_tourist,
            a.is_distress_guest,
            a.home_pad_id,
            a.stay_timer,
            a.infected,
            a.armed,
            a.oxygen,
            a.health,
            a.nutrition,
            a.hydration,
            a.sleep,
            a.morale,
            a.integrity,
        )
    })
    else {
        return;
    };

    if downed {
        if let Some(a) = world.agent_mut(agent_id) {
            a.task = AgentTask::Downed;
        }
        return;
    }
    if hostile {
        if let Some(a) = world.agent_mut(agent_id) {
            a.task = AgentTask::IntruderRampage;
        }
        return;
    }

    let tile = world.tile_at(pos);
    let evac = world.active_evacuation();
    if evac && !tile.is_interior {
        if let Some(a) = world.agent_mut(agent_id) {
            a.task = AgentTask::SeekShelter;
            a.status_text = "Evacuating indoors!".to_string();
        }
        return;
    }

    if is_tourist {
        if stay_timer <= 0.0 {
            if let Some(pad_id) = home_pad {
                if let Some(a) = world.agent_mut(agent_id) {
                    a.task = AgentTask::DepartToPad { pad_id };
                    a.status_text = "Returning to Shuttle".to_string();
                }
            } else {
                world.agents.retain(|a| a.id != agent_id);
            }
            return;
        }
        if let Some(a) = world.agent_mut(agent_id) {
            a.task = AgentTask::TouristSightsee {
                target: None,
                timer: stay_timer,
            };
        }
        return;
    }

    if is_distress {
        let mission_opt = world.active_distress.clone();
        let Some(mission) = mission_opt else {
            if let Some(pad_id) = home_pad {
                if let Some(a) = world.agent_mut(agent_id) {
                    a.task = AgentTask::DepartToPad { pad_id };
                    a.status_text = "Returning to Vessel".to_string();
                }
            } else {
                world.agents.retain(|a| a.id != agent_id);
            }
            return;
        };
        for &aid in &mission.needs {
            if mission.fulfilled.contains(&aid) {
                continue;
            }
            match aid {
                DistressAidKind::Medical if hp < 95.0 => {
                    if let Some(bed_id) =
                        find_available_component(world, pos, ComponentKind::MedicalBed)
                    {
                        assign_seek_heal(world, agent_id, bed_id);
                        return;
                    }
                }
                DistressAidKind::Water => {
                    if let Some(fid) =
                        find_available_component(world, pos, ComponentKind::WaterFountain)
                    {
                        assign_drink(world, agent_id, fid);
                        return;
                    }
                }
                DistressAidKind::Food => {
                    if assign_eat(world, agent_id) {
                        return;
                    }
                }
                DistressAidKind::Sleep => {
                    if let Some(bid) = find_available_component(world, pos, ComponentKind::Bunk) {
                        assign_sleep(world, agent_id, bid);
                        return;
                    }
                }
                DistressAidKind::Recreation => {
                    if assign_relax(world, agent_id) {
                        return;
                    }
                }
                _ => {}
            }
        }
        if !tile.is_pressurized {
            let shelter = nearest_pressurized_tiles(world, pos, 4);
            if !shelter.is_empty() && find_path_to_any(world, pos, &shelter, false).is_some() {
                if let Some(a) = world.agent_mut(agent_id) {
                    a.task = AgentTask::SeekOxygen;
                    a.status_text = "Awaiting Colony Aid".to_string();
                }
                return;
            }
        }
        if let Some(dest) = pick_wander_tile(world, pos, true) {
            if let Some(a) = world.agent_mut(agent_id) {
                a.task = AgentTask::Wander { target: dest };
                a.status_text = "Awaiting Colony Aid".to_string();
            }
        } else if let Some(a) = world.agent_mut(agent_id) {
            a.idle_cooldown = 1.0;
        }
        return;
    }

    // 1) Proactive Personal Survival Needs
    match kind {
        AgentKind::Human(_) => {
            if !tile.is_pressurized && o2 < 78.0 {
                let shelter = nearest_pressurized_tiles(world, pos, 4);
                if !shelter.is_empty() && find_path_to_any(world, pos, &shelter, false).is_some() {
                    if let Some(a) = world.agent_mut(agent_id) {
                        a.task = AgentTask::SeekOxygen;
                        a.status_text = "Returning for O2".to_string();
                    }
                    return;
                }
            }
            if hp < 88.0 || infected {
                if let Some(bed_id) =
                    find_available_component(world, pos, ComponentKind::MedicalBed)
                {
                    assign_seek_heal(world, agent_id, bed_id);
                    return;
                }
            }
            if hydr < 60.0 {
                if let Some(fid) =
                    find_available_component(world, pos, ComponentKind::WaterFountain)
                {
                    assign_drink(world, agent_id, fid);
                    return;
                }
            }
            if nutr < 60.0 && assign_eat(world, agent_id) {
                return;
            }
            if slp < 52.0 {
                if let Some(bid) = find_available_component(world, pos, ComponentKind::Bunk) {
                    assign_sleep(world, agent_id, bid);
                    return;
                }
            }
            if mor < 55.0 && assign_relax(world, agent_id) {
                return;
            }
        }
        AgentKind::Bot(_) => {
            if integ < 48.0 {
                if let Some(pod_id) =
                    find_available_component(world, pos, ComponentKind::AutoRepairPod)
                {
                    if let Some(c) = world.component_mut(pod_id) {
                        c.occupied_by = Some(agent_id);
                    }
                    if let Some(a) = world.agent_mut(agent_id) {
                        a.task = AgentTask::RechargeBot { comp_id: pod_id };
                        a.status_text = "Heading to Repair Pod".to_string();
                    }
                    return;
                }
            }
        }
    }

    // 2) Role Jobs (uses Custom Role Priorities matrix in Mode 3n)
    if world.config.has_custom_priorities() {
        let jobs = world.role_priorities.ordered_jobs_for(kind.role_index());
        for job in jobs {
            if try_dispatch_job_category(world, agent_id, kind, armed, job) {
                return;
            }
        }
    } else {
        match kind {
            AgentKind::Human(ColonistRole::Guard) => {
                if try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Combat)
                    || try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Rescue)
                    || try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Console)
                    || try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Deliver)
                {
                    return;
                }
            }
            AgentKind::Bot(BotKind::Guard) => {
                if try_dispatch_job_category(world, agent_id, kind, true, JobCategory::Combat)
                    || try_dispatch_job_category(world, agent_id, kind, true, JobCategory::Rescue)
                {
                    return;
                }
            }
            AgentKind::Human(ColonistRole::Medic) => {
                if try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Rescue)
                    || try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Operate)
                    || try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Console)
                    || try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Deliver)
                {
                    return;
                }
            }
            AgentKind::Human(ColonistRole::Engineer) => {
                // Reasonable PB1 priorities for 2n/2i: Urgent Repair -> Rescue -> Build -> Telescope -> Operate -> Console -> Deliver -> Haul
                if try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Repair)
                    || try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Rescue)
                    || try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Build)
                    || try_dispatch_job_category(
                        world,
                        agent_id,
                        kind,
                        armed,
                        JobCategory::Telescope,
                    )
                    || try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Operate)
                    || try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Console)
                    || try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Deliver)
                    || try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Haul)
                {
                    return;
                }
            }
            AgentKind::Human(ColonistRole::Biologist) => {
                if try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Rescue)
                    || try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Operate)
                    || try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Console)
                    || try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Deliver)
                    || try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Haul)
                {
                    return;
                }
            }
            AgentKind::Human(ColonistRole::Worker) | AgentKind::Bot(BotKind::Worker) => {
                if try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Rescue)
                    || try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Deliver)
                    || try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Operate)
                    || try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Console)
                    || try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Haul)
                {
                    return;
                }
            }
            AgentKind::Bot(BotKind::Carrier) => {
                if try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Rescue)
                    || try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Deliver)
                    || try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Haul)
                {
                    return;
                }
            }
            AgentKind::Bot(BotKind::Constructor) => {
                if try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Repair)
                    || try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Build)
                    || try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Rescue)
                    || try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Deliver)
                {
                    return;
                }
            }
            AgentKind::Bot(BotKind::Driller) => {
                if try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Operate)
                    || try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Rescue)
                    || try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Deliver)
                    || try_dispatch_job_category(world, agent_id, kind, armed, JobCategory::Haul)
                {
                    return;
                }
            }
        }
    }

    // 3) Idle Bot behavior
    if kind.is_bot() {
        if tile.is_interior {
            if let Some(dest) = pick_wander_tile(world, pos, true) {
                if let Some(a) = world.agent_mut(agent_id) {
                    a.task = AgentTask::Wander { target: dest };
                    a.status_text = if matches!(kind, AgentKind::Bot(BotKind::Guard)) {
                        "Patrolling Colony".to_string()
                    } else {
                        "Idle (Indoors)".to_string()
                    };
                }
            } else if let Some(a) = world.agent_mut(agent_id) {
                a.idle_cooldown = 1.0;
            }
            return;
        }
        if world.config.effective_bot_tether() {
            let max_range = if matches!(kind, AgentKind::Bot(BotKind::Guard)) {
                0
            } else {
                world.recruitment.bot_airlock_range as i32
            };
            let airlocks = airlock_positions(world);
            if max_range == 0 {
                let shelters = nearest_shelter_tiles(world, pos, 6);
                if let Some(&dest) = shelters
                    .iter()
                    .find(|&&s| find_path_to_any(world, pos, &[s], false).is_some())
                {
                    if let Some(a) = world.agent_mut(agent_id) {
                        a.task = AgentTask::Wander { target: dest };
                        a.status_text = "Returning indoors".to_string();
                    }
                    return;
                }
            }
            let anchors = if !airlocks.is_empty() {
                airlocks
            } else if let Some(b) = world.buildings.first() {
                vec![b.center_pos()]
            } else {
                vec![Pos::new(0, 0)]
            };
            let cur_dist = nearest_airlock_dist(&anchors, pos)
                .map(|(_, d)| d)
                .unwrap_or(999);
            let eff_range = max_range.max(1);
            if cur_dist > eff_range || tile.is_airlock {
                if let Some(dest) = pick_bot_tethered_tile(world, pos, &anchors, eff_range) {
                    if let Some(a) = world.agent_mut(agent_id) {
                        a.task = AgentTask::Wander { target: dest };
                        a.status_text = "Returning near Airlock".to_string();
                    }
                    return;
                }
            } else if world.rand_range(100) < 55 {
                if let Some(dest) = pick_bot_tethered_tile(world, pos, &anchors, eff_range) {
                    if let Some(a) = world.agent_mut(agent_id) {
                        a.task = AgentTask::Wander { target: dest };
                        a.status_text = "Idle (Near Airlock)".to_string();
                    }
                    return;
                }
            }
            if let Some(a) = world.agent_mut(agent_id) {
                a.status_text = "Standby (Near Airlock)".to_string();
                a.idle_cooldown = 1.2;
            }
            return;
        }
        if let Some(dest) = pick_wander_tile(world, pos, evac) {
            if let Some(a) = world.agent_mut(agent_id) {
                a.task = AgentTask::Wander { target: dest };
                a.status_text = "Standby".to_string();
            }
        } else if let Some(a) = world.agent_mut(agent_id) {
            a.idle_cooldown = 1.2;
        }
        return;
    }

    // 4) Idle Human: return indoors if pressurized dome exists
    if !tile.is_pressurized {
        let shelter = nearest_pressurized_tiles(world, pos, 4);
        if !shelter.is_empty() && find_path_to_any(world, pos, &shelter, false).is_some() {
            if let Some(a) = world.agent_mut(agent_id) {
                a.task = AgentTask::SeekOxygen;
                a.status_text = "Returning indoors".to_string();
            }
            return;
        }
    }
    if let Some(dest) = pick_wander_tile(world, pos, tile.is_pressurized || evac) {
        if let Some(a) = world.agent_mut(agent_id) {
            a.task = AgentTask::Wander { target: dest };
            a.status_text = "Idle".to_string();
        }
    } else if let Some(a) = world.agent_mut(agent_id) {
        a.idle_cooldown = 1.0;
    }
}

fn try_dispatch_job_category(
    world: &mut World,
    agent_id: u32,
    kind: AgentKind,
    armed: bool,
    job: JobCategory,
) -> bool {
    let pos = world.agent(agent_id).unwrap().pos;
    let pb1_scopes = world.config.uses_pb1_telescopes();
    match job {
        JobCategory::Rescue => {
            if kind == AgentKind::Human(ColonistRole::Medic) {
                if assign_treat_patient(world, agent_id) {
                    return true;
                }
                if world.config.effective_stretchers()
                    && assign_field_emergency_treat(world, agent_id)
                {
                    return true;
                }
                return false;
            }
            if world.config.effective_stretchers() {
                assign_stretcher_rescue(world, agent_id)
            } else {
                false
            }
        }
        JobCategory::Combat => {
            if let Some(target_id) = find_nearest_revealed_hostile(world, pos) {
                if let Some(a) = world.agent_mut(agent_id) {
                    a.task = AgentTask::FightIntruder { target_id };
                    a.status_text = "Intercepting Intruder!".to_string();
                }
                return true;
            }
            if kind == AgentKind::Human(ColonistRole::Guard) && !armed {
                return assign_equip_gun(world, agent_id);
            }
            false
        }
        JobCategory::Repair => {
            if assign_repair_distress_ship(world, agent_id) || assign_repair_job(world, agent_id) {
                return true;
            }
            let can_repair_bots = kind == AgentKind::Human(ColonistRole::Engineer)
                || (kind == AgentKind::Bot(BotKind::Constructor)
                    && world.config.effective_bot_repairs_bots());
            if can_repair_bots {
                return assign_repair_bot_job(world, agent_id);
            }
            false
        }
        JobCategory::Build => assign_build_job(world, agent_id),
        JobCategory::Operate => match kind {
            AgentKind::Human(ColonistRole::Worker) | AgentKind::Bot(BotKind::Worker) => {
                assign_operate_component(world, agent_id, ColonistRole::Worker)
                    || assign_mine_job(world, agent_id)
            }
            AgentKind::Human(ColonistRole::Biologist) => {
                assign_operate_component(world, agent_id, ColonistRole::Biologist)
            }
            AgentKind::Human(ColonistRole::Engineer) => {
                assign_operate_component(world, agent_id, ColonistRole::Engineer)
            }
            AgentKind::Human(ColonistRole::Medic) => {
                assign_operate_component(world, agent_id, ColonistRole::Medic)
            }
            AgentKind::Bot(BotKind::Driller) => assign_mine_job(world, agent_id),
            _ => false,
        },
        JobCategory::Telescope => {
            if kind == AgentKind::Human(ColonistRole::Engineer)
                && world.stats.telescope_count > 0
            {
                assign_man_console(world, agent_id, &[ComponentKind::TelescopeConsole], 24.0)
            } else {
                false
            }
        }
        JobCategory::Console => match kind {
            AgentKind::Human(ColonistRole::Guard) => {
                if assign_man_console(world, agent_id, &[ComponentKind::SecurityConsole], 18.0) {
                    return true;
                }
                if pb1_scopes {
                    assign_man_console(world, agent_id, &[ComponentKind::RadioConsole], 18.0)
                } else {
                    assign_man_console(
                        world,
                        agent_id,
                        &[ComponentKind::RadioConsole, ComponentKind::TelescopeConsole],
                        18.0,
                    )
                }
            }
            AgentKind::Human(ColonistRole::Medic) => {
                assign_man_console(world, agent_id, &[ComponentKind::RadioConsole], 18.0)
            }
            AgentKind::Human(ColonistRole::Engineer) => {
                if pb1_scopes {
                    assign_man_console(world, agent_id, &[ComponentKind::RadioConsole], 18.0)
                } else {
                    assign_man_console(
                        world,
                        agent_id,
                        &[ComponentKind::TelescopeConsole, ComponentKind::RadioConsole],
                        18.0,
                    )
                }
            }
            AgentKind::Human(ColonistRole::Worker)
            | AgentKind::Bot(BotKind::Worker)
            | AgentKind::Human(ColonistRole::Biologist) => {
                if pb1_scopes {
                    assign_man_console(world, agent_id, &[ComponentKind::RadioConsole], 18.0)
                } else {
                    assign_man_console(
                        world,
                        agent_id,
                        &[ComponentKind::RadioConsole, ComponentKind::TelescopeConsole],
                        18.0,
                    )
                }
            }
            _ => false,
        },
        JobCategory::Deliver => {
            let indoor_only = kind == AgentKind::Human(ColonistRole::Medic)
                && !medic_allowed_outdoor_logistics(world, agent_id);
            assign_delivery_job(world, agent_id, indoor_only)
        }
        JobCategory::Haul => {
            let indoor_only = kind == AgentKind::Human(ColonistRole::Medic)
                && !medic_allowed_outdoor_logistics(world, agent_id);
            assign_haul_to_storage(world, agent_id, indoor_only)
        }
    }
}

fn assign_field_emergency_treat(world: &mut World, medic_id: u32) -> bool {
    let pos = world.agent(medic_id).unwrap().pos;
    let can_out = can_human_go_outdoors(world, medic_id);
    let patient = world
        .agents
        .iter()
        .filter(|p| {
            let pt = world.tile_at(p.pos);
            let reachable_mode = can_out || pt.is_airlock;
            p.id != medic_id
                && p.kind.is_human()
                && !p.hostile
                && p.health > 0.0
                && p.inside_mine.is_none()
                && !pt.is_interior
                && reachable_mode
                && (p.downed || p.health < 36.0)
                && !world.agents.iter().any(|o| {
                    matches!(o.task, AgentTask::FieldEmergencyTreat { patient_id, .. } if patient_id == p.id)
                })
        })
        .min_by_key(|p| (!p.downed, p.health as i32, p.pos.manhattan(pos)))
        .map(|p| (p.id, p.pos));
    let Some((patient_id, ppos)) = patient else {
        return false;
    };
    let adj = walkable_adjacent_or_self(world, ppos);
    if find_path_to_any(world, pos, &adj, false).is_none() {
        return false;
    }
    let med_item = find_nearest_free_item(world, pos, ResourceKind::MedicalSupplies, !can_out);
    if let Some(iid) = med_item {
        if let Some(it) = world.item_mut(iid) {
            it.reserved_by = Some(medic_id);
        }
    }
    if let Some(a) = world.agent_mut(medic_id) {
        a.task = AgentTask::FieldEmergencyTreat {
            patient_id,
            med_item,
        };
        a.status_text = "Rushing to Field Emergency!".to_string();
    }
    true
}

fn assign_stretcher_rescue(world: &mut World, lead_id: u32) -> bool {
    let lead_pos = world.agent(lead_id).unwrap().pos;
    let can_out = can_human_go_outdoors(world, lead_id);
    let patient = world
        .agents
        .iter()
        .filter(|p| {
            let pt = world.tile_at(p.pos);
            let reachable_mode = can_out || pt.is_airlock;
            p.id != lead_id
                && p.downed
                && !p.carried_by_rescue
                && !p.hostile
                && p.health > 0.0
                && !pt.is_interior
                && reachable_mode
                && !world.agents.iter().any(|o| {
                    matches!(o.task, AgentTask::StretcherRescueLead { patient_id, .. } if patient_id == p.id)
                })
        })
        .min_by_key(|p| (p.health as i32, p.pos.manhattan(lead_pos)))
        .map(|p| (p.id, p.pos));
    let Some((patient_id, ppos)) = patient else {
        return false;
    };
    let Some(stretcher_item) =
        find_nearest_free_item(world, lead_pos, ResourceKind::Stretcher, !can_out)
    else {
        return false;
    };
    let partner = world
        .agents
        .iter()
        .filter(|pa| {
            pa.id != lead_id
                && pa.id != patient_id
                && !pa.hostile
                && !pa.downed
                && !pa.is_tourist
                && !pa.is_distress_guest
                && pa.inside_mine.is_none()
                && !matches!(pa.kind, AgentKind::Human(ColonistRole::Medic))
                && (!pa.kind.is_human() || (pa.oxygen >= 65.0 && pa.health >= 55.0))
                && matches!(pa.task, AgentTask::Idle | AgentTask::Wander { .. })
        })
        .min_by_key(|pa| pa.pos.manhattan(ppos))
        .map(|pa| (pa.id, pa.pos));
    let Some((partner_id, partner_pos)) = partner else {
        return false;
    };
    let adj = walkable_adjacent_or_self(world, ppos);
    if find_path_to_any(world, lead_pos, &adj, false).is_none()
        || find_path_to_any(world, partner_pos, &adj, false).is_none()
    {
        return false;
    }
    if let Some(it) = world.item_mut(stretcher_item) {
        it.reserved_by = Some(lead_id);
    }
    if let Some(lead) = world.agent_mut(lead_id) {
        lead.task = AgentTask::StretcherRescueLead {
            patient_id,
            stretcher_item,
            partner_id,
            loaded: false,
            dest_bed: None,
        };
        lead.path.clear();
        lead.status_text = "Fetching Medical Stretcher".to_string();
    }
    if let Some(pa) = world.agent_mut(partner_id) {
        pa.task = AgentTask::StretcherRescueAssist {
            patient_id,
            lead_id,
        };
        pa.path.clear();
        pa.status_text = "Joining Stretcher Rescue".to_string();
    }
    true
}

fn airlock_positions(world: &World) -> Vec<Pos> {
    let pb1_lander = world.config.has_pb1_lander();
    let mut out = Vec::new();
    for b in &world.buildings {
        if !b.is_operational() {
            continue;
        }
        if b.kind == BuildingKind::Airlock {
            out.push(b.origin);
        } else if b.kind == BuildingKind::ColonyShip && !pb1_lander {
            out.push(Pos::new(b.origin.x + 1, b.origin.y + 2));
        }
    }
    out
}

fn nearest_airlock_dist(airlocks: &[Pos], p: Pos) -> Option<(Pos, i32)> {
    airlocks
        .iter()
        .copied()
        .map(|a| (a, p.manhattan(a)))
        .min_by_key(|&(_, d)| d)
}

fn pick_bot_tethered_tile(
    world: &mut World,
    from: Pos,
    airlocks: &[Pos],
    max_range: i32,
) -> Option<Pos> {
    let (anchor, _) = nearest_airlock_dist(airlocks, from)?;
    let r = max_range.max(1);
    let span = (r * 2 + 1) as usize;
    for _ in 0..32 {
        let dx = (world.rand_range(span) as i32) - r;
        let dy = (world.rand_range(span) as i32) - r;
        let p = Pos::new(anchor.x + dx, anchor.y + dy);
        if p == from || !world.in_bounds(p) {
            continue;
        }
        let d = p.manhattan(anchor);
        if d == 0 || d > r {
            continue;
        }
        let t = world.tile_at(p);
        if !t.walkable || t.is_interior || t.is_airlock {
            continue;
        }
        if find_path_to_any(world, from, &[p], false).is_some() {
            return Some(p);
        }
    }
    for dist in 1..=r {
        for dy in -dist..=dist {
            for dx in -dist..=dist {
                if dx.abs() + dy.abs() != dist {
                    continue;
                }
                let p = Pos::new(anchor.x + dx, anchor.y + dy);
                if p == from || !world.in_bounds(p) {
                    continue;
                }
                let t = world.tile_at(p);
                if t.walkable && !t.is_interior && !t.is_airlock {
                    if find_path_to_any(world, from, &[p], false).is_some() {
                        return Some(p);
                    }
                }
            }
        }
    }
    None
}

fn find_nearest_revealed_hostile(world: &World, from: Pos) -> Option<u32> {
    world
        .agents
        .iter()
        .filter(|a| a.hostile && !a.disguised && a.health > 0.0)
        .min_by_key(|a| a.pos.manhattan(from))
        .map(|a| a.id)
}

fn assign_equip_gun(world: &mut World, agent_id: u32) -> bool {
    let pos = world.agent(agent_id).unwrap().pos;
    let Some(item_id) = find_nearest_free_item(world, pos, ResourceKind::Gun, false) else {
        return false;
    };
    if let Some(it) = world.item_mut(item_id) {
        it.reserved_by = Some(agent_id);
    }
    if let Some(a) = world.agent_mut(agent_id) {
        a.task = AgentTask::EquipGun { item_id };
        a.status_text = "Arming at Armory".to_string();
    }
    true
}

fn assign_man_console(
    world: &mut World,
    agent_id: u32,
    kinds: &[ComponentKind],
    duration: f32,
) -> bool {
    let pos = world.agent(agent_id).unwrap().pos;
    for &ck in kinds {
        let mut cands: Vec<(u32, Pos, i32)> = world
            .components
            .iter()
            .filter(|c| {
                c.built
                    && c.kind == ck
                    && c.occupied_by.is_none()
                    && world
                        .building(c.building_id)
                        .map(|b| b.is_operational())
                        .unwrap_or(false)
            })
            .map(|c| (c.id, c.pos, c.pos.manhattan(pos)))
            .collect();
        cands.sort_by_key(|(_, _, d)| *d);
        for (cid, cpos, _) in cands {
            if find_path_to_any(world, pos, &[cpos], false).is_some() {
                if let Some(c) = world.component_mut(cid) {
                    c.occupied_by = Some(agent_id);
                }
                if let Some(a) = world.agent_mut(agent_id) {
                    a.task = AgentTask::ManConsole {
                        comp_id: cid,
                        timer: duration,
                    };
                    a.status_text = format!("Heading to {}", ck.short_name());
                }
                return true;
            }
        }
    }
    false
}

fn assign_drink(world: &mut World, agent_id: u32, comp_id: u32) {
    if let Some(c) = world.component_mut(comp_id) {
        c.occupied_by = Some(agent_id);
    }
    if let Some(a) = world.agent_mut(agent_id) {
        a.task = AgentTask::Drink { comp_id };
        a.status_text = "Going to drink".to_string();
    }
}

fn assign_sleep(world: &mut World, agent_id: u32, comp_id: u32) {
    if let Some(c) = world.component_mut(comp_id) {
        c.occupied_by = Some(agent_id);
    }
    if let Some(a) = world.agent_mut(agent_id) {
        a.task = AgentTask::Sleep { comp_id };
        a.status_text = "Heading to Bunk".to_string();
    }
}

fn assign_seek_heal(world: &mut World, agent_id: u32, comp_id: u32) {
    if let Some(c) = world.component_mut(comp_id) {
        c.occupied_by = Some(agent_id);
    }
    if let Some(a) = world.agent_mut(agent_id) {
        a.task = AgentTask::SeekHeal { comp_id };
        a.status_text = "Heading to Sick Bay".to_string();
    }
}

fn assign_eat(world: &mut World, agent_id: u32) -> bool {
    let pos = world.agent(agent_id).unwrap().pos;
    let food_id = if world.config.is_classic() {
        find_nearest_free_item(world, pos, ResourceKind::Meal, false)
    } else {
        find_nearest_free_item(world, pos, ResourceKind::Meal, false)
            .or_else(|| find_nearest_free_item(world, pos, ResourceKind::Vegetables, false))
    };
    let Some(item_id) = food_id else {
        return false;
    };
    let table_pos = world
        .components
        .iter()
        .filter(|c| c.built && c.kind == ComponentKind::Table)
        .min_by_key(|c| c.pos.manhattan(pos))
        .map(|c| c.pos);
    abort_task(world, agent_id);
    if let Some(it) = world.item_mut(item_id) {
        it.reserved_by = Some(agent_id);
    }
    if let Some(a) = world.agent_mut(agent_id) {
        a.task = AgentTask::Eat { item_id, table_pos };
        a.status_text = "Getting Food".to_string();
    }
    true
}

fn assign_relax(world: &mut World, agent_id: u32) -> bool {
    let pos = world.agent(agent_id).unwrap().pos;
    let best = world
        .components
        .iter()
        .filter(|c| {
            c.built
                && c.kind.is_relax_station()
                && c.occupied_by.is_none()
                && world
                    .building(c.building_id)
                    .map(|b| b.is_operational())
                    .unwrap_or(false)
        })
        .min_by_key(|c| c.pos.manhattan(pos))
        .map(|c| c.id);
    let Some(comp_id) = best else {
        return false;
    };
    if let Some(c) = world.component_mut(comp_id) {
        c.occupied_by = Some(agent_id);
    }
    if let Some(a) = world.agent_mut(agent_id) {
        a.task = AgentTask::Relax {
            comp_id,
            timer: 5.5,
        };
        a.status_text = "Taking a break".to_string();
    }
    true
}

fn assign_treat_patient(world: &mut World, medic_id: u32) -> bool {
    let pos = world.agent(medic_id).unwrap().pos;
    let classic = world.config.is_classic();
    let patient = world
        .agents
        .iter()
        .filter_map(|p| {
            if let AgentTask::SeekHeal { comp_id } = p.task {
                let already_treated = world.agents.iter().any(|other| {
                    matches!(
                        other.task,
                        AgentTask::TreatPatient { patient_id, .. } if patient_id == p.id
                    )
                });
                if !already_treated && (p.health < 95.0 || p.infected) {
                    return Some((p.id, comp_id, p.infected, p.pos.manhattan(pos)));
                }
            }
            None
        })
        .min_by_key(|(_, _, inf, d)| (!*inf, *d));
    let Some((patient_id, bed_comp, pat_infected, _)) = patient else {
        return false;
    };

    let cabinet_med = world
        .items
        .iter()
        .filter(|i| {
            i.kind == ResourceKind::MedicalSupplies
                && i.carried_by.is_none()
                && i.reserved_by.is_none()
                && world
                    .tile_at(i.pos)
                    .component_id
                    .and_then(|cid| world.component(cid))
                    .map(|c| c.built && c.kind == ComponentKind::MedicalCabinet)
                    .unwrap_or(false)
        })
        .min_by_key(|i| i.pos.manhattan(pos))
        .and_then(|i| {
            if find_path_to_any(world, pos, &[i.pos], false).is_some() {
                Some(i.id)
            } else {
                None
            }
        });

    let indoor_only = !medic_allowed_outdoor_logistics(world, medic_id);
    let med_item = cabinet_med
        .or_else(|| find_nearest_free_item(world, pos, ResourceKind::MedicalSupplies, indoor_only))
        .or_else(|| find_nearest_free_item(world, pos, ResourceKind::MedicalSupplies, false));
    if (classic || pat_infected) && med_item.is_none() {
        return false;
    }
    if let Some(iid) = med_item {
        if let Some(it) = world.item_mut(iid) {
            it.reserved_by = Some(medic_id);
        }
    }
    if let Some(a) = world.agent_mut(medic_id) {
        a.task = AgentTask::TreatPatient {
            patient_id,
            bed_comp,
            med_item,
        };
        a.status_text = "Treating patient".to_string();
    }
    true
}

fn assign_repair_distress_ship(world: &mut World, agent_id: u32) -> bool {
    if !can_human_go_outdoors(world, agent_id) {
        return false;
    }
    let Some(pad_id) = world.active_distress.as_ref().and_then(|m| {
        if m.needs.contains(&DistressAidKind::Repair)
            && !m.fulfilled.contains(&DistressAidKind::Repair)
        {
            Some(m.pad_id)
        } else {
            None
        }
    }) else {
        return false;
    };
    let already_going = world
        .agents
        .iter()
        .any(|a| matches!(a.task, AgentTask::RepairDistressShip { pad_id: p, .. } if p == pad_id));
    if already_going {
        return false;
    }
    let pos = world.agent(agent_id).unwrap().pos;
    let targets = pad_delivery_tiles(world, pad_id);
    if targets.is_empty() || find_path_to_any(world, pos, &targets, false).is_none() {
        return false;
    }
    let spares = find_nearest_free_item(world, pos, ResourceKind::Spares, false);
    if world.config.is_classic() && spares.is_none() {
        return false;
    }
    if let Some(iid) = spares {
        if let Some(it) = world.item_mut(iid) {
            it.reserved_by = Some(agent_id);
        }
    }
    if let Some(a) = world.agent_mut(agent_id) {
        a.task = AgentTask::RepairDistressShip {
            pad_id,
            spares_item: spares,
        };
        a.status_text = "Repairing Distress Vessel".to_string();
    }
    true
}

/// Repairs EVERY damaged built structure (including non-degrading Domes/Collectors/Pads hit by
/// meteors or lightning!) so no structure is ever "forgotten".
fn repair_urgency_tier(world: &World, b: &Building) -> Option<u8> {
    if !b.built || b.kind == BuildingKind::ColonyShip || b.condition >= 94.0 {
        return None;
    }
    let o2_working = world
        .buildings
        .iter()
        .filter(|x| x.kind == BuildingKind::OxygenGenerator && x.is_operational())
        .count();
    let water_working = world
        .buildings
        .iter()
        .filter(|x| x.kind == BuildingKind::WaterExtractor && x.is_operational())
        .count();
    let airlock_working = world
        .buildings
        .iter()
        .filter(|x| x.kind == BuildingKind::Airlock && x.is_operational())
        .count();
    match b.kind {
        BuildingKind::WaterExtractor => {
            if b.condition <= 20.0 && water_working == 0 {
                Some(0)
            } else if b.condition < 82.0 {
                Some(if water_working <= 1 { 0 } else { 1 })
            } else {
                None
            }
        }
        BuildingKind::OxygenGenerator => {
            if b.condition <= 20.0 && o2_working == 0 {
                Some(0)
            } else if b.condition < 82.0 {
                Some(if o2_working <= 1 { 0 } else { 1 })
            } else {
                None
            }
        }
        BuildingKind::Airlock => {
            if b.condition <= 25.0 && airlock_working == 0 {
                Some(0)
            } else if b.condition < 88.0 {
                Some(1)
            } else {
                None
            }
        }
        BuildingKind::SolarPanel
        | BuildingKind::WindTurbine
        | BuildingKind::LightningRod
        | BuildingKind::PowerCollector
        | BuildingKind::WaterStorage => {
            if b.condition <= 10.0 {
                Some(1)
            } else if b.condition < 75.0 {
                Some(2)
            } else {
                None
            }
        }
        _ => {
            if b.condition <= 15.0 {
                Some(1)
            } else if b.condition < 85.0 {
                Some(3)
            } else {
                None
            }
        }
    }
}

fn colony_needs_spares_urgently(world: &World) -> bool {
    let spares_have = world.stats.resource_counts[ResourceKind::Spares.idx()];
    if spares_have >= 3 {
        return false;
    }
    let bld_need = world
        .buildings
        .iter()
        .any(|b| repair_urgency_tier(world, b).is_some());
    let bot_need = world
        .agents
        .iter()
        .any(|a| a.kind.is_bot() && a.integrity < 65.0);
    bld_need || bot_need
}

fn assign_repair_job(world: &mut World, agent_id: u32) -> bool {
    let pos = world.agent(agent_id).unwrap().pos;
    let can_out = can_human_go_outdoors(world, agent_id);
    let classic = world.config.is_classic();
    let mut damaged: Vec<(u8, u32, f32, i32)> = world
        .buildings
        .iter()
        .filter_map(|b| {
            let tier = repair_urgency_tier(world, b)?;
            // Airlocks touch interior tiles so they can be repaired from indoors even if can_out == false!
            if !can_out && b.kind.is_exterior() {
                return None;
            }
            let already = world.agents.iter().any(|a| {
                matches!(
                    a.task,
                    AgentTask::RepairBuilding { building_id, .. } if building_id == b.id
                )
            });
            if already {
                return None;
            }
            Some((tier, b.id, b.condition, b.center_pos().manhattan(pos)))
        })
        .collect();
    if damaged.is_empty() {
        return false;
    }
    damaged.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.2.partial_cmp(&b.2).unwrap_or(Ordering::Equal))
            .then_with(|| a.3.cmp(&b.3))
    });
    for (_, bid, cond, _) in damaged {
        let targets = world
            .building(bid)
            .map(|b| approach_tiles_for_building(world, b))
            .unwrap_or_default();
        if targets.is_empty() || find_path_to_any(world, pos, &targets, false).is_none() {
            continue;
        }
        let spares = find_nearest_free_item(world, pos, ResourceKind::Spares, !can_out);
        if spares.is_none() && (classic || cond >= 35.0) {
            continue;
        }
        if let Some(iid) = spares {
            if let Some(it) = world.item_mut(iid) {
                it.reserved_by = Some(agent_id);
            }
        }
        if let Some(a) = world.agent_mut(agent_id) {
            a.task = AgentTask::RepairBuilding {
                building_id: bid,
                spares_item: spares,
            };
            a.status_text = "Urgent Repair".to_string();
        }
        return true;
    }
    false
}

/// Dispatches a human Engineer (or Constructor Bot when `bot_repairs_bots` is enabled) to repair
/// a damaged Robot before it breaks down permanently at 0% integrity.
fn assign_repair_bot_job(world: &mut World, agent_id: u32) -> bool {
    let pos = world.agent(agent_id).unwrap().pos;
    let can_out = can_human_go_outdoors(world, agent_id);
    let classic = world.config.is_classic();

    let mut targets: Vec<(u32, Pos, f32, i32)> = world
        .agents
        .iter()
        .filter(|b| {
            b.id != agent_id
                && b.kind.is_bot()
                && b.integrity > 0.0
                && b.integrity < 65.0
                && b.inside_mine.is_none()
                && !matches!(b.task, AgentTask::RechargeBot { .. })
                && (can_out || world.tile_at(b.pos).is_interior)
                && !world.agents.iter().any(|o| {
                    matches!(o.task, AgentTask::RepairBot { bot_id, .. } if bot_id == b.id)
                })
        })
        .map(|b| (b.id, b.pos, b.integrity, b.pos.manhattan(pos)))
        .collect();
    if targets.is_empty() {
        return false;
    }
    targets.sort_by(|a, b| {
        a.2.partial_cmp(&b.2)
            .unwrap_or(Ordering::Equal)
            .then_with(|| a.3.cmp(&b.3))
    });

    for (bot_id, bpos, integ, _) in targets {
        let adj = walkable_adjacent_or_self(world, bpos);
        if adj.is_empty() || find_path_to_any(world, pos, &adj, false).is_none() {
            continue;
        }
        let spares = find_nearest_free_item(world, pos, ResourceKind::Spares, !can_out);
        if spares.is_none() && (classic || integ >= 30.0) {
            continue;
        }
        if let Some(iid) = spares {
            if let Some(it) = world.item_mut(iid) {
                it.reserved_by = Some(agent_id);
            }
        }
        if let Some(a) = world.agent_mut(agent_id) {
            a.task = AgentTask::RepairBot {
                bot_id,
                spares_item: spares,
            };
            a.status_text = "Servicing Robot".to_string();
        }
        return true;
    }
    false
}

fn blueprint_sbco_rank(b: &Building) -> (u8, bool, u32) {
    let role_prio = match b.kind {
        BuildingKind::Airlock => 0,
        BuildingKind::OxygenGenerator | BuildingKind::WaterExtractor => 1,
        BuildingKind::PowerCable
        | BuildingKind::SolarPanel
        | BuildingKind::WindTurbine
        | BuildingKind::PowerCollector
        | BuildingKind::WaterStorage => 2,
        BuildingKind::Canteen | BuildingKind::BioDome | BuildingKind::Corridor => 3,
        BuildingKind::SickBay | BuildingKind::Dormitory | BuildingKind::Storage => 4,
        _ => 5,
    };
    let has_partial_delivery = !b.delivered.is_empty();
    (role_prio, !has_partial_delivery, b.id)
}

fn assign_build_job(world: &mut World, agent_id: u32) -> bool {
    let pos = world.agent(agent_id).unwrap().pos;
    let can_out = can_human_go_outdoors(world, agent_id);
    let classic = world.config.is_classic();

    let mut comp_cands: Vec<(u32, Pos, i32)> = world
        .components
        .iter()
        .filter(|c| {
            !c.built
                && c.all_materials_delivered(classic)
                && !world.agents.iter().any(
                    |a| matches!(a.task, AgentTask::BuildComponent { comp_id } if comp_id == c.id),
                )
        })
        .map(|c| (c.id, c.pos, c.pos.manhattan(pos)))
        .collect();
    comp_cands.sort_by_key(|(_, _, d)| *d);
    for (cid, cpos, _) in comp_cands {
        if find_path_to_any(world, pos, &[cpos], false).is_some() {
            if let Some(a) = world.agent_mut(agent_id) {
                a.task = AgentTask::BuildComponent { comp_id: cid };
                a.status_text = "Installing component".to_string();
            }
            return true;
        }
    }

    if !can_out {
        return false;
    }

    let mut bld_cands: Vec<((u8, bool, u32), u32, i32)> = world
        .buildings
        .iter()
        .filter(|b| {
            !b.built
                && b.all_materials_delivered(classic)
                && world
                    .agents
                    .iter()
                    .filter(|a| {
                        matches!(a.task, AgentTask::BuildBuilding { building_id } if building_id == b.id)
                    })
                    .count()
                    < 2
        })
        .map(|b| (blueprint_sbco_rank(b), b.id, b.center_pos().manhattan(pos)))
        .collect();
    bld_cands.sort_by_key(|&(rank, _, d)| (rank, d));
    for (_, bid, _) in bld_cands {
        let targets = world
            .building(bid)
            .map(|b| approach_tiles_for_building(world, b))
            .unwrap_or_default();
        if !targets.is_empty() && find_path_to_any(world, pos, &targets, false).is_some() {
            if let Some(a) = world.agent_mut(agent_id) {
                a.task = AgentTask::BuildBuilding { building_id: bid };
                a.status_text = "Heading to build".to_string();
            }
            return true;
        }
    }
    false
}

fn assign_delivery_job(world: &mut World, agent_id: u32, indoor_only: bool) -> bool {
    let pos = world.agent(agent_id).unwrap().pos;
    let can_out = !indoor_only && can_human_go_outdoors(world, agent_id);
    let classic = world.config.is_classic();

    // Priority 0: Outbound crates & Coin payment for a confirmed Merchant Trade order!
    if can_out {
        if let Some((pad_id, pay_crate, outbound)) = world.active_trader.as_ref().and_then(|tr| {
            tr.pending_trade
                .as_ref()
                .map(|pt| (tr.pad_id, pt.payment_coin_crate, pt.outbound_items.clone()))
        }) {
            let pad_targets = pad_delivery_tiles(world, pad_id);
            if !pad_targets.is_empty() {
                if let Some(coin_id) = pay_crate {
                    let coin_free = world
                        .item(coin_id)
                        .filter(|i| i.carried_by.is_none() && i.reserved_by.is_none())
                        .map(|i| i.pos);
                    if let Some(cpos) = coin_free {
                        if find_path_to_any(world, pos, &[cpos], false).is_some()
                            && find_path_to_any(world, cpos, &pad_targets, false).is_some()
                        {
                            if let Some(it) = world.item_mut(coin_id) {
                                it.reserved_by = Some(agent_id);
                            }
                            if let Some(a) = world.agent_mut(agent_id) {
                                a.task = AgentTask::DeliverToTrader {
                                    item_id: coin_id,
                                    pad_id,
                                };
                                a.status_text = "Hauling Coins to Trader".to_string();
                            }
                            return true;
                        }
                    }
                }
                for (res, need_qty) in outbound {
                    let inflight = in_flight_to_trader(world, pad_id, res);
                    if inflight >= need_qty as usize {
                        continue;
                    }
                    if let Some(item_id) =
                        find_reachable_free_item(world, pos, res, &pad_targets, false)
                    {
                        if let Some(it) = world.item_mut(item_id) {
                            it.reserved_by = Some(agent_id);
                        }
                        if let Some(a) = world.agent_mut(agent_id) {
                            a.task = AgentTask::DeliverToTrader { item_id, pad_id };
                            a.status_text = format!("Hauling {} to Trader", res.short_name());
                        }
                        return true;
                    }
                }
            }
        }
    }

    // Priority A: Materials for Component blueprints
    let mut comp_bp: Vec<(bool, u32, Pos, Vec<(ResourceKind, u8)>)> = world
        .components
        .iter()
        .filter(|c| !c.built)
        .map(|c| {
            (
                !c.delivered.is_empty(),
                c.id,
                c.pos,
                c.missing_materials(classic),
            )
        })
        .collect();
    comp_bp.sort_by_key(|&(has_some, cid, _, _)| (!has_some, cid));
    for (_, cid, cpos, missing) in comp_bp {
        for (res, need_count) in missing {
            let inflight = in_flight_to_component(world, cid, res, true);
            if inflight >= need_count as usize {
                continue;
            }
            if let Some(item_id) = find_reachable_free_item(world, pos, res, &[cpos], !can_out) {
                if let Some(it) = world.item_mut(item_id) {
                    it.reserved_by = Some(agent_id);
                }
                if let Some(a) = world.agent_mut(agent_id) {
                    a.task = AgentTask::DeliverToComponent {
                        item_id,
                        comp_id: cid,
                        for_construction: true,
                    };
                    a.status_text = format!("Hauling {} to blueprint", res.short_name());
                }
                return true;
            }
        }
    }

    // Priority B: Materials for Building blueprints
    if can_out {
        let mut bld_bp: Vec<((u8, bool, u32), u32, Vec<(ResourceKind, u8)>, Vec<Pos>)> = world
            .buildings
            .iter()
            .filter(|b| !b.built)
            .map(|b| {
                (
                    blueprint_sbco_rank(b),
                    b.id,
                    b.missing_materials(classic),
                    approach_tiles_for_building(world, b),
                )
            })
            .collect();
        bld_bp.sort_by_key(|&(rank, _, _, _)| rank);
        for (_, bid, missing, targets) in bld_bp {
            if targets.is_empty() {
                continue;
            }
            for (res, need_count) in missing {
                let inflight = in_flight_to_building(world, bid, res);
                if inflight >= need_count as usize {
                    continue;
                }
                if let Some(item_id) = find_reachable_free_item(world, pos, res, &targets, false) {
                    if let Some(it) = world.item_mut(item_id) {
                        it.reserved_by = Some(agent_id);
                    }
                    if let Some(a) = world.agent_mut(agent_id) {
                        a.task = AgentTask::DeliverToBuilding {
                            item_id,
                            building_id: bid,
                        };
                        a.status_text = format!("Hauling {} to site", res.short_name());
                    }
                    return true;
                }
            }
        }
    }

    // Priority C: Recipe inputs for built operational production Components
    // Boost MealMaker & urgent SparesWorkshop so colonies never starve or stall on repairs!
    let urgent_spares = colony_needs_spares_urgently(world);
    let mut recipe_cands: Vec<(u8, u8, u32, Pos, ComponentKind, Vec<ResourceKind>)> = world
        .components
        .iter()
        .filter(|c| {
            c.built
                && c.priority > 0
                && (c.kind.accepts_meal_input() || !c.kind.inputs_for(classic).is_empty())
                && under_production_cap(world, c.kind)
                && world
                    .building(c.building_id)
                    .map(|b| b.is_operational())
                    .unwrap_or(false)
        })
        .map(|c| {
            let boost = if c.kind == ComponentKind::MealMaker {
                0
            } else if urgent_spares && c.kind == ComponentKind::SparesWorkshop {
                0
            } else {
                1
            };
            (
                boost,
                c.priority,
                c.id,
                c.pos,
                c.kind,
                c.missing_recipe_inputs(classic),
            )
        })
        .filter(|(_, _, _, _, _, miss)| !miss.is_empty())
        .collect();
    recipe_cands.sort_by_key(|&(boost, cprio, _, cpos, _, _)| {
        (boost, Reverse(cprio), cpos.manhattan(pos))
    });

    for (_, _, cid, cpos, ckind, missing) in recipe_cands {
        if ckind.accepts_meal_input() {
            let already_coming = world.agents.iter().any(|a| {
                matches!(
                    a.task,
                    AgentTask::DeliverToComponent {
                        comp_id,
                        for_construction: false,
                        ..
                    } if comp_id == cid
                )
            });
            if already_coming {
                continue;
            }
            let item_opt =
                find_reachable_free_item(world, pos, ResourceKind::Vegetables, &[cpos], !can_out)
                    .or_else(|| {
                        find_reachable_free_item(
                            world,
                            pos,
                            ResourceKind::LabMeat,
                            &[cpos],
                            !can_out,
                        )
                    });
            if let Some(item_id) = item_opt {
                if let Some(it) = world.item_mut(item_id) {
                    it.reserved_by = Some(agent_id);
                }
                if let Some(a) = world.agent_mut(agent_id) {
                    a.task = AgentTask::DeliverToComponent {
                        item_id,
                        comp_id: cid,
                        for_construction: false,
                    };
                    a.status_text = "Loading Meal Maker".to_string();
                }
                return true;
            }
        } else {
            for res in missing {
                let need_qty = ckind
                    .inputs_for(classic)
                    .iter()
                    .filter(|&&k| k == res)
                    .count();
                let have_qty = world
                    .component(cid)
                    .map(|c| c.loaded_inputs.iter().filter(|&&k| k == res).count())
                    .unwrap_or(0);
                let inflight = in_flight_to_component(world, cid, res, false);
                if have_qty + inflight >= need_qty {
                    continue;
                }
                if let Some(item_id) = find_reachable_free_item(world, pos, res, &[cpos], !can_out)
                {
                    if let Some(it) = world.item_mut(item_id) {
                        it.reserved_by = Some(agent_id);
                    }
                    if let Some(a) = world.agent_mut(agent_id) {
                        a.task = AgentTask::DeliverToComponent {
                            item_id,
                            comp_id: cid,
                            for_construction: false,
                        };
                        a.status_text = format!("Loading {}", ckind.short_name());
                    }
                    return true;
                }
            }
        }
    }
    false
}

fn assign_operate_component(world: &mut World, agent_id: u32, role: ColonistRole) -> bool {
    let pos = world.agent(agent_id).unwrap().pos;
    let classic = world.config.is_classic();
    let urgent_spares = colony_needs_spares_urgently(world);
    let mut cands: Vec<(u8, u8, u32, Pos, i32)> = world
        .components
        .iter()
        .filter(|c| {
            c.built
                && c.priority > 0
                && !c.kind.is_control_console()
                && c.occupied_by.is_none()
                && c.kind.operator_role() == Some(role)
                && c.has_all_recipe_inputs(classic)
                && under_production_cap(world, c.kind)
                && world
                    .building(c.building_id)
                    .map(|b| b.is_operational())
                    .unwrap_or(false)
        })
        .map(|c| {
            let boost = if urgent_spares && c.kind == ComponentKind::SparesWorkshop {
                0
            } else {
                1
            };
            (boost, c.priority, c.id, c.pos, c.pos.manhattan(pos))
        })
        .collect();
    cands.sort_by_key(|&(boost, prio, _, _, d)| (boost, Reverse(prio), d));
    for (_, _, cid, cpos, _) in cands {
        if find_path_to_any(world, pos, &[cpos], false).is_some() {
            if let Some(c) = world.component_mut(cid) {
                c.occupied_by = Some(agent_id);
            }
            if let Some(a) = world.agent_mut(agent_id) {
                a.task = AgentTask::OperateComponent { comp_id: cid };
                a.status_text = "Heading to workstation".to_string();
            }
            return true;
        }
    }
    false
}

fn assign_mine_job(world: &mut World, agent_id: u32) -> bool {
    let ore_cap = world.manufacture_limits.get(ManufactureLimits::IDX_ORE);
    if !can_human_go_outdoors(world, agent_id)
        || world.stats.resource_counts[ResourceKind::Ore.idx()] >= ore_cap
    {
        return false;
    }
    let pos = world.agent(agent_id).unwrap().pos;
    let mut mines: Vec<(u32, i32)> = world
        .buildings
        .iter()
        .filter(|b| {
            b.kind == BuildingKind::Mine
                && b.is_operational()
                && world
                    .agents
                    .iter()
                    .filter(|a| {
                        matches!(a.task, AgentTask::MineOre { building_id } if building_id == b.id)
                    })
                    .count()
                    < 2
        })
        .map(|b| (b.id, b.center_pos().manhattan(pos)))
        .collect();
    mines.sort_by_key(|(_, d)| *d);
    for (bid, _) in mines {
        let targets = world
            .building(bid)
            .map(|b| approach_tiles_for_building(world, b))
            .unwrap_or_default();
        if !targets.is_empty() && find_path_to_any(world, pos, &targets, false).is_some() {
            if let Some(a) = world.agent_mut(agent_id) {
                a.task = AgentTask::MineOre { building_id: bid };
                a.status_text = "Heading to Ore Mine".to_string();
            }
            return true;
        }
    }
    false
}

fn assign_haul_to_storage(world: &mut World, agent_id: u32, indoor_only: bool) -> bool {
    let pos = world.agent(agent_id).unwrap().pos;
    let can_out = !indoor_only && can_human_go_outdoors(world, agent_id);
    let pay_crate = world
        .active_trader
        .as_ref()
        .and_then(|t| t.pending_trade.as_ref())
        .and_then(|pt| pt.payment_coin_crate);

    let mut tile_load: HashMap<Pos, usize> = HashMap::new();
    for it in &world.items {
        if it.carried_by.is_none() {
            *tile_load.entry(it.pos).or_insert(0) += 1;
        }
    }
    for ag in &world.agents {
        if let AgentTask::HaulToStorage { dest, .. } = ag.task {
            *tile_load.entry(dest).or_insert(0) += 1;
        }
    }

    // Existing primary Coin Crate in Storage (so any new Coin Crates consolidate into 1 crate!)
    let primary_coin_crate: Option<(u32, Pos)> = world
        .items
        .iter()
        .filter(|i| {
            i.kind == ResourceKind::Credit
                && i.carried_by.is_none()
                && i.reserved_by.is_none()
                && Some(i.id) != pay_crate
                && world
                    .tile_at(i.pos)
                    .building_id
                    .and_then(|bid| world.building(bid))
                    .map(|b| b.built && b.kind == BuildingKind::Storage)
                    .unwrap_or(false)
        })
        .min_by_key(|i| i.id)
        .map(|i| (i.id, i.pos));

    let storage_tiles: Vec<Pos> = world
        .buildings
        .iter()
        .filter(|b| b.built && b.kind == BuildingKind::Storage)
        .flat_map(|b| b.interior_tiles())
        .filter(|p| tile_load.get(p).copied().unwrap_or(0) < STORAGE_CRATES_PER_TILE)
        .collect();

    let canteen_tiles: Vec<Pos> = world
        .buildings
        .iter()
        .filter(|b| b.built && b.kind == BuildingKind::Canteen)
        .flat_map(|b| b.interior_tiles())
        .filter(|&p| {
            world.tile_at(p).component_id.is_none() && tile_load.get(&p).copied().unwrap_or(0) < 3
        })
        .collect();

    let armory_tiles: Vec<Pos> = world
        .components
        .iter()
        .filter(|c| c.built && c.kind == ComponentKind::Armory)
        .map(|c| c.pos)
        .collect();

    let med_cabinet_tiles: Vec<Pos> = world
        .components
        .iter()
        .filter(|c| {
            c.built
                && c.kind == ComponentKind::MedicalCabinet
                && tile_load.get(&c.pos).copied().unwrap_or(0) < MED_CABINET_CAP
        })
        .map(|c| c.pos)
        .collect();

    let all_med_cabinet_pos: HashSet<Pos> = world
        .components
        .iter()
        .filter(|c| c.built && c.kind == ComponentKind::MedicalCabinet)
        .map(|c| c.pos)
        .collect();

    let sickbay_tiles: Vec<Pos> = world
        .buildings
        .iter()
        .filter(|b| b.built && b.kind == BuildingKind::SickBay)
        .flat_map(|b| b.interior_tiles())
        .filter(|&p| world.tile_at(p).component_id.is_none())
        .collect();

    if storage_tiles.is_empty()
        && primary_coin_crate.is_none()
        && canteen_tiles.is_empty()
        && armory_tiles.is_empty()
        && med_cabinet_tiles.is_empty()
        && sickbay_tiles.is_empty()
    {
        return false;
    }

    let mut loose: Vec<(u8, u32, ResourceKind, Pos, i32)> = world
        .items
        .iter()
        .filter(|it| {
            if it.carried_by.is_some() || it.reserved_by.is_some() || Some(it.id) == pay_crate {
                return false;
            }
            let tile = world.tile_at(it.pos);
            if !can_out && !tile.is_interior {
                return false;
            }
            if it.kind == ResourceKind::Credit {
                if let Some((pid, _)) = primary_coin_crate {
                    return it.id != pid;
                }
                let in_storage = tile
                    .building_id
                    .and_then(|id| world.building(id))
                    .map(|b| b.kind == BuildingKind::Storage)
                    .unwrap_or(false);
                return !in_storage;
            }
            if it.kind == ResourceKind::Gun && !armory_tiles.is_empty() {
                return !armory_tiles.contains(&it.pos);
            }
            if it.kind == ResourceKind::MedicalSupplies {
                if all_med_cabinet_pos.contains(&it.pos) {
                    return false;
                }
                if !med_cabinet_tiles.is_empty() {
                    return true;
                }
            }
            if it.kind == ResourceKind::Stretcher && !sickbay_tiles.is_empty() {
                return !sickbay_tiles.contains(&it.pos);
            }
            if it.kind == ResourceKind::Meal {
                let in_canteen_floor = tile
                    .building_id
                    .and_then(|id| world.building(id))
                    .map(|b| b.kind == BuildingKind::Canteen)
                    .unwrap_or(false)
                    && tile.component_id.is_none();
                !in_canteen_floor
            } else {
                let in_storage = tile
                    .building_id
                    .and_then(|id| world.building(id))
                    .map(|b| b.kind == BuildingKind::Storage)
                    .unwrap_or(false);
                !in_storage
            }
        })
        .map(|it| {
            let prio = if it.kind == ResourceKind::MedicalSupplies && !med_cabinet_tiles.is_empty() {
                0
            } else if !it.is_primary && !world.tile_at(it.pos).is_interior {
                1
            } else if !it.is_primary {
                2
            } else {
                3
            };
            (prio, it.id, it.kind, it.pos, it.pos.manhattan(pos))
        })
        .collect();
    loose.sort_by_key(|&(prio, _, _, _, d)| (prio, d));

    for (_, iid, kind, ipos, _) in loose.into_iter().take(12) {
        let dest = if kind == ResourceKind::Credit {
            if let Some((_, ppos)) = primary_coin_crate {
                ppos
            } else if let Some(&spos) = storage_tiles
                .iter()
                .min_by_key(|&&p| (tile_load.get(&p).copied().unwrap_or(0), p.manhattan(ipos)))
            {
                spos
            } else {
                continue;
            }
        } else {
            let dest_pool = if kind == ResourceKind::Gun && !armory_tiles.is_empty() {
                &armory_tiles
            } else if kind == ResourceKind::MedicalSupplies && !med_cabinet_tiles.is_empty() {
                &med_cabinet_tiles
            } else if kind == ResourceKind::Stretcher && !sickbay_tiles.is_empty() {
                &sickbay_tiles
            } else if kind == ResourceKind::Meal && !canteen_tiles.is_empty() {
                &canteen_tiles
            } else if !storage_tiles.is_empty() {
                &storage_tiles
            } else {
                continue;
            };
            dest_pool
                .iter()
                .copied()
                .min_by_key(|&p| {
                    let on_tile = tile_load.get(&p).copied().unwrap_or(0);
                    (on_tile, p.manhattan(ipos))
                })
                .unwrap()
        };

        if find_path_to_any(world, pos, &[ipos], false).is_some()
            && find_path_to_any(world, ipos, &[dest], false).is_some()
        {
            if let Some(it) = world.item_mut(iid) {
                it.reserved_by = Some(agent_id);
            }
            if let Some(a) = world.agent_mut(agent_id) {
                a.task = AgentTask::HaulToStorage { item_id: iid, dest };
                a.status_text = format!("Storing {}", kind.short_name());
            }
            return true;
        }
    }
    false
}

fn under_production_cap(world: &World, kind: ComponentKind) -> bool {
    let counts = &world.stats.resource_counts;
    let lim = &world.manufacture_limits;
    match kind {
        ComponentKind::MealMaker => {
            counts[ResourceKind::Meal.idx()] < lim.get(ManufactureLimits::IDX_MEAL)
        }
        ComponentKind::VegPad => {
            counts[ResourceKind::Vegetables.idx()] < lim.get(ManufactureLimits::IDX_VEG)
        }
        ComponentKind::StarchPad => {
            counts[ResourceKind::Starch.idx()] < lim.get(ManufactureLimits::IDX_STARCH)
        }
        ComponentKind::MedicinalPad => {
            counts[ResourceKind::MedicinalPlant.idx()] < lim.get(ManufactureLimits::IDX_HERB)
        }
        ComponentKind::TissueSynthesizer => {
            counts[ResourceKind::LabMeat.idx()] < lim.get(ManufactureLimits::IDX_MEAT)
        }
        ComponentKind::MedicalBench => {
            counts[ResourceKind::MedicalSupplies.idx()] < lim.get(ManufactureLimits::IDX_MED)
        }
        ComponentKind::StretcherBench => {
            counts[ResourceKind::Stretcher.idx()] < lim.get(ManufactureLimits::IDX_STRETCHER)
        }
        ComponentKind::MetalProcessor => {
            counts[ResourceKind::Metal.idx()] < lim.get(ManufactureLimits::IDX_METAL)
        }
        ComponentKind::BioplasticProcessor => {
            counts[ResourceKind::Bioplastic.idx()] < lim.get(ManufactureLimits::IDX_BIOPLASTIC)
        }
        ComponentKind::SparesWorkshop => {
            counts[ResourceKind::Spares.idx()] < lim.get(ManufactureLimits::IDX_SPARES)
        }
        ComponentKind::SemiconductorFoundry => {
            counts[ResourceKind::Semiconductors.idx()] < lim.get(ManufactureLimits::IDX_SEMI)
        }
        ComponentKind::WeaponsWorkshop => {
            counts[ResourceKind::Gun.idx()] < lim.get(ManufactureLimits::IDX_GUN)
        }
        ComponentKind::BotWorkbench => world.stats.bot_count < lim.get(ManufactureLimits::IDX_BOTS),
        _ => true,
    }
}

fn in_flight_to_building(world: &World, bid: u32, kind: ResourceKind) -> usize {
    world
        .agents
        .iter()
        .filter(|a| match a.task {
            AgentTask::DeliverToBuilding {
                item_id,
                building_id,
            } if building_id == bid => world.item(item_id).map(|i| i.kind == kind).unwrap_or(false),
            _ => false,
        })
        .count()
}

fn in_flight_to_component(world: &World, cid: u32, kind: ResourceKind, for_const: bool) -> usize {
    world
        .agents
        .iter()
        .filter(|a| match a.task {
            AgentTask::DeliverToComponent {
                item_id,
                comp_id,
                for_construction,
            } if comp_id == cid && for_construction == for_const => {
                world.item(item_id).map(|i| i.kind == kind).unwrap_or(false)
            }
            _ => false,
        })
        .count()
}

fn in_flight_to_trader(world: &World, pad_id: u32, kind: ResourceKind) -> usize {
    world
        .agents
        .iter()
        .filter(|a| match a.task {
            AgentTask::DeliverToTrader { item_id, pad_id: p } if p == pad_id => {
                world.item(item_id).map(|i| i.kind == kind).unwrap_or(false)
            }
            _ => false,
        })
        .count()
}

fn find_available_component(world: &World, from: Pos, kind: ComponentKind) -> Option<u32> {
    let mut cands: Vec<(u32, Pos, i32)> = world
        .components
        .iter()
        .filter(|c| {
            c.built
                && c.kind == kind
                && c.occupied_by.is_none()
                && world
                    .building(c.building_id)
                    .map(|b| {
                        b.is_operational()
                            || kind == ComponentKind::Bunk
                            || kind == ComponentKind::MedicalBed
                    })
                    .unwrap_or(false)
        })
        .map(|c| (c.id, c.pos, c.pos.manhattan(from)))
        .collect();
    cands.sort_by_key(|(_, _, d)| *d);
    for (cid, cpos, _) in cands {
        if find_path_to_any(world, from, &[cpos], false).is_some() {
            return Some(cid);
        }
    }
    None
}

fn component_operational_pos(world: &World, comp_id: u32) -> Option<(Pos, bool)> {
    let c = world.component(comp_id)?;
    if !c.built {
        return None;
    }
    let host_ok = world
        .building(c.building_id)
        .map(|b| b.is_operational())
        .unwrap_or(false);
    Some((c.pos, host_ok))
}

fn find_nearest_free_item(
    world: &World,
    from: Pos,
    kind: ResourceKind,
    indoor_only: bool,
) -> Option<u32> {
    let evac = world.active_evacuation();
    let pay_crate = world
        .active_trader
        .as_ref()
        .and_then(|t| t.pending_trade.as_ref())
        .and_then(|pt| pt.payment_coin_crate);
    let mut cands: Vec<(u32, Pos, i32)> = world
        .items
        .iter()
        .filter(|i| {
            i.kind == kind
                && i.carried_by.is_none()
                && i.reserved_by.is_none()
                && Some(i.id) != pay_crate
                && ((!evac && !indoor_only) || world.tile_at(i.pos).is_interior)
        })
        .map(|i| (i.id, i.pos, i.pos.manhattan(from)))
        .collect();
    cands.sort_by_key(|(_, _, d)| *d);
    for (id, pos, _) in cands.into_iter().take(6) {
        if find_path_to_any(world, from, &[pos], false).is_some() {
            return Some(id);
        }
    }
    None
}

fn find_reachable_free_item(
    world: &World,
    agent_pos: Pos,
    kind: ResourceKind,
    dest_targets: &[Pos],
    indoor_only: bool,
) -> Option<u32> {
    let evac = world.active_evacuation();
    let pay_crate = world
        .active_trader
        .as_ref()
        .and_then(|t| t.pending_trade.as_ref())
        .and_then(|pt| pt.payment_coin_crate);
    let mut cands: Vec<(u32, Pos, i32)> = world
        .items
        .iter()
        .filter(|i| {
            i.kind == kind
                && i.carried_by.is_none()
                && i.reserved_by.is_none()
                && Some(i.id) != pay_crate
                && ((!evac && !indoor_only) || world.tile_at(i.pos).is_interior)
        })
        .map(|i| (i.id, i.pos, i.pos.manhattan(agent_pos)))
        .collect();
    cands.sort_by_key(|(_, _, d)| *d);
    for (id, ipos, _) in cands.into_iter().take(6) {
        if find_path_to_any(world, agent_pos, &[ipos], false).is_some()
            && find_path_to_any(world, ipos, dest_targets, false).is_some()
        {
            return Some(id);
        }
    }
    None
}

fn pad_delivery_tiles(world: &World, pad_id: u32) -> Vec<Pos> {
    let Some(b) = world.building(pad_id) else {
        return Vec::new();
    };
    let mut out: Vec<Pos> = b
        .all_tiles()
        .into_iter()
        .filter(|&p| world.in_bounds(p) && world.tile_at(p).walkable)
        .collect();
    for p in approach_tiles_for_building(world, b) {
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

// ============================================================================
// Anti-Wall-In & Tight-Grid Construction/Repair Positioning System
// ============================================================================

fn approach_tiles_for_building(world: &World, b: &Building) -> Vec<Pos> {
    let (bw, bh) = b.size();
    let mut cardinal_ring = Vec::new();
    let mut diag_ring = Vec::new();
    for y in (b.origin.y - 1)..=(b.origin.y + bh) {
        for x in (b.origin.x - 1)..=(b.origin.x + bw) {
            let p = Pos::new(x, y);
            if b.contains(p) || !world.in_bounds(p) || !world.tile_at(p).walkable {
                continue;
            }
            let touches_cardinal = p.neighbors4().iter().any(|&n| b.contains(n));
            if touches_cardinal {
                cardinal_ring.push(p);
            } else {
                diag_ring.push(p);
            }
        }
    }

    // For built structures that are tightly grid-packed, also include diagonal corner access
    // so Engineers & Constructor Bots can still reach and repair nooks/crannies!
    let mut ring = cardinal_ring;
    if b.built {
        if ring.is_empty() {
            ring.extend(diag_ring);
        } else {
            // Also include walkable tiles ON walkable buildings (Landing Pads / Power Cables)
            for p in b.all_tiles() {
                if world.in_bounds(p) && world.tile_at(p).walkable && !ring.contains(&p) {
                    ring.push(p);
                }
            }
            // Add diagonal corners so repairs from tightly packed corners succeed
            for p in diag_ring {
                if !ring.contains(&p) {
                    ring.push(p);
                }
            }
        }
        return ring;
    }

    // Blueprint anti-wall-in check
    if ring.is_empty() {
        ring.extend(diag_ring);
    }
    if !ring.is_empty() && b.kind != BuildingKind::PowerCable {
        let mut safe_tiles = Vec::new();
        let mut scored: Vec<(usize, Pos)> = Vec::with_capacity(ring.len());
        for &p in &ring {
            let (is_safe, area) = check_escape_without_building(world, p, Some(b));
            if is_safe {
                safe_tiles.push(p);
            }
            scored.push((area, p));
        }
        if !safe_tiles.is_empty() {
            return safe_tiles;
        }
        scored.sort_by(|a, b| b.0.cmp(&a.0));
        let best_area = scored[0].0;
        return scored
            .into_iter()
            .filter(|&(a, _)| a * 2 >= best_area)
            .map(|(_, p)| p)
            .collect();
    }
    if !ring.is_empty() {
        return ring;
    }
    for p in b.all_tiles() {
        if world.in_bounds(p) && world.tile_at(p).walkable {
            ring.push(p);
        }
    }
    ring
}

fn check_escape_without_building(
    world: &World,
    start: Pos,
    blocked_bp: Option<&Building>,
) -> (bool, usize) {
    if !world.in_bounds(start) || !world.tile_at(start).walkable {
        return (false, 0);
    }
    if let Some(bp) = blocked_bp {
        if bp.contains(start) {
            return (false, 0);
        }
    }
    let mut vis: HashSet<Pos> = HashSet::with_capacity(64);
    let mut q: VecDeque<Pos> = VecDeque::with_capacity(64);
    vis.insert(start);
    q.push_back(start);
    while let Some(cur) = q.pop_front() {
        let ct = world.tile_at(cur);
        if ct.is_airlock && ct.walkable {
            return (true, vis.len());
        }
        if vis.len() >= 45 {
            return (true, vis.len());
        }
        for nb in cur.neighbors4() {
            if vis.contains(&nb) || !world.in_bounds(nb) {
                continue;
            }
            if let Some(bp) = blocked_bp {
                if bp.contains(nb) {
                    continue;
                }
            }
            if can_step(world, cur, nb, true) {
                vis.insert(nb);
                q.push_back(nb);
            }
        }
    }
    (false, vis.len())
}

fn rescue_enclosed_agents(world: &mut World, building_id: u32) {
    sim::eject_trapped_agents(world);
    let Some(center) = world.building(building_id).map(|b| b.center_pos()) else {
        return;
    };
    let trapped: Vec<(u32, Pos, bool)> = world
        .agents
        .iter()
        .filter(|a| a.inside_mine.is_none() && a.pos.manhattan(center) <= 18)
        .filter(|a| !check_escape_without_building(world, a.pos, None).0)
        .map(|a| (a.id, a.pos, world.tile_at(a.pos).is_interior))
        .collect();
    for (aid, from, prefer_interior) in trapped {
        if let Some(safe_dest) = find_nearest_escaped_tile(world, from, prefer_interior) {
            let carried = world.agent(aid).and_then(|a| a.carrying);
            if let Some(a) = world.agent_mut(aid) {
                a.pos = safe_dest;
                a.render_x = safe_dest.x as f32;
                a.render_y = safe_dest.y as f32;
                a.path.clear();
            }
            if let Some(iid) = carried {
                if let Some(it) = world.item_mut(iid) {
                    it.pos = safe_dest;
                }
            }
        }
    }
}

fn find_nearest_escaped_tile(world: &World, near: Pos, prefer_interior: bool) -> Option<Pos> {
    for pass in 0..2 {
        let require_int = pass == 0 && prefer_interior;
        for radius in 1i32..=14 {
            for dy in -radius..=radius {
                for dx in -radius..=radius {
                    if dx.abs() != radius && dy.abs() != radius {
                        continue;
                    }
                    let p = Pos::new(near.x + dx, near.y + dy);
                    if !world.in_bounds(p) {
                        continue;
                    }
                    let t = world.tile_at(p);
                    if !t.walkable || (require_int && !t.is_interior) {
                        continue;
                    }
                    if check_escape_without_building(world, p, None).0 {
                        return Some(p);
                    }
                }
            }
        }
        if !prefer_interior {
            break;
        }
    }
    None
}

fn walkable_adjacent_or_self(world: &World, center: Pos) -> Vec<Pos> {
    let mut out = Vec::new();
    if world.in_bounds(center) && world.tile_at(center).walkable {
        out.push(center);
    }
    for n in center.neighbors4() {
        if world.in_bounds(n) && world.tile_at(n).walkable && can_step(world, n, center, true) {
            out.push(n);
        }
    }
    out
}

fn nearest_pressurized_tiles(world: &World, from: Pos, limit: usize) -> Vec<Pos> {
    let pb1_lander = world.config.has_pb1_lander();
    let mut cands: Vec<(Pos, i32)> = Vec::new();
    for b in &world.buildings {
        if !b.built || !b.pressurized {
            continue;
        }
        if b.kind == BuildingKind::ColonyShip {
            if !pb1_lander {
                let c = b.center_pos();
                let t = world.tile_at(c);
                if t.is_pressurized && t.walkable {
                    cands.push((c, c.manhattan(from)));
                }
            }
        } else {
            for p in b.interior_tiles() {
                let t = world.tile_at(p);
                if t.is_pressurized && t.walkable && !t.is_door {
                    cands.push((p, p.manhattan(from)));
                }
            }
        }
    }
    cands.sort_by_key(|(_, d)| *d);
    cands.into_iter().take(limit).map(|(p, _)| p).collect()
}

fn nearest_shelter_tiles(world: &World, from: Pos, limit: usize) -> Vec<Pos> {
    let press = nearest_pressurized_tiles(world, from, limit);
    if !press.is_empty() {
        return press;
    }
    let pb1_lander = world.config.has_pb1_lander();
    let mut cands: Vec<(Pos, i32)> = Vec::new();
    for b in &world.buildings {
        if !b.built {
            continue;
        }
        if b.kind == BuildingKind::ColonyShip {
            if !pb1_lander {
                let c = b.center_pos();
                if world.tile_at(c).walkable {
                    cands.push((c, c.manhattan(from)));
                }
            }
        } else if b.kind.is_interior() {
            for p in b.interior_tiles() {
                let t = world.tile_at(p);
                if t.walkable && !t.is_door {
                    cands.push((p, p.manhattan(from)));
                }
            }
        }
    }
    cands.sort_by_key(|(_, d)| *d);
    cands.into_iter().take(limit).map(|(p, _)| p).collect()
}

fn pick_wander_tile(world: &mut World, from: Pos, stay_indoors: bool) -> Option<Pos> {
    let mob_limit = world.config.max_mobs_per_tile.max(1) as usize;
    for _ in 0..24 {
        let dx = (world.rand_range(13) as i32) - 6;
        let dy = (world.rand_range(13) as i32) - 6;
        let p = Pos::new(from.x + dx, from.y + dy);
        if p == from || !world.in_bounds(p) {
            continue;
        }
        let t = world.tile_at(p);
        if !t.walkable || t.is_airlock {
            continue;
        }
        if stay_indoors && !t.is_interior {
            continue;
        }
        let occ = world
            .agents
            .iter()
            .filter(|a| !a.carried_by_rescue && !a.downed && a.inside_mine.is_none() && a.pos == p)
            .count();
        if occ >= mob_limit {
            continue;
        }
        if find_path_to_any(world, from, &[p], false).is_some() {
            return Some(p);
        }
    }
    None
}

// ============================================================================
// Movement, Bug-Free Airlock Cycling, MOB Cap & Multi-Airlock A* (12k cap)
// ============================================================================

fn follow_path_to(
    world: &mut World,
    agent_id: u32,
    goals: &[Pos],
    dt: f32,
    speed_mult: f32,
) -> bool {
    if goals.is_empty() {
        return false;
    }

    // Airlock pressurization timer is ticked unconditionally in `update_needs`
    if let Some(a) = world.agent_mut(agent_id) {
        if a.airlock_timer > 0.0 {
            a.status_text = "Cycling Airlock".to_string();
            return true;
        }
    }

    let sec_boost = world.stats.security_manned;
    let mob_limit = world.config.max_mobs_per_tile.max(1) as usize;
    let (pos, speed, need_repath, carrying, hostile, allow_exit, my_prio) = {
        let a = world.agent(agent_id).unwrap();
        let goal_match = a
            .path
            .last()
            .map(|last| goals.contains(last))
            .unwrap_or(false);
        let limping = a.kind.is_bot() && a.integrity <= 20.0;
        let mut spd = if limping {
            a.move_speed() * 0.55
        } else {
            a.move_speed()
        };
        if sec_boost && matches!(a.task, AgentTask::FightIntruder { .. }) {
            spd *= 1.25;
        }
        spd *= speed_mult;
        let allow_evac_exit = a.hostile || matches!(a.task, AgentTask::FightIntruder { .. });
        (
            a.pos,
            spd,
            a.path.is_empty() || !goal_match,
            a.carrying,
            a.hostile,
            allow_evac_exit,
            a.kind.airlock_priority(),
        )
    };

    if goals.contains(&pos) {
        return true;
    }

    if need_repath {
        let Some(new_path) = find_path_to_any(world, pos, goals, allow_exit) else {
            return false;
        };
        if let Some(a) = world.agent_mut(agent_id) {
            a.path = new_path;
        }
    }

    let peek_next = world.agent(agent_id).and_then(|a| a.path.first().copied());
    let cur_tile = world.tile_at(pos);

    // Evacuation Airlock Priority Queue (excludes downed units so they never jam airlocks!)
    if !hostile && world.active_evacuation() {
        if let Some(next_pos) = peek_next {
            let next_tile = world.tile_at(next_pos);
            let entering_airlock_from_outside =
                !cur_tile.is_interior && !cur_tile.is_airlock && next_tile.is_airlock;
            if entering_airlock_from_outside {
                let airlock_occupied = world.agents.iter().any(|o| {
                    o.id != agent_id
                        && !o.carried_by_rescue
                        && !o.downed
                        && o.inside_mine.is_none()
                        && o.pos == next_pos
                });
                let higher_prio_waiting = world.agents.iter().any(|o| {
                    if o.id == agent_id || o.hostile || o.downed || o.inside_mine.is_some() {
                        return false;
                    }
                    if o.kind.airlock_priority() >= my_prio {
                        return false;
                    }
                    let ot = world.tile_at(o.pos);
                    !ot.is_interior
                        && !ot.is_airlock
                        && o.pos.manhattan(next_pos) <= 6
                        && matches!(o.task, AgentTask::SeekShelter | AgentTask::SeekOxygen)
                });
                if airlock_occupied || higher_prio_waiting {
                    if let Some(a) = world.agent_mut(agent_id) {
                        a.move_timer = a.move_timer.min(0.85);
                        if higher_prio_waiting {
                            a.status_text = "Yielding Airlock (Priority)".to_string();
                        } else {
                            a.status_text = "Queued at Airlock".to_string();
                        }
                    }
                    return true;
                }
            }
        }
    }

    // Airlock chamber occupancy check (max 2 active units cycling; downed units never jam!)
    if let Some(next_pos) = peek_next {
        let next_tile = world.tile_at(next_pos);
        if next_tile.is_airlock {
            let in_lock = world
                .agents
                .iter()
                .filter(|o| {
                    o.id != agent_id
                        && !o.carried_by_rescue
                        && !o.downed
                        && o.inside_mine.is_none()
                        && o.pos == next_pos
                })
                .count();
            if in_lock >= 2 {
                if let Some(a) = world.agent_mut(agent_id) {
                    a.move_timer = a.move_timer.min(0.85);
                    a.status_text = "Waiting for Airlock".to_string();
                }
                return true;
            }
        }
    }

    // Max MOBs per Tile enforcement — exempt units EXITING an Airlock so airlocks NEVER deadlock!
    if let Some(next_pos) = peek_next {
        let next_tile = world.tile_at(next_pos);
        let exiting_airlock = cur_tile.is_airlock && !next_tile.is_airlock;
        if !exiting_airlock {
            let occ = world
                .agents
                .iter()
                .filter(|o| {
                    o.id != agent_id
                        && !o.carried_by_rescue
                        && !o.downed
                        && o.inside_mine.is_none()
                        && o.pos == next_pos
                })
                .count();
            if occ >= mob_limit {
                let swapping = world
                    .agents
                    .iter()
                    .any(|o| o.pos == next_pos && o.path.first().copied() == Some(pos));
                let cur_timer = world.agent(agent_id).map(|a| a.move_timer).unwrap_or(0.0);
                if !swapping && cur_timer < 1.8 {
                    if let Some(a) = world.agent_mut(agent_id) {
                        a.move_timer += speed * dt * 0.65;
                    }
                    return true;
                }
            }
        }
    }

    let next_step = {
        let a = world.agent_mut(agent_id).unwrap();
        a.move_timer += speed * dt;
        if a.move_timer >= 1.0 {
            a.move_timer = (a.move_timer - 1.0).min(0.5);
            if a.path.is_empty() {
                None
            } else {
                Some(a.path.remove(0))
            }
        } else {
            return true;
        }
    };

    if let Some(next_pos) = next_step {
        if can_step(world, pos, next_pos, allow_exit) {
            let entering_airlock =
                !world.tile_at(pos).is_airlock && world.tile_at(next_pos).is_airlock;
            if let Some(a) = world.agent_mut(agent_id) {
                a.pos = next_pos;
                if entering_airlock {
                    a.airlock_timer = AIRLOCK_CYCLE_SECS;
                }
            }
            if let Some(iid) = carrying {
                if let Some(it) = world.item_mut(iid) {
                    it.pos = next_pos;
                }
            }
        } else if let Some(a) = world.agent_mut(agent_id) {
            a.path.clear();
        }
    }
    true
}

#[inline]
fn can_step(world: &World, from: Pos, to: Pos, allow_evac_exit: bool) -> bool {
    if !world.in_bounds(from) || !world.in_bounds(to) {
        return false;
    }
    let ft = world.tile_at(from);
    let tt = world.tile_at(to);
    if !tt.walkable {
        return false;
    }
    let from_ext = !ft.is_interior && !ft.is_airlock;
    let to_ext = !tt.is_interior && !tt.is_airlock;
    if (ft.is_interior && to_ext) || (from_ext && tt.is_interior) {
        return false;
    }
    if !allow_evac_exit && world.active_evacuation() && ft.is_airlock && to_ext {
        return false;
    }
    true
}

#[derive(Copy, Clone, Eq, PartialEq)]
struct HeapNode {
    f: i32,
    g: i32,
    pos: Pos,
}

impl Ord for HeapNode {
    fn cmp(&self, other: &Self) -> Ordering {
        other.f.cmp(&self.f).then_with(|| other.g.cmp(&self.g))
    }
}

impl PartialOrd for HeapNode {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn find_path_to_any(
    world: &World,
    start: Pos,
    goals: &[Pos],
    allow_evac_exit: bool,
) -> Option<Vec<Pos>> {
    if goals.is_empty() || !world.in_bounds(start) {
        return None;
    }
    if goals.contains(&start) {
        return Some(Vec::new());
    }
    let valid_goals: Vec<Pos> = goals
        .iter()
        .copied()
        .filter(|&g| world.in_bounds(g) && world.tile_at(g).walkable)
        .collect();
    if valid_goals.is_empty() {
        return None;
    }
    let mob_limit = world.config.max_mobs_per_tile.max(1) as i32;
    let mut tile_occ: HashMap<Pos, i32> = HashMap::with_capacity(world.agents.len());
    for a in &world.agents {
        if !a.carried_by_rescue && !a.downed && a.inside_mine.is_none() && a.pos != start {
            *tile_occ.entry(a.pos).or_insert(0) += 1;
        }
    }

    let mut g_score: HashMap<Pos, i32> = HashMap::with_capacity(512);
    let mut came_from: HashMap<Pos, Pos> = HashMap::with_capacity(512);
    let mut open = BinaryHeap::new();
    let h = |p: Pos| -> i32 {
        valid_goals
            .iter()
            .map(|&g| p.manhattan(g))
            .min()
            .unwrap_or(0)
    };
    g_score.insert(start, 0);
    open.push(HeapNode {
        f: h(start),
        g: 0,
        pos: start,
    });

    // High expansion limit (12,000) so large older multi-airlock colonies never lose repair paths!
    let mut expansions = 0usize;
    while let Some(cur) = open.pop() {
        let best_g = g_score.get(&cur.pos).copied().unwrap_or(i32::MAX);
        if cur.g > best_g {
            continue;
        }
        if valid_goals.contains(&cur.pos) {
            let mut path = Vec::new();
            let mut p = cur.pos;
            while p != start {
                path.push(p);
                if let Some(&prev) = came_from.get(&p) {
                    p = prev;
                } else {
                    break;
                }
            }
            path.reverse();
            return Some(path);
        }
        expansions += 1;
        if expansions > 12_000 {
            break;
        }
        let ct = world.tile_at(cur.pos);
        let prev_pos = came_from.get(&cur.pos).copied();

        for nb in cur.pos.neighbors4() {
            if !can_step(world, cur.pos, nb, allow_evac_exit) {
                continue;
            }
            let nt = world.tile_at(nb);
            let mut step_cost = if nt.is_airlock {
                // Bounded queue penalty spreads traffic across nearby Airlocks without ping-pong oscillation!
                let queue_n = tile_occ.get(&nb).copied().unwrap_or(0);
                4 + (queue_n * 2).min(8)
            } else {
                1
            };
            // Heavily penalize cutting through an Airlock without actually crossing interior <-> exterior!
            if ct.is_airlock {
                if let Some(prev) = prev_pos {
                    let pt = world.tile_at(prev);
                    let prev_ext = !pt.is_interior && !pt.is_airlock;
                    let next_ext = !nt.is_interior && !nt.is_airlock;
                    if (prev_ext && next_ext) || (pt.is_interior && nt.is_interior) {
                        step_cost += 25;
                    }
                }
            }
            let occ = tile_occ.get(&nb).copied().unwrap_or(0);
            if occ >= mob_limit && !ct.is_airlock {
                step_cost += 3;
            }
            let tentative_g = cur.g + step_cost;
            let nb_g = g_score.get(&nb).copied().unwrap_or(i32::MAX);
            if tentative_g < nb_g {
                g_score.insert(nb, tentative_g);
                came_from.insert(nb, cur.pos);
                open.push(HeapNode {
                    f: tentative_g + h(nb),
                    g: tentative_g,
                    pos: nb,
                });
            }
        }
    }
    None
}

