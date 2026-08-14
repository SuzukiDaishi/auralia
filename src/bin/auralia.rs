use auralia::{
    artifact::load_bank,
    bank::{Bank, core_supported_features},
    bindings::{BindingTarget, write_bindings},
    ids::ResourceId,
    migration::migrate_project,
    query::parse_query,
    runtime::{CallbackType, OutputLayout, Runtime, RuntimeConfig},
    scaffold::create_project,
    toolchain::{
        build_all_projects, build_project, build_project_named, check_project, format_project,
    },
};
use clap::{Parser, Subcommand};
use std::{ffi::OsString, fs, path::PathBuf, str::FromStr, sync::Arc};

#[derive(Parser)]
#[command(
    name = "auralia",
    version,
    about = "Auralia v0.4.4 reference toolchain"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    Check {
        #[arg(default_value = ".")]
        project: PathBuf,
    },
    Build {
        #[arg(default_value = ".")]
        project: PathBuf,
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[arg(long)]
        profile: Option<String>,
        #[arg(long)]
        target: Option<String>,
        /// Build one declared Bank. Without this option, all declared Banks are built.
        #[arg(long)]
        bank: Option<String>,
        /// Generate one or more of: rust, c, csharp, typescript.
        #[arg(long = "bindings", value_delimiter = ',')]
        bindings: Vec<String>,
    },
    Fmt {
        #[arg(default_value = ".")]
        project: PathBuf,
        #[arg(long)]
        check: bool,
    },
    Test {
        #[arg(default_value = ".")]
        project: PathBuf,
        #[arg(long)]
        profile: Option<String>,
    },
    Render {
        bank: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long)]
        event: Option<String>,
        #[arg(long, default_value_t = 48_000)]
        sample_rate: u32,
        #[arg(long, default_value_t = 300.0)]
        max_seconds: f64,
    },
    Inspect {
        bank: PathBuf,
        #[arg(long)]
        verify_all: bool,
    },
    Query {
        query: String,
    },
    Scaffold {
        directory: PathBuf,
        name: String,
    },
    Migrate {
        #[arg(default_value = ".")]
        project: PathBuf,
        #[arg(long)]
        to: String,
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[arg(long)]
        apply: bool,
    },
}

