//! 从固定 Gitee、GitHub 更新源检查、验签和安装更新。
//!
//! # 作者
//! lhy

use crate::domain::AppResult;
use serde::{Deserialize, Serialize};
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tauri::{ipc::Channel, Manager};
use tauri_plugin_updater::UpdaterExt;
use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::ERROR_SUCCESS,
        System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ},
    },
};

static INSTALLING: AtomicBool = AtomicBool::new(false);

/// 当前应用与已发布版本的比较结果。
///
/// # 作者
/// lhy
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    /// 是否存在高于当前版本的正式发布。
    pub available: bool,
    /// 发布版本号。
    pub latest: String,
    /// 仓库是否存在正式发布。
    pub published: bool,
    /// 当前安装版能否通过签名安装包升级。
    pub can_install: bool,
}

/// 更新包下载进度，完成验签后进入安装阶段。
///
/// # 作者
/// lhy
#[derive(Serialize)]
pub struct UpdateProgress {
    downloaded: u64,
    total: Option<u64>,
    installing: bool,
}

/// 只允许升级 Windows 安装记录指向的程序，避免便携版误触发覆盖安装。
///
/// # 作者
/// lhy
fn installed_executable() -> bool {
    if cfg!(debug_assertions) {
        return false;
    }
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    // NSIS 根据发行者注册项恢复安装目录，卸载项用于确认安装仍存在。
    let install = registry_location(w!("Software\\zorvilo\\SplitRoute"), PCWSTR::null());
    let uninstall = registry_location(
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\SplitRoute"),
        w!("InstallLocation"),
    );
    install.zip(uninstall).is_some_and(|(install, uninstall)| {
        matches_install_location(&exe, &install) && matches_install_location(&exe, &uninstall)
    })
}

/// 读取 NSIS 保存的当前用户安装目录。
///
/// # 作者
/// lhy
fn registry_location(key: PCWSTR, name: PCWSTR) -> Option<String> {
    let mut value = [0u16; 1024];
    let mut size = std::mem::size_of_val(&value) as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            RRF_RT_REG_SZ,
            None,
            Some(value.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if result != ERROR_SUCCESS {
        return None;
    }
    let end = value
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(value.len());
    String::from_utf16(&value[..end]).ok()
}

/// 比较安装记录里的程序路径，兼容 NSIS 写入的带引号目录。
///
/// # 作者
/// lhy
fn matches_install_location(exe: &Path, location: &str) -> bool {
    let dir = Path::new(location.trim_matches('"'));
    dir.is_absolute()
        && dir
            .join("splitroute.exe")
            .canonicalize()
            .ok()
            .zip(exe.canonicalize().ok())
            .is_some_and(|(installed, running)| installed == running)
}

/// 固定更新来源；自动模式仅在请求失败时尝试备用来源。
#[derive(Clone, Copy, Deserialize, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum UpdateSource {
    #[default]
    Auto,
    Gitee,
    Github,
}
impl UpdateSource {
    fn endpoint(self) -> &'static str {
        match self {
            Self::Auto | Self::Gitee => {
                "https://gitee.com/liuliang6666/split-route/raw/main/latest.json"
            }
            Self::Github => {
                "https://github.com/zorvilo/SplitRoute/releases/latest/download/latest.json"
            }
        }
    }
}

async fn find_update(
    app: &tauri::AppHandle,
    source: UpdateSource,
) -> AppResult<Option<tauri_plugin_updater::Update>> {
    let sources: &[UpdateSource] = match source {
        UpdateSource::Auto => &[UpdateSource::Gitee, UpdateSource::Github],
        UpdateSource::Gitee => &[UpdateSource::Gitee],
        UpdateSource::Github => &[UpdateSource::Github],
    };
    let mut errors = Vec::new();
    for source in sources {
        let updater = app
            .updater_builder()
            .endpoints(vec![source
                .endpoint()
                .parse()
                .map_err(|e| format!("更新地址无效：{e}"))?])
            .map_err(|e| e.to_string())?
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| e.to_string())?;
        match updater.check().await {
            Ok(update) => return Ok(update),
            Err(error) => errors.push(format!("{}: {error:?}", source.endpoint())),
        }
    }
    Err(format!("检查更新失败：{}", errors.join("；")))
}

/// 使用与下载相同的官方更新器检查清单，避免两套检查结果不一致。
#[tauri::command]
pub async fn check_update(
    app: tauri::AppHandle,
    source: Option<UpdateSource>,
) -> AppResult<UpdateInfo> {
    let update = find_update(&app, source.unwrap_or_default()).await?;
    Ok(UpdateInfo {
        available: update.is_some(),
        latest: update
            .as_ref()
            .map(|u| u.version.clone())
            .unwrap_or_else(|| env!("CARGO_PKG_VERSION").into()),
        published: true,
        can_install: update.is_some() && installed_executable(),
    })
}

