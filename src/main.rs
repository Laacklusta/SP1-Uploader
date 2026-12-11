use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(name = "sp1-uploader", version, about = "Stock SP-1 album preparation and USB upload CLI")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Validate one combined eight-channel WAV track.
    Validate {
        /// WAV file to inspect.
        file: PathBuf,
    },
    /// List serial ports currently visible to Windows.
    Ports,
    /// Show protocol implementation status. Device writes are intentionally disabled for now.
    Status,
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Validate { file } => validate_wav(&file),
        Commands::Ports => list_ports(),
        Commands::Status => {
            println!("Stock SP-1 uploader: early development");
            println!("USB upload writes: DISABLED");
            println!("Firmware flashing: NOT SUPPORTED");
            println!("Protocol framing and device-state handling must be verified before upload is enabled.");
            Ok(())
        }
    }
}

fn validate_wav(path: &PathBuf) -> Result<()> {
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
