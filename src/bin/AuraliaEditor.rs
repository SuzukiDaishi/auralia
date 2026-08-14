use auralia::editor_host::{EditorHostOptions, run_editor_host};
use clap::Parser;
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "AuraliaEditor",
    version,
    about = "Auralia Studio Editor Host (Tauri and browser automation share this backend)"
)]
struct Args {
    #[arg(default_value = ".")]
    project: PathBuf,
    #[arg(long)]
    automation: bool,
    #[arg(long)]
    no_audio: bool,
    #[arg(long)]
    profile: Option<String>,
}

#[tokio::main]
async fn main() {
    if let Err(error) = run().await {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    let host = run_editor_host(EditorHostOptions {
        project: args.project,
        automation: args.automation,
        no_audio: args.no_audio,
        profile: args.profile,
    })
    .await?;
    println!("Auralia Studio: {}", host.url);
    println!("WebCLAP UI origin: {}", host.plugin_ui_origin);
    if let Some(path) = &host.session_file {
        println!("Automation session: {}", path.display());
    }
    tokio::signal::ctrl_c().await?;
    if let Some(path) = host.session_file {
        let _ = std::fs::remove_file(path);
    }
    Ok(())
}
