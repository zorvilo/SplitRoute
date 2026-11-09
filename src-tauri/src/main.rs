//! 桌面应用入口，组装状态、单实例机制、托盘和命令。
//!
//! # 作者
//! lhy

#![windows_subsystem = "windows"]
mod application;
mod commands;
mod desktop;
mod domain;
mod infrastructure;
mod settings;
use tauri::Manager;
/// 配置实例标识，组装共享服务并注册桌面命令后启动应用。
///
/// # 作者
/// lhy
fn main() {
    let mut context = tauri::generate_context!();
    if cfg!(debug_assertions) {
        context.config_mut().identifier.push_str(".dev");
        for window in &mut context.config_mut().app.windows {
            window.title.push_str("（开发）");
        }
    }
    // 管理员实例必须使用独立标识，避免被重定向到普通权限实例。
    if infrastructure::privilege::require_admin().is_ok() {
        context.config_mut().identifier.push_str(".admin");
    }
    tauri::Builder::default()
        .manage(desktop::MainWindowShown::default())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            desktop::show(app);
        }))
        .on_page_load(desktop::show_after_page_load)
        .setup(|app| {
            let journal =
                infrastructure::storage::FileJournal::new().map_err(std::io::Error::other)?;
            app.manage(commands::AppState(std::sync::Mutex::new(
                application::Service {
                    network: infrastructure::network::WindowsNetwork,
                    journal,
                },
            )));
            let preferences = settings::Preferences::load().map_err(std::io::Error::other)?;
            app.manage(settings::PreferencesState(std::sync::Mutex::new(
                preferences,
            )));
            desktop::setup(app)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            infrastructure::privilege::restart_as_admin,
            commands::snapshot,
            commands::enable,
            commands::restore,
            commands::probe_connectivity,
            settings::get_preferences,
            settings::save_preferences,
            desktop::finish_window_close,
            settings::open_project_link,
            infrastructure::releases::check_update,
            infrastructure::releases::install_update
        ])
        .run(context)
        .expect("无法启动 SplitRoute");
}
