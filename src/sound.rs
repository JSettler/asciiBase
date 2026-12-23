use std::f32::consts::TAU;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;

const SAMPLE_RATE: u32 = 22_050;
const CHUNK_SAMPLES: usize = 256; // ~11.6 ms per mixed chunk for low-latency audio

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sfx {
    UiClick = 0,
    UiToggle = 1,
    PlaceBlueprint = 2,
    BuildComplete = 3,
    Demolish = 4,
    Error = 5,
    AlertWarn = 6,
    AlertDanger = 7,
    StormStart = 8,
    Lightning = 9,
    LaserFire = 10,
    MeteorImpact = 11,
    GunShot = 12,
    ShuttleLand = 13,
    TradeDeal = 14,
    DistressCall = 15,
    PlagueAlert = 16,
    PauseToggle = 17,
    MedRescue = 18,
    GameOver = 19,
}

impl Sfx {
    pub const COUNT: usize = 20;
}

enum AudioCmd {
    Play(Sfx),
    Shutdown,
}

struct SharedAudioParams {
    muted: AtomicBool,
    volume_pct: AtomicU16,
}

pub struct SoundEngine {
    tx: Option<Sender<AudioCmd>>,
    params: Arc<SharedAudioParams>,
    handle: Option<thread::JoinHandle<()>>,
}

impl SoundEngine {
    /// Synthesizes all 20 sound effects mathematically at GUI startup and launches
    /// a low-latency polyphonic software mixer thread.
    pub fn new(volume_pct: u8, muted: bool) -> Self {
        let bank = Arc::new(synthesize_all_sfx());
        let params = Arc::new(SharedAudioParams {
            muted: AtomicBool::new(muted),
            volume_pct: AtomicU16::new(volume_pct as u16),
        });
        let (tx, rx) = mpsc::channel::<AudioCmd>();
        let params_bg = Arc::clone(&params);
        let bank_bg = Arc::clone(&bank);
        let handle = thread::Builder::new()
            .name("asciiBase-audio".to_string())
            .spawn(move || audio_thread_main(rx, bank_bg, params_bg))
            .ok();
        Self {
            tx: Some(tx),
            params,
            handle,
        }
    }

    pub fn play(&self, sfx: Sfx) {
        if self.params.muted.load(Ordering::Relaxed)
            || self.params.volume_pct.load(Ordering::Relaxed) == 0
        {
            return;
        }
        if let Some(tx) = &self.tx {
            let _ = tx.send(AudioCmd::Play(sfx));
        }
    }

    pub fn set_volume(&self, volume_pct: u8) {
        self.params
            .volume_pct
            .store(volume_pct.min(150) as u16, Ordering::Relaxed);
    }

    pub fn set_muted(&self, muted: bool) {
        self.params.muted.store(muted, Ordering::Relaxed);
    }
}

