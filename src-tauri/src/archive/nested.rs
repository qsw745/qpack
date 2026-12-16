//! 内层归档仅在应用管理的私有目录展开单个文件。用独占锁区分崩溃残留和其他运行实例。
use crate::error::{QPackError, QResult};
use crate::models::ArchiveFormat;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tempfile::{Builder, TempDir};

const MAX_DEPTH: usize = 3;
const LAYER_BYTES: u64 = 512 * 1024 * 1024;
const SESSION_BYTES: u64 = 1024 * 1024 * 1024;
const PREFIX: &str = "qpack-nested-";
const OWNER: &str = ".qpack-owner";
const MAGIC: &[u8] = b"QPack nested archive v1";
static SESSIONS: Mutex<Vec<Session>> = Mutex::new(Vec::new());

struct Layer {
    path: PathBuf,
    _dir: TempDir,
}

struct Session {
    layers: Vec<Layer>,
    written: u64,
    // 字段按声明顺序释放，Windows 上先关闭锁文件再删除目录。
    _lock: File,
    root: TempDir,
}

impl Session {
    fn create(base: &Path) -> QResult<Self> {
        let mut builder = Builder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        let root = builder.prefix(PREFIX).tempdir_in(base)?;
        let mut lock = File::create_new(root.path().join(OWNER))?;
        lock.lock()?;
        lock.write_all(MAGIC)?;
        Ok(Self {
            layers: vec![],
            written: 0,
            _lock: lock,
            root,
        })
    }

    fn push(
        &mut self,
        outer: &Path,
        name: &str,
        index: usize,
        encoding: &str,
        pwd: Option<&str>,
    ) -> QResult<String> {
        if self.layers.len() >= MAX_DEPTH {
            return Err(QPackError::ArchiveError(
                "最多可继续打开三层压缩包，请先单独解压此文件".into(),
            ));
        }
        let remaining = SESSION_BYTES.saturating_sub(self.written);
        let limit = LAYER_BYTES.min(remaining);
        let dir = Builder::new()
            .prefix("layer-")
            .tempdir_in(self.root.path())?;
        // 只取文件名，包内父目录不会创建在临时目录中。
        let filename = name.rsplit('/').next().unwrap_or_default();
        if filename.contains(['\\', ':']) {
            return Err(QPackError::UnsafePath(name.into()));
        }
        let path = dir.path().join(filename);
        let mut out = io::BufWriter::new(File::create_new(&path)?);
        let copied = super::preview::copy_entry(outer, name, index, encoding, pwd, limit, &mut out)
            .map_err(|err| match err {
                QPackError::PreviewTooLarge(_) if limit < LAYER_BYTES => {
                    QPackError::ArchiveError("本次嵌套预览累计超过 1 GB，请先单独解压此文件".into())
                }
                _ => err,
            })?;
        out.flush()?;
        drop(out);
        self.written += copied;
        let visible_path = path.to_string_lossy().into_owned();
        self.layers.push(Layer { path, _dir: dir });
        Ok(visible_path)
    }
}

fn open_layer(
    sessions: &mut Vec<Session>,
    path: &Path,
    name: &str,
    index: usize,
    encoding: &str,
    pwd: Option<&str>,
) -> QResult<String> {
    if !matches!(
        ArchiveFormat::from_path(Path::new(name)),
        ArchiveFormat::Zip
            | ArchiveFormat::SevenZ
            | ArchiveFormat::Rar
            | ArchiveFormat::Tar
            | ArchiveFormat::TarGz
            | ArchiveFormat::TarBz2
            | ArchiveFormat::TarXz
            | ArchiveFormat::TarZst
    ) {
        return Err(QPackError::UnsupportedFormat(name.to_owned()));
    }
    for session in sessions.iter_mut() {
        if session
            .layers
            .last()
            .is_some_and(|layer| layer.path == path)
        {
            return session.push(path, name, index, encoding, pwd);
        }
        if path.starts_with(session.root.path()) {
            return Err(QPackError::ArchiveError("请先返回对应的上层压缩包".into()));
        }
    }
    let mut session = Session::create(&std::env::temp_dir())?;
    let result = session.push(path, name, index, encoding, pwd)?;
    sessions.push(session);
    Ok(result)
}

fn close_layer(sessions: &mut Vec<Session>, path: &Path) {
    // 永远只清理已记录的临时目录，不能用界面传入的路径直接删除文件。
    sessions.retain_mut(|session| {
        if let Some(index) = session.layers.iter().position(|layer| layer.path == path) {
            session.layers.truncate(index);
        }
        !session.layers.is_empty()
    });
}

#[tauri::command]
pub async fn open_nested_archive(
    archive_path: String,
    entry_path: String,
    entry_index: usize,
    encoding: String,
    password: Option<String>,
) -> QResult<String> {
    tokio::task::spawn_blocking(move || {
        let mut sessions = SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
        open_layer(
            &mut sessions,
            Path::new(&archive_path),
            &entry_path,
            entry_index,
            &encoding,
            password.as_deref(),
        )
    })
    .await
    .map_err(|e| QPackError::ArchiveError(e.to_string()))?
}

#[tauri::command]
pub async fn close_archive_session(archive_path: String) -> QResult<()> {
    tokio::task::spawn_blocking(move || {
        let mut sessions = SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
        close_layer(&mut sessions, Path::new(&archive_path));
    })
    .await
    .map_err(|e| QPackError::ArchiveError(e.to_string()))
}

