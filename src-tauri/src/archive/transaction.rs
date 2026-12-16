//! 引擎先在目标卷的私有目录内生成结果，校验通过后再提交。
//! 只有本次提交的文件会被回滚。失败时先恢复旧文件，恢复失败则保留备份供手动恢复。
use super::task_control::ProgressTracker;
use super::{effective_extract_mode, extract_staged, native, smart, volumes};
use crate::error::{QPackError, QResult};
use crate::models::{
    ArchiveFormat, ArchiveInfo, CompressFormat, CompressOptions, CompressResult, ExtractOptions,
    ExtractResult,
};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;
use tempfile::TempDir;
use walkdir::WalkDir;

const PREFIX: &str = ".qpack-job-";

fn registry() -> PathBuf {
    std::env::temp_dir().join("qpack-output-jobs-v1")
}

// 仅清理由本机任务记录、目录名、标记三重匹配且未被锁定的残留。旧数据备份永不自动清理。
pub(crate) fn cleanup_stale() {
    let Ok(records) = fs::read_dir(registry()) else {
        return;
    };
    for record in records.flatten() {
        let Some(token) = record.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if uuid::Uuid::parse_str(&token).is_err() {
            continue;
        }
        let Ok(mut lock) = File::options().read(true).write(true).open(record.path()) else {
            continue;
        };
        if fs2::FileExt::try_lock_exclusive(&lock).is_err() {
            continue;
        }
        let mut value = String::new();
        if lock.read_to_string(&mut value).is_err() {
            continue;
        }
        let root = Path::new(&value);
        if !root.is_absolute()
            || root.file_name().and_then(|s| s.to_str()) != Some(&format!("{PREFIX}{token}"))
        {
            continue;
        }
        if root.try_exists().unwrap_or(true)
            && (!fs::symlink_metadata(root).is_ok_and(|m| m.is_dir())
                || !fs::read_to_string(root.join("owner")).is_ok_and(|s| s == token)
                || root.join("backups").try_exists().unwrap_or(true)
                || fs::remove_dir_all(root).is_err())
        {
            continue;
        }
        drop(lock);
        let _ = fs::remove_file(record.path());
    }
}

enum Change {
    Directory(PathBuf),
    File {
        target: PathBuf,
        backup: Option<PathBuf>,
    },
    Backup {
        target: PathBuf,
        saved: PathBuf,
    },
}

struct Transaction {
    dir: TempDir,
    record: PathBuf,
    lock: Option<File>,
    changes: Vec<Change>,
}

fn existing_parent(path: &Path) -> QResult<PathBuf> {
    for parent in path.ancestors() {
        if parent.as_os_str().is_empty() {
            return Ok(std::env::current_dir()?);
        }
        if parent.try_exists()? {
            if !parent.is_dir() {
                return Err(QPackError::Conflict(format!(
                    "{} 不是目录",
                    parent.display()
                )));
            }
            return Ok(parent.to_path_buf());
        }
    }
    Err(QPackError::NotFound(path.display().to_string()))
}

pub(super) fn ensure_space(path: &Path, bytes: u64) -> QResult<()> {
    if let Ok(available) = fs2::available_space(path) {
        if bytes > available {
            return Err(QPackError::InsufficientSpace(format!(
                "需要约 {} MB，可用 {} MB",
                bytes.div_ceil(1 << 20),
                available >> 20
            )));
        }
    }
    Ok(())
}

// tempfile 在 Windows 提交文件时直接调用 Win32。只扩展传给该接口的路径，
// 其余逻辑与界面仍使用原始路径。只解析父目录，目标文件可能尚未创建。
#[cfg(windows)]
fn persist_path(path: &Path) -> QResult<std::borrow::Cow<'_, Path>> {
    if path.is_absolute() && path.as_os_str().len() < 248 {
        return Ok(std::borrow::Cow::Borrowed(path));
    }
    let name = path
        .file_name()
        .ok_or_else(|| QPackError::Conflict(path.display().to_string()))?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    Ok(std::borrow::Cow::Owned(parent.canonicalize()?.join(name)))
}

