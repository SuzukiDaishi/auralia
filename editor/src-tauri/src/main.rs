#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use auralia::editor_host::{EditorHostOptions, run_editor_host};
use std::{path::PathBuf, sync::Mutex, time::Duration};
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

#[derive(Default)]
struct SessionFile(Mutex<Option<PathBuf>>);

fn options() -> EditorHostOptions {
    let mut project = std::env::var_os("AURALIA_PROJECT").map(PathBuf::from);
    let mut automation = std::env::var_os("AURALIA_AUTOMATION").is_some_and(|value| value == "1");
    let mut no_audio = std::env::var_os("AURALIA_NO_AUDIO").is_some_and(|value| value == "1");
    let mut profile = std::env::var("AURALIA_PROFILE").ok();
    let mut args = std::env::args_os().skip(1);
    while let Some(argument) = args.next() {
        match argument.to_string_lossy().as_ref() {
            "--automation" => automation = true,
            "--no-audio" => no_audio = true,
            "--profile" => {
                profile = args
                    .next()
                    .map(PathBuf::from)
                    .map(|value| value.to_string_lossy().into_owned())
            }
            value if value.starts_with('-') => {}
            _ => project = Some(PathBuf::from(argument)),
        }
    }
    EditorHostOptions {
        project: project.unwrap_or_else(|| PathBuf::from(".")),
        automation,
        no_audio,
        profile,
    }
}

fn main() {
    let builder = tauri::Builder::default();
    #[cfg(debug_assertions)]
    let builder = builder
        .plugin(tauri_plugin_wdio::init())
        .plugin(tauri_plugin_wdio_webdriver::init());
    builder
        .plugin(tauri_plugin_dialog::init())
        .manage(SessionFile::default())
        .setup(|app| {
            let (sender, receiver) = std::sync::mpsc::sync_channel(1);
            tauri::async_runtime::spawn(async move {
                let _ = sender.send(run_editor_host(options()).await);
            });
            let host = receiver
                .recv_timeout(Duration::from_secs(30))
                .map_err(|_| "Editor Host startup timed out")??;
            if let Some(path) = host.session_file.clone() {
                *app.state::<SessionFile>()
                    .0
                    .lock()
                    .map_err(|_| "session lock")? = Some(path);
            }
            WebviewWindowBuilder::new(
                app,
                "main",
                WebviewUrl::External(host.url.parse().map_err(|_| "invalid Editor Host URL")?),
            )
            .title("Auralia Studio")
            .inner_size(1600.0, 1000.0)
            .min_inner_size(1100.0, 720.0)
            .resizable(true)
            .build()?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if matches!(event, tauri::WindowEvent::Destroyed)
                && let Ok(mut session) = window.state::<SessionFile>().0.lock()
                && let Some(path) = session.take()
            {
                let _ = std::fs::remove_file(path);
            }
        })
        .run(tauri::generate_context!())
        .expect("failed to run Auralia Editor");
}