impl Drop for SoundEngine {
    fn drop(&mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(AudioCmd::Shutdown);
        }
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

struct ActiveVoice {
    sfx: usize,
    cursor: usize,
}

fn mix_chunk(
    voices: &mut Vec<ActiveVoice>,
    bank: &[Vec<i16>],
    params: &SharedAudioParams,
    out: &mut [i16; CHUNK_SAMPLES],
) -> bool {
    let muted = params.muted.load(Ordering::Relaxed);
    let vol_pct = params.volume_pct.load(Ordering::Relaxed);
    if muted || vol_pct == 0 || voices.is_empty() {
        if muted {
            voices.clear();
        }
        return false;
    }
    let mut accum = [0i32; CHUNK_SAMPLES];
    for v in voices.iter_mut() {
        let samples = &bank[v.sfx];
        let avail = samples.len().saturating_sub(v.cursor);
        let n = avail.min(CHUNK_SAMPLES);
        for i in 0..n {
            accum[i] += samples[v.cursor + i] as i32;
        }
        v.cursor += n;
    }
    voices.retain(|v| v.cursor < bank[v.sfx].len());
    let vol = vol_pct as i32;
    for i in 0..CHUNK_SAMPLES {
        let s = (accum[i] * vol) / 100;
        out[i] = if s > 30_000 {
            30_000 + ((s - 30_000) / 4).min(2_767)
        } else if s < -30_000 {
            -30_000 - ((-s - 30_000) / 4).min(2_767)
        } else {
            s
        } as i16;
    }
    true
}

fn drain_commands(rx: &Receiver<AudioCmd>, voices: &mut Vec<ActiveVoice>) -> bool {
    while let Ok(cmd) = rx.try_recv() {
        match cmd {
            AudioCmd::Play(sfx) => {
                if voices.len() < 16 {
                    voices.push(ActiveVoice {
                        sfx: sfx as usize,
                        cursor: 0,
                    });
                }
            }
            AudioCmd::Shutdown => return true,
        }
    }
    false
}

#[cfg(target_os = "linux")]
fn try_run_pulse_simple(
    rx: &Receiver<AudioCmd>,
    bank: &[Vec<i16>],
    params: &SharedAudioParams,
) -> bool {
    use std::ffi::{c_char, c_void};
    use std::mem::transmute;
    use std::ptr::null;

    const RTLD_LAZY: i32 = 1;
    const PA_SAMPLE_S16LE: i32 = 3;
    const PA_STREAM_PLAYBACK: i32 = 1;

    #[repr(C)]
    struct PaSampleSpec {
        format: i32,
        rate: u32,
        channels: u8,
    }

    #[repr(C)]
    struct PaBufferAttr {
        maxlength: u32,
        tlength: u32,
        prebuf: u32,
        minreq: u32,
        fragsize: u32,
    }

    #[link(name = "dl")]
    extern "C" {
        fn dlopen(filename: *const c_char, flags: i32) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        fn dlclose(handle: *mut c_void) -> i32;
    }

    type PaSimpleNewFn = unsafe extern "C" fn(
        *const c_char,
        *const c_char,
        i32,
        *const c_char,
        *const c_char,
        *const PaSampleSpec,
        *const c_void,
        *const PaBufferAttr,
        *mut i32,
    ) -> *mut c_void;
    type PaSimpleWriteFn = unsafe extern "C" fn(*mut c_void, *const c_void, usize, *mut i32) -> i32;
    type PaSimpleFreeFn = unsafe extern "C" fn(*mut c_void);

    let lib = unsafe { dlopen(b"libpulse-simple.so.0\0".as_ptr() as *const c_char, RTLD_LAZY) };
    if lib.is_null() {
        return false;
    }

    let sym_new = unsafe { dlsym(lib, b"pa_simple_new\0".as_ptr() as *const c_char) };
    let sym_write = unsafe { dlsym(lib, b"pa_simple_write\0".as_ptr() as *const c_char) };
    let sym_free = unsafe { dlsym(lib, b"pa_simple_free\0".as_ptr() as *const c_char) };
    if sym_new.is_null() || sym_write.is_null() || sym_free.is_null() {
        unsafe {
            dlclose(lib);
        }
        return false;
    }

    let pa_new: PaSimpleNewFn = unsafe { transmute(sym_new) };
    let pa_write: PaSimpleWriteFn = unsafe { transmute(sym_write) };
    let pa_free: PaSimpleFreeFn = unsafe { transmute(sym_free) };

    let ss = PaSampleSpec {
        format: PA_SAMPLE_S16LE,
        rate: SAMPLE_RATE,
        channels: 1,
    };
    // ~23ms target latency, 46ms hard ceiling -> zero pipe queuing, zero clock drift
    let attr = PaBufferAttr {
        maxlength: (CHUNK_SAMPLES * 2 * 4) as u32,
        tlength: (CHUNK_SAMPLES * 2 * 2) as u32,
        prebuf: (CHUNK_SAMPLES * 2) as u32,
        minreq: (CHUNK_SAMPLES) as u32,
        fragsize: u32::MAX,
    };

    let mut err: i32 = 0;
    let stream = unsafe {
        pa_new(
            null(),
            b"asciiBase\0".as_ptr() as *const c_char,
            PA_STREAM_PLAYBACK,
            null(),
            b"SFX\0".as_ptr() as *const c_char,
            &ss,
            null(),
            &attr,
            &mut err,
        )
    };
    if stream.is_null() {
        unsafe {
            dlclose(lib);
        }
        return false;
    }

    let mut voices: Vec<ActiveVoice> = Vec::with_capacity(16);
    let mut pcm = [0i16; CHUNK_SAMPLES];
    let mut raw = [0u8; CHUNK_SAMPLES * 2];
    let silence = [0u8; CHUNK_SAMPLES * 2];

    loop {
        if drain_commands(rx, &mut voices) {
            break;
        }
        let buf_ptr = if mix_chunk(&mut voices, bank, params, &mut pcm) {
            for (i, &s) in pcm.iter().enumerate() {
                let b = s.to_le_bytes();
                raw[i * 2] = b[0];
                raw[i * 2 + 1] = b[1];
            }
            raw.as_ptr() as *const c_void
        } else {
            silence.as_ptr() as *const c_void
        };

        // pa_simple_write blocks directly on the audio server clock (zero drift, zero lag)
        let rc = unsafe { pa_write(stream, buf_ptr, CHUNK_SAMPLES * 2, &mut err) };
        if rc < 0 {
            break;
        }
    }

    unsafe {
        pa_free(stream);
        dlclose(lib);
    }
    true
}

#[cfg(target_os = "linux")]
fn audio_thread_main(
    rx: Receiver<AudioCmd>,
    bank: Arc<Vec<Vec<i16>>>,
    params: Arc<SharedAudioParams>,
) {
    // Primary path: direct libpulse-simple (PulseAudio / PipeWire-Pulse) with zero pipe buffering
    if try_run_pulse_simple(&rx, &bank, &params) {
        return;
    }

    // Fallback path if libpulse-simple.so.0 is unavailable: paplay / aplay subprocess
    use std::io::Write;
    use std::process::{Child, Command, Stdio};
    use std::time::{Duration, Instant};

    let mut child: Option<Child> = Command::new("paplay")
        .env("PULSE_LATENCY_MSEC", "20")
        .args([
            "--raw",
            "--rate=22050",
            "--channels=1",
            "--format=s16le",
            "--latency-msec=20",
            "--process-time-msec=10",
            "--client-name=asciiBase",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .or_else(|_| {
            Command::new("aplay")
                .args([
                    "-q",
                    "-f",
                    "S16_LE",
                    "-r",
                    "22050",
                    "-c",
                    "1",
                    "-t",
                    "raw",
                    "--buffer-time=30000",
                    "--period-time=10000",
                ])
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
        })
        .ok();

    let Some(ref mut proc_child) = child else {
        while let Ok(cmd) = rx.recv() {
            if matches!(cmd, AudioCmd::Shutdown) {
                break;
            }
        }
        return;
    };

    let mut stdin = proc_child.stdin.take();
    let mut voices: Vec<ActiveVoice> = Vec::with_capacity(16);
    let mut pcm = [0i16; CHUNK_SAMPLES];
    let mut raw = [0u8; CHUNK_SAMPLES * 2];
    let silence = [0u8; CHUNK_SAMPLES * 2];
    let chunk_dur =
        Duration::from_micros(((CHUNK_SAMPLES as u64) * 1_000_000) / SAMPLE_RATE as u64);
    let mut next_tick = Instant::now();

    loop {
        if drain_commands(&rx, &mut voices) {
            break;
        }
        let slice = if mix_chunk(&mut voices, &bank, &params, &mut pcm) {
            for (i, &s) in pcm.iter().enumerate() {
                let b = s.to_le_bytes();
                raw[i * 2] = b[0];
                raw[i * 2 + 1] = b[1];
            }
            &raw[..]
        } else {
            &silence[..]
        };
        if let Some(ref mut pipe) = stdin {
            if pipe.write_all(slice).is_err() || pipe.flush().is_err() {
                break;
            }
        } else {
            break;
        }
        next_tick += chunk_dur;
        let now = Instant::now();
        if next_tick > now {
            thread::sleep(next_tick - now);
        } else if now.duration_since(next_tick) > Duration::from_millis(30) {
            next_tick = now;
        }
    }
    drop(stdin);
    let _ = proc_child.kill();
    let _ = proc_child.wait();
}

#[cfg(target_os = "windows")]
fn audio_thread_main(
    rx: Receiver<AudioCmd>,
    bank: Arc<Vec<Vec<i16>>>,
    params: Arc<SharedAudioParams>,
) {
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr::null_mut;
    use std::time::Duration;

    const WAVE_MAPPER: u32 = 0xFFFF_FFFF;
    const WAVE_FORMAT_PCM: u16 = 1;
    const WHDR_DONE: u32 = 0x0000_0001;

    #[repr(C)]
    struct WaveFormatEx {
        w_format_tag: u16,
        n_channels: u16,
        n_samples_per_sec: u32,
        n_avg_bytes_per_sec: u32,
        n_block_align: u16,
        w_bits_per_sample: u16,
        cb_size: u16,
    }
    #[repr(C)]
    struct WaveHdr {
        lp_data: *mut u8,
        dw_buffer_length: u32,
        dw_bytes_recorded: u32,
        dw_user: usize,
        dw_flags: u32,
        dw_loops: u32,
        lp_next: *mut WaveHdr,
        reserved: usize,
    }
    #[link(name = "winmm")]
    extern "system" {
        fn waveOutOpen(
            phwo: *mut *mut c_void,
            u_device_id: u32,
            pwfx: *const WaveFormatEx,
            dw_callback: usize,
            dw_instance: usize,
            fdw_open: u32,
        ) -> u32;
        fn waveOutPrepareHeader(hwo: *mut c_void, pwh: *mut WaveHdr, cbwh: u32) -> u32;
        fn waveOutWrite(hwo: *mut c_void, pwh: *mut WaveHdr, cbwh: u32) -> u32;
        fn waveOutUnprepareHeader(hwo: *mut c_void, pwh: *mut WaveHdr, cbwh: u32) -> u32;
        fn waveOutReset(hwo: *mut c_void) -> u32;
        fn waveOutClose(hwo: *mut c_void) -> u32;
    }

    let wfx = WaveFormatEx {
        w_format_tag: WAVE_FORMAT_PCM,
        n_channels: 1,
        n_samples_per_sec: SAMPLE_RATE,
        n_avg_bytes_per_sec: SAMPLE_RATE * 2,
        n_block_align: 2,
        w_bits_per_sample: 16,
        cb_size: 0,
    };
    let mut hwo: *mut c_void = null_mut();
    let open_res = unsafe { waveOutOpen(&mut hwo, WAVE_MAPPER, &wfx, 0, 0, 0) };
    if open_res != 0 || hwo.is_null() {
        while let Ok(cmd) = rx.recv() {
            if matches!(cmd, AudioCmd::Shutdown) {
                break;
            }
        }
        return;
    }

    const NUM_BUFS: usize = 4;
    let mut bufs: Vec<Box<[u8; CHUNK_SAMPLES * 2]>> = (0..NUM_BUFS)
        .map(|_| Box::new([0u8; CHUNK_SAMPLES * 2]))
        .collect();
    let mut hdrs: Vec<Box<WaveHdr>> = bufs
        .iter_mut()
        .map(|b| {
            Box::new(WaveHdr {
                lp_data: b.as_mut_ptr(),
                dw_buffer_length: (CHUNK_SAMPLES * 2) as u32,
                dw_bytes_recorded: 0,
                dw_user: 0,
                dw_flags: 0,
                dw_loops: 0,
                lp_next: null_mut(),
                reserved: 0,
            })
        })
        .collect();
    let hdr_sz = size_of::<WaveHdr>() as u32;
    for h in &mut hdrs {
        unsafe {
            waveOutPrepareHeader(hwo, &mut **h, hdr_sz);
            waveOutWrite(hwo, &mut **h, hdr_sz);
        }
    }

    let mut voices: Vec<ActiveVoice> = Vec::with_capacity(16);
    let mut pcm = [0i16; CHUNK_SAMPLES];
    'outer: loop {
        if drain_commands(&rx, &mut voices) {
            break 'outer;
        }
        let mut submitted = false;
        for idx in 0..NUM_BUFS {
            let done = unsafe { (hdrs[idx].dw_flags & WHDR_DONE) != 0 };
            if done {
                if drain_commands(&rx, &mut voices) {
                    break 'outer;
                }
                let dst = &mut *bufs[idx];
                if mix_chunk(&mut voices, &bank, &params, &mut pcm) {
                    for (i, &s) in pcm.iter().enumerate() {
                        let b = s.to_le_bytes();
                        dst[i * 2] = b[0];
                        dst[i * 2 + 1] = b[1];
                    }
                } else {
                    dst.fill(0);
                }
                unsafe {
                    waveOutWrite(hwo, &mut *hdrs[idx], hdr_sz);
                }
                submitted = true;
            }
        }
        if !submitted {
            thread::sleep(Duration::from_millis(4));
        }
    }
    unsafe {
        waveOutReset(hwo);
        for h in &mut hdrs {
            waveOutUnprepareHeader(hwo, &mut **h, hdr_sz);
        }
        waveOutClose(hwo);
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
fn audio_thread_main(
    rx: Receiver<AudioCmd>,
    _bank: Arc<Vec<Vec<i16>>>,
    _params: Arc<SharedAudioParams>,
) {
    while let Ok(cmd) = rx.recv() {
        if matches!(cmd, AudioCmd::Shutdown) {
            break;
        }
    }
}

// ============================================================================
// Procedural Sound Synthesis (Calculated Once at GUI Startup)
// ============================================================================

fn synthesize_all_sfx() -> Vec<Vec<i16>> {
    let mut bank = Vec::with_capacity(Sfx::COUNT);
    bank.push(synth_ui_click());
    bank.push(synth_ui_toggle());
    bank.push(synth_place_blueprint());
    bank.push(synth_build_complete());
    bank.push(synth_demolish());
    bank.push(synth_error());
    bank.push(synth_alert_warn());
    bank.push(synth_alert_danger());
    bank.push(synth_storm_start());
    bank.push(synth_lightning());
    bank.push(synth_laser_fire());
    bank.push(synth_meteor_impact());
    bank.push(synth_gun_shot());
    bank.push(synth_shuttle_land());
    bank.push(synth_trade_deal());
    bank.push(synth_distress_call());
    bank.push(synth_plague_alert());
    bank.push(synth_pause_toggle());
    bank.push(synth_med_rescue());
    bank.push(synth_game_over());
    bank
}

fn next_noise(state: &mut u32) -> f32 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *state = x;
    ((x as f32) / (u32::MAX as f32)) * 2.0 - 1.0
}

fn to_pcm(samples: &[f32], gain: f32) -> Vec<i16> {
    samples
        .iter()
        .map(|&s| (s * gain).clamp(-1.0, 1.0) * 32_000.0)
        .map(|v| v as i16)
        .collect()
}

fn synth_ui_click() -> Vec<i16> {
    let n = (SAMPLE_RATE as f32 * 0.032) as usize;
    let mut out = vec![0.0f32; n];
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let env = (-t * 130.0).exp();
        let freq = 1350.0 - 450.0 * (t / 0.032);
        *s = (TAU * freq * t).sin() * env;
    }
    to_pcm(&out, 0.24)
}

fn synth_ui_toggle() -> Vec<i16> {
    let n = (SAMPLE_RATE as f32 * 0.075) as usize;
    let mut out = vec![0.0f32; n];
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let freq = if t < 0.035 { 620.0 } else { 940.0 };
        let env = (1.0 - t / 0.075).max(0.0);
        *s = (TAU * freq * t).sin() * env;
    }
    to_pcm(&out, 0.24)
}

fn synth_place_blueprint() -> Vec<i16> {
    let n = (SAMPLE_RATE as f32 * 0.13) as usize;
    let mut out = vec![0.0f32; n];
    let mut phase = 0.0f32;
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let p = t / 0.13;
        let freq = 420.0 + 520.0 * p;
        phase += TAU * freq / SAMPLE_RATE as f32;
        let env = (p * 12.0).min(1.0) * (1.0 - p);
        *s = (phase.sin() * 0.7 + (phase * 2.0).sin() * 0.3) * env;
    }
    to_pcm(&out, 0.30)
}

