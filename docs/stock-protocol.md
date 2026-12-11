# Stock SP-1 upload protocol notes

This document records the host-side stock album-transfer protocol. It is not a firmware-flashing guide.

## Transport and framing

- USB CDC serial, 115200 baud, 8 data bits, no parity, 1 stop bit.
- Each message is a COBS-encoded packet terminated by `0x00`.
- Decoded packet: `0x51 | sequence:u8 | command:u8 | payload_len:u8 | payload | CRC8`.
- CRC-8 uses the published 256-byte lookup table, initial value 0, updated as `table[crc XOR byte]` over the header and payload.
- Host sequence increments for every packet. The device echoes the sequence in command responses.

## Album commands

| Command | Meaning | Response |
| --- | --- | --- |
| `0x52` | Query device state | `0x53`, state bytes |
| `0x70 [0x01]` | Request album-transfer mode | `0x71` |
| `0x50` | Reboot after mode switch | No response |
| `0x37` | Reset album write counter | No response |
| `0x39` | Write one album data chunk | No per-chunk response |
| `0x43` | Read write counter | `0x44`, LE32 counter |
| `0x66` | Verify album data | `0x67`, validity/error bytes |
| `0x51` | End album upload | Reboot/finalization behavior |

**Do not confuse** the packet's fixed leading magic byte `0x51` with command `0x51` in the command field.

## Data chunks

Each `0x39` payload is exactly 136 bytes:

- bytes 0–3: chunk counter, little-endian
- bytes 4–7: absolute eMMC byte offset, little-endian
- bytes 8–135: 128 data bytes

The command is fire-and-forget. There is no per-chunk acknowledgement. The stock loader checks the device write counter at sector boundaries and retries a sector if the count does not match. A dropped chunk can otherwise silently corrupt the album.

## Throughput

The public stock implementation uses a 115200-baud CDC link and pacing between groups of chunks. That is the primary host-visible constraint. A native uploader should benchmark serial write latency and device counter-query latency before changing pacing. Do not simply remove the delay: the delay exists to avoid overrunning the device's receive/write path.

## State handling

The documented state values are returned as raw bytes. The bootloader state is commonly represented as `[0, 0, 1, 0, 0]`; transfer mode as `[1, 0, 5, 1, 0]`. Compare the byte vector directly; do not treat the payload as ASCII.

## Sources

- [Solderless Engineering](https://solderless.engineering/) — stock Web Serial application and user-facing transfer workflow.
- [SP-1 Firmware Guide: The wire protocol](https://marcabisamra.github.io/sp1-firmware-guide/protocol.html) — protocol framing, CRC table, command table, and cautions.
- [sh4tteredd/sp1-loader](https://github.com/sh4tteredd/sp1-loader) — independent Python implementation of the Solderless stock loader.

The implementation in this repository is an independent Rust implementation. The Python loader is AGPL-3.0; its source code is not copied into this project.
