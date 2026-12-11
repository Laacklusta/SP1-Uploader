# SP1 Uploader

A Windows-first command-line uploader for the **original stock SP-1 firmware**.

This project is intentionally independent of Stemware, ROMe, Marisko, and all firmware-modification or flashing workflows. It communicates with the device only through the stock USB upload interface.

## Status

Early development. The repository is being established before enabling any device writes.

Planned milestones:

1. Inspect and validate album files before connecting to the player.
2. Detect the SP-1 stock USB serial interface and query its state.
3. Reproduce the Solderless stock upload protocol exactly.
4. Stream uploads with progress reporting and conservative error handling.
5. Verify completion using the stock protocol's available checks.

## Important performance limit

The currently documented stock path uses USB CDC serial at 115200 baud and small fixed-size data chunks. That places a hard ceiling on host-side throughput. A native CLI can reduce avoidable host overhead, prepare data before connecting, and improve progress/recovery behavior, but it cannot remove limits imposed by stock firmware or the device's storage implementation. This project will not change the baud rate or invent a faster device protocol.

## Host-side throughput work

The protocol layer can encode multiple independent COBS-framed packets into one
contiguous buffer. The transport has a bounded 16-packet batch-write primitive,
so a future sender can amortize Windows serial-write overhead without changing
the device's packet format. Packet encoding uses a fixed stack buffer and
appends directly into the batch buffer rather than allocating temporary packet
buffers. Receive framing also uses block reads instead of one read call per byte.

These are host-side efficiency improvements, not a claim that the stock device
writes faster. The 16-packet batch size is a conservative starting point and
must be measured against real stock hardware before upload support is enabled.
The sender will retain counter checks and conservative checkpoints because
album data packets are not individually acknowledged.

## Album input

The validator will target the stock Solderless album format: one combined WAV per track containing four stereo stems (eight channels), 24-bit PCM, 48 kHz. Validation will be implemented before upload support.

## Safety

- No firmware flashing, bootloader operations, or firmware patches.
- No commands will be sent to enter upload mode until the protocol implementation is verified.
- Never disconnect the player during an active transfer.
- If a transfer is interrupted, follow the stock Solderless recovery procedure and re-upload the affected album.

## Build

A Rust toolchain is required.

```powershell
cargo build --release
```

The CLI is under active development; consult `--help` for the commands currently available.
