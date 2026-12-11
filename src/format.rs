//! Stock SP-1 audio-sector geometry and sample packing.
//!
//! This is an independent Rust implementation of the documented stock data
//! layout. Golden-vector comparison and device validation are still required
//! before any write command is enabled.

pub const SECTOR_SIZE: usize = 8192;
pub const BLOCK_SIZE: usize = 2048;
pub const FRAME_SIZE: usize = 24;
pub const STEM_FRAME_SIZE: usize = 6;
pub const FRAMES_PER_SECTOR: usize = 340;
pub const STEM_COUNT: usize = 4;
pub const CHANNELS_PER_TRACK: usize = 8;
pub const BLOCK_ORDER: [usize; 4] = [0, 2, 1, 3];
pub const LED_OFFSET: usize = 2044;
pub const TEMPO_OFFSET: usize = 2042;
pub const CLOCK_OFFSET: usize = 2040;

/// Byte offset for a frame within one 8 KiB sector.
pub fn frame_offset(frame: usize) -> Option<usize> {
    if frame >= FRAMES_PER_SECTOR {
        return None;
    }
    let block = BLOCK_ORDER[frame % 4];
    Some(BLOCK_SIZE * block + FRAME_SIZE * (frame / 4))
}

/// Pack one 24-bit signed stereo sample pair into the SP-1's six-byte
/// stem-frame representation: L middle, L high, R high, L low, R low, R middle.
pub fn pack_stereo_frame(left: i32, right: i32, output: &mut [u8]) -> bool {
    if output.len() < STEM_FRAME_SIZE {
        return false;
    }
    let left = left as u32;
    let right = right as u32;
    output[0] = (left >> 8) as u8;
    output[1] = (left >> 16) as u8;
    output[2] = (right >> 16) as u8;
    output[3] = left as u8;
    output[4] = right as u8;
    output[5] = (right >> 8) as u8;
    true
}

/// Place the four stereo stems from one interleaved eight-channel WAV frame
/// into their respective positions in a sector buffer.
pub fn pack_audio_frame(samples: [i32; CHANNELS_PER_TRACK], frame: usize, sector: &mut [u8]) -> bool {
    if sector.len() < SECTOR_SIZE {
        return false;
    }
    let Some(base) = frame_offset(frame) else {
        return false;
    };
    for stem in 0..STEM_COUNT {
        let offset = base + stem * STEM_FRAME_SIZE;
        if !pack_stereo_frame(samples[stem * 2], samples[stem * 2 + 1], &mut sector[offset..offset + STEM_FRAME_SIZE]) {
            return false;
        }
    }
    true
}


/// Stateful encoder for the per-sector tempo/clock fields. Keeping this state
/// across sectors is essential: the clock value is cumulative across a track.
pub struct AudioSectorEncoder {
    samples_per_tick: f64,
    tempo: u16,
    clock: i64,
    clock_accumulator: f64,
    last_tick_sector: usize,
    next_tick_sample: f64,
    first_tick: bool,
}

impl AudioSectorEncoder {
    pub fn new(bpm: f64) -> Self {
        let bpm = if bpm.is_finite() { bpm.clamp(20.0, 300.0) } else { 80.0 };
        let samples_per_tick = (48_000.0 * 60.0) / (24.0 * bpm);
        Self {
            samples_per_tick,
            tempo: samples_per_tick.round() as u16,
            clock: 0,
            clock_accumulator: 0.0,
            last_tick_sector: 0,
            next_tick_sample: 0.0,
            first_tick: true,
        }
    }

