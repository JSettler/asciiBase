use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use serde::{Deserialize, Serialize};
use crate::sim;
use crate::types::{Camera, World};

pub const SAVE_FILE: &str = "asciiBase_save.json";
pub const IRONMAN_FILE: &str = "asciiBase_ironman.dat";
const SAVE_VERSION: u32 = 5;
const IRONMAN_MAGIC: &[u8; 8] = b"ABIM05\0\0";

const CIPHER_KEY: [u64; 4] = [
    0xA3F1_9C4B_7D2E_5019,
    0x4B82_E61D_C903_A754,
    0x91D4_28FA_3E67_B0C2,
    0x6E07_5A91_F2B8_4D3E,
];

#[derive(Serialize, Deserialize)]
struct SaveEnvelope {
    version: u32,
    camera: Camera,
    world: World,
}

pub fn delete_ironman_save() {
    if Path::new(IRONMAN_FILE).exists() {
        let _ = fs::remove_file(IRONMAN_FILE);
    }
}

/// Auto-loads on startup. Prioritizes an encrypted 2i Ironman save (and deletes it immediately
/// once loaded so save-scumming is prevented). Falls back to the standard JSON save.
pub fn auto_load_on_start() -> Option<Result<(World, Camera, bool), String>> {
    if Path::new(IRONMAN_FILE).exists() {
        return Some(load_and_consume_ironman().map(|(w, c)| (w, c, true)));
    }
    if Path::new(SAVE_FILE).exists() {
        return Some(load_standard().map(|(w, c)| (w, c, false)));
    }
    None
}

pub fn save_standard(world: &World, camera: Camera) -> Result<(), String> {
    let envelope = SaveEnvelope {
        version: SAVE_VERSION,
        camera,
        world: world.clone(),
    };
    let json = serde_json::to_string_pretty(&envelope)
        .map_err(|e| format!("Serialize error: {}", e))?;
    atomic_write(SAVE_FILE, json.as_bytes())
}

pub fn load_standard() -> Result<(World, Camera), String> {
    let text = fs::read_to_string(SAVE_FILE).map_err(|e| format!("Read error: {}", e))?;
    let mut envelope: SaveEnvelope =
        serde_json::from_str(&text).map_err(|e| format!("Parse error: {}", e))?;
    if envelope.version != SAVE_VERSION {
        return Err(format!(
            "Incompatible save version {} (expected {})",
            envelope.version, SAVE_VERSION
        ));
    }
    if envelope.world.config.is_ironman() {
        return Err("Ironman (2i) saves cannot be loaded from standard slots".to_string());
    }
    sim::post_load_init(&mut envelope.world);
    // In 2n (and 1n/3n) with Free Save-Scum RNG enabled, re-randomize the event stream on load
    // so upcoming randomized events are NOT pre-destined.
    if envelope.world.config.effective_free_savescum_rng() {
        sim::reseed_for_savescum(&mut envelope.world);
    }
    Ok((envelope.world, envelope.camera))
}

pub fn save_ironman(world: &World, camera: Camera) -> Result<(), String> {
    let envelope = SaveEnvelope {
        version: SAVE_VERSION,
        camera,
        world: world.clone(),
    };
    let plaintext =
        serde_json::to_vec(&envelope).map_err(|e| format!("Serialize error: {}", e))?;
    let now_nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x1234_5678_9ABC_DEF0);
    let nonce = mix64(
        now_nanos ^ world.rng_state ^ ((world.sim_time.to_bits() as u64) << 17) ^ world.world_seed,
    );
    let mut ciphertext = plaintext;
    apply_keystream(&mut ciphertext, nonce);
    let mac = compute_mac(nonce, &ciphertext);
    let mut blob = Vec::with_capacity(24 + ciphertext.len());
    blob.extend_from_slice(IRONMAN_MAGIC);
    blob.extend_from_slice(&nonce.to_le_bytes());
    blob.extend_from_slice(&mac.to_le_bytes());
    blob.extend_from_slice(&ciphertext);
    atomic_write(IRONMAN_FILE, &blob)
}

