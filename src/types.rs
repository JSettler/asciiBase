use std::collections::HashMap;
use std::f32::consts::TAU;

use serde::{Deserialize, Serialize};

use crate::config::{GameConfig, MapSizePreset, PlanetPreset, RecruitmentPolicy};
use crate::sound::Sfx;

pub const CHUNK_SIZE: i32 = 16;
pub const LINK_RADIUS: f32 = 11.0;
pub const BASE_TILE_PX: f32 = 20.0;
pub const MIN_ZOOM: f32 = 0.50;
pub const MAX_ZOOM: f32 = 2.60;
pub const DAY_LENGTH_SECS: f32 = 120.0;
pub const PRIMARY_CRATE_DURABILITY: f32 = 14_400.0;
pub const CRAFTED_CRATE_DURABILITY: f32 = 220.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Color {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub const fn to_u32(self) -> u32 {
        ((self.r as u32) << 16) | ((self.g as u32) << 8) | (self.b as u32)
    }

    pub fn blend(self, other: Color, t: f32) -> Color {
        let t = t.clamp(0.0, 1.0);
        let inv = 1.0 - t;
        Color {
            r: (self.r as f32 * inv + other.r as f32 * t).round() as u8,
            g: (self.g as f32 * inv + other.g as f32 * t).round() as u8,
            b: (self.b as f32 * inv + other.b as f32 * t).round() as u8,
        }
    }

    pub fn dim(self, factor: f32) -> Color {
        let f = factor.clamp(0.0, 2.0);
        Color {
            r: ((self.r as f32 * f).min(255.0)) as u8,
            g: ((self.g as f32 * f).min(255.0)) as u8,
            b: ((self.b as f32 * f).min(255.0)) as u8,
        }
    }
}

pub mod pal {
    use super::Color;

    pub const BG_VOID: Color = Color::rgb(10, 12, 16);
    pub const UI_BG: Color = Color::rgb(20, 24, 32);
    pub const UI_PANEL: Color = Color::rgb(26, 31, 42);
    pub const UI_BORDER: Color = Color::rgb(62, 76, 98);
    pub const UI_HOVER: Color = Color::rgb(44, 56, 76);
    pub const UI_ACTIVE: Color = Color::rgb(46, 96, 128);
    pub const UI_TEXT: Color = Color::rgb(220, 228, 238);
    pub const UI_MUTED: Color = Color::rgb(138, 152, 172);
    pub const UI_ACCENT: Color = Color::rgb(96, 206, 246);

    pub const GOOD: Color = Color::rgb(96, 224, 132);
    pub const WARN: Color = Color::rgb(244, 194, 72);
    pub const DANGER: Color = Color::rgb(240, 88, 88);

    pub const SOIL_BG: Color = Color::rgb(54, 34, 24);
    pub const SOIL_FG: Color = Color::rgb(96, 62, 42);
    pub const ROUGH_BG: Color = Color::rgb(62, 39, 27);
    pub const ROUGH_FG: Color = Color::rgb(126, 82, 54);
    pub const MOUNTAIN_BG: Color = Color::rgb(40, 32, 30);
    pub const MOUNTAIN_FG: Color = Color::rgb(122, 102, 92);
    pub const ORE_BG: Color = Color::rgb(52, 38, 30);
    pub const ORE_FG: Color = Color::rgb(232, 168, 78);

    pub const FLOOR_INT: Color = Color::rgb(30, 38, 48);
    pub const FLOOR_UNPRESS: Color = Color::rgb(48, 28, 30);
    pub const FLOOR_EXT: Color = Color::rgb(38, 42, 48);
    pub const WALL_BUILT: Color = Color::rgb(168, 186, 204);
    pub const WALL_UNPOWERED: Color = Color::rgb(110, 114, 124);
    pub const BLUEPRINT: Color = Color::rgb(74, 156, 214);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Pos {
    pub x: i32,
    pub y: i32,
}

impl Pos {
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }

    pub fn manhattan(self, other: Pos) -> i32 {
        (self.x - other.x).abs() + (self.y - other.y).abs()
    }

