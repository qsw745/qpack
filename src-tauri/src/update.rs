//! 更新只在用户确认后交接前台窗口。常规启动和独立解压窗口不参与。
use tauri::AppHandle;

#[tauri::command]
pub fn prepare_update_install(app: AppHandle) -> Result<(), String> {
    use tauri::Manager;
    if crate::platform::is_microsoft_store_build() {
        return Err("请通过微软商店更新".into());
    }
    if app
        .state::<crate::archive::task_control::TaskRegistry>()
        .is_busy()
    {
        return Err("任务仍在进行中，请完成后再更新".into());
    }
    crate::show_main_window(&app);
    Ok(())
}

/// Tauri 2.12 的 macOS 重启调用 open -n -g，-g 会让访达留在前台。
/// 只在本次更新成功后通过 LaunchServices 前台启动同一个应用包。
#[tauri::command]
pub fn relaunch_after_update(app: AppHandle) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        use std::process::Command;
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        if let Some(bundle) = exe.ancestors().nth(3).filter(|p| {
            p.extension().is_some_and(|ext| ext == "app")
                && exe.parent() == Some(p.join("Contents/MacOS").as_path())
        }) {
            let result = Command::new("/usr/bin/open")
                .arg("-n")
                .arg(bundle)
                .arg("--args")
                .args(std::env::args_os().skip(1))
                .status();
            if result.is_ok_and(|s| s.success()) {
                app.exit(0);
                return Ok(());
            }
        }
    }
    if !crate::platform::is_microsoft_store_build() {
        app.request_restart();
    }
    Ok(())
}

/// MSI 需要在旧进程退出前把前台权限交给实际的 Windows Installer 进程。
/// 其他安装格式继续交给 Tauri 的标准安装器处理。
#[tauri::command]
pub async fn install_msi_update(
    window: tauri::WebviewWindow,
    rid: u32,
    progress: tauri::ipc::Channel<(usize, Option<u64>)>,
) -> Result<bool, String> {
    #[cfg(not(windows))]
    let _ = (window, rid, progress);
    #[cfg(windows)]
    {
        use tauri::{
            utils::{config::BundleType, platform::bundle_type},
            Manager,
        };
        if crate::platform::is_microsoft_store_build() {
            return Err("请通过微软商店更新".into());
        }
        if matches!(bundle_type(), Some(BundleType::Msi)) {
            let update = window
                .resources_table()
                .get::<tauri_plugin_updater::Update>(rid)
                .map_err(|e| e.to_string())?;
            let mut received = 0;
            // download 在返回前使用内置公钥验签，前端不能传入可执行文件或路径。
            let bytes = update
                .download(
                    |size, total| {
                        received += size;
                        let _ = progress.send((received, total));
                    },
                    || {},
                )
                .await
                .map_err(|e| e.to_string())?;
            let app = window.app_handle();
            prepare_update_install(app.clone())?;
            msi::launch(&update.version, &bytes).map_err(|e| e.to_string())?;
            app.exit(0);
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(windows)]
mod msi {
    use std::{io, os::windows::process::CommandExt, process::Command, time::Duration};

    #[link(name = "user32")]
    extern "system" {
        fn AllowSetForegroundWindow(process: u32) -> i32;
        fn GetWindowThreadProcessId(hwnd: isize, process: *mut u32) -> u32;
        fn IsWindowVisible(hwnd: isize) -> i32;
        fn SetForegroundWindow(hwnd: isize) -> i32;
        fn EnumWindows(
            callback: unsafe extern "system" fn(isize, isize) -> i32,
            data: isize,
        ) -> i32;
    }

    unsafe extern "system" fn focus_installer(hwnd: isize, pid: isize) -> i32 {
        let mut owner = 0;
        GetWindowThreadProcessId(hwnd, &mut owner);
        if owner == pid as u32 && IsWindowVisible(hwnd) != 0 && SetForegroundWindow(hwnd) != 0 {
            return 0;
        }
        1
    }

    pub(super) fn launch(version: &str, bytes: &[u8]) -> io::Result<()> {
        if !bytes.starts_with(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1")
            || !version
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b".-+".contains(&c))
        {
            return Err(io::Error::other("更新包不是有效的 MSI 安装包"));
        }
        let dir = tempfile::Builder::new()
            .prefix(&format!("QPack-{version}-updater-"))
            .tempdir()?;
        let file = dir.path().join(format!("QPack-{version}-installer.msi"));
        std::fs::write(&file, bytes)?;
        let system = std::env::var_os("SystemRoot")
            .ok_or_else(|| io::Error::other("找不到 Windows 目录"))?;
        let mut cmd = Command::new(std::path::PathBuf::from(system).join(r"System32\msiexec.exe"));
        cmd.arg("/i")
            .arg(&file)
            .args(["/passive", "/promptrestart", "AUTOLAUNCHAPP=True"]);
        // MSI 的字符串属性用双写的引号保留含空格的文件名。
        let args = std::env::args_os()
            .skip(1)
            .map(|arg| format!("\"\"{}\"\"", arg.to_string_lossy().replace('"', "\"\"\"\"")))
            .collect::<Vec<_>>();
        if !args.is_empty() {
            cmd.raw_arg(format!("LAUNCHAPPARGS=\"{}\"", args.join(" ")));
        }
        let mut child = cmd.spawn()?;
        let pid = child.id();
        // 仅允许自己启动的进程接手，不更改 UAC，也不触碰系统授权窗口。
        unsafe {
            AllowSetForegroundWindow(pid);
        }
        for _ in 0..60 {
            if let Some(status) = child.try_wait()? {
                if !status.success() {
                    return Err(io::Error::other(format!("安装器已退出 ({status})")));
                }
                break;
            }
            if unsafe { EnumWindows(focus_installer, pid as isize) } == 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let _ = dir.keep();
        Ok(())
    }
}
