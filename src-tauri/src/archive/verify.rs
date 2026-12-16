//! 校验时只读取数据流，绝不向用户目录写文件。
use super::{sevenz, task_control::ProgressTracker, volumes};
use crate::error::{QPackError, QResult};
use crate::models::ArchiveFormat;
use std::{path::Path, time::Instant};

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TestReport {
    pub checked_files: usize,
    pub total_bytes: u64,
    pub elapsed_ms: u64,
    pub volumes: usize,
}

pub fn check(
    path: &Path,
    password: Option<&str>,
    tracker: &mut ProgressTracker,
) -> QResult<TestReport> {
    let started = Instant::now();
    let v = volumes::resolve(path)?;
    let entry = Path::new(&v.first_path);
    tracker.set_pausable(false)?;
    tracker.checkpoint()?;
    if matches!(
        v.format,
        ArchiveFormat::Gz | ArchiveFormat::Bz2 | ArchiveFormat::Xz | ArchiveFormat::Zst
    ) {
        // 单文件压缩流可能没有存储原文件名和大小，按实际读出的数据计数。
        let name = entry.file_name().unwrap_or_default().to_string_lossy();
        let mut reader = super::native::open_stream_reader(entry, v.format)?;
        tracker.set_totals(1, 0);
        tracker.begin_file(&name, 0);
        let mut buf = vec![0; 256 * 1024];
        let mut total_bytes = 0;
        loop {
            tracker.checkpoint()?;
            let n = reader
                .read(&mut buf)
                .map_err(|e| QPackError::Corrupt(format!("{name}，{e}")))?;
            if n == 0 {
                break;
            }
            total_bytes += n as u64;
            tracker.add_bytes(n as u64);
        }
        tracker.finish_file();
        return Ok(TestReport {
            checked_files: 1,
            total_bytes,
            elapsed_ms: started.elapsed().as_millis() as u64,
            volumes: 1,
        });
    }
    if matches!(
        v.format,
        ArchiveFormat::Tar
            | ArchiveFormat::TarGz
            | ArchiveFormat::TarBz2
            | ArchiveFormat::TarXz
            | ArchiveFormat::TarZst
    ) {
        let reader = super::native::open_stream_reader(entry, v.format)?;
        let mut archive = tar::Archive::new(reader);
        let mut count = 0;
        let mut size = 0u64;
        tracker.set_totals(0, 0);
        let corrupt = |e: std::io::Error| QPackError::Corrupt(e.to_string());
        let mut buf = vec![0; 256 * 1024];
        for item in archive.entries().map_err(corrupt)? {
            let mut item = item.map_err(corrupt)?;
            tracker.checkpoint()?;
            if item.header().entry_type().is_dir() {
                continue;
            }
            let name = item.path().map_err(corrupt)?.display().to_string();
            tracker.begin_file(&name, item.size());
            let mut actual = 0;
            loop {
                tracker.checkpoint()?;
                let n = std::io::Read::read(&mut item, &mut buf)
                    .map_err(|e| QPackError::Corrupt(format!("{name}，{e}")))?;
                if n == 0 {
                    break;
                }
                actual += n as u64;
                tracker.add_bytes(n as u64);
            }
            if actual != item.size() {
                return Err(QPackError::Corrupt(format!("{name}，文件被截断")));
            }
            tracker.finish_file();
            size = size.saturating_add(actual);
            count += 1;
        }
        // 读到流末尾以校验外层压缩流的尾部与校验码。
        let mut tail = archive.into_inner();
        while tail.read(&mut buf).map_err(corrupt)? > 0 {
            tracker.checkpoint()?;
        }
        return Ok(TestReport {
            checked_files: count,
            total_bytes: size,
            elapsed_ms: started.elapsed().as_millis() as u64,
            volumes: 1,
        });
    }
    if v.format == ArchiveFormat::Zip && (!v.multipart || volumes::numbered_zip(entry)) {
        // 与预览、提取一致，ZIP 的 AES 密码始终按 UTF-8 传入。
        // 避免 Windows 版外部引擎使用本机代码页导致非 ASCII 密码误报。
        if let Ok((entries, _)) = super::native::inspect_zip(entry, None) {
            if entries.iter().any(|e| e.encrypted) {
                let pwd = password
                    .filter(|s| !s.is_empty())
                    .ok_or(QPackError::InvalidPassword)?;
                let count = entries.iter().filter(|e| !e.is_dir).count();
                let total_bytes = entries.iter().fold(0u64, |a, e| a.saturating_add(e.size));
                tracker.set_totals(count, total_bytes);
                let mut zip = zip::ZipArchive::new(volumes::ZipReader::open(entry)?)
                    .map_err(|e| QPackError::Corrupt(e.to_string()))?;
                for item in entries.iter().filter(|e| !e.is_dir) {
                    tracker.checkpoint()?;
                    tracker.begin_file(&item.path, item.size);
                    let mut file =
                        zip.by_index_decrypt(item.index, pwd.as_bytes())
                            .map_err(|e| match e {
                                zip::result::ZipError::InvalidPassword => {
                                    QPackError::InvalidPassword
                                }
                                _ => QPackError::Corrupt(format!("{}，{e}", item.path)),
                            })?;
                    let size = super::task_control::copy_with_progress(
                        &mut file,
                        &mut std::io::sink(),
                        tracker,
                    )
                    .map_err(|e| match e {
                        QPackError::Cancelled => e,
                        _ => QPackError::Corrupt(format!("{}，{e}", item.path)),
                    })?;
                    if size != item.size {
                        return Err(QPackError::Corrupt(item.path.clone()));
                    }
                    tracker.finish_file();
                }
                return Ok(TestReport {
                    checked_files: count,
                    total_bytes,
                    elapsed_ms: started.elapsed().as_millis() as u64,
                    volumes: v.paths.len(),
                });
            }
        }
    }
    let entries = sevenz::inspect_with_sevenz_cli(entry, password)?;
    if entries.iter().any(|e| e.encrypted) && password.unwrap_or_default().is_empty() {
        return Err(QPackError::InvalidPassword);
    }
    let count = entries.iter().filter(|e| !e.is_dir).count();
    let size = entries.iter().fold(0u64, |a, e| a.saturating_add(e.size));
    tracker.set_totals(count, size);
    tracker.begin_file("正在测试压缩包完整性", size);
    let mut cmd = sevenz::read_command(&["t", "-y", "-bsp1", "-bb1"], entry, password, None)?;
    sevenz::run_tracked(&mut cmd, tracker, size)?;
    Ok(TestReport {
        checked_files: count,
        total_bytes: size,
        elapsed_ms: started.elapsed().as_millis() as u64,
        volumes: v.paths.len(),
    })
}