impl Transaction {
    fn new(parent: &Path) -> QResult<Self> {
        cleanup_stale();
        let id = uuid::Uuid::new_v4().to_string();
        fs::create_dir_all(registry())?;
        let record = registry().join(&id);
        let mut builder = tempfile::Builder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        let dir = builder
            .prefix(&format!("{PREFIX}{id}"))
            .rand_bytes(0)
            .tempdir_in(parent)?;
        fs::write(dir.path().join("owner"), id)?;
        let canonical = dir.path().canonicalize()?;
        fs::create_dir(dir.path().join("data"))?;
        let mut lock = File::options()
            .create_new(true)
            .read(true)
            .write(true)
            .open(&record)?;
        fs2::FileExt::lock_exclusive(&lock)?;
        lock.write_all(canonical.to_string_lossy().as_bytes())?;
        Ok(Self {
            dir,
            record,
            lock: Some(lock),
            changes: Vec::new(),
        })
    }

    fn payload(&self) -> PathBuf {
        self.dir.path().join("data")
    }

    fn mkdir(&mut self, path: &Path) -> QResult<()> {
        if path.as_os_str().is_empty() {
            return Ok(());
        }
        if let Some(meta) = stat(path)? {
            return if meta.is_dir() {
                Ok(())
            } else {
                Err(QPackError::Conflict(path.display().to_string()))
            };
        }
        if let Some(parent) = path.parent() {
            self.mkdir(parent)?;
        }
        fs::create_dir(path)?;
        self.changes.push(Change::Directory(path.to_owned()));
        Ok(())
    }

    fn publish(&mut self, from: &Path, target: &Path, overwrite: bool) -> QResult<()> {
        #[cfg(windows)]
        let (from_path, target_path) = (persist_path(from)?, persist_path(target)?);
        #[cfg(windows)]
        let (from, destination) = (from_path.as_ref(), target_path.as_ref());
        #[cfg(not(windows))]
        let destination = target;
        let staged = tempfile::TempPath::try_from_path(from)?;
        let backup = if let Some(meta) = stat(target)? {
            if !overwrite || !meta.is_file() {
                return Err(QPackError::Conflict(target.display().to_string()));
            }
            let backups = self.dir.path().join("backups");
            fs::create_dir_all(&backups)?;
            let saved = backups.join(format!("old-{}", self.changes.len()));
            fs::write(
                saved.with_extension("target"),
                target.to_string_lossy().as_bytes(),
            )?;
            fs::rename(target, &saved)?;
            Some(saved)
        } else {
            None
        };
        // 不覆盖在冲突检查之后才出现的文件。移动失败仅回滚此前已发布的内容。
        let committed = staged.persist_noclobber(destination).map_err(|e| e.error);
        if committed.is_ok() {
            self.changes.push(Change::File {
                target: target.to_owned(),
                backup,
            });
        } else if let Some(saved) = backup {
            self.changes.push(Change::Backup {
                target: target.to_owned(),
                saved,
            });
        }
        committed?;
        Ok(())
    }

    fn complete(mut self) {
        self.changes.clear();
    }

    fn rollback(&mut self) -> io::Result<()> {
        let mut failure = None;
        for change in self.changes.drain(..).rev() {
            let result = match change {
                Change::Directory(path) => fs::remove_dir(&path),
                // 旧文件已移走、新文件未成功发布时，绝不覆盖此刻才出现的其他文件。
                Change::Backup { target, saved } => {
                    if let Err(e) = fs::hard_link(saved, target) {
                        failure = Some(e);
                    }
                    Ok(())
                }
                Change::File {
                    target,
                    backup: Some(old),
                } => {
                    if let Err(e) = fs::rename(old, target) {
                        // 旧数据恢复失败时，即使为 NotFound 也必须保留整个暂存区。
                        failure = Some(e);
                    }
                    Ok(())
                }
                Change::File {
                    target,
                    backup: None,
                } => fs::remove_file(target),
            };
            if let Err(e) = result {
                if e.kind() != io::ErrorKind::NotFound {
                    failure = Some(e);
                }
            }
        }
        failure.map_or(Ok(()), Err)
    }
}

