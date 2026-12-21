//! Development support extracted from Arkham d0b57009ba037ca8756a4f2756dcb550d8634773.
//! Consumers own check commands, publication policy and game-specific preparation.
//! This crate is independent of the tabletop runtime and rendering dependencies,
//! and the runtime crate does not depend on it.
//!
//! A consumer may embed [`reader`], [`check`], [`process`], [`shared_pins`], [`bevy_version`],
//! [`source_analysis`], [`window_capture`], [`planted_fault`], [`build_slot`], [`digest`] and [`copy_verified`], or call [`run_cli`] for the same reading,
//! admission and recording commands in a
//! process of their own, which installs its interrupt handler there. Reader arguments keep their
//! explicit byte limits, paging cursors and source hashes; recording keeps complete
//! logs, source fingerprints, interruption and child cleanup. What they produce is
//! mechanical evidence, not authority to accept or publish a result. The
//! `compare-captures` binary is not part of [`run_cli`], so the commands a consumer
//! wraps through it are unchanged.
use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsString,
    fs::{self, File, Permissions},
    io::{self, Read, Write},
    path::Path,
};

pub mod bevy_version;
pub mod build_slot;
pub mod check;
pub mod planted_fault;
pub mod process;
pub mod reader;
pub mod shared_pins;
pub mod source_analysis;
pub mod window_capture;

#[derive(Parser)]
#[command(name = "unfolded-dev-tools")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    ReadContext(reader::Args),
    ReadContextBatch(reader::BatchArgs),
    SearchContext(reader::SearchArgs),
    CheckSummary(check::summary::Args),
    ResourceSummary(check::resources::summary::Args),
    RecordCheck(check::CheckArgs),
    BuildSlot(build_slot::Args),
}

/// Run the shared commands in a dedicated process. Installs one interrupt handler;
/// callers embedding individual modules instead own their handler and exit policy.
/// `args` includes `argv[0]`, following clap's parsing convention.
pub fn run_cli(args: impl IntoIterator<Item = OsString>) -> u8 {
    let cli = match Cli::try_parse_from(args) {
        Ok(cli) => cli,
        Err(error) => {
            let code = error.exit_code() as u8;
            let _ = error.print();
            return code;
        }
    };
    let failure = if matches!(cli.command, Command::RecordCheck(_) | Command::BuildSlot(_)) {
        1
    } else {
        2
    };
    let result = process::install_interrupt_handler().and_then(|()| match cli.command {
        Command::ReadContext(args) => write_page(reader::page(args)),
        Command::ReadContextBatch(args) => write_page(reader::batch(args)),
        Command::SearchContext(args) => write_page(reader::search(args)),
        Command::CheckSummary(args) => check::summary::run(args),
        Command::ResourceSummary(args) => check::resources::summary::run(args),
        Command::RecordCheck(args) => check::run(args),
        Command::BuildSlot(args) => build_slot::run(args),
    });
    match result {
        Ok(code) => code,
        Err(error) => {
            eprintln!("unfolded-dev-tools: {error:#}");
            if process::interrupted() { 130 } else { failure }
        }
    }
}

fn write_page(page: std::result::Result<String, String>) -> Result<u8> {
    std::io::stdout().write_all(page.map_err(anyhow::Error::msg)?.as_bytes())?;
    Ok(0)
}

pub fn digest(path: &Path) -> Result<String> {
    let mut file = File::open(path).with_context(|| format!("Cannot read {}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0; 65536];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

/// Copy a file selected by its lowercase hexadecimal SHA-256 to a fresh destination.
///
/// The temporary copy is created beside the destination. Both its bytes and a
/// fresh read of the source must match `expected_sha256` before publication.
/// The installation preserves an occupied destination, including when another
/// writer wins the installation race. In that case the error chain contains an
/// I/O error with kind [`io::ErrorKind::AlreadyExists`].
///
/// If supplied, `permissions` are applied to the verified temporary file before
/// installation. Otherwise its private temporary-file permissions are kept.
/// The caller owns the source selection, destination directory and any further
/// checks between installation and use.
pub fn copy_verified(
    source: &Path,
    destination: &Path,
    expected_sha256: &str,
    permissions: Option<Permissions>,
) -> Result<()> {
    let bytes = fs::metadata(source)
        .with_context(|| {
            format!(
                "Cannot prepare copy from {} to {}",
                source.display(),
                destination.display()
            )
        })?
        .len();
    let transfer = || {
        format!(
            "{bytes} bytes from {} to {}",
            source.display(),
            destination.display()
        )
    };
    let parent = destination
        .parent()
        .with_context(|| format!("Cannot stage {}: destination needs a parent", transfer()))?;
    let directory = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    };
    let mut staged = tempfile::NamedTempFile::new_in(directory)
        .with_context(|| format!("Cannot prepare staging of {}", transfer()))?;
    let copied = (|| -> Result<()> {
        io::copy(&mut File::open(source)?, staged.as_file_mut())?;
        ensure!(
            digest(staged.path())? == expected_sha256 && digest(source)? == expected_sha256,
            "Selected source changed while copying"
        );
        if let Some(permissions) = permissions {
            staged.as_file().set_permissions(permissions)?;
        }
        Ok(())
    })();
    let (error, staged) = match copied {
        Ok(()) => match staged.persist_noclobber(destination) {
            Ok(_) => return Ok(()),
            Err(error) => (
                anyhow::Error::from(error.error).context("Cannot install verified copy"),
                error.file,
            ),
        },
        Err(error) => (error, staged),
    };
    let partial = staged.path().to_owned();
    let cleanup = match staged.close() {
        Ok(()) => "incomplete copy removed".to_owned(),
        Err(error) => format!(
            "could not remove incomplete copy {}: {error}",
            partial.display()
        ),
    };
    Err(error.context(format!("Cannot stage {}; {cleanup}", transfer())))
}
