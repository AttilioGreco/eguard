mod agent;
mod app;
mod config;

use std::sync::{Arc, RwLock};

use tokio::sync::mpsc;

use agent::UiRequest;
use config::Placement;

fn main() -> std::io::Result<()> {
    let (ui_tx, mut ui_rx) = mpsc::unbounded_channel();
    let responses = agent::ResponderMap::default();
    let (initial, modified) = config::load();
    let shared_config = Arc::new(RwLock::new(initial));
    config::watch(Arc::clone(&shared_config), modified)?;
    agent::spawn(ui_tx, responses.clone(), Arc::clone(&shared_config));

    let mut next = None;
    loop {
        let info = match next.take() {
            Some(info) => info,
            None => match ui_rx.blocking_recv() {
                Some(UiRequest::Begin { info }) => info,
                Some(UiRequest::Prompt { info, .. }) => {
                    app::cancel_pending(&responses, &info.cookie);
                    continue;
                }
                Some(_) => continue,
                // ponytail: the agent thread only drops the sender when it failed; exit non-zero so systemd restarts us
                None => return Err(std::io::Error::other("polkit agent stopped")),
            },
        };

        let config = shared_config.read().unwrap().clone();
        let viewport = config.window.viewport(&config.text.window_title);
        let options = eframe::NativeOptions {
            viewport: viewport.clone(),
            centered: config.window.placement == Placement::Center,
            run_and_return: true,
            ..Default::default()
        };

        if let Err(error) = eframe::run_native(
            "eguard",
            options,
            Box::new(|_| {
                Ok(Box::new(app::App::new(
                    info,
                    &mut ui_rx,
                    &mut next,
                    &responses,
                    &shared_config,
                    config,
                    viewport,
                )))
            }),
        ) {
            eprintln!("eguard: could not run the authentication window: {error}");
        }
    }
}