/// 下载签名安装包，完成验签后交给 Tauri 安装并退出旧进程。
///
/// # 作者
/// lhy
#[tauri::command]
pub async fn install_update(
    app: tauri::AppHandle,
    progress: Channel<UpdateProgress>,
    source: Option<UpdateSource>,
    version: String,
) -> AppResult<()> {
    if !installed_executable() {
        return Err("只有安装版支持应用内更新".into());
    }
    if INSTALLING.swap(true, Ordering::AcqRel) {
        return Err("正在更新，请稍候".into());
    }
    let result = async {
        let mut update = find_update(&app, source.unwrap_or_default())
            .await?
            .ok_or("当前没有可安装的新版")?;
        if update.version != version {
            return Err("更新源版本已变化，请重新检查更新".into());
        }
        update.timeout = Some(Duration::from_secs(120));
        let mut downloaded = 0u64;
        let bytes = update
            .download(
                |chunk, total| {
                    downloaded = downloaded.saturating_add(chunk as u64);
                    let _ = progress.send(UpdateProgress {
                        downloaded,
                        total,
                        installing: false,
                    });
                },
                || {},
            )
            .await
            .map_err(|e| format!("下载或校验更新失败：{e:?}"))?;
        if !installed_executable() {
            return Err("安装位置已改变，请重新打开安装版再更新".into());
        }
        let routing = app.state::<crate::commands::AppState>();
        let mut routing_guard = routing
            .0
            .try_lock()
            .map_err(|_| "请在分流操作完成后重试更新")?;
        let preferences = app.state::<crate::settings::PreferencesState>();
        let _preferences_guard = preferences
            .0
            .try_lock()
            .map_err(|_| "请在设置保存完成后重试更新")?;
        routing_guard
            .restore()
            .map_err(|e| format!("安装前停止分流失败：{e}"))?;
        let _ = progress.send(UpdateProgress {
            downloaded,
            total: Some(downloaded),
            installing: true,
        });
        update
            .install(bytes)
            .map_err(|e| format!("无法启动更新安装程序：{e}"))
    }
    .await;
    INSTALLING.store(false, Ordering::Release);
    result
}

/// 解析发布标签并与编译时版本比较，判断是否存在新版。
///
/// # 作者
/// lhy
#[cfg(test)]
fn release_info(tag: &str) -> AppResult<UpdateInfo> {
    let latest =
        semver::Version::parse(tag.trim_start_matches('v')).map_err(|_| "发布版本号无效")?;
    let current = semver::Version::parse(env!("CARGO_PKG_VERSION")).map_err(|e| e.to_string())?;
    Ok(UpdateInfo {
        available: latest > current,
        latest: latest.to_string(),
        published: true,
        can_install: false,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn update_sources_are_fixed_and_unknown_sources_are_rejected() {
        assert!(UpdateSource::Gitee
            .endpoint()
            .starts_with("https://gitee.com/"));
        assert!(UpdateSource::Github
            .endpoint()
            .starts_with("https://github.com/"));
        assert!(serde_json::from_str::<UpdateSource>(r#""https://example.com""#).is_err());
        assert!(matches!(
            serde_json::from_str::<UpdateSource>(r#""auto""#).unwrap(),
            UpdateSource::Auto
        ));
    }

    /// 验证未来版本、当前版本、旧版和非法标签的更新判断。
    ///
    /// # 作者
    /// lhy
    #[test]
    fn compares_actual_release_versions() {
        let current = env!("CARGO_PKG_VERSION");
        let mut next = semver::Version::parse(current).unwrap();
        next.major += 1;
        assert!(release_info(&format!("v{next}")).unwrap().available);
        assert!(!release_info(current).unwrap().available);
        assert!(!release_info("0.1.0").unwrap().available);
        assert!(!release_info("v0.1.0-beta.1").unwrap().available);
        assert!(release_info("invalid").is_err());
    }

    /// 验证带引号的安装路径可以识别，其他位置的 exe 保持手动下载。
    ///
    /// # 作者
    /// lhy
    #[test]
    fn recognizes_only_the_registered_executable() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("splitroute.exe");
        let portable = dir.path().join("SplitRoute-portable.exe");
        std::fs::write(&exe, []).unwrap();
        std::fs::write(&portable, []).unwrap();
        let location = format!("\"{}\"", dir.path().display());
        assert!(matches_install_location(&exe, &location));
        assert!(!matches_install_location(&portable, &location));
        assert!(!matches_install_location(&exe, ""));
    }
}