impl Drop for Transaction {
    fn drop(&mut self) {
        if self.rollback().is_err() {
            // 保留未能恢复的备份以及对应的目标路径。
            self.dir.disable_cleanup(true);
            eprintln!("QPack 保留了未能恢复的备份 {}", self.dir.path().display());
            return;
        }
        self.lock.take();
        let _ = fs::remove_file(&self.record);
    }
}

fn stat(path: &Path) -> QResult<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta) => Ok(Some(meta)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn unique_target(path: &Path, directory: bool) -> QResult<PathBuf> {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| QPackError::Conflict(path.display().to_string()))?;
    for n in 2..=100_000 {
        let alt = path.with_file_name(smart::numbered_name(name, directory, n));
        if stat(&alt)?.is_none() {
            return Ok(alt);
        }
    }
    Err(QPackError::Conflict(name.into()))
}

pub(super) fn compress(
    options: &CompressOptions,
    tracker: &mut ProgressTracker,
) -> QResult<CompressResult> {
    let start = Instant::now();
    let target = Path::new(&options.output_path);
    let filename = target
        .file_name()
        .ok_or_else(|| QPackError::Conflict("请选择文件名".into()))?;
    let parent = target.parent().unwrap_or(Path::new("."));
    let base = existing_parent(parent)?;
    if options.volume_size.is_none()
        && stat(target)?.is_some_and(|m| !options.overwrite || !m.is_file())
    {
        return Err(QPackError::Conflict(target.display().to_string()));
    }
    let roots = smart::input_roots(&options.input_paths, options.auto_rename)?;
    for (src, _) in &roots {
        let root = src.canonicalize()?;
        if (src.is_dir() && base.canonicalize()?.starts_with(&root))
            || target.canonicalize().is_ok_and(|dest| dest == root)
        {
            return Err(QPackError::Conflict(
                "压缩包不能覆盖源文件或保存在待压缩目录中".into(),
            ));
        }
    }
    let mut job = Transaction::new(&base)?;
    let staged = job.payload().join(filename);
    let tmp = CompressOptions {
        output_path: staged.to_string_lossy().into_owned(),
        ..options.clone()
    };
    tracker.set_pausable(options.format != CompressFormat::Dmg)?;
    let mut result = match options.format {
        CompressFormat::Dmg => {
            #[cfg(target_os = "macos")]
            {
                super::dmg::compress_dmg_macos(&tmp, tracker)?
            }
            #[cfg(not(target_os = "macos"))]
            {
                return Err(QPackError::UnsupportedFormat(
                    "仅 macOS 支持创建 DMG 磁盘映像".into(),
                ));
            }
        }
        _ => native::compress_native(&tmp, tracker)?,
    };
    tracker.checkpoint()?;
    let final_options = CompressOptions {
        verify: options.verify || (options.volume_size.is_none() && target.try_exists()?),
        ..options.clone()
    };
    tracker.set_pausable(false)?;
    let parts = volumes::finish_compression(&staged, &final_options, tracker)?;
    if parts.is_empty() {
        return Err(QPackError::Corrupt("没有生成压缩包".into()));
    }
    if options.volume_size.is_some() && (parent.is_dir() || parent.as_os_str().is_empty()) {
        let prefix = format!("{}.", filename.to_string_lossy().to_lowercase());
        for existing in fs::read_dir(&base)? {
            let name = existing?.file_name().to_string_lossy().to_lowercase();
            if name
                .strip_prefix(&prefix)
                .is_some_and(|ext| ext.len() >= 3 && ext.bytes().all(|ch| ch.is_ascii_digit()))
            {
                return Err(QPackError::Conflict(
                    "已有同名分卷，请更换名称或目录".into(),
                ));
            }
        }
    }
    tracker.begin_commit()?;
    job.mkdir(parent)?;
    result.output_paths.clear();
    result.archive_bytes = 0;
    for part in parts {
        tracker.checkpoint()?;
        if part.parent() != staged.parent() || !fs::symlink_metadata(&part)?.is_file() {
            return Err(QPackError::Corrupt("分卷输出路径无效".into()));
        }
        let final_path = parent.join(part.file_name().unwrap());
        let file = File::options().write(true).open(&part)?;
        let len = file.metadata()?.len();
        if len == 0 {
            return Err(QPackError::Corrupt("生成了空压缩包".into()));
        }
        file.sync_all()?;
        drop(file);
        job.publish(
            &part,
            &final_path,
            options.overwrite && options.volume_size.is_none(),
        )?;
        result
            .output_paths
            .push(final_path.to_string_lossy().into_owned());
        result.archive_bytes = result.archive_bytes.saturating_add(len);
    }
    tracker.checkpoint()?;
    job.complete();
    result.output_path = result.output_paths[0].clone();
    result.elapsed_ms = start.elapsed().as_millis() as u64;
    Ok(result)
}