fn synth_build_complete() -> Vec<i16> {
    let notes = [523.25f32, 659.25, 783.99, 1046.5];
    let dur = 0.36;
    let n = (SAMPLE_RATE as f32 * dur) as usize;
    let mut out = vec![0.0f32; n];
    for (k, &freq) in notes.iter().enumerate() {
        let start = (k as f32 * 0.065 * SAMPLE_RATE as f32) as usize;
        for i in start..n {
            let lt = (i - start) as f32 / SAMPLE_RATE as f32;
            let env = (lt * 45.0).min(1.0) * (-lt * 9.5).exp();
            out[i] += (TAU * freq * lt).sin() * 0.35 * env;
        }
    }
    to_pcm(&out, 0.34)
}

fn synth_demolish() -> Vec<i16> {
    let dur = 0.24;
    let n = (SAMPLE_RATE as f32 * dur) as usize;
    let mut out = vec![0.0f32; n];
    let mut rng = 0x1337_BEEFu32;
    let mut lp = 0.0f32;
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let p = t / dur;
        let noise = next_noise(&mut rng);
        lp = lp * 0.78 + noise * 0.22;
        let thud = (TAU * (150.0 - 95.0 * p) * t).sin();
        let env = (-t * 11.0).exp();
        *s = (thud * 0.55 + lp * 0.65) * env;
    }
    to_pcm(&out, 0.42)
}

