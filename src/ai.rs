use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet, VecDeque};

use crate::sim;
use crate::sound::Sfx;
use crate::types::{
    add_delivered, pal, AgentKind, AgentTask, BotKind, Building, BuildingKind, ColonistRole,
    ComponentKind, DistressAidKind, Pos, ResourceKind, VisualEffect, World,
};

pub fn step_agents(world: &mut World, dt: f32) {
    reconcile_reservations(world);

    // During imminent/active disasters, process agents strictly in Airlock Priority order
    // (Medics first -> other Humans -> Worker/Constructor/Driller Bots -> Carrier Bots last)
    let mut agent_ids: Vec<u32> = world.agents.iter().map(|a| a.id).collect();
    if world.disaster_imminent() {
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
            .map(|a| a.kind.is_human() && a.health <= 0.0)
            .unwrap_or(false)
        {
            continue;
        }
        check_urgent_interrupt(world, id);
        step_agent_task(world, id, dt);
        smooth_render_pos(world, id, dt);
    }

    // Handle any defeated intruders or perished colonists
    let dead: Vec<(u32, String, Pos, Option<u32>, bool, bool)> = world
        .agents
        .iter()
        .filter(|a| a.kind.is_human() && a.health <= 0.0)
        .map(|a| {
            (
                a.id,
                a.name.clone(),
                a.pos,
                a.carrying,
                a.hostile,
                a.is_tourist || a.is_distress_guest,
            )
        })
        .collect();

    for (aid, name, pos, carried, hostile, is_guest) in dead {
        if let Some(iid) = carried {
            if let Some(it) = world.item_mut(iid) {
                it.carried_by = None;
                it.reserved_by = None;
                it.pos = pos;
            }
        }
        world.agents.retain(|a| a.id != aid);
        if hostile {
            world.push_log(format!("Armed intruder {} neutralized!", name), pal::GOOD);
        } else if is_guest {
            sim::adjust_reputation(world, -6.0);
            world.play_sfx(Sfx::AlertDanger);
            world.push_log(
                format!("ALERT: Colony visitor {} perished (-Reputation)!", name),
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

    for a in &world.agents {
        if let Some(iid) = a.carrying {
            active_items.insert((iid, a.id));
            active_carried.insert((iid, a.id));
        }
        match a.task {
            AgentTask::Eat { item_id, .. }
            | AgentTask::DeliverToBuilding { item_id, .. }
            | AgentTask::DeliverToComponent { item_id, .. }
            | AgentTask::HaulToStorage { item_id, .. }
            | AgentTask::EquipGun { item_id } => {
                active_items.insert((item_id, a.id));
            }
            AgentTask::TreatPatient { med_item, .. } => {
                if let Some(iid) = med_item {
                    active_items.insert((iid, a.id));
                }
            }
            AgentTask::RepairBuilding { spares_item, .. }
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
}

fn update_needs(world: &mut World, agent_id: u32, dt: f32) {
    let classic = world.config.is_classic();
    let Some((pos, hostile)) = world.agent(agent_id).map(|a| (a.pos, a.hostile)) else {
        return;
    };
    let tile = world.tile_at(pos);
    let (is_interior, is_airlock, is_pressurized) =
        (tile.is_interior, tile.is_airlock, tile.is_pressurized);

    let Some(a) = world.agent_mut(agent_id) else {
        return;
    };

    if a.attack_cooldown > 0.0 {
        a.attack_cooldown = (a.attack_cooldown - dt).max(0.0);
    }
    if (a.is_tourist || a.is_distress_guest) && a.stay_timer > 0.0 {
        a.stay_timer = (a.stay_timer - dt).max(0.0);
    }

    match a.kind {
        AgentKind::Human(_) => {
            if is_interior {
                a.in_suit = false;
            } else if !is_airlock {
                a.in_suit = true;
            }

            if hostile {
                if is_pressurized {
                    a.oxygen = (a.oxygen + 24.0 * dt).min(100.0);
                } else {
                    a.oxygen = (a.oxygen - 1.0 * dt).max(0.0);
                    if a.oxygen <= 0.1 {
                        a.health = (a.health - 4.0 * dt).max(0.0);
                    }
                }
                return;
            }

            if is_pressurized {
                a.oxygen = (a.oxygen + 28.0 * dt).min(100.0);
            } else if is_interior {
                a.oxygen = (a.oxygen - 5.5 * dt).max(0.0);
            } else {
                a.oxygen = (a.oxygen - 2.3 * dt).max(0.0);
            }

            let sleeping = matches!(a.task, AgentTask::Sleep { .. });
            a.nutrition = (a.nutrition - (if sleeping { 0.30 } else { 0.60 }) * dt).max(0.0);
            a.hydration = (a.hydration - (if sleeping { 0.38 } else { 0.78 }) * dt).max(0.0);
            if !sleeping {
                a.sleep = (a.sleep - 0.50 * dt).max(0.0);
            }

            if !matches!(a.task, AgentTask::Relax { .. }) {
                let morale_drain = if a.nutrition < 25.0 || a.hydration < 25.0 || a.sleep < 20.0 {
                    0.82
                } else {
                    0.24
                };
                a.morale = (a.morale - morale_drain * dt).max(0.0);
            }

            if a.oxygen <= 0.1 {
                a.health = (a.health - 6.0 * dt).max(0.0);
            }
            if a.nutrition <= 0.1 {
                a.health = (a.health - 1.8 * dt).max(0.0);
            }
            if a.hydration <= 0.1 {
                a.health = (a.health - 2.2 * dt).max(0.0);
            }
            if a.sleep <= 0.1 {
                a.health = (a.health - 0.4 * dt).max(0.0);
            }

            // In Classic (PB1 Strict) mode, colonists NEVER regenerate health on their own!
            // Infected colonists also never passively regenerate until cured.
            if !classic
                && !a.infected
                && a.oxygen > 60.0
                && a.nutrition > 40.0
                && a.hydration > 40.0
                && a.health > 65.0
            {
                a.health = (a.health + 0.35 * dt).min(100.0);
            }
        }
        AgentKind::Bot(_) => {
            a.in_suit = false;
            if !matches!(a.task, AgentTask::Idle | AgentTask::RechargeBot { .. }) {
                a.integrity = (a.integrity - 0.25 * dt).max(15.0);
            }
        }
    }
}

fn check_urgent_interrupt(world: &mut World, agent_id: u32) {
    let Some((kind, pos, hostile, infected, o2, hp, nutr, hydr, slp, task)) =
        world.agent(agent_id).map(|a| {
            (
                a.kind,
                a.pos,
                a.hostile,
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

    if hostile {
        return;
    }

    let tile = world.tile_at(pos);
    let disaster = world.disaster_imminent();

    // 1) Imminent/active disaster while outdoors -> immediately evacuate indoors!
    if disaster
        && !tile.is_interior
        && !matches!(task, AgentTask::SeekShelter | AgentTask::SeekOxygen)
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

    // 2) Low oxygen outside a pressurized dome
    if o2 < 42.0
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

    // 3) Guards immediately engage ONLY revealed (already attacking) intruders
    if kind == AgentKind::Human(ColonistRole::Guard)
        && hp >= 35.0
        && !matches!(
            task,
            AgentTask::FightIntruder { .. } | AgentTask::SeekOxygen | AgentTask::SeekShelter
        )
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

    // Don't interrupt active survival, departure, or combat tasks
    if matches!(
        task,
        AgentTask::SeekOxygen
            | AgentTask::SeekShelter
            | AgentTask::Eat { .. }
            | AgentTask::Drink { .. }
            | AgentTask::Sleep { .. }
            | AgentTask::SeekHeal { .. }
            | AgentTask::FightIntruder { .. }
            | AgentTask::DepartToPad { .. }
    ) {
        return;
    }

    if hp < 45.0 || (infected && hp < 85.0) {
        if let Some(bed_id) = find_available_component(world, pos, ComponentKind::MedicalBed) {
            abort_task(world, agent_id);
            assign_seek_heal(world, agent_id, bed_id);
            return;
        }
    }
    if hydr < 16.0 {
        if let Some(fid) = find_available_component(world, pos, ComponentKind::WaterFountain) {
            abort_task(world, agent_id);
            assign_drink(world, agent_id, fid);
            return;
        }
    }
    if nutr < 16.0 && assign_eat(world, agent_id) {
        return;
    }
    if slp < 12.0 {
        if let Some(bid) = find_available_component(world, pos, ComponentKind::Bunk) {
            abort_task(world, agent_id);
            assign_sleep(world, agent_id, bid);
        }
    }
}

fn abort_task(world: &mut World, agent_id: u32) {
    let mut dropped: Option<(u32, Pos)> = None;
    if let Some(a) = world.agent_mut(agent_id) {
        if let Some(iid) = a.carrying.take() {
            dropped = Some((iid, a.pos));
        }
        a.task = AgentTask::Idle;
        a.path.clear();
        a.status_text = "Idle".to_string();
    }
    if let Some((iid, pos)) = dropped {
        if let Some(it) = world.item_mut(iid) {
            it.carried_by = None;
            it.reserved_by = None;
            it.pos = pos;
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

    match task {
        AgentTask::Idle => {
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
            if is_bot && !world.tile_at(target).is_interior {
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
            if !follow_path_to(world, agent_id, &[target], dt) {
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
                if o2 >= 94.0 {
                    finish_task(world, agent_id, 0.1);
                }
                return;
            }
            let targets = nearest_pressurized_tiles(world, pos, 8);
            if targets.is_empty() || !follow_path_to(world, agent_id, &targets, dt) {
                finish_task(world, agent_id, 0.8);
            }
        }
        AgentTask::SeekShelter => {
            let pos = world.agent(agent_id).unwrap().pos;
            if world.tile_at(pos).is_interior {
                finish_task(world, agent_id, 0.25);
                return;
            }
            if !world.disaster_imminent() {
                finish_task(world, agent_id, 0.2);
                return;
            }
            let targets = nearest_shelter_tiles(world, pos, 8);
            if targets.is_empty() || !follow_path_to(world, agent_id, &targets, dt) {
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
                } else if !follow_path_to(world, agent_id, &[item_pos], dt) {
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
                                a.nutrition = (a.nutrition + 68.0).min(100.0);
                                a.morale = (a.morale
                                    + if table_pos.is_some() { 12.0 } else { 5.0 })
                                .min(100.0);
                            }
                            _ => {
                                a.nutrition = (a.nutrition + 36.0).min(100.0);
                                a.morale = (a.morale - 2.0).max(0.0);
                            }
                        }
                    }
                    if is_distress {
                        sim::mark_distress_aid_fulfilled(world, DistressAidKind::Food);
                    }
                    finish_task(world, agent_id, 0.2);
                } else if !follow_path_to(world, agent_id, &[dest], dt) {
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
                    a.hydration = (a.hydration + 32.0 * dt).min(100.0);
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
            } else if !follow_path_to(world, agent_id, &[cpos], dt) {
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
                    a.sleep = (a.sleep + 15.0 * dt).min(100.0);
                    a.morale = (a.morale + 1.5 * dt).min(100.0);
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
            } else if !follow_path_to(world, agent_id, &[cpos], dt) {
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
                    a.morale = (a.morale + 14.0 * dt).min(100.0);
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
            } else if !follow_path_to(world, agent_id, &[cpos], dt) {
                finish_task(world, agent_id, 0.4);
            }
        }
        AgentTask::SeekHeal { comp_id } => {
            let Some((cpos, _)) = component_operational_pos(world, comp_id) else {
                finish_task(world, agent_id, 0.3);
                return;
            };
            let classic = world.config.is_classic();
            let (pos, is_distress) = {
                let a = world.agent(agent_id).unwrap();
                (a.pos, a.is_distress_guest)
            };
            if pos == cpos {
                if let Some(c) = world.component_mut(comp_id) {
                    c.occupied_by = Some(agent_id);
                }
                let done = if let Some(a) = world.agent_mut(agent_id) {
                    // In Classic Strict mode or while infected, bed rest alone does NOT heal;
                    // the patient awaits a Medic carrying Medical Supplies.
                    if !classic && !a.infected {
                        a.health = (a.health + 1.8 * dt).min(100.0);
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
            } else if !follow_path_to(world, agent_id, &[cpos], dt) {
                finish_task(world, agent_id, 0.4);
            }
        }
        AgentTask::TreatPatient {
            patient_id,
            bed_comp,
            med_item,
        } => {
            let classic = world.config.is_classic();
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
            let Some((bed_pos, host_bid)) =
                world.component(bed_comp).map(|c| (c.pos, c.building_id))
            else {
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
                        } else if !follow_path_to(world, agent_id, &[ipos], dt) {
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
                let has_cabinet = world.components.iter().any(|c| {
                    c.built && c.building_id == host_bid && c.kind == ComponentKind::MedicalCabinet
                });
                let base_rate = if carrying.is_some() { 24.0 } else { 8.5 };
                let rate = if has_cabinet {
                    base_rate * 1.35
                } else {
                    base_rate
                };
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
                if !follow_path_to(world, agent_id, &adj, dt) {
                    abort_task(world, agent_id);
                }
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
            } else if !follow_path_to(world, agent_id, &[cpos], dt) {
                finish_task(world, agent_id, 0.5);
            }
        }
        AgentTask::DeliverToBuilding {
            item_id,
            building_id,
        } => {
            let classic = world.config.is_classic();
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
                } else if !follow_path_to(world, agent_id, &[ipos], dt) {
                    abort_task(world, agent_id);
                }
            } else if targets.contains(&pos) {
                sim::remove_item(world, item_id);
                if let Some(b) = world.building_mut(building_id) {
                    add_delivered(&mut b.delivered, item_kind);
                }
                finish_task(world, agent_id, 0.1);
            } else if targets.is_empty() || !follow_path_to(world, agent_id, &targets, dt) {
                abort_task(world, agent_id);
            }
        }
        AgentTask::DeliverToComponent {
            item_id,
            comp_id,
            for_construction,
        } => {
            let classic = world.config.is_classic();
            let Some((cpos, still_needs)) = world.component(comp_id).and_then(|c| {
                let item_kind = world.item(item_id)?.kind;
                let needs = if for_construction {
                    !c.built
                        && c.missing_materials(classic)
                            .iter()
                            .any(|(k, _)| *k == item_kind)
                } else {
                    c.built && c.missing_recipe_inputs().contains(&item_kind)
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
                } else if !follow_path_to(world, agent_id, &[ipos], dt) {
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
            } else if !follow_path_to(world, agent_id, &[cpos], dt) {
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
                } else if !follow_path_to(world, agent_id, &[ipos], dt) {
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
                finish_task(world, agent_id, 0.15);
            } else if !follow_path_to(world, agent_id, &[dest], dt) {
                abort_task(world, agent_id);
            }
        }
        AgentTask::BuildBuilding { building_id } => {
            let classic = world.config.is_classic();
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
                    // Rebuild immediately & guarantee NO unit (builder or bystander) is ever walled in!
                    sim::rebuild_grid_and_networks(world);
                    rescue_enclosed_agents(world, building_id);
                    world.play_sfx(Sfx::BuildComplete);
                    world.push_log(format!("Completed construction: {}", bname), pal::GOOD);
                    finish_task(world, agent_id, 0.1);
                }
            } else if targets.is_empty() || !follow_path_to(world, agent_id, &targets, dt) {
                finish_task(world, agent_id, 0.5);
            }
        }
        AgentTask::BuildComponent { comp_id } => {
            let classic = world.config.is_classic();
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
            } else if !follow_path_to(world, agent_id, &[cpos], dt) {
                finish_task(world, agent_id, 0.5);
            }
        }
        AgentTask::RepairBuilding {
            building_id,
            spares_item,
        } => {
            if world.config.is_classic() && spares_item.is_none() {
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
                        } else if !follow_path_to(world, agent_id, &[ipos], dt) {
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
            } else if targets.is_empty() || !follow_path_to(world, agent_id, &targets, dt) {
                abort_task(world, agent_id);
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
            let Some(targets) = world
                .building(pad_id)
                .map(|b| approach_tiles_for_building(world, b))
            else {
                abort_task(world, agent_id);
                return;
            };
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
                        } else if !follow_path_to(world, agent_id, &[ipos], dt) {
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
            } else if targets.is_empty() || !follow_path_to(world, agent_id, &targets, dt) {
                abort_task(world, agent_id);
            }
        }
        AgentTask::MineOre { building_id } => {
            let Some((op, targets)) = world
                .building(building_id)
                .map(|b| (b.is_operational(), approach_tiles_for_building(world, b)))
            else {
                finish_task(world, agent_id, 0.3);
                return;
            };
            if !op || world.stats.resource_counts[ResourceKind::Ore.idx()] >= 26 {
                finish_task(world, agent_id, 0.3);
                return;
            }
            let (pos, kind) = {
                let a = world.agent(agent_id).unwrap();
                (a.pos, a.kind)
            };
            if targets.contains(&pos) {
                if let Some(a) = world.agent_mut(agent_id) {
                    a.status_text = "Mining Ore".to_string();
                }
                let rate = match kind {
                    AgentKind::Bot(BotKind::Driller) => 1.65,
                    AgentKind::Bot(BotKind::Worker) => 1.25,
                    _ => 1.0,
                };
                let produced = if let Some(b) = world.building_mut(building_id) {
                    b.work_timer += rate * dt;
                    if b.work_timer >= 7.5 {
                        b.work_timer = 0.0;
                        true
                    } else {
                        false
                    }
                } else {
                    false
                };
                if produced {
                    sim::spawn_item(world, ResourceKind::Ore, pos, false);
                    finish_task(world, agent_id, 0.15);
                }
            } else if targets.is_empty() || !follow_path_to(world, agent_id, &targets, dt) {
                finish_task(world, agent_id, 0.5);
            }
        }
        AgentTask::OperateComponent { comp_id } => {
            let Some((cpos, ckind, has_inputs, ok, bot_recipe)) = world.component(comp_id).map(|c| {
                let host_ok = world
                    .building(c.building_id)
                    .map(|b| b.is_operational())
                    .unwrap_or(false);
                (
                    c.pos,
                    c.kind,
                    c.has_all_recipe_inputs(),
                    c.built && host_ok,
                    c.bot_recipe,
                )
            }) else {
                finish_task(world, agent_id, 0.3);
                return;
            };
            if !ok || !has_inputs || !under_production_cap(world, ckind) {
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
                        sim::spawn_bot(world, bot_recipe, cpos);
                    } else if let Some(out) = ckind.output() {
                        sim::spawn_item(world, out, cpos, false);
                    }
                    finish_task(world, agent_id, 0.15);
                }
            } else if !follow_path_to(world, agent_id, &[cpos], dt) {
                finish_task(world, agent_id, 0.4);
            }
        }
        AgentTask::ManConsole { comp_id, mut timer } => {
            let Some((cpos, cname, ok)) = world.component(comp_id).map(|c| {
                let host_ok = world
                    .building(c.building_id)
                    .map(|b| b.is_operational())
                    .unwrap_or(false);
                (c.pos, c.kind.name(), c.built && host_ok)
            }) else {
                finish_task(world, agent_id, 0.3);
                return;
            };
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
            } else if !follow_path_to(world, agent_id, &[cpos], dt) {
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
            } else if !follow_path_to(world, agent_id, &[ipos], dt) {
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
            let (pos, armed, cd) = {
                let a = world.agent(agent_id).unwrap();
                (a.pos, a.armed, a.attack_cooldown)
            };
            let range = if armed { 5 } else { 1 };
            let same_zone = world.tile_at(pos).is_interior == world.tile_at(tpos).is_interior
                || pos.manhattan(tpos) <= 2;

            if pos.manhattan(tpos) <= range && same_zone {
                if let Some(a) = world.agent_mut(agent_id) {
                    a.path.clear();
                    a.status_text = if armed {
                        "Firing at Intruder!".to_string()
                    } else {
                        "Fighting Intruder!".to_string()
                    };
                }
                if cd <= 0.0 {
                    let dmg = if armed { 25.0 } else { 12.0 };
                    if let Some(a) = world.agent_mut(agent_id) {
                        a.attack_cooldown = if armed { 0.85 } else { 1.10 };
                    }
                    if let Some(t) = world.agent_mut(target_id) {
                        t.health = (t.health - dmg).max(0.0);
                    }
                    if armed {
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
                if !follow_path_to(world, agent_id, &adj, dt) {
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
                .filter(|v| !v.hostile && v.kind.is_human() && v.health > 0.0)
                .min_by_key(|v| v.pos.manhattan(pos))
                .map(|v| (v.id, v.pos));

            // Disguised raiders act like harmless Tourists until inside the colony and ready to strike!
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
                        if !targets.is_empty() && follow_path_to(world, agent_id, &targets, dt) {
                            return;
                        }
                    }
                    if let Some((_, vpos)) = victim {
                        let adj = walkable_adjacent_or_self(world, vpos);
                        let _ = follow_path_to(world, agent_id, &adj, dt);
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
                let _ = follow_path_to(world, agent_id, &adj, dt);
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
                if pos == dest || !follow_path_to(world, agent_id, &[dest], dt) {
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
            let Some(targets) = world
                .building(pad_id)
                .map(|b| approach_tiles_for_building(world, b))
            else {
                world.agents.retain(|a| a.id != agent_id);
                return;
            };
            if targets.contains(&pos) || targets.is_empty() {
                world.agents.retain(|a| a.id != agent_id);
                return;
            }
            if !follow_path_to(world, agent_id, &targets, dt) {
                // Couldn't reach pad (e.g. storm lock); wait briefly
                if let Some(a) = world.agent_mut(agent_id) {
                    a.status_text = "Awaiting Shuttle Boarding".to_string();
                }
            }
        }
    }
}

fn finish_task(world: &mut World, agent_id: u32, cooldown: f32) {
    for c in &mut world.components {
        if c.occupied_by == Some(agent_id) {
            c.occupied_by = None;
        }
    }
    if let Some(a) = world.agent_mut(agent_id) {
        a.task = AgentTask::Idle;
        a.path.clear();
        a.status_text = "Idle".to_string();
        a.idle_cooldown = cooldown;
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

fn pick_new_task(world: &mut World, agent_id: u32) {
    let Some((
        kind,
        pos,
        hostile,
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

    if hostile {
        if let Some(a) = world.agent_mut(agent_id) {
            a.task = AgentTask::IntruderRampage;
        }
        return;
    }

    let tile = world.tile_at(pos);
    let disaster = world.disaster_imminent();

    // During imminent disasters, anyone outdoors evacuates indoors first
    if disaster && !tile.is_interior {
        if let Some(a) = world.agent_mut(agent_id) {
            a.task = AgentTask::SeekShelter;
            a.status_text = "Evacuating indoors!".to_string();
        }
        return;
    }

    // Special AI for Peaceful Tourists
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

    // Special AI for Distress Survivors seeking Colony Aid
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

        // Wait inside a pressurized dome while Engineer finishes ship repairs or timer runs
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

    // 1) Personal survival needs first
    match kind {
        AgentKind::Human(_) => {
            if !tile.is_pressurized && o2 < 70.0 {
                if let Some(a) = world.agent_mut(agent_id) {
                    a.task = AgentTask::SeekOxygen;
                    a.status_text = "Returning for O2".to_string();
                }
                return;
            }
            if hp < 82.0 || infected {
                if let Some(bed_id) = find_available_component(world, pos, ComponentKind::MedicalBed)
                {
                    assign_seek_heal(world, agent_id, bed_id);
                    return;
                }
            }
            if hydr < 48.0 {
                if let Some(fid) =
                    find_available_component(world, pos, ComponentKind::WaterFountain)
                {
                    assign_drink(world, agent_id, fid);
                    return;
                }
            }
            if nutr < 48.0 && assign_eat(world, agent_id) {
                return;
            }
            if slp < 42.0 {
                if let Some(bid) = find_available_component(world, pos, ComponentKind::Bunk) {
                    assign_sleep(world, agent_id, bid);
                    return;
                }
            }
            if mor < 48.0 && assign_relax(world, agent_id) {
                return;
            }
        }
        AgentKind::Bot(_) => {
            if integ < 38.0 {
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

    // 2) Role-specialized high-priority jobs
    match kind {
        AgentKind::Human(ColonistRole::Guard) => {
            if let Some(target_id) = find_nearest_revealed_hostile(world, pos) {
                if let Some(a) = world.agent_mut(agent_id) {
                    a.task = AgentTask::FightIntruder { target_id };
                    a.status_text = "Intercepting Intruder!".to_string();
                }
                return;
            }
            if !armed && assign_equip_gun(world, agent_id) {
                return;
            }
            if assign_man_console(world, agent_id, &[ComponentKind::SecurityConsole]) {
                return;
            }
            if assign_man_console(
                world,
                agent_id,
                &[ComponentKind::RadioConsole, ComponentKind::TelescopeConsole],
            ) {
                return;
            }
            if assign_delivery_job(world, agent_id) {
                return;
            }
        }
        AgentKind::Human(ColonistRole::Medic) => {
            if assign_treat_patient(world, agent_id) {
                return;
            }
            if assign_operate_component(world, agent_id, ColonistRole::Medic) {
                return;
            }
            if assign_man_console(world, agent_id, &[ComponentKind::RadioConsole]) {
                return;
            }
            if assign_delivery_job(world, agent_id) {
                return;
            }
        }
        AgentKind::Human(ColonistRole::Engineer) => {
            if assign_repair_distress_ship(world, agent_id) {
                return;
            }
            if assign_repair_job(world, agent_id) {
                return;
            }
            if assign_build_job(world, agent_id) {
                return;
            }
            if assign_man_console(
                world,
                agent_id,
                &[ComponentKind::TelescopeConsole, ComponentKind::RadioConsole],
            ) {
                return;
            }
            if assign_operate_component(world, agent_id, ColonistRole::Engineer) {
                return;
            }
            if assign_delivery_job(world, agent_id) {
                return;
            }
            if assign_haul_to_storage(world, agent_id) {
                return;
            }
        }
        AgentKind::Human(ColonistRole::Biologist) => {
            if assign_operate_component(world, agent_id, ColonistRole::Biologist) {
                return;
            }
            if assign_man_console(
                world,
                agent_id,
                &[ComponentKind::RadioConsole, ComponentKind::TelescopeConsole],
            ) {
                return;
            }
            if assign_delivery_job(world, agent_id) {
                return;
            }
            if assign_haul_to_storage(world, agent_id) {
                return;
            }
        }
        AgentKind::Human(ColonistRole::Worker) | AgentKind::Bot(BotKind::Worker) => {
            if assign_delivery_job(world, agent_id) {
                return;
            }
            if assign_operate_component(world, agent_id, ColonistRole::Worker) {
                return;
            }
            if assign_mine_job(world, agent_id) {
                return;
            }
            if assign_man_console(
                world,
                agent_id,
                &[ComponentKind::TelescopeConsole, ComponentKind::RadioConsole],
            ) {
                return;
            }
            if assign_haul_to_storage(world, agent_id) {
                return;
            }
        }
        AgentKind::Bot(BotKind::Carrier) => {
            if assign_delivery_job(world, agent_id) {
                return;
            }
            if assign_haul_to_storage(world, agent_id) {
                return;
            }
        }
        AgentKind::Bot(BotKind::Constructor) => {
            if assign_repair_distress_ship(world, agent_id) {
                return;
            }
            if assign_repair_job(world, agent_id) {
                return;
            }
            if assign_build_job(world, agent_id) {
                return;
            }
            if assign_delivery_job(world, agent_id) {
                return;
            }
        }
        AgentKind::Bot(BotKind::Driller) => {
            if assign_mine_job(world, agent_id) {
                return;
            }
            if assign_delivery_job(world, agent_id) {
                return;
            }
            if assign_haul_to_storage(world, agent_id) {
                return;
            }
        }
    }

    // 3) Idle Bot Airlock Tether safety behavior
    if kind.is_bot() {
        if tile.is_interior {
            if let Some(dest) = pick_wander_tile(world, pos, true) {
                if let Some(a) = world.agent_mut(agent_id) {
                    a.task = AgentTask::Wander { target: dest };
                    a.status_text = "Idle (Indoors)".to_string();
                }
            } else if let Some(a) = world.agent_mut(agent_id) {
                a.idle_cooldown = 1.0;
            }
            return;
        }

        let max_range = world.recruitment.bot_airlock_range as i32;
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

    // 4) Idle Human behavior: return indoors if outside, otherwise gently wander inside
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

    if let Some(dest) = pick_wander_tile(world, pos, tile.is_pressurized || disaster) {
        if let Some(a) = world.agent_mut(agent_id) {
            a.task = AgentTask::Wander { target: dest };
            a.status_text = "Idle".to_string();
        }
    } else if let Some(a) = world.agent_mut(agent_id) {
        a.idle_cooldown = 1.0;
    }
}

fn airlock_positions(world: &World) -> Vec<Pos> {
    let mut out = Vec::new();
    for b in &world.buildings {
        if !b.built {
            continue;
        }
        if b.kind == BuildingKind::Airlock {
            out.push(b.origin);
        } else if b.kind == BuildingKind::ColonyShip {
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
    let Some(item_id) = find_nearest_free_item(world, pos, ResourceKind::Gun) else {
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

fn assign_man_console(world: &mut World, agent_id: u32, kinds: &[ComponentKind]) -> bool {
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
                        timer: 18.0,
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
    // In Classic Strict mode, colonists ONLY eat Prepared Meals (no raw Vegetables!)
    let food_id = if world.config.is_classic() {
        find_nearest_free_item(world, pos, ResourceKind::Meal)
    } else {
        find_nearest_free_item(world, pos, ResourceKind::Meal)
            .or_else(|| find_nearest_free_item(world, pos, ResourceKind::Vegetables))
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
    let med_item = find_nearest_free_item(world, pos, ResourceKind::MedicalSupplies);
    // Classic Strict mode AND Plague infections strictly require Medical Supplies!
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
    if world.disaster_imminent() {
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
    let targets = world
        .building(pad_id)
        .map(|b| approach_tiles_for_building(world, b))
        .unwrap_or_default();
    if targets.is_empty() || find_path_to_any(world, pos, &targets, false).is_none() {
        return false;
    }

    let spares = find_nearest_free_item(world, pos, ResourceKind::Spares);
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

fn assign_repair_job(world: &mut World, agent_id: u32) -> bool {
    let pos = world.agent(agent_id).unwrap().pos;
    let disaster = world.disaster_imminent();
    let classic = world.config.is_classic();
    let damaged: Vec<(u32, f32, i32)> = world
        .buildings
        .iter()
        .filter(|b| {
            b.built
                && b.condition < 65.0
                && (!disaster || !b.kind.is_exterior())
                && !world.agents.iter().any(|a| {
                    matches!(
                        a.task,
                        AgentTask::RepairBuilding { building_id, .. } if building_id == b.id
                    )
                })
        })
        .map(|b| (b.id, b.condition, b.center_pos().manhattan(pos)))
        .collect();

    if damaged.is_empty() {
        return false;
    }

    let mut sorted = damaged;
    sorted.sort_by(|a, b| {
        a.1.partial_cmp(&b.1)
            .unwrap_or(Ordering::Equal)
            .then_with(|| a.2.cmp(&b.2))
    });

    for (bid, cond, _) in sorted {
        let targets = world
            .building(bid)
            .map(|b| approach_tiles_for_building(world, b))
            .unwrap_or_default();
        if targets.is_empty() || find_path_to_any(world, pos, &targets, false).is_none() {
            continue;
        }
        let spares = find_nearest_free_item(world, pos, ResourceKind::Spares);
        // In Classic Strict mode, Spares are ALWAYS required to repair infrastructure!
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
            a.status_text = "Going to repair".to_string();
        }
        return true;
    }
    false
}

fn assign_build_job(world: &mut World, agent_id: u32) -> bool {
    let pos = world.agent(agent_id).unwrap().pos;
    let disaster = world.disaster_imminent();
    let classic = world.config.is_classic();

    let mut comp_cands: Vec<(u32, Pos, i32)> = world
        .components
        .iter()
        .filter(|c| {
            !c.built
                && c.all_materials_delivered(classic)
                && !world
                    .agents
                    .iter()
                    .any(|a| matches!(a.task, AgentTask::BuildComponent { comp_id } if comp_id == c.id))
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

    if disaster {
        return false;
    }

    let mut bld_cands: Vec<(u32, i32)> = world
        .buildings
        .iter()
        .filter(|b| {
            !b.built
                && b.all_materials_delivered(classic)
                && world
                    .agents
                    .iter()
                    .filter(|a| matches!(a.task, AgentTask::BuildBuilding { building_id } if building_id == b.id))
                    .count()
                    < 2
        })
        .map(|b| (b.id, b.center_pos().manhattan(pos)))
        .collect();
    bld_cands.sort_by_key(|(_, d)| *d);

    for (bid, _) in bld_cands {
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

fn assign_delivery_job(world: &mut World, agent_id: u32) -> bool {
    let pos = world.agent(agent_id).unwrap().pos;
    let disaster = world.disaster_imminent();
    let classic = world.config.is_classic();

    // Priority A: Materials for Component blueprints (always indoors)
    let comp_bp: Vec<(u32, Pos, Vec<(ResourceKind, u8)>)> = world
        .components
        .iter()
        .filter(|c| !c.built)
        .map(|c| (c.id, c.pos, c.missing_materials(classic)))
        .collect();

    for (cid, cpos, missing) in comp_bp {
        for (res, need_count) in missing {
            let inflight = in_flight_to_component(world, cid, res, true);
            if inflight >= need_count as usize {
                continue;
            }
            if let Some(item_id) = find_reachable_free_item(world, pos, res, &[cpos]) {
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
    if !disaster {
        let bld_bp: Vec<(u32, Vec<(ResourceKind, u8)>, Vec<Pos>)> = world
            .buildings
            .iter()
            .filter(|b| !b.built)
            .map(|b| {
                (
                    b.id,
                    b.missing_materials(classic),
                    approach_tiles_for_building(world, b),
                )
            })
            .collect();

        for (bid, missing, targets) in bld_bp {
            if targets.is_empty() {
                continue;
            }
            for (res, need_count) in missing {
                let inflight = in_flight_to_building(world, bid, res);
                if inflight >= need_count as usize {
                    continue;
                }
                if let Some(item_id) = find_reachable_free_item(world, pos, res, &targets) {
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
    let mut recipe_cands: Vec<(u8, u32, Pos, ComponentKind, Vec<ResourceKind>)> = world
        .components
        .iter()
        .filter(|c| {
            c.built
                && (c.kind.accepts_meal_input() || !c.kind.inputs().is_empty())
                && under_production_cap(world, c.kind)
                && world
                    .building(c.building_id)
                    .map(|b| b.is_operational())
                    .unwrap_or(false)
        })
        .map(|c| {
            let prio = if c.kind == ComponentKind::MealMaker { 0 } else { 1 };
            (prio, c.id, c.pos, c.kind, c.missing_recipe_inputs())
        })
        .filter(|(_, _, _, _, miss)| !miss.is_empty())
        .collect();
    recipe_cands.sort_by_key(|(prio, _, cpos, _, _)| (*prio, cpos.manhattan(pos)));

    for (_, cid, cpos, ckind, missing) in recipe_cands {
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
            let item_opt = find_reachable_free_item(world, pos, ResourceKind::Vegetables, &[cpos])
                .or_else(|| find_reachable_free_item(world, pos, ResourceKind::LabMeat, &[cpos]));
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
                let need_qty = ckind.inputs().iter().filter(|&&k| k == res).count();
                let have_qty = world
                    .component(cid)
                    .map(|c| c.loaded_inputs.iter().filter(|&&k| k == res).count())
                    .unwrap_or(0);
                let inflight = in_flight_to_component(world, cid, res, false);
                if have_qty + inflight >= need_qty {
                    continue;
                }
                if let Some(item_id) = find_reachable_free_item(world, pos, res, &[cpos]) {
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
    let mut cands: Vec<(u32, Pos, i32)> = world
        .components
        .iter()
        .filter(|c| {
            c.built
                && !c.kind.is_control_console()
                && c.occupied_by.is_none()
                && c.kind.operator_role() == Some(role)
                && c.has_all_recipe_inputs()
                && under_production_cap(world, c.kind)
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
                a.task = AgentTask::OperateComponent { comp_id: cid };
                a.status_text = "Heading to workstation".to_string();
            }
            return true;
        }
    }
    false
}

fn assign_mine_job(world: &mut World, agent_id: u32) -> bool {
    if world.disaster_imminent() || world.stats.resource_counts[ResourceKind::Ore.idx()] >= 26 {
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
                    .filter(|a| matches!(a.task, AgentTask::MineOre { building_id } if building_id == b.id))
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

fn assign_haul_to_storage(world: &mut World, agent_id: u32) -> bool {
    let pos = world.agent(agent_id).unwrap().pos;
    let disaster = world.disaster_imminent();

    let storage_tiles: Vec<Pos> = world
        .buildings
        .iter()
        .filter(|b| b.built && b.kind == BuildingKind::Storage)
        .flat_map(|b| b.interior_tiles())
        .collect();

    let canteen_tiles: Vec<Pos> = world
        .buildings
        .iter()
        .filter(|b| b.built && b.kind == BuildingKind::Canteen)
        .flat_map(|b| b.interior_tiles())
        .filter(|&p| world.tile_at(p).component_id.is_none())
        .collect();

    let armory_tiles: Vec<Pos> = world
        .components
        .iter()
        .filter(|c| c.built && c.kind == ComponentKind::Armory)
        .map(|c| c.pos)
        .collect();

    if storage_tiles.is_empty() && canteen_tiles.is_empty() && armory_tiles.is_empty() {
        return false;
    }

    // Prioritize decaying Crafted crates (especially outdoors!) so players don't lose resources
    let mut loose: Vec<(u8, u32, ResourceKind, Pos, i32)> = world
        .items
        .iter()
        .filter(|it| {
            if it.carried_by.is_some() || it.reserved_by.is_some() {
                return false;
            }
            let tile = world.tile_at(it.pos);
            if disaster && !tile.is_interior {
                return false;
            }
            if it.kind == ResourceKind::Gun && !armory_tiles.is_empty() {
                return !armory_tiles.contains(&it.pos);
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
            let prio = if !it.is_primary && !world.tile_at(it.pos).is_interior {
                0
            } else if !it.is_primary {
                1
            } else {
                2
            };
            (prio, it.id, it.kind, it.pos, it.pos.manhattan(pos))
        })
        .collect();
    loose.sort_by_key(|&(prio, _, _, _, d)| (prio, d));

    for (_, iid, kind, ipos, _) in loose.into_iter().take(10) {
        let dest_pool = if kind == ResourceKind::Gun && !armory_tiles.is_empty() {
            &armory_tiles
        } else if kind == ResourceKind::Meal && !canteen_tiles.is_empty() {
            &canteen_tiles
        } else if !storage_tiles.is_empty() {
            &storage_tiles
        } else {
            continue;
        };

        let dest = dest_pool
            .iter()
            .copied()
            .min_by_key(|&p| {
                let on_tile = world
                    .items
                    .iter()
                    .filter(|i| i.carried_by.is_none() && i.pos == p)
                    .count();
                (on_tile, p.manhattan(ipos))
            })
            .unwrap();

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
    match kind {
        ComponentKind::MealMaker => counts[ResourceKind::Meal.idx()] < 32,
        ComponentKind::VegPad => counts[ResourceKind::Vegetables.idx()] < 24,
        ComponentKind::StarchPad => counts[ResourceKind::Starch.idx()] < 22,
        ComponentKind::MedicinalPad => counts[ResourceKind::MedicinalPlant.idx()] < 16,
        ComponentKind::TissueSynthesizer => counts[ResourceKind::LabMeat.idx()] < 20,
        ComponentKind::MedicalBench => counts[ResourceKind::MedicalSupplies.idx()] < 16,
        ComponentKind::MetalProcessor => counts[ResourceKind::Metal.idx()] < 42,
        ComponentKind::BioplasticProcessor => counts[ResourceKind::Bioplastic.idx()] < 42,
        ComponentKind::SparesWorkshop => counts[ResourceKind::Spares.idx()] < 18,
        ComponentKind::SemiconductorFoundry => counts[ResourceKind::Semiconductors.idx()] < 18,
        ComponentKind::WeaponsWorkshop => counts[ResourceKind::Gun.idx()] < 10,
        ComponentKind::BotWorkbench => world.stats.bot_count < 20,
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

fn find_nearest_free_item(world: &World, from: Pos, kind: ResourceKind) -> Option<u32> {
    let disaster = world.disaster_imminent();
    let mut cands: Vec<(u32, Pos, i32)> = world
        .items
        .iter()
        .filter(|i| {
            i.kind == kind
                && i.carried_by.is_none()
                && i.reserved_by.is_none()
                && (!disaster || world.tile_at(i.pos).is_interior)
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
) -> Option<u32> {
    let disaster = world.disaster_imminent();
    let mut cands: Vec<(u32, Pos, i32)> = world
        .items
        .iter()
        .filter(|i| {
            i.kind == kind
                && i.carried_by.is_none()
                && i.reserved_by.is_none()
                && (!disaster || world.tile_at(i.pos).is_interior)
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

// ============================================================================
// Anti-Wall-In & Anti-Trapping Construction Positioning System
// ============================================================================

/// Returns perimeter approach tiles for building/delivering/repairing a structure.
/// For blueprints (`!b.built`), actively simulates the completed footprint to FILTER OUT
/// any tile inside a dead-end pocket so builders and haulers NEVER wall themselves in!
fn approach_tiles_for_building(world: &World, b: &Building) -> Vec<Pos> {
    let (bw, bh) = b.size();
    let mut ring = Vec::new();
    for y in (b.origin.y - 1)..=(b.origin.y + bh) {
        for x in (b.origin.x - 1)..=(b.origin.x + bw) {
            let p = Pos::new(x, y);
            if b.contains(p) || !world.in_bounds(p) {
                continue;
            }
            let touches_cardinal = p.neighbors4().iter().any(|&n| b.contains(n));
            if touches_cardinal && world.tile_at(p).walkable {
                ring.push(p);
            }
        }
    }

    if !b.built && !ring.is_empty() && b.kind != BuildingKind::PowerCable {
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
        // Extreme fallback: pick tiles with the largest connected open area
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

    // Fallback for PowerCables or completely boxed-in tiles
    if !b.built {
        for p in b.all_tiles() {
            if world.in_bounds(p) && world.tile_at(p).walkable {
                ring.push(p);
            }
        }
    }
    ring
}

/// Tests whether standing at `start` (optionally pretending blueprint `blocked_bp` is solid)
/// still has guaranteed egress to either an Airlock or open world (>= 45 reachable tiles).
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
        if ct.is_airlock {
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

/// Safety net invoked the instant any building completes construction:
/// rescues any unit standing on a newly solid tile OR sealed into a newly created dead-end pocket
/// or isolated room, relocating them cleanly to the nearest safe connected tile.
fn rescue_enclosed_agents(world: &mut World, building_id: u32) {
    sim::eject_trapped_agents(world);

    let Some(center) = world.building(building_id).map(|b| b.center_pos()) else {
        return;
    };

    let trapped: Vec<(u32, Pos, bool)> = world
        .agents
        .iter()
        .filter(|a| a.pos.manhattan(center) <= 18)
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
    let mut cands: Vec<(Pos, i32)> = Vec::new();
    for b in &world.buildings {
        if !b.built || !b.pressurized {
            continue;
        }
        if b.kind == BuildingKind::ColonyShip {
            let c = b.center_pos();
            let t = world.tile_at(c);
            if t.is_pressurized && t.walkable {
                cands.push((c, c.manhattan(from)));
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
    let mut cands: Vec<(Pos, i32)> = Vec::new();
    for b in &world.buildings {
        if !b.built {
            continue;
        }
        if b.kind == BuildingKind::ColonyShip {
            let c = b.center_pos();
            if world.tile_at(c).walkable {
                cands.push((c, c.manhattan(from)));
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
        if find_path_to_any(world, from, &[p], false).is_some() {
            return Some(p);
        }
    }
    None
}

// ============================================================================
// Movement, Airlock Priority Queue & Chunk-Aware A* Pathfinding
// ============================================================================

fn follow_path_to(world: &mut World, agent_id: u32, goals: &[Pos], dt: f32) -> bool {
    if goals.is_empty() {
        return false;
    }
    let sec_boost = world.stats.security_manned;
    let (pos, speed, need_repath, carrying, hostile, my_prio) = {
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
        (
            a.pos,
            spd,
            a.path.is_empty() || !goal_match,
            a.carrying,
            a.hostile,
            a.kind.airlock_priority(),
        )
    };

    if goals.contains(&pos) {
        return true;
    }

    if need_repath {
        let Some(new_path) = find_path_to_any(world, pos, goals, hostile) else {
            return false;
        };
        if let Some(a) = world.agent_mut(agent_id) {
            a.path = new_path;
        }
    }

    let peek_next = world.agent(agent_id).and_then(|a| a.path.first().copied());

    // Disaster Airlock Priority Queue: Medics -> Humans -> Bots -> Carrier Bots last
    if !hostile && world.disaster_imminent() {
        if let Some(next_pos) = peek_next {
            let cur_tile = world.tile_at(pos);
            let next_tile = world.tile_at(next_pos);
            let entering_airlock_from_outside =
                !cur_tile.is_interior && !cur_tile.is_airlock && next_tile.is_airlock;

            if entering_airlock_from_outside {
                let airlock_occupied = world
                    .agents
                    .iter()
                    .any(|o| o.id != agent_id && o.pos == next_pos);
                let higher_prio_waiting = world.agents.iter().any(|o| {
                    if o.id == agent_id || o.hostile {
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

    let next_step = {
        let a = world.agent_mut(agent_id).unwrap();
        a.move_timer += speed * dt;
        if a.move_timer >= 1.0 {
            a.move_timer -= 1.0;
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
        if can_step(world, pos, next_pos, hostile) {
            if let Some(a) = world.agent_mut(agent_id) {
                a.pos = next_pos;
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
fn can_step(world: &World, from: Pos, to: Pos, allow_disaster_exit: bool) -> bool {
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
    if !allow_disaster_exit && world.disaster_imminent() && ft.is_airlock && to_ext {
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
    allow_disaster_exit: bool,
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

    let mut g_score: HashMap<Pos, i32> = HashMap::with_capacity(256);
    let mut came_from: HashMap<Pos, Pos> = HashMap::with_capacity(256);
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
        if expansions > 2600 {
            break;
        }

        for nb in cur.pos.neighbors4() {
            if !can_step(world, cur.pos, nb, allow_disaster_exit) {
                continue;
            }
            let step_cost = if world.tile_at(nb).is_airlock { 2 } else { 1 };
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

