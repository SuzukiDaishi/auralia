use auralia::scaffold::create_project;
use clap::Parser;
use std::{ffi::OsString, path::PathBuf};

#[derive(Parser)]
#[command(
    name = "cargo create-auralia",
    version,
    about = "Create a buildable Cargo-based Auralia project"
)]
struct Args {
    project_name: String,
    #[arg(long, default_value = ".")]
    directory: PathBuf,
}

fn main() {
    if let Err(error) = run() {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args: Vec<OsString> = std::env::args_os().collect();
    if args.get(1).is_some_and(|value| value == "create-auralia") {
        args.remove(1);
    }
    let args = Args::parse_from(args);
    let created = create_project(&args.directory, &args.project_name)?;
    println!("Created Auralia project {}", created.root.display());
    println!("Namespace: {}", created.namespace);
    println!("Demo Bank: {}", created.demo_bank.bank_path.display());
    Ok(())
}