    /// Encode up to 340 interleaved eight-channel PCM frames into one stock
    /// 8 KiB sector. The caller reuses this encoder for sequential sectors.
    pub fn encode_sector(&mut self, sector_index: usize, frames: &[[i32; 8]]) -> Option<[u8; SECTOR_SIZE]> {
        if frames.len() > FRAMES_PER_SECTOR {
            return None;
        }
        let mut sector = [0u8; SECTOR_SIZE];
        let mut envelopes = [0i32; STEM_COUNT];

        for (frame_index, samples) in frames.iter().enumerate() {
            if !pack_audio_frame(*samples, frame_index, &mut sector) {
                return None;
            }
            for stem in 0..STEM_COUNT {
                let left = samples[stem * 2].saturating_abs();
                let right = samples[stem * 2 + 1].saturating_abs();
                envelopes[stem] = envelopes[stem].max(left).max(right);
            }
        }

        for (stem, envelope) in envelopes.iter().enumerate() {
            sector[LED_OFFSET + stem] =
                ((255.0 * (*envelope as f64 / 8_388_608.0)).clamp(0.0, 255.0)) as u8;
        }

        let sector_frame_end = (sector_index + 1) * FRAMES_PER_SECTOR;
        let mut clock_tick = false;
        while self.next_tick_sample < sector_frame_end as f64 {
            clock_tick = true;
            if self.first_tick {
                self.clock = 1;
                self.first_tick = false;
            } else {
                let elapsed = (sector_index - self.last_tick_sector) as f64
                    * FRAMES_PER_SECTOR as f64;
                self.clock_accumulator += 512.0 + self.samples_per_tick - elapsed;
                let increment = self.clock_accumulator as i64;
                self.clock_accumulator -= increment as f64;
                self.clock = (self.clock + increment).rem_euclid(49_152);
            }
            self.last_tick_sector = sector_index;
            self.next_tick_sample += self.samples_per_tick;
        }

        if clock_tick {
            sector[CLOCK_OFFSET..CLOCK_OFFSET + 2]
                .copy_from_slice(&(self.clock as u16).to_le_bytes());
            sector[TEMPO_OFFSET..TEMPO_OFFSET + 2]
                .copy_from_slice(&self.tempo.to_le_bytes());
        } else {
            sector[CLOCK_OFFSET..CLOCK_OFFSET + 2].copy_from_slice(&[0xff, 0xff]);
            sector[TEMPO_OFFSET..TEMPO_OFFSET + 2].copy_from_slice(&[0x00, 0x00]);
        }
        Some(sector)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_audio_frames_fit_without_overlapping_reserved_tail() {
        let mut occupied = vec![false; SECTOR_SIZE];
        for frame in 0..FRAMES_PER_SECTOR {
            let base = frame_offset(frame).unwrap();
            for byte in base..base + FRAME_SIZE {
                assert!(!occupied[byte], "overlap at byte {byte}");
                occupied[byte] = true;
            }
        }
        assert_eq!(occupied.iter().filter(|used| **used).count(), FRAMES_PER_SECTOR * FRAME_SIZE);
        // Each 2 KiB block has an 8-byte reserved tail; the final sector
        // region also contains the LED, tempo, and clock fields.
        for block in 0..4 {
            let start = block * BLOCK_SIZE + 85 * FRAME_SIZE;
            assert!(occupied[start..(block + 1) * BLOCK_SIZE].iter().all(|used| !*used));
        }
        assert!(occupied[CLOCK_OFFSET..BLOCK_SIZE].iter().all(|used| !*used));
    }

    #[test]
    fn frame_order_matches_four_way_interleave() {
        assert_eq!(frame_offset(0), Some(0));
        assert_eq!(frame_offset(1), Some(2 * BLOCK_SIZE));
        assert_eq!(frame_offset(2), Some(BLOCK_SIZE));
        assert_eq!(frame_offset(3), Some(3 * BLOCK_SIZE));
        assert_eq!(frame_offset(FRAMES_PER_SECTOR), None);
    }

    #[test]
    fn packs_signed_24_bit_sample_bytes() {
        let mut out = [0u8; STEM_FRAME_SIZE];
        assert!(pack_stereo_frame(0x123456, -2, &mut out));
        assert_eq!(out, [0x34, 0x12, 0xff, 0x56, 0xfe, 0xff]);
    }

    #[test]
    fn sector_encoder_writes_tempo_and_clock_fields() {
        let mut encoder = AudioSectorEncoder::new(80.0);
        let frames = vec![[0i32; 8]; FRAMES_PER_SECTOR];
        let first = encoder.encode_sector(0, &frames).unwrap();
        assert_eq!(u16::from_le_bytes([first[CLOCK_OFFSET], first[CLOCK_OFFSET + 1]]), 1);
        assert_eq!(u16::from_le_bytes([first[TEMPO_OFFSET], first[TEMPO_OFFSET + 1]]), 1500);
        let second = encoder.encode_sector(1, &frames).unwrap();
        assert_eq!(&second[CLOCK_OFFSET..CLOCK_OFFSET + 2], &[0xff, 0xff]);
        let fifth = encoder.encode_sector(4, &frames).unwrap();
        assert_eq!(u16::from_le_bytes([fifth[CLOCK_OFFSET], fifth[CLOCK_OFFSET + 1]]), 653);
    }

    #[test]
    fn sector_encoder_rejects_too_many_frames() {
        let mut encoder = AudioSectorEncoder::new(80.0);
        let frames = vec![[0i32; 8]; FRAMES_PER_SECTOR + 1];
        assert!(encoder.encode_sector(0, &frames).is_none());
    }

    #[test]
    fn rejects_short_buffers() {
        let mut short = [0u8; 5];
        assert!(!pack_stereo_frame(0, 0, &mut short));
        assert!(!pack_audio_frame([0; 8], 0, &mut [0; 100]));
    }
}