pub(super) fn extract(
    options: &ExtractOptions,
    info: &ArchiveInfo,
    tracker: &mut ProgressTracker,
) -> QResult<ExtractResult> {
    let start = Instant::now();
    let source = Path::new(&info.path);
    let dest = Path::new(&options.dest_dir);
    let base = existing_parent(dest)?;
    let selection = smart::build_selection_set(&options.selected_paths);
    let (mut output, subfolder) = smart::resolve_extract_output_dir_with_mode(
        source,
        dest,
        &info.entries,
        effective_extract_mode(options),
        selection.is_some(),
    );
    let mut expected = HashMap::new();
    let mut required = 0u64;
    let stream = matches!(
        info.format,
        ArchiveFormat::Bz2 | ArchiveFormat::Xz | ArchiveFormat::Gz | ArchiveFormat::Zst
    );
    let mut matched = false;
    for entry in &info.entries {
        if !smart::matches_selection(&entry.path, &selection) {
            continue;
        }
        let rel = smart::safe_join(Path::new(""), &entry.path)?;
        matched = true;
        if !entry.is_dir {
            if expected.insert(rel, entry.size).is_some() {
                return Err(QPackError::Conflict(format!(
                    "包内有重复条目 {}",
                    entry.path
                )));
            }
            if !stream {
                required = required.saturating_add(entry.size);
            }
        }
    }
    if !matched && selection.is_some() {
        return Err(QPackError::NotFound("选中的包内文件".into()));
    }
    ensure_space(&base, required)?;
    let group = volumes::resolve(source)?;
    let sources: HashSet<_> = group
        .paths
        .iter()
        .map(fs::canonicalize)
        .collect::<io::Result<_>>()?;
    let mut job = Transaction::new(&base)?;
    let stage = job.payload();
    let tmp = ExtractOptions {
        dest_dir: stage.to_string_lossy().into_owned(),
        archive_path: info.path.clone(),
        overwrite: true,
        ..options.clone()
    };
    let mut result = extract_staged(info, &stage, &tmp, tracker)?;
    tracker.begin_commit()?;
    if subfolder && options.auto_rename && stat(&output)?.is_some() {
        result.conflicts.push(output.to_string_lossy().into_owned());
        output = unique_target(&output, true)?;
    }
    result.output_dir = output.to_string_lossy().into_owned();
    result.extracted_files = 0;
    result.total_bytes = 0;
    result.written_paths.clear();
    let count = expected.len();
    let mut destinations = HashMap::new();
    let mut skipped_directory = false;
    destinations.insert(PathBuf::new(), Some(output.clone()));
    job.mkdir(&output)?;
    for item in WalkDir::new(&stage).min_depth(1).sort_by_file_name() {
        tracker.checkpoint()?;
        let entry = item.map_err(|e| QPackError::ArchiveError(e.to_string()))?;
        let relative = entry.path().strip_prefix(&stage).unwrap();
        let kind = entry.file_type();
        if !kind.is_dir() && !kind.is_file() {
            return Err(QPackError::UnsupportedFormat(format!(
                "特殊条目 {}",
                relative.display()
            )));
        }
        let mut bytes = 0;
        if kind.is_file() {
            let planned = expected
                .remove(relative)
                .ok_or_else(|| QPackError::Corrupt(format!("意外输出 {}", relative.display())))?;
            bytes = entry
                .metadata()
                .map_err(|e| QPackError::ArchiveError(e.to_string()))?
                .len();
            if !stream && planned != bytes {
                return Err(QPackError::Corrupt(format!(
                    "文件长度不符 {}",
                    relative.display()
                )));
            }
        }
        let Some(Some(parent)) = destinations.get(relative.parent().unwrap()) else {
            if kind.is_file() {
                result.skipped_files += 1;
            }
            continue;
        };
        let mut target = parent.join(entry.file_name());
        if let Some(existing) = stat(&target)? {
            if !kind.is_dir() || !existing.is_dir() {
                result.conflicts.push(target.to_string_lossy().into_owned());
                if options.auto_rename {
                    target = unique_target(&target, kind.is_dir())?;
                } else if !options.overwrite {
                    if kind.is_file() {
                        result.skipped_files += 1;
                    }
                    if kind.is_dir() {
                        skipped_directory = true;
                        destinations.insert(relative.to_owned(), None);
                    }
                    continue;
                } else if kind.is_dir()
                    || !existing.is_file()
                    || sources.contains(&target.canonicalize()?)
                {
                    return Err(QPackError::Conflict(target.display().to_string()));
                }
            }
        }
        if kind.is_dir() {
            job.mkdir(&target)?;
            destinations.insert(relative.to_owned(), Some(target));
        } else {
            job.publish(
                entry.path(),
                &target,
                options.overwrite && !options.auto_rename,
            )?;
            result
                .written_paths
                .push(target.to_string_lossy().into_owned());
            result.extracted_files += 1;
            result.total_bytes = result.total_bytes.saturating_add(bytes);
        }
    }
    if let Some(missing) = expected.keys().next() {
        return Err(QPackError::Corrupt(format!(
            "未生成预期文件 {}",
            missing.display()
        )));
    }
    tracker.checkpoint()?;
    job.complete();
    result.source_removable = !group.multipart
        && !skipped_directory
        && options.selected_paths.is_none()
        && count > 0
        && result.skipped_files == 0
        && result.failed_files == 0
        && result.extracted_files == count;
    let (mut primary, mut is_dir) =
        smart::resolve_primary_target(&output, subfolder, &info.entries, &options.selected_paths);
    if let Some(mapped) = primary
        .as_deref()
        .and_then(|p| Path::new(p).strip_prefix(&output).ok())
        .and_then(|p| destinations.get(p))
    {
        primary = Some(
            mapped
                .as_deref()
                .unwrap_or(&output)
                .to_string_lossy()
                .into_owned(),
        );
        is_dir = true;
    }
    if !subfolder && result.written_paths.len() == 1 && result.extracted_files == 1 {
        let file = Path::new(&result.written_paths[0]);
        if file.parent() == Some(&output) {
            primary = Some(result.written_paths[0].clone());
            is_dir = false;
        }
    }
    result.primary_target = primary;
    result.primary_target_is_dir = is_dir;
    result.elapsed_ms = start.elapsed().as_millis() as u64;
    Ok(result)
}
