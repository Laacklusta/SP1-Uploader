//! Stock SP-1 USB CDC packet framing.
//!
//! Protocol values were cross-checked against the published Solderless-derived
//! SP-1 protocol guide and independent loader implementation. Keep this module
//! transport-only: firmware flashing commands are intentionally absent.

use anyhow::{bail, Result};

pub const BAUD_RATE: u32 = 115_200;
pub const DATA_CHUNK_SIZE: usize = 128;
pub const DATA_PAYLOAD_SIZE: usize = 136;
pub const PACKET_MAGIC: u8 = 0x51;

pub mod command {
    pub const CLEAR_FOR_WRITE: u8 = 0x37;
    pub const WRITE_ALBUM_CHUNK: u8 = 0x39;
    pub const GET_WRITE_COUNTER: u8 = 0x43;
    pub const REBOOT_TO_TRANSFER: u8 = 0x50;
    pub const END_ALBUM_UPLOAD: u8 = 0x51;
    pub const GET_DEVICE_STATE: u8 = 0x52;
    pub const GET_ALBUM_TITLE: u8 = 0x58;
    pub const VERIFY_ALBUM: u8 = 0x66;
    pub const SET_DEVICE_STATE: u8 = 0x70;
}

const CRC8_TABLE: [u8; 256] = [
    0xea,0xd4,0x96,0xa8,0x12,0x2c,0x6e,0x50,0x7f,0x41,0x03,0x3d,0x87,0xb9,0xfb,0xc5,
    0xa5,0x9b,0xd9,0xe7,0x5d,0x63,0x21,0x1f,0x30,0x0e,0x4c,0x72,0xc8,0xf6,0xb4,0x8a,
    0x74,0x4a,0x08,0x36,0x8c,0xb2,0xf0,0xce,0xe1,0xdf,0x9d,0xa3,0x19,0x27,0x65,0x5b,
    0x3b,0x05,0x47,0x79,0xc3,0xfd,0xbf,0x81,0xae,0x90,0xd2,0xec,0x56,0x68,0x2a,0x14,
    0xb3,0x8d,0xcf,0xf1,0x4b,0x75,0x37,0x09,0x26,0x18,0x5a,0x64,0xde,0xe0,0xa2,0x9c,
    0xfc,0xc2,0x80,0xbe,0x04,0x3a,0x78,0x46,0x69,0x57,0x15,0x2b,0x91,0xaf,0xed,0xd3,
    0x2d,0x13,0x51,0x6f,0xd5,0xeb,0xa9,0x97,0xb8,0x86,0xc4,0xfa,0x40,0x7e,0x3c,0x02,
    0x62,0x5c,0x1e,0x20,0x9a,0xa4,0xe6,0xd8,0xf7,0xc9,0x8b,0xb5,0x0f,0x31,0x73,0x4d,
    0x58,0x66,0x24,0x1a,0xa0,0x9e,0xdc,0xe2,0xcd,0xf3,0xb1,0x8f,0x35,0x0b,0x49,0x77,
    0x17,0x29,0x6b,0x55,0xef,0xd1,0x93,0xad,0x82,0xbc,0xfe,0xc0,0x7a,0x44,0x06,0x38,
    0xc6,0xf8,0xba,0x84,0x3e,0x00,0x42,0x7c,0x53,0x6d,0x2f,0x11,0xab,0x95,0xd7,0xe9,
    0x89,0xb7,0xf5,0xcb,0x71,0x4f,0x0d,0x33,0x1c,0x22,0x60,0x5e,0xe4,0xda,0x98,0xa6,
    0x01,0x3f,0x7d,0x43,0xf9,0xc7,0x85,0xbb,0x94,0xaa,0xe8,0xd6,0x6c,0x52,0x10,0x2e,
    0x4e,0x70,0x32,0x0c,0xb6,0x88,0xca,0xf4,0xdb,0xe5,0xa7,0x99,0x23,0x1d,0x5f,0x61,
    0x9f,0xa1,0xe3,0xdd,0x67,0x59,0x1b,0x25,0x0a,0x34,0x76,0x48,0xf2,0xcc,0x8e,0xb0,
    0xd0,0xee,0xac,0x92,0x28,0x16,0x54,0x6a,0x45,0x7b,0x39,0x07,0xbd,0x83,0xc1,0xff,
];

pub fn crc8(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |crc, byte| CRC8_TABLE[(crc ^ *byte) as usize])
}

pub fn cobs_encode(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len() + input.len() / 254 + 2);
    cobs_encode_into(input, &mut out);
    out
}

/// Append one zero-delimited COBS frame without allocating a temporary buffer.
fn cobs_encode_into(input: &[u8], out: &mut Vec<u8>) {
    let mut code_index = out.len();
    let mut code = 1u8;
    out.push(0);
    for &byte in input {
        if byte == 0 {
            out[code_index] = code;
            code_index = out.len();
            out.push(0);
            code = 1;
        } else {
            out.push(byte);
            code = code.wrapping_add(1);
            if code == 0xff {
                out[code_index] = code;
                code_index = out.len();
                out.push(0);
                code = 1;
            }
        }
    }
    out[code_index] = code;
    out.push(0);
}

