//! 应用设置目录与原子写入。
//!
//! # 作者
//! lhy

use crate::domain::AppResult;
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};
use windows::{
    core::PCWSTR,
    Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH},
};

/// 应用本地目录中的设置存储。
///
/// # 作者
/// lhy
pub struct AppData {
    /// 当前用户的应用数据目录。
    pub root: PathBuf,
}
impl AppData {
    /// 定位当前用户的应用数据目录，不存在时创建目录。
    ///
    /// # 作者
    /// lhy
    pub fn new() -> AppResult<Self> {
        let root = std::env::var_os("LOCALAPPDATA").ok_or("无法定位本地配置目录")?;
        let root = PathBuf::from(root).join("SplitRoute");
        fs::create_dir_all(&root).map_err(|e| e.to_string())?;
        Ok(Self { root })
    }
}
/// 先写入并同步临时文件，再以写穿透方式替换目标文件。
///
/// # 参数
/// - `path`：目标文件路径。
/// - `bytes`：需要完整落盘的文件内容。
///
/// # 错误
/// 创建、写入、同步或替换文件失败时返回错误。
///
/// # 作者
/// lhy
pub(crate) fn atomic(path: &Path, bytes: &[u8]) -> AppResult<()> {
    let temp = path.with_extension("tmp");
    let mut f = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&temp)
        .map_err(|e| format!("无法写入应用设置：{e}"))?;
    f.write_all(bytes)
        .and_then(|_| f.sync_all())
        .map_err(|e| e.to_string())?;
    drop(f);
    let from: Vec<u16> = temp.as_os_str().encode_wide().chain(Some(0)).collect();
    let to: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    unsafe {
        MoveFileExW(
            PCWSTR(from.as_ptr()),
            PCWSTR(to.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    }
    .map_err(|e| format!("无法提交应用设置：{e}"))
}
use std::os::windows::ffi::OsStrExt;