    pub fn neighbors4(self) -> [Pos; 4] {
        [
            Pos::new(self.x + 1, self.y),
            Pos::new(self.x - 1, self.y),
            Pos::new(self.x, self.y + 1),
            Pos::new(self.x, self.y - 1),
        ]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Terrain {
    Flat,
    Rough,
    Mountain,
    OreVein,
}

impl Terrain {
    pub fn is_walkable(self) -> bool {
        !matches!(self, Terrain::Mountain)
    }

    pub fn is_buildable(self) -> bool {
        matches!(self, Terrain::Flat | Terrain::Rough)
    }

    pub fn name(self) -> &'static str {
        match self {
            Terrain::Flat => "Red Regolith",
            Terrain::Rough => "Rocky Ground",
            Terrain::Mountain => "Basalt Ridge",
            Terrain::OreVein => "Surface Ore Vein",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Terrain::Flat => "Flat planetary soil. Suitable for any structure.",
            Terrain::Rough => "Pebbled regolith. Suitable for construction.",
            Terrain::Mountain => "Impassable rock formation.",
            Terrain::OreVein => "Rich metal deposits. Place a Mine here to extract Ore.",
        }
    }

    pub fn glyph(self, x: i32, y: i32) -> char {
        let h = ((x as u32).wrapping_mul(374761393) ^ (y as u32).wrapping_mul(668265263)) % 17;
        match self {
            Terrain::Flat => match h {
                0..=2 => '·',
                3 => '.',
                _ => ' ',
            },
            Terrain::Rough => match h {
                0..=3 => ',',
                4..=6 => '·',
                7 => '`',
                _ => '.',
            },
            Terrain::Mountain => match h % 3 {
                0 => '▲',
                1 => '▓',
                _ => '▒',
            },
            Terrain::OreVein => match h % 2 {
                0 => '♦',
                _ => '*',
            },
        }
    }

    pub fn colors(self) -> (Color, Color) {
        match self {
            Terrain::Flat => (pal::SOIL_FG, pal::SOIL_BG),
            Terrain::Rough => (pal::ROUGH_FG, pal::ROUGH_BG),
            Terrain::Mountain => (pal::MOUNTAIN_FG, pal::MOUNTAIN_BG),
            Terrain::OreVein => (pal::ORE_FG, pal::ORE_BG),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ResourceKind {
    Metal = 0,
    Bioplastic = 1,
    Ore = 2,
    Starch = 3,
    Vegetables = 4,
    LabMeat = 5,
    Meal = 6,
    MedicinalPlant = 7,
    MedicalSupplies = 8,
    Spares = 9,
    Semiconductors = 10,
    Gun = 11,
    Credit = 12,
}

impl ResourceKind {
    pub const ALL: [ResourceKind; 13] = [
        ResourceKind::Metal,
        ResourceKind::Bioplastic,
        ResourceKind::Ore,
        ResourceKind::Starch,
        ResourceKind::Vegetables,
        ResourceKind::LabMeat,
        ResourceKind::Meal,
        ResourceKind::MedicinalPlant,
        ResourceKind::MedicalSupplies,
        ResourceKind::Spares,
        ResourceKind::Semiconductors,
        ResourceKind::Gun,
        ResourceKind::Credit,
    ];

    pub const TRADEABLE: [ResourceKind; 12] = [
        ResourceKind::Metal,
        ResourceKind::Bioplastic,
        ResourceKind::Ore,
        ResourceKind::Starch,
        ResourceKind::Vegetables,
        ResourceKind::LabMeat,
        ResourceKind::Meal,
        ResourceKind::MedicinalPlant,
        ResourceKind::MedicalSupplies,
        ResourceKind::Spares,
        ResourceKind::Semiconductors,
        ResourceKind::Gun,
    ];

    pub fn idx(self) -> usize {
        self as usize
    }

    pub fn name(self) -> &'static str {
        match self {
            ResourceKind::Metal => "Metal",
            ResourceKind::Bioplastic => "Bioplastic",
            ResourceKind::Ore => "Raw Ore",
            ResourceKind::Starch => "Starch",
            ResourceKind::Vegetables => "Vegetables",
            ResourceKind::LabMeat => "Lab Meat",
            ResourceKind::Meal => "Prepared Meal",
            ResourceKind::MedicinalPlant => "Medicinal Herb",
            ResourceKind::MedicalSupplies => "Medical Supplies",
            ResourceKind::Spares => "Spare Parts",
            ResourceKind::Semiconductors => "Semiconductors",
            ResourceKind::Gun => "Laser Pistol",
            ResourceKind::Credit => "GalCred (¢1)",
        }
    }

    pub fn short_name(self) -> &'static str {
        match self {
            ResourceKind::Metal => "Met",
            ResourceKind::Bioplastic => "Bio",
            ResourceKind::Ore => "Ore",
            ResourceKind::Starch => "Str",
            ResourceKind::Vegetables => "Veg",
            ResourceKind::LabMeat => "Meat",
            ResourceKind::Meal => "Meal",
            ResourceKind::MedicinalPlant => "Herb",
            ResourceKind::MedicalSupplies => "Med",
            ResourceKind::Spares => "Spr",
            ResourceKind::Semiconductors => "Semi",
            ResourceKind::Gun => "Gun",
            ResourceKind::Credit => "GC",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            ResourceKind::Metal => "Refined structural alloy used in most construction.",
            ResourceKind::Bioplastic => "Synthetic polymer used for domes, gear, and components.",
            ResourceKind::Ore => "Unrefined ore extracted at a Mine. Smelt into Metal.",
            ResourceKind::Starch => "Plant starch grown in Bio-Domes. Refine into Bioplastic.",
            ResourceKind::Vegetables => "Fresh crops. Processed into Meals at a Meal Maker.",
            ResourceKind::LabMeat => "Cultured protein. Processed into nutritious Meals.",
            ResourceKind::Meal => "Ready-to-eat colonist ration.",
            ResourceKind::MedicinalPlant => "Medicinal flora. Crafted into Medical Supplies in a Lab.",
            ResourceKind::MedicalSupplies => "Used by Medics in Sick Bay to heal & cure Space Plague.",
            ResourceKind::Spares => "Used by Engineers to repair worn-down structures & distress ships.",
            ResourceKind::Semiconductors => "High-tech electronics for Bots, Lasers, and Telescopes.",
            ResourceKind::Gun => "Stored in an Armory. Guards equip Guns to stop armed intruders.",
            ResourceKind::Credit => "Physical ¢1 GalCred chip. Barter with Traders for cargo & Patents.",
        }
    }

    pub fn base_value(self) -> u16 {
        match self {
            ResourceKind::Ore => 3,
            ResourceKind::Starch => 3,
            ResourceKind::Vegetables => 4,
            ResourceKind::LabMeat => 5,
            ResourceKind::MedicinalPlant => 5,
            ResourceKind::Meal => 6,
            ResourceKind::Metal => 7,
            ResourceKind::Bioplastic => 7,
            ResourceKind::MedicalSupplies => 12,
            ResourceKind::Spares => 14,
            ResourceKind::Semiconductors => 18,
            ResourceKind::Gun => 22,
            ResourceKind::Credit => 1,
        }
    }

    pub fn glyph(self) -> char {
        match self {
            ResourceKind::Metal => '▪',
            ResourceKind::Bioplastic => '▫',
            ResourceKind::Ore => '♦',
            ResourceKind::Starch => '%',
            ResourceKind::Vegetables => '♣',
            ResourceKind::LabMeat => '♥',
            ResourceKind::Meal => '≡',
            ResourceKind::MedicinalPlant => '¥',
            ResourceKind::MedicalSupplies => '+',
            ResourceKind::Spares => '☼',
            ResourceKind::Semiconductors => '◈',
            ResourceKind::Gun => '⌐',
            ResourceKind::Credit => '¢',
        }
    }

    pub fn color(self) -> Color {
        match self {
            ResourceKind::Metal => Color::rgb(196, 208, 220),
            ResourceKind::Bioplastic => Color::rgb(126, 232, 232),
            ResourceKind::Ore => Color::rgb(214, 146, 74),
            ResourceKind::Starch => Color::rgb(224, 204, 128),
            ResourceKind::Vegetables => Color::rgb(104, 224, 112),
            ResourceKind::LabMeat => Color::rgb(236, 138, 138),
            ResourceKind::Meal => Color::rgb(248, 214, 96),
            ResourceKind::MedicinalPlant => Color::rgb(82, 218, 186),
            ResourceKind::MedicalSupplies => Color::rgb(252, 108, 108),
            ResourceKind::Spares => Color::rgb(242, 178, 72),
            ResourceKind::Semiconductors => Color::rgb(112, 174, 255),
            ResourceKind::Gun => Color::rgb(244, 152, 92),
            ResourceKind::Credit => Color::rgb(248, 216, 82),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ItemEntity {
    pub id: u32,
    pub kind: ResourceKind,
    pub pos: Pos,
    pub reserved_by: Option<u32>,
    pub carried_by: Option<u32>,
    pub is_primary: bool,
    pub durability: f32,
    pub max_durability: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BuildingTier {
    Small,
    Medium,
    Large,
    Huge,
}

impl BuildingTier {
    pub const ALL: [BuildingTier; 4] = [
        BuildingTier::Small,
        BuildingTier::Medium,
        BuildingTier::Large,
        BuildingTier::Huge,
    ];

    pub fn name(self) -> &'static str {
        match self {
            BuildingTier::Small => "Small",
            BuildingTier::Medium => "Medium",
            BuildingTier::Large => "Large",
            BuildingTier::Huge => "Huge",
        }
    }

    pub fn short_code(self) -> &'static str {
        match self {
            BuildingTier::Small => "S",
            BuildingTier::Medium => "M",
            BuildingTier::Large => "L",
            BuildingTier::Huge => "H",
        }
    }

    pub fn size_bonus(self) -> i32 {
        match self {
            BuildingTier::Small => 0,
            BuildingTier::Medium => 1,
            BuildingTier::Large => 2,
            BuildingTier::Huge => 3,
        }
    }

    pub fn output_mult(self) -> f32 {
        match self {
            BuildingTier::Small => 1.0,
            BuildingTier::Medium => 1.85,
            BuildingTier::Large => 3.10,
            BuildingTier::Huge => 4.80,
        }
    }

    pub fn upkeep_mult(self) -> f32 {
        match self {
            BuildingTier::Small => 1.0,
            BuildingTier::Medium => 1.55,
            BuildingTier::Large => 2.35,
            BuildingTier::Huge => 3.30,
        }
    }

    pub fn cost_mult(self) -> f32 {
        match self {
            BuildingTier::Small => 1.0,
            BuildingTier::Medium => 1.75,
            BuildingTier::Large => 2.75,
            BuildingTier::Huge => 4.00,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PatentKind {
    MediumPower,
    LargePower,
    HugePower,
    MediumLifeSupport,
    LargeLifeSupport,
    HugeLifeSupport,
    MediumDomes,
    LargeDomes,
    HugeDomes,
}

impl PatentKind {
    pub const ALL: [PatentKind; 9] = [
        PatentKind::MediumPower,
        PatentKind::LargePower,
        PatentKind::HugePower,
        PatentKind::MediumLifeSupport,
        PatentKind::LargeLifeSupport,
        PatentKind::HugeLifeSupport,
        PatentKind::MediumDomes,
        PatentKind::LargeDomes,
        PatentKind::HugeDomes,
    ];

    pub fn name(self) -> &'static str {
        match self {
            PatentKind::MediumPower => "Medium Power Patent",
            PatentKind::LargePower => "Large Power Patent",
            PatentKind::HugePower => "Huge Power Patent",
            PatentKind::MediumLifeSupport => "Medium Life-Support Patent",
            PatentKind::LargeLifeSupport => "Large Life-Support Patent",
            PatentKind::HugeLifeSupport => "Huge Life-Support Patent",
            PatentKind::MediumDomes => "Medium Domes Patent",
            PatentKind::LargeDomes => "Large Domes Patent",
            PatentKind::HugeDomes => "Huge Domes Patent",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            PatentKind::MediumPower => "Unlocks Medium Solar Panels, Wind Turbines & Power Collectors.",
            PatentKind::LargePower => "Unlocks Large Solar Panels, Wind Turbines & Power Collectors.",
            PatentKind::HugePower => "Unlocks Huge Giga Solar Arrays, Goliath Turbines & Mega Batteries.",
            PatentKind::MediumLifeSupport => "Unlocks Medium Water Extractors, O2 Generators, Storage & Bio-Domes.",
            PatentKind::LargeLifeSupport => "Unlocks Large Water Extractors, O2 Generators, Storage & Bio-Domes.",
            PatentKind::HugeLifeSupport => "Unlocks Huge Water Extractors, O2 Generators, Storage & Farm Domes.",
            PatentKind::MediumDomes => "Unlocks Medium Canteens, Dorms, Factories, Labs, Sick Bays & Control Centers.",
            PatentKind::LargeDomes => "Unlocks Large Canteens, Dorms, Factories, Labs, Sick Bays & Control Centers.",
            PatentKind::HugeDomes => "Unlocks Huge Canteens, Dorms, Factories, Labs, Sick Bays & Control Centers.",
        }
    }

    pub fn base_price(self) -> u16 {
        match self {
            PatentKind::MediumPower | PatentKind::MediumLifeSupport => 35,
            PatentKind::MediumDomes => 40,
            PatentKind::LargePower | PatentKind::LargeLifeSupport => 75,
            PatentKind::LargeDomes => 85,
            PatentKind::HugePower | PatentKind::HugeLifeSupport => 140,
            PatentKind::HugeDomes => 155,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BuildCategory {
    Exterior,
    Structures,
    Production,
    Living,
}

impl BuildCategory {
    pub const ALL: [BuildCategory; 4] = [
        BuildCategory::Exterior,
        BuildCategory::Structures,
        BuildCategory::Production,
        BuildCategory::Living,
    ];

    pub fn name(self) -> &'static str {
        match self {
            BuildCategory::Exterior => "Exterior",
            BuildCategory::Structures => "Core",
            BuildCategory::Production => "Industry",
            BuildCategory::Living => "Living",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BuildingKind {
    // Exterior
    PowerCable,
    SolarPanel,
    WindTurbine,
    LightningRod,
    WaterExtractor,
    PowerCollector,
    Mine,
    LandingPad,
    LargeLandingPad,
    Telescope,
    Laser,
    // Starter Lander (non-buildable)
    ColonyShip,
    // Core structures
    Airlock,
    Corridor,
    OxygenGenerator,
    Storage,
    ControlCenter,
    // Industry
    BioDome,
    ProcessingPlant,
    Factory,
    Lab,
    RoboticsFacility,
    // Living
    Canteen,
    Dormitory,
    SickBay,
    MultiDome,
}

impl BuildingKind {
    pub const BUILDABLE: [BuildingKind; 25] = [
        BuildingKind::PowerCable,
        BuildingKind::SolarPanel,
        BuildingKind::WindTurbine,
        BuildingKind::LightningRod,
        BuildingKind::WaterExtractor,
        BuildingKind::PowerCollector,
        BuildingKind::Mine,
        BuildingKind::LandingPad,
        BuildingKind::LargeLandingPad,
        BuildingKind::Telescope,
        BuildingKind::Laser,
        BuildingKind::Airlock,
        BuildingKind::Corridor,
        BuildingKind::OxygenGenerator,
        BuildingKind::Storage,
        BuildingKind::ControlCenter,
        BuildingKind::BioDome,
        BuildingKind::ProcessingPlant,
        BuildingKind::Factory,
        BuildingKind::Lab,
        BuildingKind::RoboticsFacility,
        BuildingKind::Canteen,
        BuildingKind::Dormitory,
        BuildingKind::SickBay,
        BuildingKind::MultiDome,
    ];

    pub fn category(self) -> BuildCategory {
        match self {
            BuildingKind::PowerCable
            | BuildingKind::SolarPanel
            | BuildingKind::WindTurbine
            | BuildingKind::LightningRod
            | BuildingKind::WaterExtractor
            | BuildingKind::PowerCollector
            | BuildingKind::Mine
            | BuildingKind::LandingPad
            | BuildingKind::LargeLandingPad
            | BuildingKind::Telescope
            | BuildingKind::Laser
            | BuildingKind::ColonyShip => BuildCategory::Exterior,

            BuildingKind::Airlock
            | BuildingKind::Corridor
            | BuildingKind::OxygenGenerator
            | BuildingKind::Storage
            | BuildingKind::ControlCenter => BuildCategory::Structures,

            BuildingKind::BioDome
            | BuildingKind::ProcessingPlant
            | BuildingKind::Factory
            | BuildingKind::Lab
            | BuildingKind::RoboticsFacility => BuildCategory::Production,

            BuildingKind::Canteen
            | BuildingKind::Dormitory
            | BuildingKind::SickBay
            | BuildingKind::MultiDome => BuildCategory::Living,
        }
    }

    pub fn is_scalable(self) -> bool {
        !matches!(
            self,
            BuildingKind::PowerCable
                | BuildingKind::Airlock
                | BuildingKind::Corridor
                | BuildingKind::Mine
                | BuildingKind::LandingPad
                | BuildingKind::LargeLandingPad
                | BuildingKind::LightningRod
                | BuildingKind::Telescope
                | BuildingKind::Laser
                | BuildingKind::ColonyShip
        )
    }

    pub fn required_patent(self, tier: BuildingTier) -> Option<PatentKind> {
        if tier == BuildingTier::Small || !self.is_scalable() {
            return None;
        }
        match self {
            BuildingKind::SolarPanel
            | BuildingKind::WindTurbine
            | BuildingKind::PowerCollector => Some(match tier {
                BuildingTier::Medium => PatentKind::MediumPower,
                BuildingTier::Large => PatentKind::LargePower,
                BuildingTier::Huge => PatentKind::HugePower,
                BuildingTier::Small => unreachable!(),
            }),
            BuildingKind::WaterExtractor
            | BuildingKind::OxygenGenerator
            | BuildingKind::Storage
            | BuildingKind::BioDome => Some(match tier {
                BuildingTier::Medium => PatentKind::MediumLifeSupport,
                BuildingTier::Large => PatentKind::LargeLifeSupport,
                BuildingTier::Huge => PatentKind::HugeLifeSupport,
                BuildingTier::Small => unreachable!(),
            }),
            _ => Some(match tier {
                BuildingTier::Medium => PatentKind::MediumDomes,
                BuildingTier::Large => PatentKind::LargeDomes,
                BuildingTier::Huge => PatentKind::HugeDomes,
                BuildingTier::Small => unreachable!(),
            }),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            BuildingKind::PowerCable => "Connector Cable",
            BuildingKind::SolarPanel => "Solar Panel",
            BuildingKind::WindTurbine => "Wind Turbine",
            BuildingKind::LightningRod => "Lightning Rod",
            BuildingKind::WaterExtractor => "Water Extractor",
            BuildingKind::PowerCollector => "Power Collector",
            BuildingKind::Mine => "Ore Mine",
            BuildingKind::LandingPad => "Small Landing Pad",
            BuildingKind::LargeLandingPad => "Large Landing Pad",
            BuildingKind::Telescope => "Telescope",
            BuildingKind::Laser => "Anti-Meteor Laser",
            BuildingKind::ColonyShip => "Colony Lander",
            BuildingKind::Airlock => "Airlock",
            BuildingKind::Corridor => "Pressurized Corridor",
            BuildingKind::OxygenGenerator => "Oxygen Generator",
            BuildingKind::Storage => "Storage Dome",
            BuildingKind::ControlCenter => "Control Center",
            BuildingKind::BioDome => "Bio-Dome",
            BuildingKind::ProcessingPlant => "Processing Plant",
            BuildingKind::Factory => "Factory",
            BuildingKind::Lab => "Bio-Lab",
            BuildingKind::RoboticsFacility => "Robotics Facility",
            BuildingKind::Canteen => "Canteen",
            BuildingKind::Dormitory => "Dormitory",
            BuildingKind::SickBay => "Sick Bay",
            BuildingKind::MultiDome => "Multi-Dome",
        }
    }

    pub fn tiered_name(self, tier: BuildingTier) -> String {
        if self.is_scalable() && tier != BuildingTier::Small {
            format!("{} {}", tier.name(), self.name())
        } else {
            self.name().to_string()
        }
    }

    pub fn short_name(self) -> &'static str {
        match self {
            BuildingKind::PowerCable => "Cable",
            BuildingKind::SolarPanel => "Solar",
            BuildingKind::WindTurbine => "Wind",
            BuildingKind::LightningRod => "BoltRod",
            BuildingKind::WaterExtractor => "Water",
            BuildingKind::PowerCollector => "Battery",
            BuildingKind::Mine => "Mine",
            BuildingKind::LandingPad => "Pad(S)",
            BuildingKind::LargeLandingPad => "Pad(L)",
            BuildingKind::Telescope => "Scope",
            BuildingKind::Laser => "Laser",
            BuildingKind::ColonyShip => "Lander",
            BuildingKind::Airlock => "Airlock",
            BuildingKind::Corridor => "Tunnel",
            BuildingKind::OxygenGenerator => "O2 Gen",
            BuildingKind::Storage => "Storage",
            BuildingKind::ControlCenter => "Control",
            BuildingKind::BioDome => "BioDome",
            BuildingKind::ProcessingPlant => "Process",
            BuildingKind::Factory => "Factory",
            BuildingKind::Lab => "Lab",
            BuildingKind::RoboticsFacility => "Robots",
            BuildingKind::Canteen => "Canteen",
            BuildingKind::Dormitory => "Dorm",
            BuildingKind::SickBay => "SickBay",
            BuildingKind::MultiDome => "Multi",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            BuildingKind::PowerCable => "External Power & Water conduit (required in Classic Mode; cannot build structures over cables).",
            BuildingKind::SolarPanel => "Generates Power in daylight (drops 50-70% in dust storms & 0 at night/eclipse).",
            BuildingKind::WindTurbine => "Variable wind turbine (surges dramatically during heavy storms).",
            BuildingKind::LightningRod => "Shields radius 14 from lightning & converts bolts into +140 stored Power.",
            BuildingKind::WaterExtractor => "Extracts Water from subsurface ice.",
            BuildingKind::PowerCollector => "Stores Power for nights, eclipses, and lightning capture.",
            BuildingKind::Mine => "Place over an Ore Vein. Workers & Bots extract Raw Ore.",
            BuildingKind::LandingPad => "Small landing pad for colonist, tourist & small trader shuttles (needs powered Airlock).",
            BuildingKind::LargeLandingPad => "Large pad for heavy Merchant Freighters, big Distress vessels & large colonist ships.",
            BuildingKind::Telescope => "Scans the sky for incoming meteors. Pair with a Telescope Console & Laser.",
            BuildingKind::Laser => "Shoots down detected meteors before impact.",
            BuildingKind::ColonyShip => "Pressurized landing shelter. Salvage later for durable Primary crates.",
            BuildingKind::Airlock => "Pressurized entry/exit. Enforces human priority over bots during disasters.",
            BuildingKind::Corridor => "1x1 pressurized tunnel linking domes and airlocks.",
            BuildingKind::OxygenGenerator => "Pressurizes connected domes with breathable Oxygen.",
            BuildingKind::Storage => "Indoor warehouse halting decay on Crafted resource crates.",
            BuildingKind::ControlCenter => "Houses Security, Telescope & Radio Consoles plus an Armory.",
            BuildingKind::BioDome => "Grow Vegetables, Starch, and Medicinal Herbs inside.",
            BuildingKind::ProcessingPlant => "Houses Metal and Bioplastic processors.",
            BuildingKind::Factory => "Manufactures Spares, Semiconductors, and Laser Pistols.",
            BuildingKind::Lab => "Synthesizes Lab Meat and crafts Medical Supplies.",
            BuildingKind::RoboticsFacility => "Builds automated Bots (incl. Worker Bots) & Repair Pods.",
            BuildingKind::Canteen => "Colonists & guests eat Meals, drink Water, and socialize here.",
            BuildingKind::Dormitory => "Provides Bunks for colonists & distress guests to sleep.",
            BuildingKind::SickBay => "Medics treat injuries & Space Plague infections here.",
            BuildingKind::MultiDome => "Recreation dome boosting morale & aiding distress guests.",
        }
    }

    pub fn base_size(self) -> (i32, i32) {
        match self {
            BuildingKind::PowerCable | BuildingKind::Airlock | BuildingKind::Corridor => (1, 1),
            BuildingKind::WindTurbine
            | BuildingKind::PowerCollector
            | BuildingKind::LightningRod => (2, 2),
            BuildingKind::LandingPad => (4, 4),
            BuildingKind::LargeLandingPad => (6, 6),
            BuildingKind::SolarPanel
            | BuildingKind::WaterExtractor
            | BuildingKind::Mine
            | BuildingKind::Telescope
            | BuildingKind::Laser
            | BuildingKind::ColonyShip
            | BuildingKind::OxygenGenerator => (3, 3),
            _ => (5, 5),
        }
    }

    pub fn tiered_size(self, tier: BuildingTier) -> (i32, i32) {
        let (bw, bh) = self.base_size();
        if self.is_scalable() {
            let add = tier.size_bonus();
            (bw + add, bh + add)
        } else {
            (bw, bh)
        }
    }

    pub fn is_interior(self) -> bool {
        !self.is_exterior() && !self.is_airlock()
    }

    pub fn is_airlock(self) -> bool {
        matches!(self, BuildingKind::Airlock)
    }

    pub fn is_exterior(self) -> bool {
        matches!(
            self,
            BuildingKind::PowerCable
                | BuildingKind::SolarPanel
                | BuildingKind::WindTurbine
                | BuildingKind::LightningRod
                | BuildingKind::WaterExtractor
                | BuildingKind::PowerCollector
                | BuildingKind::Mine
                | BuildingKind::LandingPad
                | BuildingKind::LargeLandingPad
                | BuildingKind::Telescope
                | BuildingKind::Laser
                | BuildingKind::ColonyShip
        )
    }

    pub fn needs_ore_vein(self) -> bool {
        matches!(self, BuildingKind::Mine)
    }

    pub fn degrades(self) -> bool {
        matches!(
            self,
            BuildingKind::SolarPanel
                | BuildingKind::WindTurbine
                | BuildingKind::LightningRod
                | BuildingKind::WaterExtractor
                | BuildingKind::Mine
                | BuildingKind::Telescope
                | BuildingKind::Laser
                | BuildingKind::OxygenGenerator
        )
    }

    pub fn base_cost(self, classic: bool) -> &'static [(ResourceKind, u8)] {
        if classic {
            // Authentic PB1-inspired heavier construction costs
            match self {
                BuildingKind::PowerCable => &[(ResourceKind::Metal, 1)],
                BuildingKind::Corridor => &[(ResourceKind::Metal, 1)],
                BuildingKind::Airlock => &[(ResourceKind::Metal, 2), (ResourceKind::Bioplastic, 1)],
                BuildingKind::SolarPanel => &[(ResourceKind::Metal, 2), (ResourceKind::Bioplastic, 2)],
                BuildingKind::WindTurbine => &[(ResourceKind::Metal, 3), (ResourceKind::Bioplastic, 1)],
                BuildingKind::LightningRod => &[(ResourceKind::Metal, 3), (ResourceKind::Bioplastic, 1)],
                BuildingKind::WaterExtractor => &[(ResourceKind::Metal, 3), (ResourceKind::Bioplastic, 1)],
                BuildingKind::PowerCollector => &[(ResourceKind::Metal, 2), (ResourceKind::Bioplastic, 2)],
                BuildingKind::Mine => &[(ResourceKind::Metal, 3), (ResourceKind::Bioplastic, 1)],
                BuildingKind::LandingPad => &[(ResourceKind::Metal, 4), (ResourceKind::Bioplastic, 1)],
                BuildingKind::LargeLandingPad => &[(ResourceKind::Metal, 7), (ResourceKind::Bioplastic, 3)],
                BuildingKind::Telescope => &[
                    (ResourceKind::Metal, 3),
                    (ResourceKind::Bioplastic, 2),
                    (ResourceKind::Semiconductors, 1),
                ],
                BuildingKind::Laser => &[
                    (ResourceKind::Metal, 3),
                    (ResourceKind::Bioplastic, 2),
                    (ResourceKind::Semiconductors, 2),
                ],
                BuildingKind::ColonyShip => &[(ResourceKind::Metal, 5), (ResourceKind::Bioplastic, 5)],
                BuildingKind::OxygenGenerator => &[(ResourceKind::Metal, 3), (ResourceKind::Bioplastic, 2)],
                BuildingKind::Storage => &[(ResourceKind::Metal, 3), (ResourceKind::Bioplastic, 2)],
                BuildingKind::ControlCenter => &[(ResourceKind::Metal, 4), (ResourceKind::Bioplastic, 3)],
                BuildingKind::BioDome => &[(ResourceKind::Metal, 2), (ResourceKind::Bioplastic, 4)],
                BuildingKind::ProcessingPlant => &[(ResourceKind::Metal, 3), (ResourceKind::Bioplastic, 2)],
                BuildingKind::Factory => &[(ResourceKind::Metal, 4), (ResourceKind::Bioplastic, 3)],
                BuildingKind::Lab => &[(ResourceKind::Metal, 3), (ResourceKind::Bioplastic, 3)],
                BuildingKind::RoboticsFacility => &[(ResourceKind::Metal, 4), (ResourceKind::Bioplastic, 4)],
                BuildingKind::Canteen => &[(ResourceKind::Metal, 3), (ResourceKind::Bioplastic, 3)],
                BuildingKind::Dormitory => &[(ResourceKind::Metal, 3), (ResourceKind::Bioplastic, 2)],
                BuildingKind::SickBay => &[(ResourceKind::Metal, 3), (ResourceKind::Bioplastic, 3)],
                BuildingKind::MultiDome => &[(ResourceKind::Metal, 3), (ResourceKind::Bioplastic, 4)],
            }
        } else {
            // Streamlined Standard mode costs
            match self {
                BuildingKind::PowerCable => &[(ResourceKind::Metal, 1)],
                BuildingKind::Corridor => &[(ResourceKind::Metal, 1)],
                BuildingKind::Airlock => &[(ResourceKind::Metal, 1), (ResourceKind::Bioplastic, 1)],
                BuildingKind::SolarPanel => &[(ResourceKind::Metal, 1), (ResourceKind::Bioplastic, 1)],
                BuildingKind::WindTurbine => &[(ResourceKind::Metal, 2)],
                BuildingKind::LightningRod => &[(ResourceKind::Metal, 2), (ResourceKind::Bioplastic, 1)],
                BuildingKind::WaterExtractor => &[(ResourceKind::Metal, 2)],
                BuildingKind::PowerCollector => &[(ResourceKind::Metal, 1), (ResourceKind::Bioplastic, 1)],
                BuildingKind::Mine => &[(ResourceKind::Metal, 2), (ResourceKind::Bioplastic, 1)],
                BuildingKind::LandingPad => &[(ResourceKind::Metal, 3)],
                BuildingKind::LargeLandingPad => &[(ResourceKind::Metal, 5), (ResourceKind::Bioplastic, 2)],
                BuildingKind::Telescope => &[
                    (ResourceKind::Metal, 2),
                    (ResourceKind::Bioplastic, 1),
                    (ResourceKind::Semiconductors, 1),
                ],
                BuildingKind::Laser => &[
                    (ResourceKind::Metal, 2),
                    (ResourceKind::Bioplastic, 1),
                    (ResourceKind::Semiconductors, 1),
                ],
                BuildingKind::ColonyShip => &[(ResourceKind::Metal, 4), (ResourceKind::Bioplastic, 4)],
                BuildingKind::OxygenGenerator => &[(ResourceKind::Metal, 2), (ResourceKind::Bioplastic, 1)],
                BuildingKind::Storage => &[(ResourceKind::Metal, 2), (ResourceKind::Bioplastic, 1)],
                BuildingKind::ControlCenter => &[(ResourceKind::Metal, 2), (ResourceKind::Bioplastic, 2)],
                BuildingKind::BioDome => &[(ResourceKind::Metal, 1), (ResourceKind::Bioplastic, 2)],
                BuildingKind::ProcessingPlant => &[(ResourceKind::Metal, 2), (ResourceKind::Bioplastic, 1)],
                BuildingKind::Factory => &[(ResourceKind::Metal, 2), (ResourceKind::Bioplastic, 2)],
                BuildingKind::Lab => &[(ResourceKind::Metal, 1), (ResourceKind::Bioplastic, 2)],
                BuildingKind::RoboticsFacility => &[(ResourceKind::Metal, 2), (ResourceKind::Bioplastic, 2)],
                BuildingKind::Canteen => &[(ResourceKind::Metal, 1), (ResourceKind::Bioplastic, 2)],
                BuildingKind::Dormitory => &[(ResourceKind::Metal, 2), (ResourceKind::Bioplastic, 1)],
                BuildingKind::SickBay => &[(ResourceKind::Metal, 1), (ResourceKind::Bioplastic, 2)],
                BuildingKind::MultiDome => &[(ResourceKind::Metal, 1), (ResourceKind::Bioplastic, 2)],
            }
        }
    }

    pub fn cost_for(self, tier: BuildingTier, classic: bool) -> Vec<(ResourceKind, u8)> {
        let base = self.base_cost(classic);
        if !self.is_scalable() || tier == BuildingTier::Small {
            return base.to_vec();
        }
        let mult = tier.cost_mult();
        base.iter()
            .map(|&(k, qty)| (k, ((qty as f32 * mult).ceil() as u8).max(qty)))
            .collect()
    }

    pub fn build_work_for(self, tier: BuildingTier) -> f32 {
        let base = match self {
            BuildingKind::PowerCable => 1.2,
            BuildingKind::Corridor => 2.5,
            BuildingKind::Airlock => 4.0,
            BuildingKind::WindTurbine
            | BuildingKind::PowerCollector
            | BuildingKind::LightningRod => 5.0,
            BuildingKind::SolarPanel
            | BuildingKind::WaterExtractor
            | BuildingKind::Mine
            | BuildingKind::LandingPad => 6.0,
            BuildingKind::LargeLandingPad => 9.5,
            BuildingKind::Telescope | BuildingKind::Laser | BuildingKind::OxygenGenerator => 6.5,
            _ => 8.0,
        };
        if self.is_scalable() {
            base * (0.65 + 0.35 * tier.cost_mult())
        } else {
            base
        }
    }

    pub fn power_delta_for(self, tier: BuildingTier) -> f32 {
        let base = match self {
            BuildingKind::PowerCable => 0.0,
            BuildingKind::SolarPanel => 32.0,
            BuildingKind::WindTurbine => 18.0,
            BuildingKind::LightningRod => 0.0,
            BuildingKind::WaterExtractor => -6.0,
            BuildingKind::PowerCollector => 0.0,
            BuildingKind::Mine => -5.0,
            BuildingKind::LandingPad => -1.5,
            BuildingKind::LargeLandingPad => -4.0,
            BuildingKind::Telescope => -4.0,
            BuildingKind::Laser => -7.0,
            BuildingKind::ColonyShip => 4.0,
            BuildingKind::Airlock => -1.0,
            BuildingKind::Corridor => -0.2,
            BuildingKind::OxygenGenerator => -6.0,
            BuildingKind::Storage => -1.0,
            BuildingKind::ControlCenter => -3.5,
            BuildingKind::BioDome => -3.0,
            BuildingKind::ProcessingPlant => -4.0,
            BuildingKind::Factory => -5.0,
            BuildingKind::Lab => -4.0,
            BuildingKind::RoboticsFacility => -5.0,
            BuildingKind::Canteen => -2.0,
            BuildingKind::Dormitory => -2.0,
            BuildingKind::SickBay => -3.0,
            BuildingKind::MultiDome => -3.0,
        };
        if !self.is_scalable() {
            return base;
        }
        if base > 0.0 {
            base * tier.output_mult()
        } else {
            base * tier.upkeep_mult()
        }
    }

    pub fn water_delta_for(self, tier: BuildingTier) -> f32 {
        let base = match self {
            BuildingKind::WaterExtractor => 16.0,
            BuildingKind::OxygenGenerator => -4.0,
            BuildingKind::BioDome => -3.0,
            BuildingKind::Canteen => -2.0,
            BuildingKind::Lab => -1.5,
            BuildingKind::MultiDome => -1.0,
            _ => 0.0,
        };
        if !self.is_scalable() {
            return base;
        }
        if base > 0.0 {
            base * tier.output_mult()
        } else {
            base * tier.upkeep_mult()
        }
    }

    pub fn oxygen_capacity_for(self, tier: BuildingTier) -> f32 {
        match self {
            BuildingKind::OxygenGenerator => 22.0 * tier.output_mult(),
            BuildingKind::ColonyShip => 4.0,
            _ => 0.0,
        }
    }

    pub fn oxygen_use_for(self, tier: BuildingTier) -> f32 {
        let base = match self {
            BuildingKind::Corridor => 0.25,
            BuildingKind::OxygenGenerator | BuildingKind::ColonyShip => 0.0,
            k if k.is_interior() => 1.5,
            _ => 0.0,
        };
        if self.is_scalable() {
            base * tier.upkeep_mult()
        } else {
            base
        }
    }

    pub fn power_storage_for(self, tier: BuildingTier) -> f32 {
        match self {
            BuildingKind::PowerCollector => 350.0 * tier.output_mult(),
            BuildingKind::ColonyShip => 80.0,
            _ => 0.0,
        }
    }

    pub fn icon_glyph(self) -> char {
        match self {
            BuildingKind::PowerCable => '┼',
            BuildingKind::SolarPanel => '⊞',
            BuildingKind::WindTurbine => '☼',
            BuildingKind::LightningRod => '⚡',
            BuildingKind::WaterExtractor => '≈',
            BuildingKind::PowerCollector => '■',
            BuildingKind::Mine => '▲',
            BuildingKind::LandingPad => 'H',
            BuildingKind::LargeLandingPad => '★',
            BuildingKind::Telescope => '◎',
            BuildingKind::Laser => '✦',
            BuildingKind::ColonyShip => '▲',
            BuildingKind::Airlock => '╬',
            BuildingKind::Corridor => '═',
            BuildingKind::OxygenGenerator => 'Θ',
            BuildingKind::Storage => '▣',
            BuildingKind::ControlCenter => '⌘',
            BuildingKind::BioDome => '♣',
            BuildingKind::ProcessingPlant => 'Φ',
            BuildingKind::Factory => '¤',
            BuildingKind::Lab => 'λ',
            BuildingKind::RoboticsFacility => 'Ω',
            BuildingKind::Canteen => '≡',
            BuildingKind::Dormitory => '╤',
            BuildingKind::SickBay => '+',
            BuildingKind::MultiDome => '☺',
        }
    }

    pub fn accent_color(self) -> Color {
        match self {
            BuildingKind::PowerCable => Color::rgb(88, 212, 248),
            BuildingKind::SolarPanel => Color::rgb(96, 176, 255),
            BuildingKind::WindTurbine => Color::rgb(176, 224, 240),
            BuildingKind::LightningRod => Color::rgb(122, 232, 255),
            BuildingKind::WaterExtractor => Color::rgb(78, 194, 248),
            BuildingKind::PowerCollector => Color::rgb(246, 206, 78),
            BuildingKind::Mine => Color::rgb(218, 148, 76),
            BuildingKind::LandingPad => Color::rgb(198, 210, 224),
            BuildingKind::LargeLandingPad => Color::rgb(246, 216, 118),
            BuildingKind::Telescope => Color::rgb(138, 212, 248),
            BuildingKind::Laser => Color::rgb(206, 126, 255),
            BuildingKind::ColonyShip => Color::rgb(220, 232, 246),
            BuildingKind::Airlock => Color::rgb(232, 186, 86),
            BuildingKind::Corridor => Color::rgb(156, 176, 196),
            BuildingKind::OxygenGenerator => Color::rgb(108, 226, 246),
            BuildingKind::Storage => Color::rgb(186, 170, 146),
            BuildingKind::ControlCenter => Color::rgb(112, 186, 252),
            BuildingKind::BioDome => Color::rgb(94, 214, 114),
            BuildingKind::ProcessingPlant => Color::rgb(228, 162, 92),
            BuildingKind::Factory => Color::rgb(214, 134, 224),
            BuildingKind::Lab => Color::rgb(98, 214, 202),
            BuildingKind::RoboticsFacility => Color::rgb(122, 176, 248),
            BuildingKind::Canteen => Color::rgb(242, 206, 102),
            BuildingKind::Dormitory => Color::rgb(152, 166, 232),
            BuildingKind::SickBay => Color::rgb(244, 108, 118),
            BuildingKind::MultiDome => Color::rgb(156, 232, 172),
        }
    }

    pub fn allowed_components(self) -> &'static [ComponentKind] {
        match self {
            BuildingKind::ControlCenter => &[
                ComponentKind::SecurityConsole,
                ComponentKind::TelescopeConsole,
                ComponentKind::RadioConsole,
                ComponentKind::Armory,
            ],
            BuildingKind::Canteen => &[
                ComponentKind::MealMaker,
                ComponentKind::WaterFountain,
                ComponentKind::Table,
                ComponentKind::VideoScreen,
            ],
            BuildingKind::Dormitory => &[ComponentKind::Bunk],
            BuildingKind::BioDome => &[
                ComponentKind::VegPad,
                ComponentKind::StarchPad,
                ComponentKind::MedicinalPad,
            ],
            BuildingKind::Lab => &[
                ComponentKind::TissueSynthesizer,
                ComponentKind::MedicalBench,
            ],
            BuildingKind::ProcessingPlant => &[
                ComponentKind::MetalProcessor,
                ComponentKind::BioplasticProcessor,
            ],
            BuildingKind::Factory => &[
                ComponentKind::SparesWorkshop,
                ComponentKind::SemiconductorFoundry,
                ComponentKind::WeaponsWorkshop,
            ],
            BuildingKind::RoboticsFacility => &[
                ComponentKind::BotWorkbench,
                ComponentKind::AutoRepairPod,
            ],
            BuildingKind::SickBay => &[
                ComponentKind::MedicalBed,
                ComponentKind::MedicalCabinet,
            ],
            BuildingKind::MultiDome => &[
                ComponentKind::BarCounter,
                ComponentKind::GymMachine,
                ComponentKind::Planter,
            ],
            _ => &[],
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Building {
    pub id: u32,
    pub kind: BuildingKind,
    pub tier: BuildingTier,
    pub origin: Pos,
    pub built: bool,
    pub delivered: Vec<(ResourceKind, u8)>,
    pub build_progress: f32,
    pub condition: f32,
    pub powered: bool,
    pub watered: bool,
    pub pressurized: bool,
    pub enabled: bool,
    pub work_timer: f32,
    pub laser_cooldown: f32,
}

impl Building {
    pub fn size(&self) -> (i32, i32) {
        self.kind.tiered_size(self.tier)
    }

    pub fn build_work(&self) -> f32 {
        self.kind.build_work_for(self.tier)
    }

    pub fn power_delta(&self) -> f32 {
        self.kind.power_delta_for(self.tier)
    }

    pub fn water_delta(&self) -> f32 {
        self.kind.water_delta_for(self.tier)
    }

    pub fn oxygen_capacity(&self) -> f32 {
        self.kind.oxygen_capacity_for(self.tier)
    }

    pub fn oxygen_use(&self) -> f32 {
        self.kind.oxygen_use_for(self.tier)
    }

    pub fn power_storage(&self) -> f32 {
        self.kind.power_storage_for(self.tier)
    }

    pub fn contains(&self, p: Pos) -> bool {
        let (w, h) = self.size();
        p.x >= self.origin.x
            && p.x < self.origin.x + w
            && p.y >= self.origin.y
            && p.y < self.origin.y + h
    }

    pub fn is_wall_tile(&self, p: Pos) -> bool {
        if !self.contains(p) || !self.kind.is_interior() || self.kind == BuildingKind::Corridor {
            return false;
        }
        let (w, h) = self.size();
        p.x == self.origin.x
            || p.x == self.origin.x + w - 1
            || p.y == self.origin.y
            || p.y == self.origin.y + h - 1
    }

    pub fn is_corner_tile(&self, p: Pos) -> bool {
        if !self.is_wall_tile(p) {
            return false;
        }
        let (w, h) = self.size();
        let on_x = p.x == self.origin.x || p.x == self.origin.x + w - 1;
        let on_y = p.y == self.origin.y || p.y == self.origin.y + h - 1;
        on_x && on_y
    }

    pub fn is_interior_floor(&self, p: Pos) -> bool {
        if !self.contains(p) || !self.kind.is_interior() {
            return false;
        }
        if self.kind == BuildingKind::Corridor {
            return true;
        }
        !self.is_wall_tile(p)
    }

    pub fn center_pos(&self) -> Pos {
        let (w, h) = self.size();
        Pos::new(self.origin.x + w / 2, self.origin.y + h / 2)
    }

    pub fn center_f32(&self) -> (f32, f32) {
        let (w, h) = self.size();
        (
            self.origin.x as f32 + w as f32 * 0.5,
            self.origin.y as f32 + h as f32 * 0.5,
        )
    }

    pub fn all_tiles(&self) -> Vec<Pos> {
        let (w, h) = self.size();
        let mut out = Vec::with_capacity((w * h) as usize);
        for dy in 0..h {
            for dx in 0..w {
                out.push(Pos::new(self.origin.x + dx, self.origin.y + dy));
            }
        }
        out
    }

    pub fn interior_tiles(&self) -> Vec<Pos> {
        self.all_tiles()
            .into_iter()
            .filter(|&p| self.is_interior_floor(p))
            .collect()
    }

    pub fn missing_materials(&self, classic: bool) -> Vec<(ResourceKind, u8)> {
        let cost = self.kind.cost_for(self.tier, classic);
        missing_from_cost(&cost, &self.delivered)
    }

    pub fn all_materials_delivered(&self, classic: bool) -> bool {
        self.missing_materials(classic).is_empty()
    }

    pub fn is_operational(&self) -> bool {
        if !self.built || !self.enabled || self.condition <= 5.0 {
            return false;
        }
        if self.power_delta() < 0.0 && !self.powered {
            return false;
        }
        if self.water_delta() < 0.0 && !self.watered {
            return false;
        }
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ComponentKind {
    // Control Center
    SecurityConsole,
    TelescopeConsole,
    RadioConsole,
    Armory,
    // Canteen
    MealMaker,
    WaterFountain,
    Table,
    VideoScreen,
    // Dormitory
    Bunk,
    // Bio-Dome
    VegPad,
    StarchPad,
    MedicinalPad,
    // Lab
    TissueSynthesizer,
    MedicalBench,
    // Processing Plant
    MetalProcessor,
    BioplasticProcessor,
    // Factory
    SparesWorkshop,
    SemiconductorFoundry,
    WeaponsWorkshop,
    // Robotics
    BotWorkbench,
    AutoRepairPod,
    // Sick Bay
    MedicalBed,
    MedicalCabinet,
    // Multi-Dome
    BarCounter,
    GymMachine,
    Planter,
}

impl ComponentKind {
    pub fn name(self) -> &'static str {
        match self {
            ComponentKind::SecurityConsole => "Security Console",
            ComponentKind::TelescopeConsole => "Telescope Console",
            ComponentKind::RadioConsole => "Radio Console",
            ComponentKind::Armory => "Armory Cabinet",
            ComponentKind::MealMaker => "Meal Maker",
            ComponentKind::WaterFountain => "Water Fountain",
            ComponentKind::Table => "Dining Table",
            ComponentKind::VideoScreen => "Video Screen",
            ComponentKind::Bunk => "Sleep Bunk",
            ComponentKind::VegPad => "Vegetable Pad",
            ComponentKind::StarchPad => "Starch Pad",
            ComponentKind::MedicinalPad => "Medicinal Pad",
            ComponentKind::TissueSynthesizer => "Tissue Synthesizer",
            ComponentKind::MedicalBench => "Medical Bench",
            ComponentKind::MetalProcessor => "Metal Processor",
            ComponentKind::BioplasticProcessor => "Bioplastic Processor",
            ComponentKind::SparesWorkshop => "Spares Workshop",
            ComponentKind::SemiconductorFoundry => "Semiconductor Foundry",
            ComponentKind::WeaponsWorkshop => "Weapons Workshop",
            ComponentKind::BotWorkbench => "Bot Workbench",
            ComponentKind::AutoRepairPod => "Bot Repair Pod",
            ComponentKind::MedicalBed => "Medical Bed",
            ComponentKind::MedicalCabinet => "Medical Cabinet",
            ComponentKind::BarCounter => "Synth Bar",
            ComponentKind::GymMachine => "Exercise Unit",
            ComponentKind::Planter => "Ornamental Planter",
        }
    }

    pub fn short_name(self) -> &'static str {
        match self {
            ComponentKind::SecurityConsole => "SecCon",
            ComponentKind::TelescopeConsole => "ScopeCon",
            ComponentKind::RadioConsole => "Radio",
            ComponentKind::Armory => "Armory",
            ComponentKind::MealMaker => "MealMkr",
            ComponentKind::WaterFountain => "Water",
            ComponentKind::Table => "Table",
            ComponentKind::VideoScreen => "Screen",
            ComponentKind::Bunk => "Bunk",
            ComponentKind::VegPad => "VegPad",
            ComponentKind::StarchPad => "Starch",
            ComponentKind::MedicinalPad => "MedHerb",
            ComponentKind::TissueSynthesizer => "MeatSyn",
            ComponentKind::MedicalBench => "MedLab",
            ComponentKind::MetalProcessor => "Smelter",
            ComponentKind::BioplasticProcessor => "BioProc",
            ComponentKind::SparesWorkshop => "Spares",
            ComponentKind::SemiconductorFoundry => "Chips",
            ComponentKind::WeaponsWorkshop => "Guns",
            ComponentKind::BotWorkbench => "BotFab",
            ComponentKind::AutoRepairPod => "BotPod",
            ComponentKind::MedicalBed => "MedBed",
            ComponentKind::MedicalCabinet => "MedCab",
            ComponentKind::BarCounter => "Bar",
            ComponentKind::GymMachine => "Gym",
            ComponentKind::Planter => "Plant",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            ComponentKind::SecurityConsole => "Manned by Guards. Coordinates rapid Guard response the instant raiders open fire.",
            ComponentKind::TelescopeConsole => "Manned by Engineers/Workers. Links Telescopes to guide Anti-Meteor Lasers.",
            ComponentKind::RadioConsole => "Manned Radio Station. Receives Distress Calls for ¢ rewards & gives longer storm warnings.",
            ComponentKind::Armory => "Stores Laser Pistols so Guards can quickly arm themselves.",
            ComponentKind::MealMaker => "Converts Vegetables or Lab Meat into Prepared Meals.",
            ComponentKind::WaterFountain => "Restores colonist hydration using colony water.",
            ComponentKind::Table => "Colonists sit here to eat Meals for extra morale.",
            ComponentKind::VideoScreen => "Entertainment screen boosting colonist morale.",
            ComponentKind::Bunk => "Restores colonist sleep and energy.",
            ComponentKind::VegPad => "Biologists tend crops here to harvest Vegetables.",
            ComponentKind::StarchPad => "Biologists grow Starch for Bioplastic refining.",
            ComponentKind::MedicinalPad => "Biologists cultivate Medicinal Herbs.",
            ComponentKind::TissueSynthesizer => "Biologists synthesize Lab Meat protein.",
            ComponentKind::MedicalBench => "Medics refine Medicinal Herbs into Medical Supplies.",
            ComponentKind::MetalProcessor => "Workers & Worker Bots smelt Raw Ore into Metal.",
            ComponentKind::BioplasticProcessor => "Workers & Worker Bots refine Starch into Bioplastic.",
            ComponentKind::SparesWorkshop => "Engineers craft Spares from Metal + Bioplastic.",
            ComponentKind::SemiconductorFoundry => "Engineers craft Semiconductors from Metal + Bioplastic.",
            ComponentKind::WeaponsWorkshop => "Engineers manufacture Laser Pistols from Metal + Bioplastic.",
            ComponentKind::BotWorkbench => "Engineers assemble Bots (Worker, Carrier, Constructor, Driller).",
            ComponentKind::AutoRepairPod => "Automatically recharges and repairs Bots.",
            ComponentKind::MedicalBed => "Injured or infected colonists rest here for Medic treatment.",
            ComponentKind::MedicalCabinet => "Boosts Sick Bay healing efficiency.",
            ComponentKind::BarCounter => "Social hub restoring colonist morale.",
            ComponentKind::GymMachine => "Keeps colonists fit and boosts morale.",
            ComponentKind::Planter => "Lush greenery lifting colonist spirits.",
        }
    }

    pub fn host_building(self) -> BuildingKind {
        match self {
            ComponentKind::SecurityConsole
            | ComponentKind::TelescopeConsole
            | ComponentKind::RadioConsole
            | ComponentKind::Armory => BuildingKind::ControlCenter,
            ComponentKind::MealMaker
            | ComponentKind::WaterFountain
            | ComponentKind::Table
            | ComponentKind::VideoScreen => BuildingKind::Canteen,
            ComponentKind::Bunk => BuildingKind::Dormitory,
            ComponentKind::VegPad
            | ComponentKind::StarchPad
            | ComponentKind::MedicinalPad => BuildingKind::BioDome,
            ComponentKind::TissueSynthesizer | ComponentKind::MedicalBench => BuildingKind::Lab,
            ComponentKind::MetalProcessor | ComponentKind::BioplasticProcessor => {
                BuildingKind::ProcessingPlant
            }
            ComponentKind::SparesWorkshop
            | ComponentKind::SemiconductorFoundry
            | ComponentKind::WeaponsWorkshop => BuildingKind::Factory,
            ComponentKind::BotWorkbench | ComponentKind::AutoRepairPod => {
                BuildingKind::RoboticsFacility
            }
            ComponentKind::MedicalBed | ComponentKind::MedicalCabinet => BuildingKind::SickBay,
            ComponentKind::BarCounter | ComponentKind::GymMachine | ComponentKind::Planter => {
                BuildingKind::MultiDome
            }
        }
    }

    pub fn glyph(self) -> char {
        match self {
            ComponentKind::SecurityConsole => '§',
            ComponentKind::TelescopeConsole => '◎',
            ComponentKind::RadioConsole => '♫',
            ComponentKind::Armory => '⌐',
            ComponentKind::MealMaker => '⊞',
            ComponentKind::WaterFountain => '≈',
            ComponentKind::Table => '╤',
            ComponentKind::VideoScreen => '▣',
            ComponentKind::Bunk => '═',
            ComponentKind::VegPad => '♣',
            ComponentKind::StarchPad => '%',
            ComponentKind::MedicinalPad => '¥',
            ComponentKind::TissueSynthesizer => '♥',
            ComponentKind::MedicalBench => '±',
            ComponentKind::MetalProcessor => 'Φ',
            ComponentKind::BioplasticProcessor => '◈',
            ComponentKind::SparesWorkshop => '☼',
            ComponentKind::SemiconductorFoundry => '¤',
            ComponentKind::WeaponsWorkshop => '†',
            ComponentKind::BotWorkbench => 'Ω',
            ComponentKind::AutoRepairPod => '◌',
            ComponentKind::MedicalBed => '+',
            ComponentKind::MedicalCabinet => '■',
            ComponentKind::BarCounter => '╦',
            ComponentKind::GymMachine => '╬',
            ComponentKind::Planter => '♠',
        }
    }

    pub fn color(self) -> Color {
        match self {
            ComponentKind::SecurityConsole => Color::rgb(138, 178, 255),
            ComponentKind::TelescopeConsole => Color::rgb(112, 224, 255),
            ComponentKind::RadioConsole => Color::rgb(154, 242, 198),
            ComponentKind::Armory => Color::rgb(246, 158, 92),
            ComponentKind::MealMaker => Color::rgb(248, 206, 94),
            ComponentKind::WaterFountain => Color::rgb(82, 204, 250),
            ComponentKind::Table => Color::rgb(198, 174, 138),
            ComponentKind::VideoScreen => Color::rgb(122, 186, 248),
            ComponentKind::Bunk => Color::rgb(154, 174, 240),
            ComponentKind::VegPad => Color::rgb(96, 224, 112),
            ComponentKind::StarchPad => Color::rgb(226, 206, 118),
            ComponentKind::MedicinalPad => Color::rgb(78, 222, 186),
            ComponentKind::TissueSynthesizer => Color::rgb(240, 134, 140),
            ComponentKind::MedicalBench => Color::rgb(248, 116, 126),
            ComponentKind::MetalProcessor => Color::rgb(232, 162, 82),
            ComponentKind::BioplasticProcessor => Color::rgb(112, 232, 232),
            ComponentKind::SparesWorkshop => Color::rgb(242, 184, 78),
            ComponentKind::SemiconductorFoundry => Color::rgb(128, 178, 255),
            ComponentKind::WeaponsWorkshop => Color::rgb(246, 144, 96),
            ComponentKind::BotWorkbench => Color::rgb(142, 214, 255),
            ComponentKind::AutoRepairPod => Color::rgb(98, 232, 186),
            ComponentKind::MedicalBed => Color::rgb(252, 116, 116),
            ComponentKind::MedicalCabinet => Color::rgb(236, 186, 186),
            ComponentKind::BarCounter => Color::rgb(240, 176, 96),
            ComponentKind::GymMachine => Color::rgb(184, 198, 224),
            ComponentKind::Planter => Color::rgb(92, 226, 136),
        }
    }

    pub fn cost_for(self, classic: bool) -> Vec<(ResourceKind, u8)> {
        if classic {
            match self {
                ComponentKind::Table
                | ComponentKind::Planter
                | ComponentKind::Bunk
                | ComponentKind::VegPad
                | ComponentKind::StarchPad
                | ComponentKind::MedicinalPad => vec![(ResourceKind::Bioplastic, 1)],

                ComponentKind::WaterFountain
                | ComponentKind::VideoScreen
                | ComponentKind::BarCounter
                | ComponentKind::GymMachine
                | ComponentKind::MedicalBed
                | ComponentKind::MedicalCabinet
                | ComponentKind::Armory => {
                    vec![(ResourceKind::Metal, 1), (ResourceKind::Bioplastic, 1)]
                }

                ComponentKind::SecurityConsole
                | ComponentKind::TelescopeConsole
                | ComponentKind::RadioConsole => vec![
                    (ResourceKind::Metal, 1),
                    (ResourceKind::Bioplastic, 1),
                    (ResourceKind::Semiconductors, 1),
                ],

                ComponentKind::MealMaker
                | ComponentKind::TissueSynthesizer
                | ComponentKind::MedicalBench
                | ComponentKind::MetalProcessor
                | ComponentKind::BioplasticProcessor
                | ComponentKind::SparesWorkshop
                | ComponentKind::SemiconductorFoundry
                | ComponentKind::WeaponsWorkshop
                | ComponentKind::AutoRepairPod => {
                    vec![(ResourceKind::Metal, 2), (ResourceKind::Bioplastic, 1)]
                }

                ComponentKind::BotWorkbench => vec![
                    (ResourceKind::Metal, 2),
                    (ResourceKind::Bioplastic, 2),
                    (ResourceKind::Semiconductors, 1),
                ],
            }
        } else {
            match self {
                ComponentKind::Table
                | ComponentKind::Planter
                | ComponentKind::Bunk
                | ComponentKind::VegPad
                | ComponentKind::StarchPad
                | ComponentKind::MedicinalPad => vec![(ResourceKind::Bioplastic, 1)],

                ComponentKind::WaterFountain
                | ComponentKind::VideoScreen
                | ComponentKind::BarCounter
                | ComponentKind::GymMachine
                | ComponentKind::MedicalBed
                | ComponentKind::MedicalCabinet
                | ComponentKind::Armory => vec![(ResourceKind::Metal, 1)],

                ComponentKind::SecurityConsole
                | ComponentKind::TelescopeConsole
                | ComponentKind::RadioConsole
                | ComponentKind::MealMaker
                | ComponentKind::TissueSynthesizer
                | ComponentKind::MedicalBench
                | ComponentKind::MetalProcessor
                | ComponentKind::BioplasticProcessor
                | ComponentKind::SparesWorkshop
                | ComponentKind::SemiconductorFoundry
                | ComponentKind::WeaponsWorkshop
                | ComponentKind::AutoRepairPod => {
                    vec![(ResourceKind::Metal, 1), (ResourceKind::Bioplastic, 1)]
                }

                ComponentKind::BotWorkbench => vec![
                    (ResourceKind::Metal, 1),
                    (ResourceKind::Bioplastic, 1),
                    (ResourceKind::Semiconductors, 1),
                ],
            }
        }
    }

    pub fn build_work(self) -> f32 {
        match self {
            ComponentKind::BotWorkbench => 6.0,
            ComponentKind::MetalProcessor
            | ComponentKind::BioplasticProcessor
            | ComponentKind::SparesWorkshop
            | ComponentKind::SemiconductorFoundry
            | ComponentKind::WeaponsWorkshop => 4.5,
            _ => 3.0,
        }
    }

    pub fn power_draw(self) -> f32 {
        match self {
            ComponentKind::Table
            | ComponentKind::Bunk
            | ComponentKind::Planter
            | ComponentKind::MedicalCabinet
            | ComponentKind::Armory => 0.0,
            ComponentKind::BotWorkbench
            | ComponentKind::SemiconductorFoundry
            | ComponentKind::MetalProcessor => 2.0,
            _ => 1.0,
        }
    }

    pub fn inputs(self) -> &'static [ResourceKind] {
        match self {
            ComponentKind::MetalProcessor => &[ResourceKind::Ore],
            ComponentKind::BioplasticProcessor => &[ResourceKind::Starch],
            ComponentKind::MedicalBench => &[ResourceKind::MedicinalPlant],
            ComponentKind::SparesWorkshop
            | ComponentKind::SemiconductorFoundry
            | ComponentKind::WeaponsWorkshop => &[ResourceKind::Metal, ResourceKind::Bioplastic],
            ComponentKind::BotWorkbench => &[
                ResourceKind::Metal,
                ResourceKind::Bioplastic,
                ResourceKind::Semiconductors,
            ],
            _ => &[],
        }
    }

    pub fn accepts_meal_input(self) -> bool {
        matches!(self, ComponentKind::MealMaker)
    }

    pub fn output(self) -> Option<ResourceKind> {
        match self {
            ComponentKind::VegPad => Some(ResourceKind::Vegetables),
            ComponentKind::StarchPad => Some(ResourceKind::Starch),
            ComponentKind::MedicinalPad => Some(ResourceKind::MedicinalPlant),
            ComponentKind::TissueSynthesizer => Some(ResourceKind::LabMeat),
            ComponentKind::MealMaker => Some(ResourceKind::Meal),
            ComponentKind::MedicalBench => Some(ResourceKind::MedicalSupplies),
            ComponentKind::MetalProcessor => Some(ResourceKind::Metal),
            ComponentKind::BioplasticProcessor => Some(ResourceKind::Bioplastic),
            ComponentKind::SparesWorkshop => Some(ResourceKind::Spares),
            ComponentKind::SemiconductorFoundry => Some(ResourceKind::Semiconductors),
            ComponentKind::WeaponsWorkshop => Some(ResourceKind::Gun),
            _ => None,
        }
    }

    pub fn work_time(self) -> f32 {
        match self {
            ComponentKind::MealMaker => 3.5,
            ComponentKind::VegPad | ComponentKind::StarchPad => 11.0,
            ComponentKind::MedicinalPad => 13.0,
            ComponentKind::TissueSynthesizer => 10.0,
            ComponentKind::MetalProcessor | ComponentKind::BioplasticProcessor => 6.0,
            ComponentKind::MedicalBench => 6.5,
            ComponentKind::SparesWorkshop
            | ComponentKind::SemiconductorFoundry
            | ComponentKind::WeaponsWorkshop => 8.0,
            ComponentKind::BotWorkbench => 12.0,
            _ => 5.0,
        }
    }

    pub fn operator_role(self) -> Option<ColonistRole> {
        match self {
            ComponentKind::VegPad
            | ComponentKind::StarchPad
            | ComponentKind::MedicinalPad
            | ComponentKind::TissueSynthesizer => Some(ColonistRole::Biologist),
            ComponentKind::MetalProcessor | ComponentKind::BioplasticProcessor => {
                Some(ColonistRole::Worker)
            }
            ComponentKind::SparesWorkshop
            | ComponentKind::SemiconductorFoundry
            | ComponentKind::WeaponsWorkshop
            | ComponentKind::BotWorkbench => Some(ColonistRole::Engineer),
            ComponentKind::MedicalBench => Some(ColonistRole::Medic),
            ComponentKind::SecurityConsole => Some(ColonistRole::Guard),
            _ => None,
        }
    }

    pub fn is_control_console(self) -> bool {
        matches!(
            self,
            ComponentKind::SecurityConsole
                | ComponentKind::TelescopeConsole
                | ComponentKind::RadioConsole
        )
    }

    pub fn is_crop_pad(self) -> bool {
        matches!(
            self,
            ComponentKind::VegPad | ComponentKind::StarchPad | ComponentKind::MedicinalPad
        )
    }

    pub fn is_relax_station(self) -> bool {
        matches!(
            self,
            ComponentKind::VideoScreen
                | ComponentKind::BarCounter
                | ComponentKind::GymMachine
                | ComponentKind::Planter
        )
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Component {
    pub id: u32,
    pub kind: ComponentKind,
    pub building_id: u32,
    pub pos: Pos,
    pub built: bool,
    pub delivered: Vec<(ResourceKind, u8)>,
    pub build_progress: f32,
    pub work_progress: f32,
    pub loaded_inputs: Vec<ResourceKind>,
    pub occupied_by: Option<u32>,
    pub bot_recipe: BotKind,
}

impl Component {
    pub fn missing_materials(&self, classic: bool) -> Vec<(ResourceKind, u8)> {
        let cost = self.kind.cost_for(classic);
        missing_from_cost(&cost, &self.delivered)
    }

    pub fn all_materials_delivered(&self, classic: bool) -> bool {
        self.missing_materials(classic).is_empty()
    }

    pub fn missing_recipe_inputs(&self) -> Vec<ResourceKind> {
        if self.kind.accepts_meal_input() {
            if self.loaded_inputs.is_empty() {
                return vec![ResourceKind::Vegetables, ResourceKind::LabMeat];
            }
            return Vec::new();
        }
        let mut have = self.loaded_inputs.clone();
        let mut missing = Vec::new();
        for &req in self.kind.inputs() {
            if let Some(i) = have.iter().position(|&x| x == req) {
                have.remove(i);
            } else {
                missing.push(req);
            }
        }
        missing
    }

    pub fn has_all_recipe_inputs(&self) -> bool {
        if self.kind.accepts_meal_input() {
            return !self.loaded_inputs.is_empty();
        }
        self.missing_recipe_inputs().is_empty()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColonistRole {
    Worker,
    Biologist,
    Engineer,
    Medic,
    Guard,
}

impl ColonistRole {
    pub const ALL: [ColonistRole; 5] = [
        ColonistRole::Worker,
        ColonistRole::Biologist,
        ColonistRole::Engineer,
        ColonistRole::Medic,
        ColonistRole::Guard,
    ];

    pub fn name(self) -> &'static str {
        match self {
            ColonistRole::Worker => "Worker",
            ColonistRole::Biologist => "Biologist",
            ColonistRole::Engineer => "Engineer",
            ColonistRole::Medic => "Medic",
            ColonistRole::Guard => "Guard",
        }
    }

    pub fn color(self) -> Color {
        match self {
            ColonistRole::Worker => Color::rgb(246, 206, 74),
            ColonistRole::Biologist => Color::rgb(96, 232, 122),
            ColonistRole::Engineer => Color::rgb(98, 212, 250),
            ColonistRole::Medic => Color::rgb(252, 118, 128),
            ColonistRole::Guard => Color::rgb(138, 168, 255),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BotKind {
    Worker,
    Carrier,
    Constructor,
    Driller,
}

impl BotKind {
    pub fn name(self) -> &'static str {
        match self {
            BotKind::Worker => "Worker Bot",
            BotKind::Carrier => "Carrier Bot",
            BotKind::Constructor => "Constructor Bot",
            BotKind::Driller => "Driller Bot",
        }
    }

    pub fn next(self) -> BotKind {
        match self {
            BotKind::Worker => BotKind::Carrier,
            BotKind::Carrier => BotKind::Constructor,
            BotKind::Constructor => BotKind::Driller,
            BotKind::Driller => BotKind::Worker,
        }
    }

    pub fn color(self) -> Color {
        match self {
            BotKind::Worker => Color::rgb(242, 224, 112),
            BotKind::Carrier => Color::rgb(246, 174, 82),
            BotKind::Constructor => Color::rgb(138, 198, 255),
            BotKind::Driller => Color::rgb(228, 146, 108),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgentKind {
    Human(ColonistRole),
    Bot(BotKind),
}

impl AgentKind {
    pub fn is_human(self) -> bool {
        matches!(self, AgentKind::Human(_))
    }

    pub fn is_bot(self) -> bool {
        matches!(self, AgentKind::Bot(_))
    }

    pub fn role_name(self) -> &'static str {
        match self {
            AgentKind::Human(r) => r.name(),
            AgentKind::Bot(b) => b.name(),
        }
    }

    pub fn glyph(self) -> char {
        match self {
            AgentKind::Human(_) => '☺',
            AgentKind::Bot(_) => 'Ω',
        }
    }

    pub fn color(self) -> Color {
        match self {
            AgentKind::Human(r) => r.color(),
            AgentKind::Bot(b) => b.color(),
        }
    }

    /// Lower number = higher priority when queuing at an Airlock during a disaster.
    /// Medics always enter first; humans always precede robots; Carrier Bots enter last.
    pub fn airlock_priority(self) -> u8 {
        match self {
            AgentKind::Human(ColonistRole::Medic) => 0,
            AgentKind::Human(ColonistRole::Biologist) => 1,
            AgentKind::Human(ColonistRole::Engineer) => 2,
            AgentKind::Human(ColonistRole::Worker) => 3,
            AgentKind::Human(ColonistRole::Guard) => 4,
            AgentKind::Bot(BotKind::Worker) => 5,
            AgentKind::Bot(BotKind::Constructor) => 6,
            AgentKind::Bot(BotKind::Driller) => 7,
            AgentKind::Bot(BotKind::Carrier) => 8,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DistressAidKind {
    Medical,
    Food,
    Water,
    Repair,
    Recreation,
    Sleep,
}

impl DistressAidKind {
    pub const ALL: [DistressAidKind; 6] = [
        DistressAidKind::Medical,
        DistressAidKind::Food,
        DistressAidKind::Water,
        DistressAidKind::Repair,
        DistressAidKind::Recreation,
        DistressAidKind::Sleep,
    ];

    pub fn name(self) -> &'static str {
        match self {
            DistressAidKind::Medical => "Medical Treatment",
            DistressAidKind::Food => "Food Rations",
            DistressAidKind::Water => "Water Supply",
            DistressAidKind::Repair => "Hull Repair",
            DistressAidKind::Recreation => "Recreation Facility",
            DistressAidKind::Sleep => "Sleep Quarters",
        }
    }

    pub fn short_name(self) -> &'static str {
        match self {
            DistressAidKind::Medical => "Med",
            DistressAidKind::Food => "Food",
            DistressAidKind::Water => "Water",
            DistressAidKind::Repair => "Repair",
            DistressAidKind::Recreation => "Rec",
            DistressAidKind::Sleep => "Sleep",
        }
    }

    pub fn payout(self) -> u16 {
        match self {
            DistressAidKind::Medical => 14,
            DistressAidKind::Food => 10,
            DistressAidKind::Water => 8,
            DistressAidKind::Repair => 16,
            DistressAidKind::Recreation => 9,
            DistressAidKind::Sleep => 8,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DistressCall {
    pub id: u32,
    pub vessel_name: String,
    pub survivors: u8,
    pub needs: Vec<DistressAidKind>,
    pub expires_in: f32,
}

impl DistressCall {
    pub fn aid_summary(&self) -> String {
        self.needs
            .iter()
            .map(|n| n.short_name())
            .collect::<Vec<_>>()
            .join("+")
    }

    pub fn estimated_payout(&self) -> u16 {
        self.needs.iter().map(|n| n.payout()).sum()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ActiveDistressMission {
    pub shuttle_id: u32,
    pub pad_id: u32,
    pub vessel_name: String,
    pub needs: Vec<DistressAidKind>,
    pub fulfilled: Vec<DistressAidKind>,
    pub time_left: f32,
    pub repair_progress: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TraderOffer {
    pub shuttle_id: u32,
    pub pad_id: u32,
    pub name: String,
    pub base_price_mult: f32,
    pub time_left: f32,
    pub stock: [u8; 12],
    pub sell_cart: [u8; 12],
    pub buy_cart: [u8; 12],
    pub patents: Vec<PatentKind>,
    pub selected_patents: Vec<PatentKind>,
}

impl TraderOffer {
    pub fn price_tier_label(&self) -> &'static str {
        if self.base_price_mult <= 0.85 {
            "Bargain Deals"
        } else if self.base_price_mult >= 1.20 {
            "Expensive"
        } else {
            "Fair Prices"
        }
    }

    pub fn effective_price_mult(&self, world: &World) -> f32 {
        let rep_bonus = if world.config.reputation_enabled {
            // Reputation 0 -> +12% markup, Reputation 100 -> -15% discount
            1.12 - (world.reputation.clamp(0.0, 100.0) / 100.0) * 0.27
        } else {
            1.0
        };
        (self.base_price_mult * rep_bonus).clamp(0.55, 1.85)
    }

    pub fn buy_price(&self, kind: ResourceKind, mult: f32) -> u16 {
        ((kind.base_value() as f32 * mult).round() as u16).max(1)
    }

    pub fn sell_price(&self, kind: ResourceKind, mult: f32) -> u16 {
        // Inverse mild scaling so cheap traders don't pay infinite prices
        let sell_mult = (0.72 / mult.sqrt()).clamp(0.45, 0.92);
        ((kind.base_value() as f32 * sell_mult).round() as u16).max(1)
    }

    pub fn patent_price(&self, pat: PatentKind, mult: f32) -> u16 {
        ((pat.base_price() as f32 * mult).round() as u16).max(10)
    }

    /// Positive = colony gains GalCreds; Negative = colony pays GalCreds.
    pub fn net_credit_delta(&self, mult: f32) -> i32 {
        let mut delta = 0i32;
        for (idx, &kind) in ResourceKind::TRADEABLE.iter().enumerate() {
            delta += (self.sell_cart[idx] as i32) * (self.sell_price(kind, mult) as i32);
            delta -= (self.buy_cart[idx] as i32) * (self.buy_price(kind, mult) as i32);
        }
        for &pat in &self.selected_patents {
            delta -= self.patent_price(pat, mult) as i32;
        }
        delta
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum AgentTask {
    Idle,
    Wander { target: Pos },
    SeekOxygen,
    SeekShelter,
    Eat { item_id: u32, table_pos: Option<Pos> },
    Drink { comp_id: u32 },
    Sleep { comp_id: u32 },
    Relax { comp_id: u32, timer: f32 },
    SeekHeal { comp_id: u32 },
    TreatPatient { patient_id: u32, bed_comp: u32, med_item: Option<u32> },
    RechargeBot { comp_id: u32 },
    DeliverToBuilding { item_id: u32, building_id: u32 },
    DeliverToComponent { item_id: u32, comp_id: u32, for_construction: bool },
    HaulToStorage { item_id: u32, dest: Pos },
    BuildBuilding { building_id: u32 },
    BuildComponent { comp_id: u32 },
    RepairBuilding { building_id: u32, spares_item: Option<u32> },
    RepairDistressShip { pad_id: u32, spares_item: Option<u32> },
    MineOre { building_id: u32 },
    OperateComponent { comp_id: u32 },
    ManConsole { comp_id: u32, timer: f32 },
    EquipGun { item_id: u32 },
    FightIntruder { target_id: u32 },
    IntruderRampage,
    TouristSightsee { target: Option<Pos>, timer: f32 },
    DepartToPad { pad_id: u32 },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Agent {
    pub id: u32,
    pub name: String,
    pub kind: AgentKind,
    pub pos: Pos,
    pub render_x: f32,
    pub render_y: f32,
    pub move_timer: f32,
    pub in_suit: bool,
    pub hostile: bool,
    pub disguised: bool,
    pub armed: bool,
    pub attack_cooldown: f32,
    pub is_tourist: bool,
    pub is_distress_guest: bool,
    pub home_pad_id: Option<u32>,
    pub stay_timer: f32,
    pub infected: bool,
    pub infection_timer: f32,
    pub health: f32,
    pub oxygen: f32,
    pub nutrition: f32,
    pub hydration: f32,
    pub sleep: f32,
    pub morale: f32,
    pub integrity: f32,
    pub carrying: Option<u32>,
    pub path: Vec<Pos>,
    pub task: AgentTask,
    pub status_text: String,
    pub idle_cooldown: f32,
}

impl Agent {
    pub fn move_speed(&self) -> f32 {
        match self.kind {
            AgentKind::Human(_) => {
                if self.in_suit {
                    3.2
                } else {
                    4.4
                }
            }
            AgentKind::Bot(BotKind::Carrier) => 5.0,
            AgentKind::Bot(BotKind::Worker) => 4.5,
            AgentKind::Bot(_) => 4.2,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct TileMeta {
    pub terrain: Terrain,
    pub building_id: Option<u32>,
    pub component_id: Option<u32>,
    pub is_wall: bool,
    pub is_door: bool,
    pub is_airlock: bool,
    pub is_interior: bool,
    pub is_pressurized: bool,
    pub walkable: bool,
}

impl TileMeta {
    pub fn new(terrain: Terrain) -> Self {
        Self {
            terrain,
            building_id: None,
            component_id: None,
            is_wall: false,
            is_door: false,
            is_airlock: false,
            is_interior: false,
            is_pressurized: false,
            walkable: terrain.is_walkable(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Chunk {
    pub tiles: Vec<TileMeta>,
}

impl Chunk {
    pub fn idx(lx: usize, ly: usize) -> usize {
        ly * (CHUNK_SIZE as usize) + lx
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StormKind {
    Dust,
    Electric,
}

impl StormKind {
    pub fn name(self) -> &'static str {
        match self {
            StormKind::Dust => "Dust Storm",
            StormKind::Electric => "Electric Storm",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum StormPhase {
    Clear,
    Warning {
        kind: StormKind,
        intensity: f32,
        time_left: f32,
    },
    Active {
        kind: StormKind,
        intensity: f32,
        time_left: f32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum EclipsePhase {
    None,
    Active { time_left: f32, duration: f32 },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EnvironmentState {
    pub day_time: f32,
    pub day_count: u32,
    pub wind_phase: f32,
    pub current_wind_factor: f32,
    pub storm_phase: StormPhase,
    pub next_storm_timer: f32,
    pub lightning_timer: f32,
    pub eclipse_phase: EclipsePhase,
    pub next_eclipse_timer: f32,
    pub next_meteor_timer: f32,
}

impl EnvironmentState {
    pub fn daylight_curve(&self, cfg: &GameConfig) -> f32 {
        if !cfg.day_night_enabled {
            return 1.0;
        }
        let s = (self.day_time * TAU).sin();
        ((s + 0.18) / 1.18).clamp(0.0, 1.0)
    }

    pub fn effective_solar_factor(&self, cfg: &GameConfig) -> f32 {
        let mut factor = self.daylight_curve(cfg) * cfg.solar_multiplier();
        if matches!(self.eclipse_phase, EclipsePhase::Active { .. }) {
            factor *= 0.08;
        }
        if let StormPhase::Active {
            kind, intensity, ..
        } = self.storm_phase
        {
            let reduction = match kind {
                StormKind::Dust => 0.50 + 0.20 * intensity.clamp(0.0, 1.0),
                StormKind::Electric => 0.40 + 0.20 * intensity.clamp(0.0, 1.0),
            };
            factor *= 1.0 - reduction;
        }
        factor.max(0.0)
    }

    pub fn effective_wind_factor(&self) -> f32 {
        self.current_wind_factor.max(0.05)
    }

    pub fn ambient_light(&self) -> f32 {
        let mut l = if matches!(self.eclipse_phase, EclipsePhase::Active { .. }) {
            0.22
        } else {
            let s = (self.day_time * TAU).sin();
            ((s + 0.35) / 1.35).clamp(0.18, 1.0)
        };
        if let StormPhase::Active { intensity, .. } = self.storm_phase {
            l *= 0.78 - 0.16 * intensity.clamp(0.0, 1.0);
        }
        l.clamp(0.15, 1.0)
    }

    pub fn time_label(&self, cfg: &GameConfig) -> &'static str {
        if matches!(self.eclipse_phase, EclipsePhase::Active { .. }) {
            return "ECLIPSE";
        }
        if !cfg.day_night_enabled {
            return "DAY";
        }
        let t = self.day_time;
        if t < 0.08 {
            "DAWN"
        } else if t < 0.42 {
            "DAY"
        } else if t < 0.54 {
            "DUSK"
        } else {
            "NIGHT"
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShuttleKind {
    Colonist,
    Tourist,
    Trader,
    DistressAid,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VisitorShuttle {
    pub id: u32,
    pub pad_id: u32,
    pub kind: ShuttleKind,
    pub large: bool,
    pub stay_timer: f32,
    pub is_hostile: bool,
    pub passengers_left: u8,
    pub spawn_timer: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IncomingMeteor {
    pub id: u32,
    pub target: Pos,
    pub time_to_impact: f32,
    pub max_time: f32,
    pub detected: bool,
}

#[derive(Clone, Debug)]
pub enum VisualEffect {
    LaserBeam {
        from: (f32, f32),
        to: (f32, f32),
        ttl: f32,
    },
    LightningBolt {
        target: (f32, f32),
        captured: bool,
        ttl: f32,
    },
    MeteorImpact {
        pos: (f32, f32),
        intercepted: bool,
        ttl: f32,
    },
    GunShot {
        from: (f32, f32),
        to: (f32, f32),
        ttl: f32,
    },
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ColonyStats {
    pub power_gen: f32,
    pub power_use: f32,
    pub power_stored: f32,
    pub power_cap: f32,
    pub water_gen: f32,
    pub water_use: f32,
    pub oxygen_cap: f32,
    pub oxygen_use: f32,
    pub colonist_count: usize,
    pub bot_count: usize,
    pub hostile_count: usize,
    pub infected_count: usize,
    pub guest_count: usize,
    pub resource_counts: [usize; 13],
    pub security_manned: bool,
    pub telescope_manned: bool,
    pub radio_manned: bool,
    pub telescope_count: usize,
    pub laser_count: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatsSeries {
    PowerNet,
    PowerStored,
    WaterNet,
    OxygenCap,
    Colonists,
    Reputation,
    Resource(ResourceKind),
}

impl StatsSeries {
    pub const ALL: [StatsSeries; 19] = [
        StatsSeries::PowerNet,
        StatsSeries::PowerStored,
        StatsSeries::WaterNet,
        StatsSeries::OxygenCap,
        StatsSeries::Colonists,
        StatsSeries::Reputation,
        StatsSeries::Resource(ResourceKind::Credit),
        StatsSeries::Resource(ResourceKind::Metal),
        StatsSeries::Resource(ResourceKind::Bioplastic),
        StatsSeries::Resource(ResourceKind::Ore),
        StatsSeries::Resource(ResourceKind::Starch),
        StatsSeries::Resource(ResourceKind::Vegetables),
        StatsSeries::Resource(ResourceKind::LabMeat),
        StatsSeries::Resource(ResourceKind::Meal),
        StatsSeries::Resource(ResourceKind::MedicinalPlant),
        StatsSeries::Resource(ResourceKind::MedicalSupplies),
        StatsSeries::Resource(ResourceKind::Spares),
        StatsSeries::Resource(ResourceKind::Semiconductors),
        StatsSeries::Resource(ResourceKind::Gun),
    ];

    pub fn name(self) -> &'static str {
        match self {
            StatsSeries::PowerNet => "Net Power (Gen - Use)",
            StatsSeries::PowerStored => "Stored Battery Energy",
            StatsSeries::WaterNet => "Net Water (Gen - Use)",
            StatsSeries::OxygenCap => "Oxygen Capacity",
            StatsSeries::Colonists => "Human Colonists",
            StatsSeries::Reputation => "Colony Reputation",
            StatsSeries::Resource(k) => k.name(),
        }
    }

    pub fn short_name(self) -> &'static str {
        match self {
            StatsSeries::PowerNet => "⚡ Power Net",
            StatsSeries::PowerStored => "■ Battery",
            StatsSeries::WaterNet => "≈ Water Net",
            StatsSeries::OxygenCap => "Θ O2 Cap",
            StatsSeries::Colonists => "☺ Colonists",
            StatsSeries::Reputation => "★ Reput.",
            StatsSeries::Resource(k) => k.short_name(),
        }
    }

    pub fn color(self) -> Color {
        match self {
            StatsSeries::PowerNet => pal::GOOD,
            StatsSeries::PowerStored => pal::WARN,
            StatsSeries::WaterNet => Color::rgb(82, 204, 250),
            StatsSeries::OxygenCap => Color::rgb(112, 232, 246),
            StatsSeries::Colonists => pal::UI_TEXT,
            StatsSeries::Reputation => Color::rgb(248, 212, 82),
            StatsSeries::Resource(k) => k.color(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HistorySample {
    pub time_secs: f32,
    pub power_net: f32,
    pub power_stored: f32,
    pub water_net: f32,
    pub oxygen_cap: f32,
    pub colonists: u16,
    pub reputation: f32,
    pub resources: [u16; 13],
}

impl HistorySample {
    pub fn value_for(&self, ser: StatsSeries) -> f32 {
        match ser {
            StatsSeries::PowerNet => self.power_net,
            StatsSeries::PowerStored => self.power_stored,
            StatsSeries::WaterNet => self.water_net,
            StatsSeries::OxygenCap => self.oxygen_cap,
            StatsSeries::Colonists => self.colonists as f32,
            StatsSeries::Reputation => self.reputation,
            StatsSeries::Resource(k) => self.resources[k.idx()] as f32,
        }
    }
}

#[derive(Clone, Debug)]
pub struct StatsViewState {
    pub series: StatsSeries,
    pub window_idx: usize,
    pub y_zoom_idx: usize,
}

impl Default for StatsViewState {
    fn default() -> Self {
        Self {
            series: StatsSeries::PowerNet,
            window_idx: 2,
            y_zoom_idx: 0,
        }
    }
}

impl StatsViewState {
    const WINDOWS: [(usize, &'static str); 5] = [
        (30, "2m"),
        (75, "5m"),
        (150, "10m"),
        (450, "30m"),
        (1800, "All"),
    ];
    const Y_SCALES: [(f32, &'static str); 5] = [
        (0.0, "Auto"),
        (0.5, "2x In"),
        (0.75, "1.3x"),
        (1.5, "1.5x Out"),
        (2.5, "2.5x Out"),
    ];

    pub fn step_time_window(&mut self, delta: i32) {
        let len = Self::WINDOWS.len() as i32;
        self.window_idx = (self.window_idx as i32 + delta).clamp(0, len - 1) as usize;
    }

    pub fn step_y_scale(&mut self, delta: i32) {
        let len = Self::Y_SCALES.len() as i32;
        self.y_zoom_idx = (self.y_zoom_idx as i32 + delta).clamp(0, len - 1) as usize;
    }

    pub fn window_samples(&self) -> usize {
        Self::WINDOWS[self.window_idx].0
    }

    pub fn window_label(&self) -> &'static str {
        Self::WINDOWS[self.window_idx].1
    }

    pub fn y_scale_multiplier(&self) -> f32 {
        Self::Y_SCALES[self.y_zoom_idx].0
    }

    pub fn y_scale_label(&self) -> &'static str {
        Self::Y_SCALES[self.y_zoom_idx].1
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LogEntry {
    pub day: u32,
    pub text: String,
    pub color: Color,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Select,
    PlaceBuilding(BuildingKind, BuildingTier),
    PlaceComponent(ComponentKind),
    Demolish,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selection {
    None,
    Building(u32),
    Component(u32),
    Agent(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiModal {
    None,
    NewGameConfig,
    Recruitment,
    Statistics,
    Trade,
    Distress,
    QuitConfirm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigTab {
    ModeAndCrew,
    CargoAndBots,
    EnvironmentAndRisks,
}

impl ConfigTab {
    pub const ALL: [ConfigTab; 3] = [
        ConfigTab::ModeAndCrew,
        ConfigTab::CargoAndBots,
        ConfigTab::EnvironmentAndRisks,
    ];

    pub fn name(self) -> &'static str {
        match self {
            ConfigTab::ModeAndCrew => "1. Mode, Ironman & Crew",
            ConfigTab::CargoAndBots => "2. Ship Cargo & Exact Bots",
            ConfigTab::EnvironmentAndRisks => "3. Planet, Weather & Hazards",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigEdit {
    ToggleGameMode,
    ToggleIronman,
    ToggleStartMode,
    StepMapSize(i32),
    AdjustCrew(i8),
    AdjustRolePm(usize, i16),
    AdjustBotRole(usize, i8),
    AdjustRes(usize, i8),
    ToggleDayNight,
    ToggleStorms,
    ToggleReputation,
    ToggleDynamicRaiders,
    AdjustSolarPm(i16),
    AdjustWindPm(i16),
    AdjustWindVarPm(i16),
    AdjustEclipsePm(i16),
    AdjustStormPm(i16),
    AdjustElectricSharePm(i16),
    AdjustMeteorPm(i16),
    AdjustVisitorPm(i16),
    AdjustTraderPm(i16),
    AdjustIntruderPm(i16),
    AdjustPlaguePm(i16),
    AdjustRaiderScalePm(i16),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiAction {
    TogglePause,
    ToggleMute,
    SetSpeed(u8),
    SaveGame,
    LoadGame,
    OpenConfigMenu,
    SelectConfigTab(ConfigTab),
    CloseModal,
    ConfirmSaveAndQuit,
    ConfirmQuitNoSave,
    ToggleRecruitPanel,
    ToggleStatsPanel,
    OpenTradeModal,
    OpenDistressModal,
    AcceptDistress,
    RejectDistress,
    TradeAdjustBuy(usize, i8),
    TradeAdjustSell(usize, i8),
    TradeTogglePatent(PatentKind),
    TradeClearCart,
    TradeExecute,
    StatsSelectSeries(StatsSeries),
    StatsStepTimeZoom(i32),
    StatsStepYZoom(i32),
    StartConfiguredGame,
    ApplyPlanetPreset(PlanetPreset),
    ConfigAction(ConfigEdit),
    ToggleAllowVisitors,
    AdjustMaxColonists(i8),
    AdjustRoleWeight(usize, i8),
    AdjustBotAirlockRange(i8),
    SelectCategory(BuildCategory),
    SelectBuildTier(BuildingTier),
    SelectBuildTool(BuildingKind),
    SelectComponentTool(ComponentKind),
    SelectDemolish,
    CancelTool,
    ToggleBuildingEnabled(u32),
    DemolishBuilding(u32),
    DemolishComponent(u32),
    CycleBotRecipe(u32),
}

#[derive(Clone, Debug)]
pub struct HoverInfo {
    pub title: String,
    pub title_color: Color,
    pub lines: Vec<(String, Color)>,
}

#[derive(Clone, Debug)]
pub struct UiButton {
    pub rect: Rect,
    pub action: UiAction,
    pub hover: Option<HoverInfo>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Camera {
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
}

impl Camera {
    pub fn default_colony() -> Self {
        Self {
            x: 0.5,
            y: 0.5,
            zoom: 1.12,
        }
    }

    pub fn tile_px(self) -> f32 {
        (BASE_TILE_PX * self.zoom).round().max(8.0)
    }

    pub fn world_to_screen(self, wx: f32, wy: f32, view_w: i32, view_h: i32) -> (f32, f32) {
        let t = self.tile_px();
        let sx = (wx - self.x) * t + (view_w as f32) * 0.5;
        let sy = (wy - self.y) * t + (view_h as f32) * 0.5;
        (sx, sy)
    }

    pub fn screen_to_world(self, sx: f32, sy: f32, view_w: i32, view_h: i32) -> (f32, f32) {
        let t = self.tile_px();
        let wx = (sx - (view_w as f32) * 0.5) / t + self.x;
        let wy = (sy - (view_h as f32) * 0.5) / t + self.y;
        (wx, wy)
    }

    pub fn screen_to_tile(self, sx: f32, sy: f32, view_w: i32, view_h: i32) -> Pos {
        let (wx, wy) = self.screen_to_world(sx, sy, view_w, view_h);
        Pos::new(wx.floor() as i32, wy.floor() as i32)
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct World {
    pub config: GameConfig,
    pub recruitment: RecruitmentPolicy,
    pub world_seed: u64,
    #[serde(skip)]
    pub chunks: HashMap<(i32, i32), Chunk>,
    pub buildings: Vec<Building>,
    pub components: Vec<Component>,
    pub items: Vec<ItemEntity>,
    pub agents: Vec<Agent>,
    pub shuttles: Vec<VisitorShuttle>,
    pub meteors: Vec<IncomingMeteor>,
    pub unlocked_patents: Vec<PatentKind>,
    pub active_trader: Option<TraderOffer>,
    pub pending_distress: Option<DistressCall>,
    pub active_distress: Option<ActiveDistressMission>,
    pub reputation: f32,
    pub history: Vec<HistorySample>,
    pub history_timer: f32,
    #[serde(skip)]
    pub effects: Vec<VisualEffect>,
    #[serde(skip)]
    pub pending_sfx: Vec<Sfx>,
    #[serde(skip)]
    pub links: Vec<(u32, u32)>,
    pub env: EnvironmentState,
    pub stats: ColonyStats,
    pub logs: Vec<LogEntry>,
    pub sim_time: f32,
    pub sim_speed: f32,
    pub paused: bool,
    pub next_id: u32,
    pub rng_state: u64,
    pub bot_counter: u32,
    pub visitor_timer: f32,
    pub trader_timer: f32,
    pub distress_timer: f32,
    #[serde(skip)]
    pub grid_dirty: bool,
    #[serde(skip)]
    pub network_timer: f32,
}

impl World {
    pub fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn play_sfx(&mut self, sfx: Sfx) {
        if self.pending_sfx.len() < 24 {
            self.pending_sfx.push(sfx);
        }
    }

    pub fn next_rand(&mut self) -> u64 {
        let mut x = self.rng_state;
        if x == 0 {
            x = 0x9E37_79B9_7F4A_7C15;
        }
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng_state = x;
        x
    }

    pub fn rand_f32(&mut self) -> f32 {
        ((self.next_rand() >> 40) as f32) / ((1u64 << 24) as f32)
    }

    pub fn rand_range(&mut self, max: usize) -> usize {
        if max == 0 {
            return 0;
        }
        (self.next_rand() as usize) % max
    }

    pub fn in_bounds(&self, p: Pos) -> bool {
        match self.config.map_size.half_bounds() {
            Some((hw, hh)) => p.x >= -hw && p.x < hw && p.y >= -hh && p.y < hh,
            None => true,
        }
    }

    pub fn ensure_chunk(&mut self, cx: i32, cy: i32) {
        if self.chunks.contains_key(&(cx, cy)) {
            return;
        }
        let mut tiles = Vec::with_capacity((CHUNK_SIZE * CHUNK_SIZE) as usize);
        let base_x = cx * CHUNK_SIZE;
        let base_y = cy * CHUNK_SIZE;
        for ly in 0..CHUNK_SIZE {
            for lx in 0..CHUNK_SIZE {
                let p = Pos::new(base_x + lx, base_y + ly);
                let terrain = deterministic_terrain(self.world_seed, self.config.map_size, p);
                tiles.push(TileMeta::new(terrain));
            }
        }
        self.chunks.insert((cx, cy), Chunk { tiles });
    }

    pub fn ensure_chunks_in_rect(&mut self, min_x: i32, min_y: i32, max_x: i32, max_y: i32) {
        let cmin_x = min_x.div_euclid(CHUNK_SIZE);
        let cmax_x = max_x.div_euclid(CHUNK_SIZE);
        let cmin_y = min_y.div_euclid(CHUNK_SIZE);
        let cmax_y = max_y.div_euclid(CHUNK_SIZE);
        for cy in cmin_y..=cmax_y {
            for cx in cmin_x..=cmax_x {
                self.ensure_chunk(cx, cy);
            }
        }
    }

    pub fn tile_at(&self, p: Pos) -> TileMeta {
        let cx = p.x.div_euclid(CHUNK_SIZE);
        let cy = p.y.div_euclid(CHUNK_SIZE);
        if let Some(chunk) = self.chunks.get(&(cx, cy)) {
            let lx = p.x.rem_euclid(CHUNK_SIZE) as usize;
            let ly = p.y.rem_euclid(CHUNK_SIZE) as usize;
            return chunk.tiles[Chunk::idx(lx, ly)];
        }
        TileMeta::new(deterministic_terrain(
            self.world_seed,
            self.config.map_size,
            p,
        ))
    }

    pub fn tile_mut(&mut self, p: Pos) -> &mut TileMeta {
        let cx = p.x.div_euclid(CHUNK_SIZE);
        let cy = p.y.div_euclid(CHUNK_SIZE);
        self.ensure_chunk(cx, cy);
        let lx = p.x.rem_euclid(CHUNK_SIZE) as usize;
        let ly = p.y.rem_euclid(CHUNK_SIZE) as usize;
        &mut self.chunks.get_mut(&(cx, cy)).unwrap().tiles[Chunk::idx(lx, ly)]
    }

    pub fn is_tier_unlocked(&self, kind: BuildingKind, tier: BuildingTier) -> bool {
        match kind.required_patent(tier) {
            None => true,
            Some(pat) => self.unlocked_patents.contains(&pat),
        }
    }

    /// Requires at least 1 built, powered Airlock physically connected to an interior dome/corridor.
    pub fn has_active_airlock(&self) -> bool {
        self.buildings.iter().any(|b| {
            if b.kind != BuildingKind::Airlock || !b.is_operational() {
                return false;
            }
            b.origin
                .neighbors4()
                .iter()
                .any(|&n| self.in_bounds(n) && self.tile_at(n).is_interior)
        })
    }

    pub fn available_resource_count(&self, kind: ResourceKind) -> usize {
        self.items
            .iter()
            .filter(|i| i.kind == kind && i.carried_by.is_none() && i.reserved_by.is_none())
            .count()
    }

    pub fn distress_aid_available(&self, aid: DistressAidKind) -> bool {
        match aid {
            DistressAidKind::Medical => {
                self.components.iter().any(|c| {
                    c.built
                        && c.kind == ComponentKind::MedicalBed
                        && self
                            .building(c.building_id)
                            .map(|b| b.is_operational())
                            .unwrap_or(false)
                }) && self.stats.resource_counts[ResourceKind::MedicalSupplies.idx()] > 0
            }
            DistressAidKind::Food => self.stats.resource_counts[ResourceKind::Meal.idx()] > 0,
            DistressAidKind::Water => self.components.iter().any(|c| {
                c.built
                    && c.kind == ComponentKind::WaterFountain
                    && self
                        .building(c.building_id)
                        .map(|b| b.is_operational())
                        .unwrap_or(false)
            }),
            DistressAidKind::Repair => self.stats.resource_counts[ResourceKind::Spares.idx()] > 0,
            DistressAidKind::Recreation => self.components.iter().any(|c| {
                c.built
                    && c.kind.is_relax_station()
                    && self
                        .building(c.building_id)
                        .map(|b| b.is_operational())
                        .unwrap_or(false)
            }),
            DistressAidKind::Sleep => self.components.iter().any(|c| {
                c.built
                    && c.kind == ComponentKind::Bunk
                    && self
                        .building(c.building_id)
                        .map(|b| b.pressurized)
                        .unwrap_or(false)
            }),
        }
    }

    /// Computes a wealth/prosperity index used to scale Endgame Raider Band sizes.
    pub fn colony_wealth_score(&self) -> f32 {
        let bld_score = self.buildings.iter().filter(|b| b.built).count() as f32 * 2.5;
        let pop_score = (self.stats.colonist_count + self.stats.bot_count) as f32 * 4.0;
        let res_score: f32 = ResourceKind::ALL
            .iter()
            .map(|&k| self.stats.resource_counts[k.idx()] as f32 * (k.base_value() as f32) * 0.12)
            .sum();
        bld_score + pop_score + res_score + (self.unlocked_patents.len() as f32 * 18.0)
    }

    pub fn disaster_imminent(&self) -> bool {
        !matches!(self.env.storm_phase, StormPhase::Clear)
            || self.meteors.iter().any(|m| m.detected)
    }

    pub fn building(&self, id: u32) -> Option<&Building> {
        self.buildings.iter().find(|b| b.id == id)
    }

    pub fn building_mut(&mut self, id: u32) -> Option<&mut Building> {
        self.buildings.iter_mut().find(|b| b.id == id)
    }

    pub fn component(&self, id: u32) -> Option<&Component> {
        self.components.iter().find(|c| c.id == id)
    }

    pub fn component_mut(&mut self, id: u32) -> Option<&mut Component> {
        self.components.iter_mut().find(|c| c.id == id)
    }

    pub fn item(&self, id: u32) -> Option<&ItemEntity> {
        self.items.iter().find(|i| i.id == id)
    }

    pub fn item_mut(&mut self, id: u32) -> Option<&mut ItemEntity> {
        self.items.iter_mut().find(|i| i.id == id)
    }

    pub fn agent(&self, id: u32) -> Option<&Agent> {
        self.agents.iter().find(|a| a.id == id)
    }

    pub fn agent_mut(&mut self, id: u32) -> Option<&mut Agent> {
        self.agents.iter_mut().find(|a| a.id == id)
    }

    pub fn push_log(&mut self, text: impl Into<String>, color: Color) {
        self.logs.push(LogEntry {
            day: self.env.day_count,
            text: text.into(),
            color,
        });
        if self.logs.len() > 70 {
            self.logs.remove(0);
        }
    }
}

/// Deterministic procedural terrain generator supporting both bounded and unlimited chunked worlds.
pub fn deterministic_terrain(seed: u64, map_size: MapSizePreset, p: Pos) -> Terrain {
    if let Some((hw, hh)) = map_size.half_bounds() {
        let on_edge = p.x <= -hw || p.x >= hw - 1 || p.y <= -hh || p.y >= hh - 1;
        let near_edge = p.x <= -hw + 2 || p.x >= hw - 3 || p.y <= -hh + 2 || p.y >= hh - 3;
        if on_edge {
            return Terrain::Mountain;
        }
        if near_edge && (hash_coords(seed, p.x, p.y) % 100) < 42 {
            return Terrain::Mountain;
        }
    }

    for &(ox, oy) in &[(11, 0), (-16, -6), (5, -14), (-9, 13)] {
        if p.x >= ox && p.x < ox + 3 && p.y >= oy && p.y < oy + 3 {
            return Terrain::OreVein;
        }
    }

    let dist_sq = p.x * p.x + p.y * p.y;
    if dist_sq <= 144 {
        let r = hash_coords(seed, p.x, p.y) % 100;
        return if r < 18 { Terrain::Rough } else { Terrain::Flat };
    }

    let cx = p.x.div_euclid(CHUNK_SIZE);
    let cy = p.y.div_euclid(CHUNK_SIZE);
    let lx = p.x.rem_euclid(CHUNK_SIZE);
    let ly = p.y.rem_euclid(CHUNK_SIZE);
    let ch = hash_coords(seed ^ 0xA5A5_1234, cx, cy);

    if (ch % 100) < 24 {
        let vx = ((ch >> 8) % 11) as i32 + 2;
        let vy = ((ch >> 16) % 11) as i32 + 2;
        if lx >= vx && lx < vx + 3 && ly >= vy && ly < vy + 3 {
            return Terrain::OreVein;
        }
    }

    if ((ch >> 24) % 100) < 38 {
        let mx = ((ch >> 32) % 10) as i32 + 3;
        let my = ((ch >> 40) % 10) as i32 + 3;
        let rad = (((ch >> 48) % 3) as i32) + 2;
        let dx = lx - mx;
        let dy = ly - my;
        let jitter = (hash_coords(seed ^ 0x77, p.x, p.y) % 3) as i32;
        if dx * dx + dy * dy <= rad * rad - jitter {
            return Terrain::Mountain;
        }
    }

    let r = hash_coords(seed, p.x, p.y) % 100;
    if r < 24 {
        Terrain::Rough
    } else {
        Terrain::Flat
    }
}

fn hash_coords(seed: u64, x: i32, y: i32) -> u64 {
    let mut h = seed ^ ((x as i64 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    h ^= (y as i64 as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^ (h >> 31)
}

pub fn count_delivered(list: &[(ResourceKind, u8)], kind: ResourceKind) -> u8 {
    list.iter()
        .find(|(k, _)| *k == kind)
        .map(|(_, c)| *c)
        .unwrap_or(0)
}

pub fn add_delivered(list: &mut Vec<(ResourceKind, u8)>, kind: ResourceKind) {
    if let Some((_, c)) = list.iter_mut().find(|(k, _)| *k == kind) {
        *c = c.saturating_add(1);
    } else {
        list.push((kind, 1));
    }
}

pub fn missing_from_cost(
    cost: &[(ResourceKind, u8)],
    delivered: &[(ResourceKind, u8)],
) -> Vec<(ResourceKind, u8)> {
    let mut missing = Vec::new();
    for &(res, req) in cost {
        let have = count_delivered(delivered, res);
        if have < req {
            missing.push((res, req - have));
        }
    }
    missing
}