pub fn cobs_decode(frame: &[u8]) -> Result<Vec<u8>> {
    let encoded = frame.strip_suffix(&[0]).unwrap_or(frame);
    let mut out = Vec::with_capacity(encoded.len());
    let mut index = 0usize;

    while index < encoded.len() {
        let code = encoded[index] as usize;
        if code == 0 {
            bail!("invalid zero COBS code");
        }
        index += 1;
        let count = code - 1;
        if index + count > encoded.len() {
            bail!("truncated COBS frame");
        }
        out.extend_from_slice(&encoded[index..index + count]);
        index += count;
        if code < 0xff && index < encoded.len() {
            out.push(0);
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packet {
    pub sequence: u8,
    pub command: u8,
    pub payload: Vec<u8>,
}

impl Packet {
    /// Encode one packet, including its COBS frame delimiter.
    pub fn encode(&self) -> Result<Vec<u8>> {
        let mut encoded = Vec::with_capacity(self.payload.len() + 8);
        self.encode_into(&mut encoded)?;
        Ok(encoded)
    }

    /// Append an encoded packet to an existing buffer. This lets the uploader
    /// build a batch of complete COBS frames and issue one serial write instead
    /// of one operating-system write per 128-byte album chunk.
    pub fn encode_into(&self, output: &mut Vec<u8>) -> Result<()> {
        if self.payload.len() > u8::MAX as usize {
            bail!("SP-1 packet payload exceeds 255 bytes");
        }
        // Payloads are capped at 255 bytes; a fixed stack buffer avoids a
        // heap allocation for every packet in a transfer batch.
        let mut body = [0u8; 260];
        body[..4].copy_from_slice(&[
            PACKET_MAGIC,
            self.sequence,
            self.command,
            self.payload.len() as u8,
        ]);
        body[4..4 + self.payload.len()].copy_from_slice(&self.payload);
        let body_len = self.payload.len() + 4;
        body[body_len] = crc8(&body[..body_len]);
        cobs_encode_into(&body[..body_len + 1], output);
        Ok(())
    }

    pub fn decode(frame: &[u8]) -> Result<Self> {
        let body = cobs_decode(frame)?;
        if body.len() < 5 {
            bail!("SP-1 response is shorter than the packet header");
        }
        if body[0] != PACKET_MAGIC {
            bail!("invalid SP-1 packet magic: 0x{:02x}", body[0]);
        }
        let payload_len = body[3] as usize;
        let expected_len = payload_len + 5;
        if body.len() != expected_len {
            bail!("invalid SP-1 packet length: expected {expected_len}, got {}", body.len());
        }
        let expected_crc = crc8(&body[..body.len() - 1]);
        let actual_crc = body[body.len() - 1];
        if actual_crc != expected_crc {
            bail!("SP-1 packet CRC mismatch");
        }
        Ok(Self {
            sequence: body[1],
            command: body[2],
            payload: body[4..4 + payload_len].to_vec(),
        })
    }
}


/// Encode multiple independent packets into one contiguous serial-write buffer.
/// Each packet retains its own COBS zero delimiter; packet boundaries and
/// per-packet CRCs are therefore unchanged.
pub fn encode_batch(packets: &[Packet]) -> Result<Vec<u8>> {
    let estimated = packets.iter().map(|p| p.payload.len() + 8).sum();
    let mut output = Vec::with_capacity(estimated);
    for packet in packets {
        packet.encode_into(&mut output)?;
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cobs_round_trip_including_zeroes() {
        for input in [
            Vec::new(),
            vec![0],
            vec![1, 2, 3],
            vec![0, 1, 0, 2, 0],
            (0..=255).collect(),
        ] {
            assert_eq!(cobs_decode(&cobs_encode(&input)).unwrap(), input);
        }
    }

    #[test]
    fn packet_round_trip() {
        let packet = Packet { sequence: 7, command: command::GET_DEVICE_STATE, payload: vec![1, 0, 2] };
        assert_eq!(Packet::decode(&packet.encode().unwrap()).unwrap(), packet);
    }

    #[test]
    fn batch_encoding_matches_concatenated_single_packets() {
        let packets = vec![
            Packet { sequence: 1, command: command::WRITE_ALBUM_CHUNK, payload: vec![0x11; 136] },
            Packet { sequence: 2, command: command::WRITE_ALBUM_CHUNK, payload: vec![0x22; 136] },
            Packet { sequence: 3, command: command::GET_WRITE_COUNTER, payload: vec![] },
        ];
        let expected: Vec<u8> = packets.iter()
            .flat_map(|packet| packet.encode().unwrap())
            .collect();
        assert_eq!(encode_batch(&packets).unwrap(), expected);
    }

    #[test]
    fn encode_into_appends_without_overwriting_existing_data() {
        let packet = Packet { sequence: 9, command: command::GET_DEVICE_STATE, payload: vec![] };
        let mut output = vec![0xaa, 0xbb];
        packet.encode_into(&mut output).unwrap();
        assert_eq!(&output[..2], &[0xaa, 0xbb]);
        assert_eq!(Packet::decode(&output[2..]).unwrap(), packet);
    }

    #[test]
    fn rejects_corrupt_packet() {
        let packet = Packet { sequence: 1, command: command::GET_DEVICE_STATE, payload: vec![] };
        let mut frame = packet.encode().unwrap();
        frame[1] ^= 0x01;
        assert!(Packet::decode(&frame).is_err());
    }
}