fn synth_error() -> Vec<i16> {
    let dur = 0.19;
    let n = (SAMPLE_RATE as f32 * dur) as usize;
    let mut out = vec![0.0f32; n];
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let pulse = if t > 0.075 && t < 0.105 { 0.0 } else { 1.0 };
        let env = (1.0 - t / dur).max(0.0) * pulse;
        let sq = (TAU * 185.0 * t).sin().clamp(-0.6, 0.6);
        *s = sq * env;
    }
    to_pcm(&out, 0.32)
}

fn synth_alert_warn() -> Vec<i16> {
    let dur = 0.42;
    let n = (SAMPLE_RATE as f32 * dur) as usize;
    let mut out = vec![0.0f32; n];
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let beat = (t % 0.21) / 0.21;
        let gate = if beat < 0.72 { 1.0 } else { 0.0 };
        let freq = 580.0 + 180.0 * beat;
        *s = (TAU * freq * t).sin() * gate * 0.75;
    }
    to_pcm(&out, 0.30)
}

fn synth_alert_danger() -> Vec<i16> {
    let dur = 0.54;
    let n = (SAMPLE_RATE as f32 * dur) as usize;
    let mut out = vec![0.0f32; n];
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let beat = (t % 0.18) / 0.18;
        let gate = if beat < 0.78 { 1.0 } else { 0.0 };
        let freq = 760.0 + 260.0 * (1.0 - beat);
        let wave = (TAU * freq * t).sin() * 0.7 + (TAU * freq * 1.5 * t).sin() * 0.3;
        *s = wave * gate;
    }
    to_pcm(&out, 0.34)
}

