//! Read-only USB CDC transport for initial stock-device identification.

use crate::protocol::{command, Packet, BAUD_RATE};
use anyhow::{bail, Context, Result};
use serialport::{ClearBuffer, SerialPort};
use std::io::{Read, Write};
use std::time::Duration;

pub struct Sp1Connection {
    port: Box<dyn SerialPort>,
    next_sequence: u8,
}

impl Sp1Connection {
    pub fn open(port_name: &str) -> Result<Self> {
        let port = serialport::new(port_name, BAUD_RATE)
            .timeout(Duration::from_millis(250))
            .open()
            .with_context(|| format!("Could not open {port_name} at {BAUD_RATE} baud"))?;
        Ok(Self { port, next_sequence: 1 })
    }

    /// Query device state. This is read-only and does not change player mode.
    pub fn query_state(&mut self) -> Result<Vec<u8>> {
        self.port.clear(ClearBuffer::Input).context("Could not clear stale serial input")?;
        let sequence = self.next_sequence;
        self.next_sequence = self.next_sequence.wrapping_add(1);
        let request = Packet {
            sequence,
            command: command::GET_DEVICE_STATE,
            payload: Vec::new(),
        };
        self.port.write_all(&request.encode()?).context("Failed to write state query")?;
        self.port.flush().context("Failed to flush state query")?;

        let mut frame = Vec::with_capacity(32);
        let mut byte = [0u8; 1];
        loop {
            match self.port.read(&mut byte) {
                Ok(1) if byte[0] == 0 => {
                    if frame.is_empty() {
                        continue;
                    }
                    frame.push(0);
                    break;
                }
                Ok(1) => frame.push(byte[0]),
                Ok(_) => continue,
                Err(error) if error.kind() == std::io::ErrorKind::TimedOut => {
                    bail!("Timed out waiting for SP-1 state response");
                }
                Err(error) => return Err(error).context("Failed reading SP-1 response"),
            }
            if frame.len() > 300 {
                bail!("SP-1 response exceeded maximum packet size");
            }
        }

        let response = Packet::decode(&frame).context("Invalid SP-1 state response")?;
        if response.sequence != sequence {
            bail!("SP-1 response sequence mismatch: sent {sequence}, received {}", response.sequence);
        }
        if response.command != 0x53 {
            bail!("Unexpected SP-1 state response command: 0x{:02x}", response.command);
        }
        Ok(response.payload)
    }
}
