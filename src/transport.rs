//! Read-only USB CDC transport for initial stock-device identification.

use crate::protocol::{command, encode_batch, Packet, BAUD_RATE};
use anyhow::{bail, Context, Result};
use serialport::{ClearBuffer, SerialPort};
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::time::Duration;

const READ_BUFFER_SIZE: usize = 256;
const MAX_FRAME_SIZE: usize = 300;
/// Keep each queued write short enough to bound driver buffering while
/// amortizing per-write overhead across multiple 128-byte data packets.
pub const MAX_BATCH_PACKETS: usize = 16;

pub struct Sp1Connection {
    port: Box<dyn SerialPort>,
    next_sequence: u8,
    // Preserve bytes after a frame delimiter if the OS returns multiple frames
    // in one read. This also avoids one system call per received byte.
    rx_buffer: VecDeque<u8>,
}

impl Sp1Connection {
    pub fn open(port_name: &str) -> Result<Self> {
        let port = serialport::new(port_name, BAUD_RATE)
            .timeout(Duration::from_millis(250))
            .open()
            .with_context(|| format!("Could not open {port_name} at {BAUD_RATE} baud"))?;
        Ok(Self {
            port,
            next_sequence: 1,
            rx_buffer: VecDeque::with_capacity(READ_BUFFER_SIZE),
        })
    }

    /// Write a bounded batch of already-constructed protocol packets in one
    /// serial write. This is the high-throughput primitive for the future
    /// album sender; it deliberately does not flush the UART after each batch.
    /// Call flush_output only at deliberate synchronization points.
    pub fn write_packet_batch(&mut self, packets: &[Packet]) -> Result<usize> {
        if packets.is_empty() {
            return Ok(0);
        }
        if packets.len() > MAX_BATCH_PACKETS {
            bail!("serial batch has {} packets; maximum is {MAX_BATCH_PACKETS}", packets.len());
        }
        let encoded = encode_batch(packets).context("Could not encode serial packet batch")?;
        self.port.write_all(&encoded).context("Failed writing serial packet batch")?;
        Ok(encoded.len())
    }

    /// Wait for queued serial output to drain. Avoid calling this per packet;
    /// the stock album data command is fire-and-forget.
    pub fn flush_output(&mut self) -> Result<()> {
        self.port.flush().context("Failed flushing serial output")
    }

    /// Query device state. This is read-only and does not change player mode.
    pub fn query_state(&mut self) -> Result<Vec<u8>> {
        self.port.clear(ClearBuffer::Input).context("Could not clear stale serial input")?;
        self.rx_buffer.clear();

        let sequence = self.next_sequence;
        self.next_sequence = self.next_sequence.wrapping_add(1);
        let request = Packet {
            sequence,
            command: command::GET_DEVICE_STATE,
            payload: Vec::new(),
        };

        // write_all sends the complete encoded frame in one buffered operation.
        self.port.write_all(&request.encode()?).context("Failed to write state query")?;
        self.port.flush().context("Failed to flush state query")?;

        let frame = self.read_frame()?;
        let response = Packet::decode(&frame).context("Invalid SP-1 state response")?;
        if response.sequence != sequence {
            bail!("SP-1 response sequence mismatch: sent {sequence}, received {}", response.sequence);
        }
        if response.command != 0x53 {
            bail!("Unexpected SP-1 state response command: 0x{:02x}", response.command);
        }
        Ok(response.payload)
    }

    /// Read a complete COBS frame using block reads rather than a syscall for
    /// every byte. Any bytes following the delimiter remain queued for the
    /// next frame.
    fn read_frame(&mut self) -> Result<Vec<u8>> {
        let mut frame = Vec::with_capacity(32);
        let mut read_buffer = [0u8; READ_BUFFER_SIZE];

        loop {
            while let Some(byte) = self.rx_buffer.pop_front() {
                if byte == 0 {
                    if frame.is_empty() {
                        continue;
                    }
                    frame.push(0);
                    return Ok(frame);
                }
                frame.push(byte);
                if frame.len() > MAX_FRAME_SIZE {
                    bail!("SP-1 response exceeded maximum packet size");
                }
            }

            match self.port.read(&mut read_buffer) {
                Ok(0) => continue,
                Ok(count) => self.rx_buffer.extend(&read_buffer[..count]),
                Err(error) if error.kind() == std::io::ErrorKind::TimedOut => {
                    bail!("Timed out waiting for SP-1 state response");
                }
                Err(error) => return Err(error).context("Failed reading SP-1 response"),
            }
        }
    }
}