fn synth_storm_start() -> Vec<i16> {
    let dur = 0.70;
    let n = (SAMPLE_RATE as f32 * dur) as usize;
    let mut out = vec![0.0f32; n];
    let mut rng = 0xCAFE_1234u32;
    let mut lp = 0.0f32;
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let p = t / dur;
        let alpha = 0.05 + 0.18 * (p * std::f32::consts::PI).sin();
        lp = lp * (1.0 - alpha) + next_noise(&mut rng) * alpha;
        let env = (p * std::f32::consts::PI).sin();
        *s = lp * env * 2.2;
    }
    to_pcm(&out, 0.36)
}

fn synth_lightning() -> Vec<i16> {
    let dur = 0.58;
    let n = (SAMPLE_RATE as f32 * dur) as usize;
    let mut out = vec![0.0f32; n];
    let mut rng = 0xDEAD_BEEFu32;
    let mut lp = 0.0f32;
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let raw = next_noise(&mut rng);
        lp = lp * 0.90 + raw * 0.10;
        let crack = if t < 0.045 {
            raw * (1.0 - t / 0.045)
        } else {
            0.0
        };
        let rumble = lp * (-t * 4.2).exp() * 2.2;
        let zap = (TAU * (980.0 - 700.0 * (t / dur)) * t).sin() * (-t * 28.0).exp() * 0.5;
        *s = crack * 0.85 + rumble * 0.75 + zap;
    }
    to_pcm(&out, 0.48)
}

