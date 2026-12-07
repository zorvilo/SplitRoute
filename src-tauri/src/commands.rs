//! 前端路由命令入口，负责权限检查、状态互斥和快照组装。
//!
//! # 作者
//! lhy

use crate::application::Network;
use crate::{
    application::{Memory, RoutingStatus, Service},
    domain::{Adapter, AppResult, Config, Route},
    infrastructure::network::WindowsNetwork,
};
use serde::Serialize;
use std::sync::Mutex;
/// 使用 Windows 网络与文件记录存储的应用服务类型。
///
/// # 作者
/// lhy
pub type AppService = Service<WindowsNetwork, Memory>;
/// 命令间共享并通过互斥锁保护的分流服务。
///
/// # 作者
/// lhy
pub struct AppState(pub Mutex<AppService>);
/// 在线程池中执行内外网探测，避免阻塞桌面主线程。
///
/// # 作者
/// lhy
#[tauri::command]
pub async fn probe_connectivity(
    request: crate::infrastructure::connectivity::ProbeRequest,
) -> AppResult<crate::infrastructure::connectivity::Connectivity> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::infrastructure::connectivity::check(request)
    })
    .await
    .map_err(|e| e.to_string())?
}
/// 前端读取的实际网卡、路由、恢复配置和状态快照。
///
/// # 作者
/// lhy
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    /// 本次读取的可用 IPv4 接口。
    adapters: Vec<Adapter>,
    /// 本次撤销记录中的原接口，用于断开后保留名称。
    saved_adapters: Vec<Adapter>,
    /// 系统当前 IPv4 路由列表。
    routes: Vec<Route>,
    interface_names: std::collections::HashMap<String, String>,
    interface_metrics: std::collections::HashMap<String, u32>,
    /// 当前进程是否仍有待撤销的修改。
    pending: bool,
    /// 与实际网卡及路由匹配后的状态。
    routing_status: RoutingStatus,
    /// 当前进程中正在管理的分流配置。
    config: Option<Config>,
    /// 当前进程是否具有管理员权限。
    is_admin: bool,
}
/// 读取配置、当前撤销记录和实际网络，组装界面快照。
///
/// # 作者
/// lhy
#[tauri::command]
pub fn snapshot(state: tauri::State<AppState>) -> AppResult<Snapshot> {
    let s = state.0.lock().map_err(|_| "操作状态异常，请重启应用")?;
    let record = s.current_record()?;
    let config = record.as_ref().map(|r| r.config.clone());
    let adapters = s.network.adapters()?;
    let routes = s.network.routes()?;
    let routing_status = s.status(config.as_ref(), &adapters, &routes)?;
    Ok(Snapshot {
        saved_adapters: record
            .as_ref()
            .map(|r| r.adapters.clone())
            .unwrap_or_default(),
        adapters,
        interface_names: crate::infrastructure::network::route_interface_names(&routes),
        interface_metrics: crate::infrastructure::network::route_interface_metrics(&routes),
        routes,
        pending: record.is_some(),
        routing_status,
        config,
        is_admin: crate::infrastructure::privilege::require_admin().is_ok(),
    })
}
/// 检查管理员权限并互斥执行分流。
///
/// # 作者
/// lhy
#[tauri::command]
pub fn enable(config: Config, state: tauri::State<AppState>) -> AppResult<()> {
    crate::infrastructure::privilege::require_admin()?;
    let mut s = state.0.lock().map_err(|_| "操作状态异常，请重启应用")?;
    crate::domain::plan(&config, &s.network.adapters()?)?;
    s.enable(&config)
}
/// 用户手动重新应用当前分流，保留原撤销记录。
#[tauri::command]
pub fn reapply(state: tauri::State<AppState>) -> AppResult<()> {
    crate::infrastructure::privilege::require_admin()?;
    state
        .0
        .lock()
        .map_err(|_| "操作状态异常，请重启应用")?
        .reapply()
}
/// 检查管理员权限并互斥撤销本次记录的修改。
///
/// # 作者
/// lhy
#[tauri::command]
pub fn restore(state: tauri::State<AppState>) -> AppResult<()> {
    crate::infrastructure::privilege::require_admin()?;
    state
        .0
        .lock()
        .map_err(|_| "操作状态异常，请重启应用")?
        .restore()
}
