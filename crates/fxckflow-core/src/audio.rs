//! Audio metering, leading-silence detection, chunk batching, and WAV framing
//! for 16-bit signed little-endian PCM capture.

/// Standard speech ASR audio format parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioConfig {
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub bits_per_sample: u16,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            sample_rate_hz: 16_000,
            channels: 1,
            bits_per_sample: 16,
        }
    }
}

impl AudioConfig {
    /// Bytes per second of uncompressed PCM audio.
    pub const fn bytes_per_second(&self) -> u32 {
        self.sample_rate_hz * (self.channels as u32) * ((self.bits_per_sample as u32) / 8)
    }

    /// Bytes per millisecond of uncompressed PCM audio.
    pub const fn bytes_per_ms(&self) -> f64 {
        (self.bytes_per_second() as f64) / 1000.0
    }
}

/// Adaptive noise-floor audio level meter producing normalized `[0.0, 1.0]`
/// values for waveform rendering.
#[derive(Debug, Clone)]
pub struct VoiceMeter {
    noise_floor_db: f32,
    target_snr_db: f32,
    background_audio_level_db: f32,
}

impl Default for VoiceMeter {
    fn default() -> Self {
        Self::new(-50.0, 30.0)
    }
}

impl VoiceMeter {
    pub fn new(noise_floor_db: f32, target_snr_db: f32) -> Self {
        Self {
            noise_floor_db,
            target_snr_db: target_snr_db.max(1.0),
            background_audio_level_db: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.background_audio_level_db = 0.0;
    }

    pub fn background_level_db(&self) -> f32 {
        self.background_audio_level_db
    }

    pub fn observe_pcm_i16_le(&mut self, pcm_bytes: &[u8]) -> f32 {
        let sample_count = pcm_bytes.len() / 2;
        if sample_count == 0 {
            return 0.0;
        }

        let mut sum_sq = 0.0_f64;
        for chunk in pcm_bytes.chunks_exact(2) {
            let sample = i16::from_le_bytes([chunk[0], chunk[1]]) as f64;
            let norm = sample / 32767.0;
            sum_sq += norm * norm;
        }

        let rms = (sum_sq / (sample_count as f64)).sqrt();
        let db = 20.0 * (rms + 1.0e-9_f64).log10();

        if (db as f32) < self.background_audio_level_db {
            self.background_audio_level_db = (db as f32).max(self.noise_floor_db);
        }

        let level = ((db as f32) - self.background_audio_level_db) / self.target_snr_db;
        level.clamp(0.0, 1.0)
    }
}

/// Tracks leading silence at the beginning of a dictation recording until
/// sustained speech energy is detected.
#[derive(Debug, Clone)]
pub struct HeadSilenceTracker {
    sample_rate_hz: u32,
    mean_square_threshold: f64,
    silence_bytes: u64,
    resolved: bool,
}

impl HeadSilenceTracker {
    pub const DEFAULT_MEAN_SQUARE_THRESHOLD: f64 = 33_856.0;

    pub fn new(sample_rate_hz: u32) -> Self {
        Self::with_threshold(sample_rate_hz, Self::DEFAULT_MEAN_SQUARE_THRESHOLD)
    }

    pub fn with_threshold(sample_rate_hz: u32, mean_square_threshold: f64) -> Self {
        Self {
            sample_rate_hz: sample_rate_hz.max(1),
            mean_square_threshold,
            silence_bytes: 0,
            resolved: false,
        }
    }

    pub fn carries_signal(&self, pcm_bytes: &[u8]) -> bool {
        let sample_count = pcm_bytes.len() / 2;
        if sample_count == 0 {
            return false;
        }
        let mut sum_sq = 0.0_f64;
        for chunk in pcm_bytes.chunks_exact(2) {
            let sample = i16::from_le_bytes([chunk[0], chunk[1]]) as f64;
            sum_sq += sample * sample;
        }
        (sum_sq / (sample_count as f64)) > self.mean_square_threshold
    }

    pub fn observe(&mut self, pcm_bytes: &[u8]) {
        if self.resolved || pcm_bytes.is_empty() {
            return;
        }
        if self.carries_signal(pcm_bytes) {
            self.resolved = true;
        } else {
            self.silence_bytes += pcm_bytes.len() as u64;
        }
    }

    pub fn is_resolved(&self) -> bool {
        self.resolved
    }

    pub fn silence_ms(&self) -> u64 {
        let bytes_per_sec = (self.sample_rate_hz as u64) * 2;
        (self.silence_bytes * 1000) / bytes_per_sec
    }
}

/// Batches incoming PCM chunks into time/byte windows while allowing a few
/// immediate initial flushes for low first-packet streaming latency.
#[derive(Debug, Clone)]
pub struct AudioBatcher {
    window_millis: u64,
    window_bytes: usize,
    immediate_flushes_remaining: usize,
    pending: Vec<Vec<u8>>,
    pending_bytes: usize,
}

impl AudioBatcher {
    pub fn new(window_millis: u64, bytes_per_ms: f64, immediate_flushes: usize) -> Self {
        let window_bytes = ((window_millis as f64) * bytes_per_ms).ceil().max(1.0) as usize;
        Self {
            window_millis,
            window_bytes,
            immediate_flushes_remaining: immediate_flushes,
            pending: Vec::new(),
            pending_bytes: 0,
        }
    }

    pub fn for_config(config: AudioConfig, window_millis: u64, immediate_flushes: usize) -> Self {
        Self::new(window_millis, config.bytes_per_ms(), immediate_flushes)
    }

    pub fn window_millis(&self) -> u64 {
        self.window_millis
    }

    pub fn window_bytes(&self) -> usize {
        self.window_bytes
    }

