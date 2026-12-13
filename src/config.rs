use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GameMode {
    Standard,
    ClassicStrict,
}

impl GameMode {
    pub fn name(self) -> &'static str {
        match self {
            GameMode::Standard => "Standard (Streamlined)",
            GameMode::ClassicStrict => "Classic (PB1 Strict)",
        }
    }

    pub fn short_name(self) -> &'static str {
        match self {
            GameMode::Standard => "Standard",
            GameMode::ClassicStrict => "Classic",
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            GameMode::Standard => GameMode::ClassicStrict,
            GameMode::ClassicStrict => GameMode::Standard,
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

    /// Half-extents around origin (0, 0). `None` means infinite Minecraft-style chunk streaming.
    pub fn half_bounds(self) -> Option<(i32, i32)> {
        match self {
            MapSizePreset::Small => Some((32, 24)),
            MapSizePreset::Medium => Some((48, 32)),
            MapSizePreset::Large => Some((72, 48)),
            MapSizePreset::Unlimited => None,
        }
    }

    pub fn step(self, delta: i32) -> Self {
        let all = [
            MapSizePreset::Small,
            MapSizePreset::Medium,
            MapSizePreset::Large,
            MapSizePreset::Unlimited,
        ];
        let idx = all.iter().position(|&x| x == self).unwrap_or(0) as i32;
        all[(idx + delta).rem_euclid(all.len() as i32) as usize]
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

    /// Converts weights into exact integer counts summing to `crew_total`
    /// using largest-remainder apportionment. Order: [Worker, Biologist, Engineer, Medic, Guard].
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

/// Exact starting robots per role so players can craft specific starting crews.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StarterBots {
    pub worker: u8,
    pub carrier: u8,
    pub constructor: u8,
    pub driller: u8,
}

impl Default for StarterBots {
    fn default() -> Self {
        Self {
            worker: 0,
            carrier: 1,
            constructor: 0,
            driller: 0,
        }
    }
}

impl StarterBots {
    pub fn total(&self) -> u16 {
        self.worker as u16
            + self.carrier as u16
            + self.constructor as u16
            + self.driller as u16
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

/// Full mission configuration. All percentage/rate fields are stored in tenths of a percent
/// (`1 = 0.1%`, `10 = 1.0%`, `1000 = 100.0%`, up to `4000 = 400.0%`) for fine & sub-1% tuning.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameConfig {
    pub game_mode: GameMode,
    pub ironman: bool,
    pub start_mode: StartMode,
    pub map_size: MapSizePreset,
    pub initial_crew: u8,
    pub crew_pct: CrewPercentages,
    pub starter_bots: StarterBots,
    pub resources: InitialResources,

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
    pub dynamic_raiders: bool,
    pub raider_scaling_pm: u16,
}

impl Default for GameConfig {
    fn default() -> Self {
        Self {
            game_mode: GameMode::Standard,
            ironman: false,
            start_mode: StartMode::FreshLanding,
            map_size: MapSizePreset::Medium,
            initial_crew: 8,
            crew_pct: CrewPercentages::default(),
            starter_bots: StarterBots::default(),
            resources: InitialResources::default(),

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

            reputation_enabled: true,
            dynamic_raiders: true,
            raider_scaling_pm: 1000,
        }
    }
}

impl GameConfig {
    pub fn apply_preset(&mut self, preset: PlanetPreset) {
        match preset {
            PlanetPreset::DesertWorld => {
                self.day_night_enabled = true;
                self.storms_enabled = true;
                self.storm_rate_pm = 1000;
                self.electric_storm_share_pm = 350;
                self.meteor_rate_pm = 1000;
                self.solar_level_pm = 1250;
                self.wind_level_pm = 1000;
                self.wind_variability_pm = 400;
                self.eclipse_rate_pm = 0;
                self.intruder_risk_pm = 120;
                self.plague_risk_pm = 50;
                self.raider_scaling_pm = 1000;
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
            }
            PlanetPreset::GasGiantMoon => {
                self.day_night_enabled = true;
                self.storms_enabled = false;
                self.storm_rate_pm = 0;
                self.electric_storm_share_pm = 200;
                self.meteor_rate_pm = 1850;
                self.solar_level_pm = 750;
                self.wind_level_pm = 450;
                self.wind_variability_pm = 200;
                self.eclipse_rate_pm = 1800;
                self.intruder_risk_pm = 250;
                self.plague_risk_pm = 80;
                self.raider_scaling_pm = 1200;
            }
            PlanetPreset::NightmareUltra => {
                self.game_mode = GameMode::ClassicStrict;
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
            }
            PlanetPreset::PeacefulSandbox => {
                self.game_mode = GameMode::Standard;
                self.ironman = false;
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
            }
        }
    }

    pub fn is_classic(&self) -> bool {
        self.game_mode == GameMode::ClassicStrict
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
        (self.plague_risk_pm as f32) / 1000.0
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
}

pub fn fmt_pm(pm: u16) -> String {
    format!("{}.{}%", pm / 10, pm % 10)
}

pub fn default_bot_airlock_range() -> u8 {
    6
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecruitmentPolicy {
    pub allow_visitors: bool,
    pub max_colonists: u8,
    /// Relative recruitment weights (0 = do not accept this role, 1..=5 = priority weight).
    /// Order: [Worker, Biologist, Engineer, Medic, Guard].
    pub role_weights: [u8; 5],
    /// Max distance (in tiles) idle outdoor bots may wander from the nearest Airlock.
    /// 0 = return indoors when idle.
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