fn synth_laser_fire() -> Vec<i16> {
    let dur = 0.28;
    let n = (SAMPLE_RATE as f32 * dur) as usize;
    let mut out = vec![0.0f32; n];
    let mut phase = 0.0f32;
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let p = t / dur;
        let freq = 1950.0 * (0.14f32).powf(p);
        phase += TAU * freq / SAMPLE_RATE as f32;
        let env = (1.0 - p).powf(0.8);
        *s = (phase.sin() * 0.75 + (phase * 2.0).sin() * 0.25) * env;
    }
    to_pcm(&out, 0.36)
}

fn synth_meteor_impact() -> Vec<i16> {
    let dur = 0.65;
    let n = (SAMPLE_RATE as f32 * dur) as usize;
    let mut out = vec![0.0f32; n];
    let mut rng = 0x9876_5432u32;
    let mut lp = 0.0f32;
    let mut phase = 0.0f32;
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let p = t / dur;
        let freq = 125.0 * (0.28f32).powf(p);
        phase += TAU * freq / SAMPLE_RATE as f32;
        lp = lp * 0.85 + next_noise(&mut rng) * 0.15;
        let boom = phase.sin() * (-t * 5.5).exp();
        let debris = lp * (-t * 4.5).exp() * 1.9;
        *s = boom * 0.85 + debris * 0.65;
    }
    to_pcm(&out, 0.52)
}

