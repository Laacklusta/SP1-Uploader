mod format;
mod protocol;
mod transport;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use std::path::Path;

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