fn main() {
    if let Err(error) = run() {
        eprintln!("error: {error}");
        std::process::exit(1)
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    match Cli::parse_from(command_line_args()).command {
        Command::Check { project } => {
            let checked = check_project(&project)?;
            print_diagnostics(&checked.compiled.diagnostics);
            if !checked.compiled.diagnostics.is_empty() {
                return Err(format!(
                    "{} compiler diagnostic(s)",
                    checked.compiled.diagnostics.len()
                )
                .into());
            }
            println!(
                "OK: {} event(s), {} node(s), {} media file(s)",
                checked.compiled.program.events.len(),
                checked.compiled.program.nodes.len(),
                checked.compiled.program.media.len()
            );
        }
        Command::Build {
            project,
            output,
            profile,
            target,
            bank,
            bindings,
        } => {
            let checked = check_project(&project)?;
            print_diagnostics(&checked.compiled.diagnostics);
            if !checked.compiled.diagnostics.is_empty() {
                return Err(format!(
                    "{} compiler diagnostic(s)",
                    checked.compiled.diagnostics.len()
                )
                .into());
            }
            let built = if let Some(bank) = bank.as_deref() {
                vec![build_project_named(
                    &project,
                    profile.as_deref(),
                    target.as_deref(),
                    output.as_deref(),
                    Some(bank),
                )?]
            } else {
                build_all_projects(
                    &project,
                    profile.as_deref(),
                    target.as_deref(),
                    output.as_deref(),
                )?
            };
            for result in built {
                for value in &bindings {
                    let binding_target = BindingTarget::from_str(value)?;
                    let stem = result
                        .bank_path
                        .file_stem()
                        .and_then(|value| value.to_str())
                        .unwrap_or("Bank");
                    let path = result
                        .bank_path
                        .with_file_name(format!("{stem}.bindings.{}", binding_target.extension()));
                    write_bindings(&checked.compiled.program, binding_target, &path)?;
                    println!("generated {}", path.display());
                }
                println!(
                    "built {} ({} bytes, {} resources)",
                    result.bank_path.display(),
                    result.bank_size,
                    result.resource_count
                );
            }
        }
        Command::Fmt { project, check } => {
            let changed = format_project(&project, check)?;
            if check && changed != 0 {
                return Err(format!("{changed} source file(s) need formatting").into());
            }
            println!(
                "{} {} source file(s)",
                if check { "checked" } else { "formatted" },
                changed
            );
        }
        Command::Test { project, profile } => {
            let checked = check_project(&project)?;
            print_diagnostics(&checked.compiled.diagnostics);
            if !checked.compiled.diagnostics.is_empty() {
                return Err(format!(
                    "{} compiler diagnostic(s)",
                    checked.compiled.diagnostics.len()
                )
                .into());
            }
            checked.compiled.program.validate()?;
            let built = build_project(&project, profile.as_deref(), None, None)?;
            println!(
                "test OK: {} ({} exports)",
                built.bank_path.display(),
                checked.compiled.program.exports.len()
            );
        }
        Command::Render {
            bank,
            output,
            event,
            sample_rate,
            max_seconds,
        } => {
            if !max_seconds.is_finite() || max_seconds <= 0.0 {
                return Err("--max-seconds must be positive".into());
            }
            let parsed = Bank::parse(Arc::from(fs::read(&bank)?), &core_supported_features())?;
            let artifact = load_bank(&parsed)?;
            let event_id = match event {
                Some(value) => parsed
                    .manifest
                    .exports
                    .iter()
                    .find(|(name, _)| name == &value)
                    .map(|(_, id)| *id)
                    .or_else(|| ResourceId::from_str(&value).ok())
                    .ok_or_else(|| format!("event export or ResourceId not found: {value}"))?,
                None => parsed
                    .manifest
                    .default_entry
                    .ok_or("bank has no default entry; pass --event")?,
            };
            let config = RuntimeConfig {
                sample_rate,
                max_block_frames: 1,
                output_layout: OutputLayout::Stereo,
                ..RuntimeConfig::default()
            };
            let mut runtime = Runtime::new(config)?;
            let control = runtime.control();
            let handle = control.mount_program_with_plugins(
                artifact.logical_bank_id,
                0,
                artifact.program,
                artifact.media,
                artifact.plugin_modules,
            )?;
            let playing = control.event_play(handle, event_id)?;
            let spec = hound::WavSpec {
                channels: 2,
                sample_rate,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            };
            if let Some(parent) = output.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut writer = hound::WavWriter::create(&output, spec)?;
            let max_frames = (max_seconds * f64::from(sample_rate)).round() as u64;
            let mut frame = [0.0_f32; 2];
            let mut finished = false;
            for _ in 0..max_frames {
                runtime.render(1, &mut frame)?;
                writer.write_sample(frame[0])?;
                writer.write_sample(frame[1])?;
                control.dispatch_callbacks(|callback| {
                    if callback.handle == playing
                        && callback.callback_type == CallbackType::EventFinished
                    {
                        finished = true;
                    }
                });
                if finished {
                    break;
                }
            }
            writer.finalize()?;
            if !finished {
                return Err(format!("render exceeded {max_seconds}s safety limit").into());
            }
            println!("rendered {}", output.display());
        }
        Command::Inspect { bank, verify_all } => {
            let parsed = Bank::parse(Arc::from(fs::read(bank)?), &core_supported_features())?;
            if verify_all {
                parsed.verify_all_payloads()?;
            }
            println!("Auralia Bank {}", parsed.manifest.name);
            println!("id: {}", parsed.bank_id);
            println!("resources: {}", parsed.entries.len());
            println!(
                "default: {}",
                parsed
                    .manifest
                    .default_entry
                    .map_or_else(|| "none".into(), |v| v.to_string())
            );
            println!("features: {:?}", parsed.manifest.required_features);
        }
        Command::Query { query } => {
            println!("{}", serde_json::to_string_pretty(&parse_query(&query)?)?)
        }
        Command::Scaffold { directory, name } => {
            let created = create_project(&directory, &name)?;
            println!("created {}", created.root.display());
            println!("built demo {}", created.demo_bank.bank_path.display());
        }
        Command::Migrate {
            project,
            to,
            output,
            apply,
        } => {
            let (root, transaction) = migrate_project(&project, &to)?;
            if apply {
                transaction.prepare(&root)?.commit()?;
                println!("migrated {} to language {to}", root.display());
            } else {
                let json = serde_json::to_vec_pretty(&transaction)?;
                if let Some(output) = output {
                    if let Some(parent) = output.parent() {
                        fs::create_dir_all(parent)?;
                    }
                    fs::write(&output, json)?;
                    println!("wrote migration transaction {}", output.display());
                } else {
                    println!("{}", String::from_utf8(json)?);
                }
            }
        }
    }
    Ok(())
}

fn command_line_args() -> Vec<OsString> {
    let mut args: Vec<_> = std::env::args_os().collect();
    let cargo_plugin = args
        .first()
        .and_then(|value| std::path::Path::new(value).file_stem())
        .is_some_and(|value| {
            value
                .to_string_lossy()
                .eq_ignore_ascii_case("cargo-auralia")
        });
    if cargo_plugin && args.get(1).is_some_and(|value| value == "auralia") {
        args.remove(1);
    }
    args
}

fn print_diagnostics(diagnostics: &[auralia::compiler::CompilerDiagnostic]) {
    for diagnostic in diagnostics {
        eprintln!(
            "{}:{}-{}: {} {}",
            diagnostic.path.display(),
            diagnostic.start,
            diagnostic.end,
            diagnostic.code,
            diagnostic.message
        );
    }
}