fn load_and_consume_ironman() -> Result<(World, Camera), String> {
    let blob = fs::read(IRONMAN_FILE).map_err(|e| format!("Read error: {}", e))?;
    if blob.len() < 25 {
        return Err("Corrupted Ironman save (file too short)".to_string());
    }
    if &blob[0..8] != IRONMAN_MAGIC {
        return Err("Invalid Ironman save header".to_string());
    }
    let nonce = u64::from_le_bytes(blob[8..16].try_into().unwrap());
    let stored_mac = u64::from_le_bytes(blob[16..24].try_into().unwrap());
    let mut payload = blob[24..].to_vec();
    let expected_mac = compute_mac(nonce, &payload);
    if stored_mac != expected_mac {
        return Err("Ironman save integrity check failed (tampered or corrupted)".to_string());
    }
    apply_keystream(&mut payload, nonce);
    let mut envelope: SaveEnvelope =
        serde_json::from_slice(&payload).map_err(|e| format!("Decrypt/parse error: {}", e))?;
    if envelope.version != SAVE_VERSION {
        return Err(format!(
            "Incompatible Ironman save version {} (expected {})",
            envelope.version, SAVE_VERSION
        ));
    }
    // 2i Ironman enforcement: delete save immediately upon loading & NEVER reseed precomputed RNG
    delete_ironman_save();
    envelope.world.paused = false;
    sim::post_load_init(&mut envelope.world);
    Ok((envelope.world, envelope.camera))
}

fn atomic_write(path: &str, bytes: &[u8]) -> Result<(), String> {
    let tmp_path = format!("{}.tmp", path);
    fs::write(&tmp_path, bytes).map_err(|e| format!("Write error: {}", e))?;
    if let Err(e) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(path);
        fs::rename(&tmp_path, path).map_err(|_| format!("Rename error: {}", e))?;
    }
    Ok(())
}

fn mix64(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn keystream_block(nonce: u64, counter: u64) -> [u8; 8] {
    let mut a = CIPHER_KEY[0] ^ nonce;
    let mut b = CIPHER_KEY[1].wrapping_add(counter);
    let mut c = CIPHER_KEY[2] ^ nonce.rotate_left(19);
    let mut d = CIPHER_KEY[3].wrapping_add(counter.rotate_left(31));
    for _ in 0..6 {
        a = a.wrapping_add(b);
        d = (d ^ a).rotate_left(16);
        c = c.wrapping_add(d);
        b = (b ^ c).rotate_left(12);
        a = a.wrapping_add(b);
        d = (d ^ a).rotate_left(8);
        c = c.wrapping_add(d);
        b = (b ^ c).rotate_left(7);
    }
    let out = a ^ b.rotate_left(13) ^ c.rotate_left(29) ^ d.rotate_left(47);
    out.to_le_bytes()
}

fn apply_keystream(data: &mut [u8], nonce: u64) {
    for (block_idx, chunk) in data.chunks_mut(8).enumerate() {
        let ks = keystream_block(nonce, block_idx as u64);
        for (b, k) in chunk.iter_mut().zip(ks.iter()) {
            *b ^= *k;
        }
    }
}

fn compute_mac(nonce: u64, ciphertext: &[u8]) -> u64 {
    let mut h = mix64(CIPHER_KEY[0] ^ nonce ^ CIPHER_KEY[3]);
    for &b in IRONMAN_MAGIC {
        h = (h ^ (b as u64)).wrapping_mul(0x0000_0100_0000_01B3);
    }
    for &b in &nonce.to_le_bytes() {
        h = (h ^ (b as u64)).wrapping_mul(0x0000_0100_0000_01B3);
    }
    for (i, &b) in ciphertext.iter().enumerate() {
        h = (h ^ (b as u64) ^ ((i as u64).wrapping_mul(0x9E37))).wrapping_mul(0x0000_0100_0000_01B3);
    }
    mix64(h ^ CIPHER_KEY[1] ^ (ciphertext.len() as u64))
}

