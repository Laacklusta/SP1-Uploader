mod format;
mod protocol;
mod transport;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use std::path::Path;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::time::Instant;

#[derive(Debug, Parser)]
#[command(name = "sp1-uploader", version, about = "Stock SP-1 album preparation and USB upload CLI")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Validate one combined eight-channel WAV track.
    Validate { file: std::path::PathBuf },
    /// Encode one validated WAV into raw SP-1 audio sectors (no album metadata).
    EncodeTrack {
        file: std::path::PathBuf,
        #[arg(long, default_value_t = 80.0)]
        bpm: f64,
        #[arg(long)]
        output: std::path::PathBuf,
    },
    /// List serial ports currently visible to Windows.
    Ports,
    /// Read the stock device state without changing its mode.
    Inspect {
        /// Serial port name, such as COM7.
        #[arg(long)]
        port: String,
    },
    /// Show the verified stock protocol profile. Device writes are not enabled yet.
    Status,
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Validate { file } => validate_wav(&file),
        Commands::EncodeTrack { file, bpm, output } => encode_track(&file, bpm, &output),
        Commands::Ports => list_ports(),
        Commands::Inspect { port } => inspect_device(&port),
        Commands::Status => {
            println!("SP1 Uploader — stock firmware mode");
            println!("Transport: USB CDC, {} baud", protocol::BAUD_RATE);
            println!("Album sector: {} bytes ({} chunks, {} frames)", format::SECTOR_SIZE, format::SECTOR_SIZE / protocol::DATA_CHUNK_SIZE, format::FRAMES_PER_SECTOR);
            println!("Album data chunk: {} bytes", protocol::DATA_CHUNK_SIZE);
            println!("Chunk payload: {} bytes", protocol::DATA_PAYLOAD_SIZE);
            println!("Packet framing: COBS + CRC-8");
            println!("Read-only state query: available");
            println!("Album writes: DISABLED pending end-to-end protocol tests");
            println!("Firmware flashing: NOT SUPPORTED");
            Ok(())
        }
    }
}


/// Pre-encode a WAV to contiguous 8 KiB SP-1 audio sectors. The output is a
/// track payload only; it deliberately excludes album metadata and is not
/// directly flashable/uploadable until the album builder assembles the layout.
fn encode_track(input: &Path, bpm: f64, output: &Path) -> Result<()> {
    let mut reader = hound::WavReader::open(input)
        .with_context(|| format!("Could not open WAV file: {}", input.display()))?;
    let spec = reader.spec();
    if spec.channels != 8 || spec.sample_rate != 48_000
        || spec.sample_format != hound::SampleFormat::Int || spec.bits_per_sample != 24
    {
        bail!("Expected 8-channel, 48 kHz, 24-bit integer PCM WAV");
    }

    let total_frames = reader.duration() as usize;
    let total_sectors = total_frames.div_ceil(format::FRAMES_PER_SECTOR);
    let mut encoder = format::AudioSectorEncoder::new(bpm);
    let mut writer = BufWriter::new(File::create(output)
        .with_context(|| format!("Could not create {}", output.display()))?);
    let mut samples = reader.samples::<i32>();
    let started = Instant::now();
    let mut frames_written = 0usize;

    for sector_index in 0..total_sectors {
        let frame_count = (total_frames - frames_written).min(format::FRAMES_PER_SECTOR);
        // Fixed-size stack staging avoids a heap allocation for every sector.
        let mut frames = [[0i32; 8]; format::FRAMES_PER_SECTOR];
        for frame in frames.iter_mut().take(frame_count) {
            for sample in frame {
                *sample = samples.next()
                    .context("WAV ended before the declared frame count")?
                    .context("Invalid PCM sample in WAV")?;
                if *sample < -8_388_608 || *sample > 8_388_607 {
                    bail!("WAV sample is outside signed 24-bit PCM range");
                }
            }
        }
        let sector = encoder.encode_sector(sector_index, &frames[..frame_count])
            .context("Could not encode SP-1 audio sector")?;
        writer.write_all(&sector).context("Failed writing encoded sector")?;
        frames_written += frame_count;
    }
    writer.flush().context("Failed flushing encoded track file")?;

    let elapsed = started.elapsed().as_secs_f64();
    let bytes = total_sectors * format::SECTOR_SIZE;
    println!("Encoded {} frames into {} sectors ({} bytes) in {:.2}s",
        frames_written, total_sectors, bytes, elapsed);
    if elapsed > 0.0 {
        println!("Encoder throughput: {:.1} MB/s",
            (frames_written * 24) as f64 / elapsed / 1_000_000.0);
    }
    println!("Track payload: {}", output.display());
    println!("Note: this is audio-sector data only, not a complete album image.");
    Ok(())
}

fn inspect_device(port_name: &str) -> Result<()> {
    println!("Opening {port_name} in read-only mode...");
    let mut device = transport::Sp1Connection::open(port_name)?;
    let state = device.query_state()?;
    let label = match state.as_slice() {
        [0, 0, 1, 0, 0] => "bootloader mode",
        [1, 0, 5, 1, 0] => "album transfer mode",
        _ => "unknown state",
    };
    println!("Device state: {state:?} ({label})");
    Ok(())
}

fn validate_wav(path: &Path) -> Result<()> {
    let reader = hound::WavReader::open(path)
        .with_context(|| format!("Could not open WAV file: {}", path.display()))?;
    let spec = reader.spec();

    println!("File: {}", path.display());
    println!("Channels: {}", spec.channels);
    println!("Sample rate: {} Hz", spec.sample_rate);
    println!("Sample format: {:?}", spec.sample_format);
    println!("Bits per sample: {}", spec.bits_per_sample);
    println!("Duration: {:.3} seconds", reader.duration() as f64 / spec.sample_rate as f64);

    let mut problems = Vec::new();
    if spec.channels != 8 {
        problems.push(format!("expected 8 channels, found {}", spec.channels));
    }
    if spec.sample_rate != 48_000 {
        problems.push(format!("expected 48000 Hz, found {}", spec.sample_rate));
    }
    if spec.sample_format != hound::SampleFormat::Int || spec.bits_per_sample != 24 {
        problems.push(format!("expected 24-bit integer PCM, found {:?}/{}-bit", spec.sample_format, spec.bits_per_sample));
    }

    if !problems.is_empty() {
        println!("\nNOT READY for stock Solderless format:");
        for problem in problems {
            println!("  - {problem}");
        }
        bail!("WAV validation failed");
    }

    println!("\nWAV format matches the documented stock Solderless track format.");
    Ok(())
}

fn list_ports() -> Result<()> {
    let ports = serialport::available_ports().context("Could not enumerate serial ports")?;
    if ports.is_empty() {
        println!("No serial ports found.");
        return Ok(());
    }

    for port in ports {
        println!("{}\t{:?}", port.port_name, port.port_type);
    }
    Ok(())
}