fn synth_gun_shot() -> Vec<i16> {
    let dur = 0.11;
    let n = (SAMPLE_RATE as f32 * dur) as usize;
    let mut out = vec![0.0f32; n];
    let mut phase = 0.0f32;
    let mut rng = 0x55AA_1234u32;
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let p = t / dur;
        let freq = 1480.0 * (0.20f32).powf(p);
        phase += TAU * freq / SAMPLE_RATE as f32;
        let env = (-t * 28.0).exp();
        *s = (phase.sin() * 0.72 + next_noise(&mut rng) * 0.28) * env;
    }
    to_pcm(&out, 0.30)
}

fn synth_shuttle_land() -> Vec<i16> {
    let dur = 0.52;
    let n = (SAMPLE_RATE as f32 * dur) as usize;
    let mut out = vec![0.0f32; n];
    let mut rng = 0x4242_9999u32;
    let mut lp = 0.0f32;
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let p = t / dur;
        lp = lp * 0.82 + next_noise(&mut rng) * 0.18;
        let hum = (TAU * (240.0 - 150.0 * p) * t).sin() * 0.45;
        let env = (p * 10.0).min(1.0) * (1.0 - p);
        *s = (lp * 1.4 + hum) * env;
    }
    to_pcm(&out, 0.34)
}

