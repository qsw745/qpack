//! Tauri 在启动安装器后直接退出，不能依靠旧进程的 TempPath 析构。
//! 只接收离线安装器传入的实际路径；不搜索、递归删除或清空用户临时目录。
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Write},
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    time::Duration,
};

const VERSION: &str = env!("CARGO_PKG_VERSION");

struct Cache {
    root: PathBuf,
    ext: &'static str,
}

fn plain(path: &Path, directory: bool) -> bool {
    const REPARSE_POINT: u32 = 0x400;
    fs::symlink_metadata(path).is_ok_and(|m| {
        m.file_attributes() & REPARSE_POINT == 0 && if directory { m.is_dir() } else { m.is_file() }
    })
}

fn digest(path: &Path) -> io::Result<String> {
    let mut hash = Sha256::new();
    io::copy(&mut File::open(path)?, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}

impl Cache {
    fn current() -> Self {
        Self {
            root: std::env::temp_dir(),
            ext: if super::is_msi() { "msi" } else { "exe" },
        }
    }

    fn ticket(&self) -> PathBuf {
        self.root
            .join(format!("QPack-{VERSION}-{}.pending", self.ext))
    }

    fn installer(&self, suffix: &str) -> Option<PathBuf> {
        // tempfile::Builder 的默认随机后缀。票据中不存储可供直接删除的路径。
        if suffix.len() != 6 || !suffix.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return None;
        }
        let dir = self.root.join(format!("QPack-{VERSION}-updater-{suffix}"));
        let path = dir.join(format!("QPack-{VERSION}-installer.{}", self.ext));
        (plain(&dir, true) && plain(&path, false)).then_some(path)
    }

    fn remember(&self, source: &Path) -> io::Result<()> {
        let Some(suffix) = source
            .parent()
            .and_then(Path::file_name)
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_prefix(&format!("QPack-{VERSION}-updater-")))
        else {
            return Ok(());
        };
        if self.installer(suffix).as_deref() != Some(source) {
            return Ok(());
        }
        let mut ticket = tempfile::NamedTempFile::new_in(&self.root)?;
        write!(ticket, "{} {}", suffix, digest(source)?)?;
        ticket.persist(self.ticket())?;
        Ok(())
    }

    fn cleanup(&self) -> io::Result<()> {
        let ticket = self.ticket();
        if !plain(&ticket, false) || fs::metadata(&ticket)?.len() != 71 {
            return Ok(());
        }
        let text = fs::read_to_string(&ticket)?;
        if let Some((suffix, expected)) = text.split_once(' ') {
            if let Some(path) = self.installer(suffix) {
                if digest(&path)? == expected {
                    fs::remove_file(&path)?;
                    // 目录中若有其他内容，保留目录及其余文件。
                    let _ = fs::remove_dir(path.parent().unwrap());
                }
            }
        }
        fs::remove_file(ticket)
    }
}

pub(super) fn remember(source: &Path) {
    // 清理失败不能让安装事务失败。
    let _ = Cache::current().remember(source);
}

pub(crate) fn after_restart() {
    use tauri::utils::{config::BundleType, platform::bundle_type};
    if super::is_microsoft_store_build()
        || !matches!(bundle_type(), Some(BundleType::Nsis | BundleType::Msi))
    {
        return;
    }
    let cache = Cache::current();
    if !cache.ticket().exists() {
        return;
    }
    // NSIS 成功回调会在安装器释放文件前启动应用。遇到共享冲突先等待，
    // 若始终被占用则保留票据，下次启动再尝试。
    std::thread::spawn(move || {
        for delay in [0, 200, 500, 1000, 2000, 4000] {
            std::thread::sleep(Duration::from_millis(delay));
            if cache.cleanup().is_ok() {
                break;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(ext: &'static str) -> (tempfile::TempDir, Cache, PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let cache = Cache {
            root: root.path().to_owned(),
            ext,
        };
        let dir = root.path().join(format!("QPack-{VERSION}-updater-A0b3Z9"));
        fs::create_dir(&dir).unwrap();
        let path = dir.join(format!("QPack-{VERSION}-installer.{ext}"));
        fs::write(&path, b"installer").unwrap();
        (root, cache, path)
    }

    #[test]
    fn only_remove_recorded_installer_and_empty_folder() {
        for ext in ["exe", "msi"] {
            let (_root, cache, file) = fixture(ext);
            cache.cleanup().unwrap();
            assert!(file.exists());
            cache.remember(&file).unwrap();
            cache.cleanup().unwrap();
            assert!(!file.parent().unwrap().exists());
            assert!(!cache.ticket().exists());
        }
    }

    #[test]
    fn preserve_other_files_and_replaced_downloads() {
        let (_root, cache, file) = fixture("exe");
        let neighbor = file.with_file_name("notes.txt");
        fs::write(&neighbor, b"keep").unwrap();
        cache.remember(&file).unwrap();
        fs::write(&file, b"replacement").unwrap();
        cache.cleanup().unwrap();
        assert!(file.exists());
        cache.remember(&file).unwrap();
        cache.cleanup().unwrap();
        assert!(!file.exists());
        assert!(neighbor.exists());
    }

    #[test]
    fn reject_unknown_source_and_malformed_suffix() {
        let (_root, cache, file) = fixture("msi");
        for suffix in ["../xyz", "abcdefg", "", "a:b123", "abc/ef"] {
            assert!(cache.installer(suffix).is_none());
        }
        for source in [
            file.with_extension("exe"),
            file.with_file_name("user.msi"),
            cache.root.join("download.msi"),
        ] {
            fs::write(&source, "keep").unwrap();
            cache.remember(&source).unwrap();
            assert!(!cache.ticket().exists());
        }
    }

    #[test]
    fn retry_locked_installer_on_next_attempt() {
        use std::os::windows::fs::OpenOptionsExt;
        let (_root, cache, file) = fixture("msi");
        cache.remember(&file).unwrap();
        let handle = File::options()
            .read(true)
            .share_mode(1)
            .open(&file)
            .unwrap();
        assert!(cache.cleanup().is_err());
        assert!(cache.ticket().exists());
        drop(handle);
        cache.cleanup().unwrap();
        assert!(!file.exists());
    }
}
