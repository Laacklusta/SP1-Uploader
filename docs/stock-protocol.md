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

## Independent loader findings (cross-check, not copied implementation)

The independent `sh4tteredd/sp1-loader` implementation provides useful additional
format details and transfer instrumentation. Its source is AGPL-3.0, so this
project uses it only as a behavioral/format reference; no source code is copied.

### Sector geometry and audio packing

- Sector size: 8,192 bytes.
- Audio data chunk: 128 bytes; 64 chunks make one sector.
- Each audio frame is 24 bytes: four stereo stems, six bytes per stem.
- 340 audio frames are packed per sector (340 × 24 = 8,160 bytes), with
  reserved sector fields for per-stem LED/envelope values and clock/tempo data.
- The four 2,048-byte regions are interleaved in the order
  `[0, 2, 1, 3]`, rather than being written as four sequential stem planes.
- The six bytes for each stereo stem frame are arranged as
  `[L_MB, L_MSB, R_MSB, L_LSB, R_LSB, R_MB]`.
- The input mapping is four stereo stems in the eight WAV channels.

These details are now documented as a format target. Before enabling writes,
we still need independent golden-vector tests against known-good Solderless
exports or hardware-produced data. In particular, partial final sectors,
reserved bytes, and clock/tempo rounding need exact tests.

### Metadata and album structure

The reference implementation describes a 8 KiB metadata sector beginning
with `ALBUM_PRESENT`, followed by total sector count, track count, album title,
and fixed-size per-track records. A trailing 8 KiB terminator sector also carries
the `ALBUM_PRESENT` marker. Track records include sector offset, sector length,
artist, and title. The bundled JIK tracks are represented as existing offsets
in the stock device image and are preserved by default in that tool.

This is important for our Rust implementation: album metadata is not just a
list of WAV filenames. Track ordering, offsets, lengths, the bundled tracks,
and the terminator must all agree with the audio-sector layout. We will build
and test this independently rather than importing the AGPL implementation.

### Transfer pacing and measurable bottlenecks

The reference transfer loop sends 64 data packets per 8 KiB sector, queries the
device write counter at sector boundaries, and retries a sector when the
counter does not match. It inserts a 3 ms pause after every four chunks by
default (16 pauses per sector, about 48 ms of explicit pacing per sector).
It also reports average/interval throughput, maximum host write duration, and
write-counter response latency.

That suggests two separate optimization tracks:

1. **CPU/preparation:** move WAV-to-sector conversion into optimized Rust and
   prebuild sector buffers before opening the serial port. This can remove a
   large amount of Python-style per-sample work from the upload path.
2. **Transport:** use bounded multi-packet writes to reduce host syscall
   overhead, then tune pacing only with measured write-counter success on
   stock hardware. The 115200-baud wire time remains a hard lower bound.

### Sequence-number discrepancy

The independent Python loader initializes its packet sequence at zero, while
the protocol guide describes a sequence beginning at one. Our implementation
currently starts at one. This is a real interoperability discrepancy, not a
detail to guess about. Keep sequence behavior configurable or isolated until
confirmed against the stock Solderless implementation and a real device; do
not silently change it based on one third-party implementation.

## Sources

- [Solderless Engineering](https://solderless.engineering/) — stock Web Serial application and user-facing transfer workflow.
- [SP-1 Firmware Guide: The wire protocol](https://marcabisamra.github.io/sp1-firmware-guide/protocol.html) — protocol framing, CRC table, command table, and cautions.
- [sh4tteredd/sp1-loader](https://github.com/sh4tteredd/sp1-loader) — independent Python implementation of the Solderless stock loader.

The implementation in this repository is an independent Rust implementation. The Python loader is AGPL-3.0; its source code is not copied into this project.
