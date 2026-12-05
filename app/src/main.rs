// A window app in every build: no terminal opens beside it (Mel, 03/12/2026).
#![windows_subsystem = "windows"]

mod app;
mod config;
mod platform;
mod tap;
mod tap_protocol;
mod theme;
mod worker;

use std::path::PathBuf;

fn main() -> eframe::Result<()> {
    let mut shot: Option<PathBuf> = None;
    let mut tray_start = false;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--screenshot" => shot = args.next().map(PathBuf::from),
            "--tray" => tray_start = true,
            // For the installer: quit the running copy cleanly, or create the logon task for this exe.
            "--quitter" => std::process::exit(if platform::request_quit() { 0 } else { 1 }),
            "--autostart-on" => std::process::exit(if platform::set_autostart(true) { 0 } else { 1 }),
            _ => {}
        }
    }
    let headless = shot.is_some();

    // One copy at a time: a second launch asks the first one to open its window.
    if !headless && !platform::first_instance() {
        platform::request_show();
        return Ok(());
    }

    // PNT_SHOT_REAL=1: a capture with Mel's own settings (read only, the taskbar is still untouched).
    let settings = if headless && std::env::var("PNT_SHOT_REAL").is_err() { config::Settings::default() } else { config::load() };
    let want_tray = !headless && !settings.hide_tray;
    theme::set_by_name(&settings.pixel_neon.theme);
    worker::init(settings);
    // With --screenshot the taskbar is never touched.
    if !headless {
        worker::start();
        // `--quitter` from the installer: same as "Quitter" near the clock.
        std::thread::spawn(|| {
            platform::wait_for_quit_request();
            let s = worker::shared().settings.clone();
            config::save(&s);
            worker::shutdown();
            std::process::exit(0);
        });
    }

    // The icon near the clock lives on this thread for the whole run; the window comes and goes.
    // Closed, the window is really gone (no hidden eframe window: that one spun at 40 to 60 % of
    // a core, Mel, 04/12/2026), and only the worker and this icon stay, at 0 %.
    app::MAIN_TID.store(platform::current_thread_id(), std::sync::atomic::Ordering::SeqCst);
    let tray = if want_tray { app::build_tray() } else { None };
    // Without the icon, minimize stays a normal minimize (nowhere to come back from).
    app::TRAY_ON.store(tray.is_some(), std::sync::atomic::Ordering::SeqCst);
    if !headless {
        std::thread::spawn(|| {
            while platform::wait_for_show_request() {
                app::open_window();
            }
        });
    }

    // Started with Windows (--tray): no window at all until Mel asks for it.
    let mut open_now = !(tray_start && tray.is_some());
    let mut r = Ok(());
    loop {
        if open_now {
            r = eframe::run_native(platform::WINDOW_TITLE, native_options(headless), {
                let shot = shot.clone();
                Box::new(move |cc| Ok(Box::new(app::App::new(cc, shot))))
            });
        }
        if headless || tray.is_none() || r.is_err() {
            break;
        }
        // The close button quits, like Steady Frame (Mel, 05/12/2026). Only minimize keeps the icon.
        if open_now && !app::TO_TRAY.swap(false, std::sync::atomic::Ordering::SeqCst) {
            break;
        }
        platform::pump_messages_until(|| app::OPEN.swap(false, std::sync::atomic::Ordering::SeqCst));
        open_now = true;
    }
    drop(tray);
    // Leaving for good: put every taskbar back as Windows draws it.
    worker::shutdown();
    r
}

fn native_options(headless: bool) -> eframe::NativeOptions {
    let icon = theme::neon_icon(64);
    let mut vb = eframe::egui::ViewportBuilder::default()
        .with_title(platform::WINDOW_TITLE)
        .with_inner_size([1120.0, 760.0])
        .with_min_inner_size([900.0, 560.0])
        .with_icon(eframe::egui::IconData { rgba: icon, width: 64, height: 64 });
    if headless {
        vb = vb.with_active(false);
        #[cfg(windows)]
        {
            vb = vb.with_window_level(eframe::egui::WindowLevel::AlwaysOnBottom);
        }
    }
    eframe::NativeOptions { viewport: vb, ..Default::default() }
}
