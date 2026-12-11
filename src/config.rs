use serde::{Deserialize, Serialize};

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VisitorRate {
    Disabled,
    Low,
    Normal,
    High,
}

impl VisitorRate {
    pub fn name(self) -> &'static str {
        match self {
            VisitorRate::Disabled => "Disabled",
            VisitorRate::Low => "Rare",
            VisitorRate::Normal => "Normal",
            VisitorRate::High => "Frequent",
        }
    }

    /// Average seconds between shuttle arrivals when a Landing Pad is operational.
    pub fn interval_secs(self) -> Option<f32> {
        match self {
            VisitorRate::Disabled => None,
            VisitorRate::Low => Some(95.0),
            VisitorRate::Normal => Some(55.0),
            VisitorRate::High => Some(30.0),
        }
    }

    pub fn step(self, delta: i32) -> Self {
        let all = [
            VisitorRate::Disabled,
            VisitorRate::Low,
            VisitorRate::Normal,
            VisitorRate::High,
        ];
        let idx = all.iter().position(|&x| x == self).unwrap_or(2) as i32;
        all[(idx + delta).rem_euclid(all.len() as i32) as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IntruderRisk {
    Disabled,
    Low,
    Medium,
    High,
}

impl IntruderRisk {
    pub fn name(self) -> &'static str {
        match self {
            IntruderRisk::Disabled => "Disabled",
            IntruderRisk::Low => "Low (12%)",
            IntruderRisk::Medium => "Medium (25%)",
            IntruderRisk::High => "High (42%)",
        }
    }

    pub fn probability(self) -> f32 {
        match self {
            IntruderRisk::Disabled => 0.0,
            IntruderRisk::Low => 0.12,
            IntruderRisk::Medium => 0.25,
            IntruderRisk::High => 0.42,
        }
    }

    pub fn step(self, delta: i32) -> Self {
        let all = [
            IntruderRisk::Disabled,
            IntruderRisk::Low,
            IntruderRisk::Medium,
            IntruderRisk::High,
        ];
        let idx = all.iter().position(|&x| x == self).unwrap_or(1) as i32;
        all[(idx + delta).rem_euclid(all.len() as i32) as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DangerLevel {
    Safe,
    Low,
    Medium,
    High,
    Extreme,
}

impl DangerLevel {
    pub fn name(self) -> &'static str {
        match self {
            DangerLevel::Safe => "Safe (None)",
            DangerLevel::Low => "Low",
            DangerLevel::Medium => "Medium",
            DangerLevel::High => "High",
            DangerLevel::Extreme => "Extreme",
        }
    }

    /// Average seconds between storms (if storms are enabled).
    pub fn storm_interval_secs(self) -> Option<f32> {
        match self {
            DangerLevel::Safe => None,
            DangerLevel::Low => Some(190.0),
            DangerLevel::Medium => Some(125.0),
            DangerLevel::High => Some(82.0),
            DangerLevel::Extreme => Some(55.0),
        }
    }

    /// Average seconds between meteor events.
    pub fn meteor_interval_secs(self) -> Option<f32> {
        match self {
            DangerLevel::Safe => None,
            DangerLevel::Low => Some(150.0),
            DangerLevel::Medium => Some(90.0),
            DangerLevel::High => Some(55.0),
            DangerLevel::Extreme => Some(34.0),
        }
    }

    /// Chance that a storm is an Electric Storm (with Lightning) vs a Dust Storm.
    pub fn electric_storm_chance(self) -> f32 {
        match self {
            DangerLevel::Safe => 0.0,
            DangerLevel::Low => 0.30,
            DangerLevel::Medium => 0.42,
            DangerLevel::High => 0.55,
            DangerLevel::Extreme => 0.65,
        }
    }

    pub fn step(self, delta: i32) -> Self {
        let all = [
            DangerLevel::Safe,
            DangerLevel::Low,
            DangerLevel::Medium,
            DangerLevel::High,
            DangerLevel::Extreme,
        ];
        let idx = all.iter().position(|&x| x == self).unwrap_or(2) as i32;
        all[(idx + delta).rem_euclid(all.len() as i32) as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VariabilityLevel {
    Steady,
    Moderate,
    Gusty,
    Wild,
}

impl VariabilityLevel {
    pub fn name(self) -> &'static str {
        match self {
            VariabilityLevel::Steady => "Steady (±15%)",
            VariabilityLevel::Moderate => "Moderate (±40%)",
            VariabilityLevel::Gusty => "Gusty (±65%)",
            VariabilityLevel::Wild => "Wild (±90%)",
        }
    }

    pub fn amplitude(self) -> f32 {
        match self {
            VariabilityLevel::Steady => 0.15,
            VariabilityLevel::Moderate => 0.40,
            VariabilityLevel::Gusty => 0.65,
            VariabilityLevel::Wild => 0.90,
        }
    }

    pub fn step(self, delta: i32) -> Self {
        let all = [
            VariabilityLevel::Steady,
            VariabilityLevel::Moderate,
            VariabilityLevel::Gusty,
            VariabilityLevel::Wild,
        ];
        let idx = all.iter().position(|&x| x == self).unwrap_or(1) as i32;
        all[(idx + delta).rem_euclid(all.len() as i32) as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EclipseLevel {
    None,
    Rare,
    Moderate,
    Frequent,
}

impl EclipseLevel {
    pub fn name(self) -> &'static str {
        match self {
            EclipseLevel::None => "None",
            EclipseLevel::Rare => "Rare",
            EclipseLevel::Moderate => "Moderate (Moon)",
            EclipseLevel::Frequent => "Frequent (Dark Moon)",
        }
    }

    /// Average seconds between gas-giant eclipses.
    pub fn interval_secs(self) -> Option<f32> {
        match self {
            EclipseLevel::None => None,
            EclipseLevel::Rare => Some(210.0),
            EclipseLevel::Moderate => Some(115.0),
            EclipseLevel::Frequent => Some(65.0),
        }
    }

    pub fn step(self, delta: i32) -> Self {
        let all = [
            EclipseLevel::None,
            EclipseLevel::Rare,
            EclipseLevel::Moderate,
            EclipseLevel::Frequent,
        ];
        let idx = all.iter().position(|&x| x == self).unwrap_or(0) as i32;
        all[(idx + delta).rem_euclid(all.len() as i32) as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrewPercentages {
    pub worker: u8,
    pub biologist: u8,
    pub engineer: u8,
    pub medic: u8,
    pub guard: u8,
}

impl Default for CrewPercentages {
    fn default() -> Self {
        Self {
            worker: 25,
            biologist: 25,
            engineer: 25,
            medic: 15,
            guard: 10,
        }
    }
}

impl CrewPercentages {
    pub fn total(&self) -> u16 {
        self.worker as u16
            + self.biologist as u16
            + self.engineer as u16
            + self.medic as u16
            + self.guard as u16
    }

    /// Converts percentage weights into exact integer counts summing to `crew_total`
    /// using largest-remainder apportionment. Order: [Worker, Biologist, Engineer, Medic, Guard].
    pub fn compute_counts(&self, crew_total: u8) -> [u8; 5] {
        let weights = [
            self.worker as f32,
            self.biologist as f32,
            self.engineer as f32,
            self.medic as f32,
            self.guard as f32,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InitialResources {
    pub metal: u8,
    pub bioplastic: u8,
    pub meals: u8,
    pub spares: u8,
    pub med_supplies: u8,
    pub semiconductors: u8,
}

impl Default for InitialResources {
    fn default() -> Self {
        Self {
            metal: 16,
            bioplastic: 14,
            meals: 8,
            spares: 3,
            med_supplies: 2,
            semiconductors: 2,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlanetPreset {
    DesertWorld,
    StormWorld,
    GasGiantMoon,
    PeacefulSandbox,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameConfig {
    pub start_mode: StartMode,
    pub map_size: MapSizePreset,
    pub initial_crew: u8,
    pub starter_bots: u8,
    pub crew_pct: CrewPercentages,
    pub resources: InitialResources,
    pub visitor_rate: VisitorRate,
    pub intruder_risk: IntruderRisk,
    pub danger_level: DangerLevel,
    pub day_night_enabled: bool,
    pub storms_enabled: bool,
    pub solar_level: u8,
    pub wind_level: u8,
    pub wind_variability: VariabilityLevel,
    pub eclipse_level: EclipseLevel,
}

impl Default for GameConfig {
    fn default() -> Self {
        Self {
            start_mode: StartMode::FreshLanding,
            map_size: MapSizePreset::Medium,
            initial_crew: 8,
            starter_bots: 1,
            crew_pct: CrewPercentages::default(),
            resources: InitialResources::default(),
            visitor_rate: VisitorRate::Normal,
            intruder_risk: IntruderRisk::Low,
            danger_level: DangerLevel::Medium,
            day_night_enabled: true,
            storms_enabled: true,
            solar_level: 100,
            wind_level: 100,
            wind_variability: VariabilityLevel::Moderate,
            eclipse_level: EclipseLevel::None,
        }
    }
}

impl GameConfig {
    pub fn apply_preset(&mut self, preset: PlanetPreset) {
        match preset {
            PlanetPreset::DesertWorld => {
                self.danger_level = DangerLevel::Medium;
                self.day_night_enabled = true;
                self.storms_enabled = true;
                self.solar_level = 125;
                self.wind_level = 100;
                self.wind_variability = VariabilityLevel::Moderate;
                self.eclipse_level = EclipseLevel::None;
                self.intruder_risk = IntruderRisk::Low;
            }
            PlanetPreset::StormWorld => {
                self.danger_level = DangerLevel::High;
                self.day_night_enabled = true;
                self.storms_enabled = true;
                self.solar_level = 50;
                self.wind_level = 175;
                self.wind_variability = VariabilityLevel::Wild;
                self.eclipse_level = EclipseLevel::Rare;
                self.intruder_risk = IntruderRisk::Medium;
            }
            PlanetPreset::GasGiantMoon => {
                self.danger_level = DangerLevel::High;
                self.day_night_enabled = true;
                self.storms_enabled = false;
                self.solar_level = 75;
                self.wind_level = 50;
                self.wind_variability = VariabilityLevel::Steady;
                self.eclipse_level = EclipseLevel::Frequent;
                self.intruder_risk = IntruderRisk::Medium;
            }
            PlanetPreset::PeacefulSandbox => {
                self.danger_level = DangerLevel::Safe;
                self.day_night_enabled = false;
                self.storms_enabled = false;
                self.solar_level = 100;
                self.wind_level = 100;
                self.wind_variability = VariabilityLevel::Steady;
                self.eclipse_level = EclipseLevel::None;
                self.intruder_risk = IntruderRisk::Disabled;
            }
        }
    }

    pub fn solar_multiplier(&self) -> f32 {
        (self.solar_level as f32) / 100.0
    }

    pub fn wind_multiplier(&self) -> f32 {
        (self.wind_level as f32) / 100.0
    }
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