pub fn cleanup_current_session() {
    SESSIONS.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

pub fn cleanup_stale_sessions() {
    cleanup_stale_in(&std::env::temp_dir());
}

fn cleanup_stale_in(base: &Path) {
    let Ok(entries) = fs::read_dir(base) else {
        return;
    };
    for item in entries.flatten() {
        if !item.file_name().to_string_lossy().starts_with(PREFIX)
            || !item.file_type().is_ok_and(|kind| kind.is_dir())
        {
            continue;
        }
        let owner = item.path().join(OWNER);
        if !fs::symlink_metadata(&owner)
            .is_ok_and(|meta| meta.is_file() && meta.len() == MAGIC.len() as u64)
        {
            continue;
        }
        let Ok(mut lock) = File::options().read(true).write(true).open(&owner) else {
            continue;
        };
        let mut marker = [0u8; MAGIC.len()];
        if lock.try_lock().is_ok() && lock.read_exact(&mut marker).is_ok() && marker == MAGIC {
            drop(lock);
            let _ = fs::remove_dir_all(item.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use zip::{write::SimpleFileOptions, ZipWriter};

    fn zip(inner: &[u8], name: &str) -> Vec<u8> {
        let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
        archive
            .start_file(name, SimpleFileOptions::default())
            .unwrap();
        archive.write_all(inner).unwrap();
        archive.finish().unwrap().into_inner()
    }

    const CHILD: &str = "资料/内层.zip";
    fn sample() -> (TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("外层.zip");
        let bytes = (0..4).fold(zip("测试".as_bytes(), "中文.txt"), |inner, _| {
            zip(&inner, CHILD)
        });
        fs::write(&path, bytes).unwrap();
        (dir, path)
    }

    fn enter(sessions: &mut Vec<Session>, path: &Path) -> QResult<PathBuf> {
        open_layer(sessions, path, CHILD, 0, "UTF-8", None).map(PathBuf::from)
    }

    #[test]
    fn opens_three_layers_blocks_fourth() {
        let (_dir, path) = sample();
        let mut sessions = vec![];
        let mut child = path;
        for _ in 0..3 {
            child = enter(&mut sessions, &child).unwrap();
            let (entries, _) = super::super::native::inspect_zip(&child, None).unwrap();
            assert_eq!(entries[0].path, CHILD);
        }
        assert!(enter(&mut sessions, &child)
            .unwrap_err()
            .to_string()
            .contains("三层"));
        assert_eq!(sessions[0].layers.len(), 3);
    }

    #[test]
    fn closing_child_preserves_parent_and_does_not_refund_session_bytes() {
        let (_dir, path) = sample();
        let mut sessions = vec![];
        let first = enter(&mut sessions, &path).unwrap();
        let second = enter(&mut sessions, &first).unwrap();
        let written = sessions[0].written;
        close_layer(&mut sessions, &second);
        assert_eq!(sessions[0].written, written);
        assert!(first.is_file());
        assert!(!second.exists());
        close_layer(&mut sessions, &first);
        assert!(sessions.is_empty());
        assert!(!first.exists());
        assert!(path.is_file());
    }

    #[test]
    fn closing_root_layer_drops_all_descendants() {
        let (_dir, path) = sample();
        let mut sessions = vec![];
        let first = enter(&mut sessions, &path).unwrap();
        let second = enter(&mut sessions, &first).unwrap();
        let third = enter(&mut sessions, &second).unwrap();
        close_layer(&mut sessions, &first);
        assert!(!first.exists() && !second.exists() && !third.exists());
        assert!(path.is_file());
    }

    #[test]
    fn separate_sessions_do_not_delete_each_other() {
        let (_dir, path) = sample();
        let mut sessions = vec![];
        let first = enter(&mut sessions, &path).unwrap();
        let other = enter(&mut sessions, &path).unwrap();
        assert_ne!(first, other);
        close_layer(&mut sessions, &path);
        close_layer(&mut sessions, &first);
        assert_eq!(sessions.len(), 1);
        assert!(other.is_file() && path.is_file());
    }

    #[test]
    fn failed_open_never_registers_or_creates_siblings() {
        let (dir, path) = sample();
        let mut sessions = vec![];
        for name in ["不存在.zip", "应用.dmg", "../错误.zip", "普通.txt"] {
            assert!(open_layer(&mut sessions, &path, name, 0, "UTF-8", None).is_err());
        }
        assert!(sessions.is_empty());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn exhausted_session_keeps_previous_layer() {
        let (_dir, path) = sample();
        let mut sessions = vec![];
        let first = enter(&mut sessions, &path).unwrap();
        sessions[0].written = SESSION_BYTES - 1;
        let error = enter(&mut sessions, &first).unwrap_err();
        assert!(error.to_string().contains("1 GB"));
        assert_eq!(sessions[0].layers.len(), 1);
        assert!(first.exists());
    }

    #[test]
    fn layer_limit_exact_boundary() {
        assert!(super::super::preview::check_size(LAYER_BYTES, LAYER_BYTES).is_ok());
        assert!(matches!(
            super::super::preview::check_size(LAYER_BYTES + 1, LAYER_BYTES),
            Err(QPackError::PreviewTooLarge(512))
        ));
    }

    #[test]
    fn stale_cleanup_only_removes_owned_inactive_sessions() {
        let dir = tempfile::tempdir().unwrap();
        let live = Session::create(dir.path()).unwrap();
        let orphan = dir.path().join("qpack-nested-test-orphan");
        let other = dir.path().join("qpack-nested-test-other");
        for folder in [&orphan, &other] {
            fs::create_dir(folder).unwrap();
        }
        fs::write(orphan.join(OWNER), MAGIC).unwrap();
        fs::write(other.join(OWNER), vec![b'x'; MAGIC.len()]).unwrap();
        cleanup_stale_in(dir.path());
        assert!(!orphan.exists());
        assert!(live.root.path().is_dir() && other.is_dir());
    }
}
