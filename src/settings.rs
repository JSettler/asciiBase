use std::fs;
use std::time::Duration;
use serde::{Deserialize, Serialize};

pub const SETTINGS_FILE: &str = "asciiBase_settings.json";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSettings {
    /// Sound effects volume in percent (0..=150, default 85).
    pub sfx_volume: u8,
    pub muted: bool,
    /// Maximum frame rate in FPS (15..=300, or 0 for Unlimited; default 60).
    pub max_fps: u16,
    /// Display brightness in percent (50..=160, default 100).
    pub brightness_pct: u16,
    /// Gamma correction in hundredths (50 = 0.50 ..= 220 = 2.20, default 100 = 1.00).
    pub gamma_pct: u16,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            sfx_volume: 85,
            muted: false,
            max_fps: 60,
            brightness_pct: 100,
            gamma_pct: 100,
        }
    }
}

impl AppSettings {
    pub fn load_or_default() -> Self {
        let Ok(text) = fs::read_to_string(SETTINGS_FILE) else {
            return Self::default();
        };
        let mut s: Self = serde_json::from_str(&text).unwrap_or_default();
        s.clamp_all();
        s
    }

    pub fn save(&self) {
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(SETTINGS_FILE, json);
        }
    }

    pub fn clamp_all(&mut self) {
        self.sfx_volume = self.sfx_volume.min(150);
        if self.max_fps != 0 {
            self.max_fps = self.max_fps.clamp(15, 300);
        }
        self.brightness_pct = self.brightness_pct.clamp(50, 160);
        self.gamma_pct = self.gamma_pct.clamp(50, 220);
    }

    pub fn frame_duration(&self) -> Duration {
        if self.max_fps == 0 {
            Duration::from_micros(1_000)
        } else {
            Duration::from_micros(1_000_000 / (self.max_fps as u64).max(15))
        }
    }

    pub fn fps_label(&self) -> String {
        if self.max_fps == 0 {
            "Unlimited".to_string()
        } else {
            format!("{} FPS", self.max_fps)
        }
    }

    pub fn is_identity_color(&self) -> bool {
        self.brightness_pct == 100 && self.gamma_pct == 100
    }

    /// Precomputes a 256-entry RGB channel lookup table for fast brightness & gamma correction.
    pub fn build_color_lut(&self) -> [u8; 256] {
        let mut lut = [0u8; 256];
        let bright = (self.brightness_pct as f32) / 100.0;
        let inv_gamma = 1.0 / ((self.gamma_pct as f32) / 100.0).max(0.2);
        for (i, slot) in lut.iter_mut().enumerate() {
            let norm = (i as f32) / 255.0;
            let adjusted = (norm * bright).clamp(0.0, 1.0).powf(inv_gamma);
            *slot = (adjusted * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        lut
    }
}

