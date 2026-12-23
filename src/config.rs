use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GameMode {
    /// 1n: Casual / Streamlined (wireless auto-links, auto-heal, pause anytime)
    Standard,
    /// 2n: Classic PB1 Strict (defaults to PB1 rules, QoL toggles optional in PGC, normal saves)
    ClassicNormal,
    /// 2i: Classic PB1 Strict Ironman (maximum PB1 fidelity, secret precomputed RNG, PB1 pause rules)
    ClassicIronman,
    /// 3n: Classic + Custom Priorities + all extra features ON by default & toggleable in PGC
    ClassicCustomPrio,
}

impl GameMode {
    pub const ALL: [GameMode; 4] = [
        GameMode::Standard,
        GameMode::ClassicNormal,
        GameMode::ClassicIronman,
        GameMode::ClassicCustomPrio,
    ];

    pub fn name(self) -> &'static str {
        match self {
            GameMode::Standard => "1n: Standard (Casual)",
            GameMode::ClassicNormal => "2n: Classic (PB1 Strict)",
            GameMode::ClassicIronman => "2i: Classic Ironman (PB1)",
            GameMode::ClassicCustomPrio => "3n: Classic+ (Custom/Prio)",
        }
    }

    pub fn short_badge(self) -> &'static str {
        match self {
            GameMode::Standard => "1n",
            GameMode::ClassicNormal => "2n",
            GameMode::ClassicIronman => "2i·IM",
            GameMode::ClassicCustomPrio => "3n",
        }
    }

    pub fn step(self, delta: i32) -> Self {
        let idx = Self::ALL.iter().position(|&x| x == self).unwrap_or(0) as i32;
        Self::ALL[(idx + delta).rem_euclid(Self::ALL.len() as i32) as usize]
    }

    /// True for 2n, 2i, and 3n (strict repairs, meals, meds, PB1 costs, manual external cables,
    /// PB1 Engineer-only Telescope Consoles & Laser probability curve).
    pub fn is_classic(self) -> bool {
        matches!(
            self,
            GameMode::ClassicNormal | GameMode::ClassicIronman | GameMode::ClassicCustomPrio
        )
    }

    /// True for 2n and 2i (PB1-oriented modes; 2i locks rules strictly, 2n defaults to PB1 with toggles).
    pub fn is_pure_pb1(self) -> bool {
        matches!(self, GameMode::ClassicNormal | GameMode::ClassicIronman)
    }

    /// Ironman exists ONLY in mode 2i.
    pub fn is_ironman(self) -> bool {
        matches!(self, GameMode::ClassicIronman)
    }

    /// Custom per-role AI priority matrix exists in mode 3n.
    pub fn has_custom_priorities(self) -> bool {
        matches!(self, GameMode::ClassicCustomPrio)
    }

    /// Manual external connector cables are required in 2n, 2i, and 3n (not 1n).
    pub fn uses_manual_cables(self) -> bool {
        self.is_classic()
    }

    /// Faithful PB1 Telescope + Engineer Console + Laser coverage rules apply in 2n, 2i, and 3n (not 1n).
    pub fn uses_pb1_telescopes(self) -> bool {
        self.is_classic()
    }

    /// 2i enforces unmodded PB1 pause rules (no tactical pause); 1n, 2n, 3n allow tactical pause.
    pub fn allows_tactical_pause(self) -> bool {
        !self.is_ironman()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StartingBlueprints {
    SmallOnly,
    SmallMedium,
    SmallMediumLarge,
    Everything,
}

impl StartingBlueprints {
    pub fn name(self) -> &'static str {
        match self {
            StartingBlueprints::SmallOnly => "Only Small",
            StartingBlueprints::SmallMedium => "Small + Medium",
            StartingBlueprints::SmallMediumLarge => "Small + Med + Large",
            StartingBlueprints::Everything => "Everything (Non-2i)",
        }
    }

    pub fn step(self, delta: i32, ironman: bool) -> Self {
        let len: i32 = if ironman { 3 } else { 4 };
        let all = [
            StartingBlueprints::SmallOnly,
            StartingBlueprints::SmallMedium,
            StartingBlueprints::SmallMediumLarge,
            StartingBlueprints::Everything,
        ];
        let idx = (all.iter().position(|&x| x == self).unwrap_or(0) as i32).min(len - 1);
        all[(idx + delta).rem_euclid(len) as usize]
    }

    pub fn enforce_ironman(&mut self, ironman: bool) {
        if ironman && *self == StartingBlueprints::Everything {
            *self = StartingBlueprints::SmallMediumLarge;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GameOverCondition {
    LastHumanDies,
    AllUnitsLost,
}

impl GameOverCondition {
    pub fn name(self) -> &'static str {
        match self {
            GameOverCondition::LastHumanDies => "Last Human Perishes",
            GameOverCondition::AllUnitsLost => "Last Human & Bot Lost",
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            GameOverCondition::LastHumanDies => GameOverCondition::AllUnitsLost,
            GameOverCondition::AllUnitsLost => GameOverCondition::LastHumanDies,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StartMode {
    FreshLanding,
    StarterOutpost,
}

impl StartMode {
    pub fn name(self) -> &'static str {
        match self {
            StartMode::FreshLanding => "Fresh Landing (PB1)",
            StartMode::StarterOutpost => "Starter Outpost",
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            StartMode::FreshLanding => StartMode::StarterOutpost,
            StartMode::StarterOutpost => StartMode::FreshLanding,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MapSizePreset {
    Small,
    Medium,
    Large,
    Unlimited,
}

impl MapSizePreset {
    pub fn name(self) -> &'static str {
        match self {
            MapSizePreset::Small => "Small (64x48)",
            MapSizePreset::Medium => "Medium (96x64)",
            MapSizePreset::Large => "Large (144x96)",
            MapSizePreset::Unlimited => "Unlimited (Chunks)",
        }
    }

    /// Half-extents around origin (0, 0). `None` means infinite chunk streaming.
    pub fn half_bounds(self) -> Option<(i32, i32)> {
        match self {
            MapSizePreset::Small => Some((32, 24)),
            MapSizePreset::Medium => Some((48, 32)),
            MapSizePreset::Large => Some((72, 48)),
            MapSizePreset::Unlimited => None,
        }
    }

    /// Unlimited chunks are available in 1n, 2n, and 3n — restricted ONLY in 2i (Ironman).
    pub fn step(self, delta: i32, ironman: bool) -> Self {
        let len: i32 = if ironman { 3 } else { 4 };
        let all = [
            MapSizePreset::Small,
            MapSizePreset::Medium,
            MapSizePreset::Large,
            MapSizePreset::Unlimited,
        ];
        let idx = (all.iter().position(|&x| x == self).unwrap_or(0) as i32).min(len - 1);
        all[(idx + delta).rem_euclid(len) as usize]
    }
}

/// Crew role weights stored in tenths of a percent (`10 = 1.0%`, `1 = 0.1%`, `1000 = 100.0%`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrewPercentages {
    pub worker_pm: u16,
    pub biologist_pm: u16,
    pub engineer_pm: u16,
    pub medic_pm: u16,
    pub guard_pm: u16,
}

impl Default for CrewPercentages {
    fn default() -> Self {
        Self {
            worker_pm: 250,
            biologist_pm: 250,
            engineer_pm: 250,
            medic_pm: 150,
            guard_pm: 100,
        }
    }
}

impl CrewPercentages {
    pub fn total_pm(&self) -> u32 {
        self.worker_pm as u32
            + self.biologist_pm as u32
            + self.engineer_pm as u32
            + self.medic_pm as u32
            + self.guard_pm as u32
    }

    pub fn compute_counts(&self, crew_total: u8) -> [u8; 5] {
        let weights = [
            self.worker_pm as f32,
            self.biologist_pm as f32,
            self.engineer_pm as f32,
            self.medic_pm as f32,
            self.guard_pm as f32,
        ];
        let sum: f32 = weights.iter().sum();
        if sum <= 0.0 {
            let mut out = [0u8; 5];
            for i in 0..crew_total as usize {
                out[i % 5] += 1;
            }
            return out;
        }
        let mut counts = [0u8; 5];
        let mut rems = [(0.0f32, 0usize); 5];
        let mut assigned = 0u8;
        for i in 0..5 {
            let exact = (weights[i] / sum) * (crew_total as f32);
            let floor = exact.floor() as u8;
            counts[i] = floor;
            assigned += floor;
            rems[i] = (exact - floor as f32, i);
        }
        rems.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut idx = 0usize;
        while assigned < crew_total && idx < 5 {
            counts[rems[idx].1] += 1;
            assigned += 1;
            idx += 1;
        }
        counts
    }
}

/// Exact starting robots per role.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StarterBots {
    pub worker: u8,
    pub carrier: u8,
    pub constructor: u8,
    pub driller: u8,
    pub guard: u8,
}

impl Default for StarterBots {
    fn default() -> Self {
        Self {
            worker: 0,
            carrier: 1,
            constructor: 1,
            driller: 0,
            guard: 0,
        }
    }
}

impl StarterBots {
    pub fn total(&self) -> u16 {
        self.worker as u16
            + self.carrier as u16
            + self.constructor as u16
            + self.driller as u16
            + self.guard as u16
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InitialResources {
    pub metal: u8,
    pub bioplastic: u8,
    pub meals: u8,
    pub spares: u8,
    pub med_supplies: u8,
    pub semiconductors: u8,
    pub stretchers: u8,
    pub credits: u16,
}

impl Default for InitialResources {
    fn default() -> Self {
        Self {
            metal: 18,
            bioplastic: 16,
            meals: 8,
            spares: 4,
            med_supplies: 3,
            semiconductors: 2,
            stretchers: 1,
            credits: 15,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlanetPreset {
    DesertWorld,
    StormWorld,
    GasGiantMoon,
    NightmareUltra,
    PeacefulSandbox,
}

fn default_true() -> bool {
    true
}

/// Full mission configuration. Percentage/rate fields are stored in tenths of a percent
/// (`1 = 0.1%`, `10 = 1.0%`, `1000 = 100.0%`, up to `4000 = 400.0%`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameConfig {
    pub game_mode: GameMode,
    /// Custom world/event seed (`0` = fresh OS-entropy random seed at launch).
    /// Ignored & hidden in 2i (always secret & random on start).
    pub custom_seed: u64,
    /// When `true` (default in 2n/1n/3n), reloading a save re-seeds RNG from OS time so random
    /// events are NOT pre-destined. Forced `false` in 2i (all events precomputed from start).
    pub free_savescum_rng: bool,
    /// Authentic PB1 behavior: pause simulation while Trading screen is open (default `true` in all 4 modes).
    /// Toggleable in PGC in all 4 modes, and toggleable in-game in 1n/2n/3n (locked after start in 2i).
    #[serde(default = "default_true")]
    pub pause_on_trade: bool,
    pub starting_blueprints: StartingBlueprints,
    pub game_over_cond: GameOverCondition,
    pub auto_pause_disasters: bool,
    pub max_mobs_per_tile: u8,
    pub start_mode: StartMode,
    pub map_size: MapSizePreset,
    // --- Toggleable PB1 vs asciiBase QoL Rules ---
    // Locked to PB1 in 2i; default to PB1 (changeable!) in 2n; default to asciiBase QoL (changeable!) in 3n & 1n.
    /// True = authentic PB1 non-enterable salvage-only Lander (0 O2/Power). False = emergency O2/Power shelter cabin.
    pub pb1_lander: bool,
    /// False = PB1 Control Center manual alerts only. True = automatic evacuation on warnings.
    pub auto_evacuate: bool,
    /// False = PB1 3 bots only (Carrier, Constructor, Driller). True = adds Worker & Guard Bots.
    pub extended_bots: bool,
    /// False = PB1 instant outdoor death. True = Downed state, Med Stretchers & 2-unit field rescues.
    pub enable_stretchers: bool,
    /// False = PB1 rule (only human Engineers & Auto-Repair Pods repair Bots). True = Constructor Bots also repair Bots.
    pub bot_repairs_bots: bool,
    /// Enables Space Plague visitor contagion.
    pub enable_plague: bool,
    /// Enables Radio Distress Call missions & Reputation rating.
    pub enable_distress_and_rep: bool,
    /// Enables the 4th (Huge) scalable building tier.
    pub enable_huge_tier: bool,
    /// Enables picky visitors demanding 1-exit dormitories & extra amenities.
    pub enable_picky_visitors: bool,
    /// Enables Idle Bot outdoor Airlock tether range policy.
    pub enable_bot_tether: bool,
    // --- Crew, Bots & Cargo ---
    pub initial_crew: u8,
    pub crew_pct: CrewPercentages,
    pub starter_bots: StarterBots,
    pub resources: InitialResources,
    // --- Planet & Risk Rates ---
    pub visitor_rate_pm: u16,
    pub trader_rate_pm: u16,
    pub intruder_risk_pm: u16,
    pub plague_risk_pm: u16,
    pub storm_rate_pm: u16,
    pub electric_storm_share_pm: u16,
    pub meteor_rate_pm: u16,
    pub day_night_enabled: bool,
    pub storms_enabled: bool,
    pub solar_level_pm: u16,
    pub wind_level_pm: u16,
    pub wind_variability_pm: u16,
    pub eclipse_rate_pm: u16,
    pub reputation_enabled: bool,
    pub rep_morale_penalty_pm: u16,
    pub rep_raid_effect_pm: u16,
    pub rep_raid_inverted: bool,
    pub dynamic_raiders: bool,
    pub raider_scaling_pm: u16,
    /// Base crafted crate durability in tenths of an in-game day (default 50 = 5.0 days).
    pub crafted_crate_days_tenths: u16,
    /// Primary crate durability multiplier in tenths (default 50 = 5.0x crafted).
    pub primary_crate_mult_tenths: u16,
}

impl Default for GameConfig {
    fn default() -> Self {
        Self {
            game_mode: GameMode::ClassicNormal,
            custom_seed: 0,
            free_savescum_rng: true,
            pause_on_trade: true,
            starting_blueprints: StartingBlueprints::SmallOnly,
            game_over_cond: GameOverCondition::LastHumanDies,
            auto_pause_disasters: false,
            max_mobs_per_tile: 3,
            start_mode: StartMode::FreshLanding,
            map_size: MapSizePreset::Medium,
            pb1_lander: true,
            auto_evacuate: false,
            extended_bots: false,
            enable_stretchers: false,
            bot_repairs_bots: false,
            enable_plague: false,
            enable_distress_and_rep: false,
            enable_huge_tier: false,
            enable_picky_visitors: false,
            enable_bot_tether: false,
            initial_crew: 7,
            crew_pct: CrewPercentages::default(),
            starter_bots: StarterBots::default(),
            resources: InitialResources {
                stretchers: 0,
                ..InitialResources::default()
            },
            visitor_rate_pm: 1000,
            trader_rate_pm: 1000,
            intruder_risk_pm: 120,
            plague_risk_pm: 60,
            storm_rate_pm: 1000,
            electric_storm_share_pm: 420,
            meteor_rate_pm: 1000,
            day_night_enabled: true,
            storms_enabled: true,
            solar_level_pm: 1000,
            wind_level_pm: 1000,
            wind_variability_pm: 400,
            eclipse_rate_pm: 0,
            reputation_enabled: false,
            rep_morale_penalty_pm: 1000,
            rep_raid_effect_pm: 1000,
            rep_raid_inverted: false,
            dynamic_raiders: true,
            raider_scaling_pm: 1000,
            crafted_crate_days_tenths: 50,
            primary_crate_mult_tenths: 50,
        }
    }
}

impl GameConfig {
    /// Switches to a new GameMode and initializes that mode's default QoL settings.
    pub fn set_game_mode(&mut self, next: GameMode) {
        self.game_mode = next;
        match next {
            GameMode::ClassicIronman => {
                self.max_mobs_per_tile = 3;
                self.pause_on_trade = true;
                self.pb1_lander = true;
                self.auto_evacuate = false;
                self.extended_bots = false;
                self.enable_stretchers = false;
                self.bot_repairs_bots = false;
                self.enable_plague = false;
                self.enable_distress_and_rep = false;
                self.enable_huge_tier = false;
                self.enable_picky_visitors = false;
                self.enable_bot_tether = false;
                self.reputation_enabled = false;
            }
            GameMode::ClassicNormal => {
                // 2n defaults to PB1 behavior, but every toggle can be changed in PGC!
                self.free_savescum_rng = true;
                self.pause_on_trade = true;
                self.pb1_lander = true;
                self.auto_evacuate = false;
                self.extended_bots = false;
                self.enable_stretchers = false;
                self.bot_repairs_bots = false;
                self.enable_plague = false;
                self.enable_distress_and_rep = false;
                self.enable_huge_tier = false;
                self.enable_picky_visitors = false;
                self.enable_bot_tether = false;
                self.reputation_enabled = false;
            }
            GameMode::Standard | GameMode::ClassicCustomPrio => {
                // 1n and 3n default to asciiBase QoL features ON (all individually toggleable in PGC)
                self.pause_on_trade = true;
                self.pb1_lander = false;
                self.auto_evacuate = true;
                self.extended_bots = true;
                self.enable_stretchers = true;
                self.bot_repairs_bots = true;
                self.enable_plague = true;
                self.enable_distress_and_rep = true;
                self.enable_huge_tier = true;
                self.enable_picky_visitors = true;
                self.enable_bot_tether = true;
                self.reputation_enabled = true;
                if self.resources.stretchers == 0 {
                    self.resources.stretchers = 1;
                }
            }
        }
        self.enforce_mode_rules();
    }

    pub fn apply_preset(&mut self, preset: PlanetPreset) {
        // Choosing a planet preset NEVER selects Unlimited chunks (can still be tuned afterwards in non-2i)
        if self.map_size == MapSizePreset::Unlimited {
            self.map_size = MapSizePreset::Medium;
        }
        match preset {
            PlanetPreset::DesertWorld => {
                self.day_night_enabled = true;
                self.storms_enabled = true;
                self.storm_rate_pm = 1000;
                self.electric_storm_share_pm = 0;
                self.meteor_rate_pm = 1000;
                self.solar_level_pm = 1250;
                self.wind_level_pm = 1000;
                self.wind_variability_pm = 400;
                self.eclipse_rate_pm = 0;
                self.intruder_risk_pm = 120;
                self.plague_risk_pm = 50;
                self.raider_scaling_pm = 1000;
                self.crafted_crate_days_tenths = 50;
                self.primary_crate_mult_tenths = 50;
            }
            PlanetPreset::StormWorld => {
                self.day_night_enabled = true;
                self.storms_enabled = true;
                self.storm_rate_pm = 1800;
                self.electric_storm_share_pm = 650;
                self.meteor_rate_pm = 1400;
                self.solar_level_pm = 500;
                self.wind_level_pm = 1750;
                self.wind_variability_pm = 850;
                self.eclipse_rate_pm = 400;
                self.intruder_risk_pm = 220;
                self.plague_risk_pm = 100;
                self.raider_scaling_pm = 1300;
                self.crafted_crate_days_tenths = 40;
                self.primary_crate_mult_tenths = 50;
            }
            PlanetPreset::GasGiantMoon => {
                self.day_night_enabled = true;
                self.storms_enabled = false;
                self.storm_rate_pm = 0;
                self.electric_storm_share_pm = 0;
                self.meteor_rate_pm = 1850;
                self.solar_level_pm = 750;
                self.wind_level_pm = 0;
                self.wind_variability_pm = 0;
                self.eclipse_rate_pm = 1800;
                self.intruder_risk_pm = 250;
                self.plague_risk_pm = 80;
                self.raider_scaling_pm = 1200;
                self.crafted_crate_days_tenths = 45;
                self.primary_crate_mult_tenths = 50;
            }
            PlanetPreset::NightmareUltra => {
                self.set_game_mode(GameMode::ClassicNormal);
                self.day_night_enabled = true;
                self.storms_enabled = true;
                self.storm_rate_pm = 3500;
                self.electric_storm_share_pm = 750;
                self.meteor_rate_pm = 3500;
                self.solar_level_pm = 250;
                self.wind_level_pm = 350;
                self.wind_variability_pm = 950;
                self.eclipse_rate_pm = 2500;
                self.intruder_risk_pm = 450;
                self.plague_risk_pm = 250;
                self.dynamic_raiders = true;
                self.raider_scaling_pm = 2500;
                self.crafted_crate_days_tenths = 30;
                self.primary_crate_mult_tenths = 50;
            }
            PlanetPreset::PeacefulSandbox => {
                self.set_game_mode(GameMode::Standard);
                self.day_night_enabled = false;
                self.storms_enabled = false;
                self.storm_rate_pm = 0;
                self.meteor_rate_pm = 0;
                self.solar_level_pm = 1000;
                self.wind_level_pm = 1000;
                self.wind_variability_pm = 150;
                self.eclipse_rate_pm = 0;
                self.intruder_risk_pm = 0;
                self.plague_risk_pm = 0;
                self.raider_scaling_pm = 0;
                self.crafted_crate_days_tenths = 70;
                self.primary_crate_mult_tenths = 50;
            }
        }
        self.enforce_mode_rules();
    }

    pub fn enforce_mode_rules(&mut self) {
        if self.is_ironman() {
            // Mode 2i strictly locks all PB1 rules (except pause_on_trade which is selectable in PGC)
            self.pb1_lander = true;
            self.auto_evacuate = false;
            self.extended_bots = false;
            self.enable_stretchers = false;
            self.bot_repairs_bots = false;
            self.enable_plague = false;
            self.enable_distress_and_rep = false;
            self.enable_huge_tier = false;
            self.enable_picky_visitors = false;
            self.enable_bot_tether = false;
            self.reputation_enabled = false;
            self.starter_bots.worker = 0;
            self.starter_bots.guard = 0;
            self.resources.stretchers = 0;
            if self.map_size == MapSizePreset::Unlimited {
                self.map_size = MapSizePreset::Large;
            }
            self.max_mobs_per_tile = self.max_mobs_per_tile.clamp(2, 4);
            self.starting_blueprints.enforce_ironman(true);
            self.game_over_cond = GameOverCondition::LastHumanDies;
            self.auto_pause_disasters = false;
            self.free_savescum_rng = false;
            self.custom_seed = 0;
            self.crafted_crate_days_tenths = 50;
            self.primary_crate_mult_tenths = 50;
        } else {
            self.max_mobs_per_tile = self.max_mobs_per_tile.clamp(1, 8);
            if !self.extended_bots {
                self.starter_bots.worker = 0;
                self.starter_bots.guard = 0;
            }
            if !self.enable_stretchers {
                self.resources.stretchers = 0;
            }
            if !self.enable_distress_and_rep {
                self.reputation_enabled = false;
            }
        }
    }

    pub fn is_ironman(&self) -> bool {
        self.game_mode.is_ironman()
    }

    pub fn is_classic(&self) -> bool {
        self.game_mode.is_classic()
    }

    pub fn is_pure_pb1(&self) -> bool {
        self.game_mode.is_pure_pb1()
    }

    pub fn has_custom_priorities(&self) -> bool {
        self.game_mode.has_custom_priorities()
    }

    pub fn uses_manual_cables(&self) -> bool {
        self.game_mode.uses_manual_cables()
    }

    pub fn uses_pb1_telescopes(&self) -> bool {
        self.game_mode.uses_pb1_telescopes()
    }

    pub fn allows_tactical_pause(&self) -> bool {
        self.game_mode.allows_tactical_pause()
    }

    pub fn has_pb1_lander(&self) -> bool {
        self.is_ironman() || self.pb1_lander
    }

    pub fn effective_auto_evac(&self) -> bool {
        !self.is_ironman() && self.auto_evacuate
    }

    pub fn effective_extended_bots(&self) -> bool {
        !self.is_ironman() && self.extended_bots
    }

    pub fn effective_stretchers(&self) -> bool {
        !self.is_ironman() && self.enable_stretchers
    }

    pub fn effective_bot_repairs_bots(&self) -> bool {
        !self.is_ironman() && self.bot_repairs_bots
    }

    pub fn effective_plague(&self) -> bool {
        !self.is_ironman() && self.enable_plague
    }

    pub fn effective_distress_and_rep(&self) -> bool {
        !self.is_ironman() && self.enable_distress_and_rep
    }

    pub fn effective_reputation(&self) -> bool {
        self.effective_distress_and_rep() && self.reputation_enabled
    }

    pub fn effective_huge_tier(&self) -> bool {
        !self.is_ironman() && self.enable_huge_tier
    }

    pub fn effective_picky_visitors(&self) -> bool {
        !self.is_ironman() && self.enable_picky_visitors
    }

    pub fn effective_bot_tether(&self) -> bool {
        !self.is_ironman() && self.enable_bot_tether
    }

    pub fn effective_free_savescum_rng(&self) -> bool {
        !self.is_ironman() && self.free_savescum_rng
    }

    pub fn effective_game_over(&self) -> GameOverCondition {
        if self.is_ironman() {
            GameOverCondition::LastHumanDies
        } else {
            self.game_over_cond
        }
    }

    pub fn effective_auto_pause(&self) -> bool {
        !self.is_ironman() && self.auto_pause_disasters
    }

    pub fn visitor_interval_secs(&self) -> Option<f32> {
        if self.visitor_rate_pm == 0 {
            None
        } else {
            Some((55.0 * 1000.0 / self.visitor_rate_pm as f32).clamp(10.0, 900.0))
        }
    }

    pub fn trader_interval_secs(&self) -> Option<f32> {
        if self.trader_rate_pm == 0 {
            None
        } else {
            Some((85.0 * 1000.0 / self.trader_rate_pm as f32).clamp(18.0, 1200.0))
        }
    }

    pub fn storm_interval_secs(&self) -> Option<f32> {
        if !self.storms_enabled || self.storm_rate_pm == 0 {
            None
        } else {
            Some((125.0 * 1000.0 / self.storm_rate_pm as f32).clamp(18.0, 1800.0))
        }
    }

    pub fn meteor_interval_secs(&self) -> Option<f32> {
        if self.meteor_rate_pm == 0 {
            None
        } else {
            Some((90.0 * 1000.0 / self.meteor_rate_pm as f32).clamp(10.0, 1800.0))
        }
    }

    pub fn eclipse_interval_secs(&self) -> Option<f32> {
        if self.eclipse_rate_pm == 0 {
            None
        } else {
            Some((115.0 * 1000.0 / self.eclipse_rate_pm as f32).clamp(16.0, 1800.0))
        }
    }

    pub fn intruder_probability(&self) -> f32 {
        (self.intruder_risk_pm as f32) / 1000.0
    }

    pub fn plague_probability(&self) -> f32 {
        if !self.effective_plague() {
            0.0
        } else {
            (self.plague_risk_pm as f32) / 1000.0
        }
    }

    pub fn electric_storm_chance(&self) -> f32 {
        (self.electric_storm_share_pm as f32) / 1000.0
    }

    pub fn solar_multiplier(&self) -> f32 {
        (self.solar_level_pm as f32) / 1000.0
    }

    pub fn wind_multiplier(&self) -> f32 {
        (self.wind_level_pm as f32) / 1000.0
    }

    pub fn wind_variability_amp(&self) -> f32 {
        (self.wind_variability_pm as f32) / 1000.0
    }

    pub fn raider_scaling_factor(&self) -> f32 {
        if !self.dynamic_raiders {
            0.0
        } else {
            (self.raider_scaling_pm as f32) / 1000.0
        }
    }

    pub fn harshness_factor(&self) -> f32 {
        let storm_h = if self.storms_enabled {
            self.storm_rate_pm as f32 / 1000.0
        } else {
            0.0
        };
        let meteor_h = self.meteor_rate_pm as f32 / 1000.0;
        let avg_hazard = (storm_h + meteor_h) * 0.5;
        (0.75 + 0.25 * avg_hazard).clamp(0.70, 2.25)
    }

    pub fn crafted_crate_days(&self) -> f32 {
        let base_days = if self.is_ironman() {
            5.0
        } else {
            (self.crafted_crate_days_tenths as f32) / 10.0
        };
        (base_days / self.harshness_factor()).max(0.5)
    }

    pub fn primary_crate_mult(&self) -> f32 {
        if self.is_ironman() {
            1.5
        } else {
            ((self.primary_crate_mult_tenths as f32) / 10.0).max(1.0)
        }
    }
}

pub fn fmt_pm(pm: u16) -> String {
    format!("{}.{}%", pm / 10, pm % 10)
}

pub fn fmt_tenths(v: u16, suffix: &str) -> String {
    format!("{}.{}{}", v / 10, v % 10, suffix)
}

pub fn default_bot_airlock_range() -> u8 {
    6
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecruitmentPolicy {
    pub allow_visitors: bool,
    pub max_colonists: u8,
    pub role_weights: [u8; 5],
    #[serde(default = "default_bot_airlock_range")]
    pub bot_airlock_range: u8,
}

impl Default for RecruitmentPolicy {
    fn default() -> Self {
        Self {
            allow_visitors: true,
            max_colonists: 24,
            role_weights: [2, 2, 2, 1, 1],
            bot_airlock_range: default_bot_airlock_range(),
        }
    }
}

impl RecruitmentPolicy {
    pub fn total_weight(&self) -> u32 {
        self.role_weights.iter().map(|&w| w as u32).sum()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManufactureLimits {
    pub values: [u16; 14],
}

impl ManufactureLimits {
    pub const NAMES: [&'static str; 14] = [
        "Raw Ore",
        "Metal",
        "Starch",
        "Bioplastic",
        "Vegetables",
        "Lab Meat",
        "Prepared Meals",
        "Medicinal Herbs",
        "Med Supplies",
        "Spare Parts",
        "Semiconductors",
        "Laser Pistols",
        "Med Stretchers",
        "Total Bots",
    ];
    pub const IDX_ORE: usize = 0;
    pub const IDX_METAL: usize = 1;
    pub const IDX_STARCH: usize = 2;
    pub const IDX_BIOPLASTIC: usize = 3;
    pub const IDX_VEG: usize = 4;
    pub const IDX_MEAT: usize = 5;
    pub const IDX_MEAL: usize = 6;
    pub const IDX_HERB: usize = 7;
    pub const IDX_MED: usize = 8;
    pub const IDX_SPARES: usize = 9;
    pub const IDX_SEMI: usize = 10;
    pub const IDX_GUN: usize = 11;
    pub const IDX_STRETCHER: usize = 12;
    pub const IDX_BOTS: usize = 13;

    pub fn get(&self, idx: usize) -> usize {
        self.values.get(idx).copied().unwrap_or(20) as usize
    }

    pub fn adjust(&mut self, idx: usize, delta: i16) {
        if idx < self.values.len() {
            let max_v = if idx == Self::IDX_BOTS { 40 } else { 200 };
            let next = (self.values[idx] as i32 + delta as i32).clamp(0, max_v);
            self.values[idx] = next as u16;
        }
    }
}

impl Default for ManufactureLimits {
    fn default() -> Self {
        Self {
            values: [26, 42, 22, 42, 24, 20, 32, 16, 16, 18, 18, 10, 4, 20],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum JobCategory {
    Rescue = 0,
    Combat = 1,
    Repair = 2,
    Build = 3,
    Operate = 4,
    Telescope = 5,
    Console = 6,
    Deliver = 7,
    Haul = 8,
}

impl JobCategory {
    pub const ALL: [JobCategory; 9] = [
        JobCategory::Rescue,
        JobCategory::Combat,
        JobCategory::Repair,
        JobCategory::Build,
        JobCategory::Operate,
        JobCategory::Telescope,
        JobCategory::Console,
        JobCategory::Deliver,
        JobCategory::Haul,
    ];

    pub fn short_name(self) -> &'static str {
        match self {
            JobCategory::Rescue => "Resc",
            JobCategory::Combat => "Cmbt",
            JobCategory::Repair => "Repr",
            JobCategory::Build => "Bld",
            JobCategory::Operate => "Work",
            JobCategory::Telescope => "Scpe",
            JobCategory::Console => "Cons",
            JobCategory::Deliver => "Delv",
            JobCategory::Haul => "Haul",
        }
    }
}

/// Per-role AI job priorities for Mode 3n (`ClassicCustomPrio`).
/// Roles (0..10): [Worker, Biologist, Engineer, Medic, Guard,
///                 WorkerBot, CarrierBot, ConstructorBot, DrillerBot, GuardBot]
/// Values: 0 = Off, 1 = Low, 2 = Normal, 3 = High, 4 = Top.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RolePriorities {
    pub matrix: [[u8; 9]; 10],
}

impl RolePriorities {
    pub const ROLE_NAMES: [&'static str; 10] = [
        "Worker",
        "Biologist",
        "Engineer",
        "Medic",
        "Guard",
        "Worker Bot",
        "Carrier Bot",
        "Build Bot",
        "Driller Bot",
        "Guard Bot",
    ];

    pub fn supports(role_idx: usize, job: JobCategory) -> bool {
        match role_idx {
            // Worker / Worker Bot (cannot operate PB1 Telescope Consoles)
            0 | 5 => matches!(
                job,
                JobCategory::Rescue
                    | JobCategory::Operate
                    | JobCategory::Console
                    | JobCategory::Deliver
                    | JobCategory::Haul
            ),
            // Biologist
            1 => matches!(
                job,
                JobCategory::Rescue
                    | JobCategory::Operate
                    | JobCategory::Console
                    | JobCategory::Deliver
                    | JobCategory::Haul
            ),
            // Engineer (exclusively supports Telescope Console in 2n/2i/3n!)
            2 => matches!(
                job,
                JobCategory::Rescue
                    | JobCategory::Repair
                    | JobCategory::Build
                    | JobCategory::Operate
                    | JobCategory::Telescope
                    | JobCategory::Console
                    | JobCategory::Deliver
                    | JobCategory::Haul
            ),
            // Medic
            3 => matches!(
                job,
                JobCategory::Rescue
                    | JobCategory::Operate
                    | JobCategory::Console
                    | JobCategory::Deliver
            ),
            // Guard
            4 => matches!(
                job,
                JobCategory::Rescue
                    | JobCategory::Combat
                    | JobCategory::Console
                    | JobCategory::Deliver
            ),
            // Carrier Bot
            6 => matches!(
                job,
                JobCategory::Rescue | JobCategory::Deliver | JobCategory::Haul
            ),
            // Constructor Bot
            7 => matches!(
                job,
                JobCategory::Rescue
                    | JobCategory::Repair
                    | JobCategory::Build
                    | JobCategory::Deliver
            ),
            // Driller Bot
            8 => matches!(
                job,
                JobCategory::Rescue
                    | JobCategory::Operate
                    | JobCategory::Deliver
                    | JobCategory::Haul
            ),
            // Guard Bot
            9 => matches!(job, JobCategory::Rescue | JobCategory::Combat),
            _ => false,
        }
    }

    pub fn get(&self, role_idx: usize, job: JobCategory) -> u8 {
        if role_idx < 10 && Self::supports(role_idx, job) {
            self.matrix[role_idx][job as usize]
        } else {
            0
        }
    }

    pub fn cycle(&mut self, role_idx: usize, job: JobCategory, delta: i8) {
        if role_idx < 10 && Self::supports(role_idx, job) {
            let slot = &mut self.matrix[role_idx][job as usize];
            *slot = ((*slot as i32 + delta as i32).rem_euclid(5)) as u8;
        }
    }

    pub fn ordered_jobs_for(&self, role_idx: usize) -> Vec<JobCategory> {
        let mut out: Vec<(u8, usize, JobCategory)> = JobCategory::ALL
            .iter()
            .enumerate()
            .filter_map(|(i, &j)| {
                let p = self.get(role_idx, j);
                if p > 0 {
                    Some((p, i, j))
                } else {
                    None
                }
            })
            .collect();
        out.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        out.into_iter().map(|(_, _, j)| j).collect()
    }
}

impl Default for RolePriorities {
    fn default() -> Self {
        // Order: [Rescue, Combat, Repair, Build, Operate, Telescope, Console, Deliver, Haul]
        Self {
            matrix: [
                [4, 0, 0, 0, 3, 0, 2, 3, 1], // 0: Worker
                [3, 0, 0, 0, 4, 0, 2, 2, 1], // 1: Biologist
                [3, 0, 4, 4, 3, 3, 2, 2, 1], // 2: Engineer (Scpe = 3)
                [4, 0, 0, 0, 4, 0, 2, 1, 0], // 3: Medic
                [3, 4, 0, 0, 0, 0, 3, 1, 0], // 4: Guard
                [4, 0, 0, 0, 3, 0, 2, 3, 1], // 5: Worker Bot
                [4, 0, 0, 0, 0, 0, 0, 4, 2], // 6: Carrier Bot
                [3, 0, 4, 4, 0, 0, 0, 2, 0], // 7: Constructor Bot
                [3, 0, 0, 0, 4, 0, 0, 2, 1], // 8: Driller Bot
                [2, 4, 0, 0, 0, 0, 0, 0, 0], // 9: Guard Bot
            ],
        }
    }
}