fn synth_trade_deal() -> Vec<i16> {
    let notes = [880.0f32, 1174.66, 1760.0];
    let dur = 0.30;
    let n = (SAMPLE_RATE as f32 * dur) as usize;
    let mut out = vec![0.0f32; n];
    for (k, &freq) in notes.iter().enumerate() {
        let start = (k as f32 * 0.055 * SAMPLE_RATE as f32) as usize;
        for i in start..n {
            let lt = (i - start) as f32 / SAMPLE_RATE as f32;
            let env = (-lt * 14.0).exp();
            out[i] += (TAU * freq * lt).sin() * 0.40 * env;
        }
    }
    to_pcm(&out, 0.32)
}

fn synth_distress_call() -> Vec<i16> {
    let dur = 0.52;
    let n = (SAMPLE_RATE as f32 * dur) as usize;
    let mut out = vec![0.0f32; n];
    let beeps = [(0.00f32, 0.06f32), (0.09, 0.15), (0.18, 0.30), (0.35, 0.47)];
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let active = beeps.iter().any(|&(a, b)| t >= a && t <= b);
        if active {
            *s = (TAU * 1080.0 * t).sin() * 0.75;
        }
    }
    to_pcm(&out, 0.28)
}

fn synth_plague_alert() -> Vec<i16> {
    let dur = 0.48;
    let n = (SAMPLE_RATE as f32 * dur) as usize;
    let mut out = vec![0.0f32; n];
    let mut phase = 0.0f32;
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let p = t / dur;
        let warble = 390.0 - 130.0 * p + 42.0 * (TAU * 11.0 * t).sin();
        phase += TAU * warble / SAMPLE_RATE as f32;
        let env = (p * 12.0).min(1.0) * (1.0 - p);
        *s = phase.sin() * env;
    }
    to_pcm(&out, 0.34)
}

fn synth_pause_toggle() -> Vec<i16> {
    let dur = 0.055;
    let n = (SAMPLE_RATE as f32 * dur) as usize;
    let mut out = vec![0.0f32; n];
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let env = (-t * 65.0).exp();
        *s = (TAU * 520.0 * t).sin() * env;
    }
    to_pcm(&out, 0.26)
}

fn synth_med_rescue() -> Vec<i16> {
    let dur = 0.44;
    let n = (SAMPLE_RATE as f32 * dur) as usize;
    let mut out = vec![0.0f32; n];
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let freq = if (t % 0.22) < 0.11 { 740.0 } else { 987.77 };
        let env = (1.0 - t / dur).powf(0.4);
        *s = (TAU * freq * t).sin() * env * 0.72;
    }
    to_pcm(&out, 0.30)
}

fn synth_game_over() -> Vec<i16> {
    let notes = [392.0f32, 349.23, 311.13, 261.63];
    let dur = 0.85;
    let n = (SAMPLE_RATE as f32 * dur) as usize;
    let mut out = vec![0.0f32; n];
    for (k, &freq) in notes.iter().enumerate() {
        let start = (k as f32 * 0.18 * SAMPLE_RATE as f32) as usize;
        for i in start..n {
            let lt = (i - start) as f32 / SAMPLE_RATE as f32;
            let env = (lt * 25.0).min(1.0) * (-lt * 4.5).exp();
            out[i] +=
                ((TAU * freq * lt).sin() * 0.7 + (TAU * freq * 0.5 * lt).sin() * 0.3) * env * 0.45;
        }
    }
    to_pcm(&out, 0.42)
}

