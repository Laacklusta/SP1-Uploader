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
        assert!(occupied[LED_OFFSET..].iter().all(|used| !*used));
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
    fn rejects_short_buffers() {
        assert!(!pack_stereo_frame(0, 0, &[0; 5]));
        assert!(!pack_audio_frame([0; 8], 0, &mut [0; 100]));
    }
}