    pub fn buffered_bytes(&self) -> usize {
        self.pending_bytes
    }

    pub fn add(&mut self, chunk: Vec<u8>) -> Option<Vec<Vec<u8>>> {
        let len = chunk.len();
        self.pending.push(chunk);
        self.pending_bytes += len;

        if self.immediate_flushes_remaining > 0 {
            self.immediate_flushes_remaining -= 1;
            return Some(self.drain());
        }
        if self.pending_bytes < self.window_bytes {
            return None;
        }
        Some(self.drain())
    }

    pub fn drain(&mut self) -> Vec<Vec<u8>> {
        self.pending_bytes = 0;
        std::mem::take(&mut self.pending)
    }

    pub fn flush_flattened(&mut self) -> Vec<u8> {
        let total = self.pending_bytes;
        let chunks = self.drain();
        let mut out = Vec::with_capacity(total);
        for chunk in chunks {
            out.extend_from_slice(&chunk);
        }
        out
    }
}

/// Builds a standard 44-byte RIFF/WAVE PCM header.
pub fn wav_header(
    sample_rate_hz: u32,
    channels: u16,
    bits_per_sample: u16,
    total_audio_len: u32,
) -> [u8; 44] {
    let byte_rate = sample_rate_hz * (channels as u32) * ((bits_per_sample as u32) / 8);
    let block_align = channels * (bits_per_sample / 8);
    let riff_size = 36_u32.saturating_add(total_audio_len);

    let mut hdr = [0_u8; 44];
    hdr[0..4].copy_from_slice(b"RIFF");
    hdr[4..8].copy_from_slice(&riff_size.to_le_bytes());
    hdr[8..12].copy_from_slice(b"WAVE");
    hdr[12..16].copy_from_slice(b"fmt ");
    hdr[16..20].copy_from_slice(&16_u32.to_le_bytes());
    hdr[20..22].copy_from_slice(&1_u16.to_le_bytes());
    hdr[22..24].copy_from_slice(&channels.to_le_bytes());
    hdr[24..28].copy_from_slice(&sample_rate_hz.to_le_bytes());
    hdr[28..32].copy_from_slice(&byte_rate.to_le_bytes());
    hdr[32..34].copy_from_slice(&block_align.to_le_bytes());
    hdr[34..36].copy_from_slice(&bits_per_sample.to_le_bytes());
    hdr[36..40].copy_from_slice(b"data");
    hdr[40..44].copy_from_slice(&total_audio_len.to_le_bytes());
    hdr
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pcm_from_samples(samples: &[i16]) -> Vec<u8> {
        let mut out = Vec::with_capacity(samples.len() * 2);
        for &s in samples {
            out.extend_from_slice(&s.to_le_bytes());
        }
        out
    }

    #[test]
    fn audio_batcher_flushes_immediately_then_batches_by_window() {
        let mut batcher = AudioBatcher::for_config(AudioConfig::default(), 100, 2);
        assert_eq!(batcher.window_bytes(), 3200);

        let first = batcher.add(vec![1; 320]).expect("immediate flush 1");
        assert_eq!(first.len(), 1);
        assert_eq!(batcher.buffered_bytes(), 0);

        let second = batcher.add(vec![2; 320]).expect("immediate flush 2");
        assert_eq!(second.len(), 1);
        assert_eq!(batcher.buffered_bytes(), 0);

        assert!(batcher.add(vec![3; 1600]).is_none());
        assert_eq!(batcher.buffered_bytes(), 1600);

        let batched = batcher.add(vec![4; 1600]).expect("window flush");
        assert_eq!(batched.len(), 2);
        assert_eq!(batcher.buffered_bytes(), 0);
    }

    #[test]
    fn head_silence_tracker_accumulates_until_speech_threshold() {
        let mut tracker = HeadSilenceTracker::new(16_000);
        let quiet = pcm_from_samples(&vec![100_i16; 1600]);
        tracker.observe(&quiet);
        assert!(!tracker.is_resolved());
        assert_eq!(tracker.silence_ms(), 100);

        let loud = pcm_from_samples(&vec![500_i16; 320]);
        tracker.observe(&loud);
        assert!(tracker.is_resolved());
        assert_eq!(tracker.silence_ms(), 100);

        tracker.observe(&quiet);
        assert_eq!(tracker.silence_ms(), 100);
    }

    #[test]
    fn voice_meter_adapts_noise_floor_and_clamps_output() {
        let mut meter = VoiceMeter::default();
        let silence = pcm_from_samples(&vec![0_i16; 320]);
        let lvl_quiet = meter.observe_pcm_i16_le(&silence);
        assert!((0.0..=1.0).contains(&lvl_quiet));
        assert_eq!(meter.background_level_db(), -50.0);

        let loud = pcm_from_samples(&vec![16_384_i16; 320]);
        let lvl_loud = meter.observe_pcm_i16_le(&loud);
        assert!(lvl_loud > 0.8);
        assert!(lvl_loud <= 1.0);
    }

    #[test]
    fn wav_header_matches_pcm_16khz_mono() {
        let hdr = wav_header(16_000, 1, 16, 32_000);
        assert_eq!(&hdr[0..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(hdr[4..8].try_into().unwrap()), 32_036);
        assert_eq!(&hdr[8..12], b"WAVE");
        assert_eq!(&hdr[12..16], b"fmt ");
        assert_eq!(u32::from_le_bytes(hdr[24..28].try_into().unwrap()), 16_000);
        assert_eq!(u32::from_le_bytes(hdr[28..32].try_into().unwrap()), 32_000);
        assert_eq!(&hdr[36..40], b"data");
        assert_eq!(u32::from_le_bytes(hdr[40..44].try_into().unwrap()), 32_000);
    }
}
