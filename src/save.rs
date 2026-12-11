use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::sim;
use crate::types::{Camera, World};

pub const SAVE_FILE: &str = "asciiBase_save.json";
const SAVE_VERSION: u32 = 2;

#[derive(Serialize, Deserialize)]
struct SaveEnvelope {
    version: u32,
    camera: Camera,
    world: World,
}

pub fn save_exists() -> bool {
    Path::new(SAVE_FILE).exists()
}

pub fn save_game(world: &World, camera: Camera) -> Result<(), String> {
    let envelope = SaveEnvelope {
        version: SAVE_VERSION,
        camera,
        world: world.clone(),
    };
    let json = serde_json::to_string_pretty(&envelope)
        .map_err(|e| format!("Serialize error: {}", e))?;

    // Write atomically via a temporary file so an interrupted exit never corrupts the save
    let tmp_path = format!("{}.tmp", SAVE_FILE);
    fs::write(&tmp_path, json).map_err(|e| format!("Write error: {}", e))?;
    if let Err(e) = fs::rename(&tmp_path, SAVE_FILE) {
        // Fallback on filesystems/Windows where rename over an existing file can fail
        let _ = fs::remove_file(SAVE_FILE);
        fs::rename(&tmp_path, SAVE_FILE).map_err(|_| format!("Rename error: {}", e))?;
    }
    Ok(())
}

pub fn load_game() -> Result<(World, Camera), String> {
    let text = fs::read_to_string(SAVE_FILE).map_err(|e| format!("Read error: {}", e))?;
    let mut envelope: SaveEnvelope =
        serde_json::from_str(&text).map_err(|e| format!("Parse error: {}", e))?;
    if envelope.version != SAVE_VERSION {
        return Err(format!(
            "Incompatible save version {} (expected {})",
            envelope.version, SAVE_VERSION
        ));
    }
    sim::post_load_init(&mut envelope.world);
    Ok((envelope.world, envelope.camera))
}

