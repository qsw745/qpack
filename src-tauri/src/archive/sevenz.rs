use crate::archive::task_control::ProgressTracker;
use crate::error::{QPackError, QResult};
use crate::models::{ArchiveEntry, ExtractOptions, ExtractResult};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn new_hidden_command(bin: &Path) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(bin);
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// 探测内置或系统安装的 7zz / 7z 可执行文件路径（优先使用 QPack 内置静态引擎，开箱即用无需安装）
pub fn find_sevenz_binary() -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) {
        &["7z.exe", "7zz.exe"]
    } else {
        &["7zz", "7z"]
    };

    // 1. 优先检查应用包内嵌 binaries 目录（macOS Resources/binaries 与 Windows $INSTDIR/binaries）
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let mut search_dirs = vec![
                dir.join("binaries"),
                dir.join("resources").join("binaries"),
                dir.to_path_buf(),
            ];

            // macOS .app/Contents/MacOS/qpack -> ../Resources/binaries/7zz
            if let Some(contents_dir) = dir.parent() {
                search_dirs.insert(0, contents_dir.join("Resources").join("binaries"));
                search_dirs.push(contents_dir.join("Resources"));
            }

            for base in search_dirs {
                for name in names {
                    let candidate = base.join(name);
                    if candidate.is_file() {
                        return Some(candidate);
                    }
                }
            }
        }
    }

    // 2. 开发与单元测试环境：检查源码树内嵌目录 src-tauri/binaries/{macos,windows}
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dev_sub = if cfg!(windows) {
        manifest_dir
            .join("binaries")
            .join("windows")
            .join(if cfg!(target_arch = "aarch64") {
                "arm64"
            } else {
                "x64"
            })
    } else {
        manifest_dir.join("binaries").join("macos")
    };
    for name in names {
        let candidate = dev_sub.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    // 3. 回退检查系统 PATH 中的 7zz / 7z
    let candidates = if cfg!(windows) {
        vec!["7z.exe", "7zz.exe"]
    } else {
        vec!["7zz", "7z", "/opt/homebrew/bin/7zz", "/usr/local/bin/7zz"]
    };

    for bin in candidates {
        if new_hidden_command(Path::new(bin))
            .arg("--help")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok()
        {
            return Some(PathBuf::from(bin));
        }
    }

    None
}

/// 使用内置 7-Zip 引擎 (-slt) 解析压缩包条目列表（支持 RAR / ISO / CAB / DMG / WIM / RPM / DEB / LZH / ARJ 等 40+ 格式）
pub fn inspect_with_sevenz_cli(path: &Path, password: Option<&str>) -> QResult<Vec<ArchiveEntry>> {
    list_with_sevenz_cli(path, password, None)
}

pub(super) fn read_command(
    args: &[&str],
    path: &Path,
    password: Option<&str>,
    entry_path: Option<&str>,
) -> QResult<Command> {
    let bin = find_sevenz_binary().ok_or_else(|| {
        QPackError::EngineUnavailable("未检测到内置 7-Zip 扩展引擎，请重新安装 QPack".into())
    })?;
    let mut cmd = new_hidden_command(&bin);
    // 按字面值匹配，避免将文件名中的 *、?、@、- 当作通配符、列表或开关。
    cmd.args(args)
        .args(["-sccUTF-8", "-spd", "-ssc", "-r-"])
        .arg(format!("-p{}", password.unwrap_or_default()))
        .arg("--")
        .arg(path)
        .args(entry_path)
        .stdin(Stdio::null());
    Ok(cmd)
}

fn read_error(stderr: &[u8]) -> QPackError {
    let msg = String::from_utf8_lossy(stderr);
    let lower = msg.to_lowercase();
    if lower.contains("wrong password")
        || lower.contains("can not open encrypted archive")
        || lower.contains("cannot open encrypted archive")
        || lower.contains("data error in encrypted file")
    {
        QPackError::InvalidPassword
    } else if lower.contains("missing volume") {
        QPackError::MissingVolume(
            msg.lines()
                .find_map(|l| {
                    l.split_once("Missing volume")
                        .map(|(_, name)| name.trim_start_matches([' ', ':']))
                })
                .filter(|s| !s.is_empty())
                .unwrap_or("后续分卷")
                .to_owned(),
        )
    } else if lower.contains("crc failed") {
        let names = msg
            .lines()
            .filter_map(|l| l.split_once("CRC Failed : ").map(|(_, n)| n.trim()))
            .collect::<Vec<_>>();
        let detail = if names.is_empty() {
            msg.trim().to_owned()
        } else {
            names.join("、")
        };
        QPackError::Corrupt(format!("校验值不匹配，{detail}"))
    } else {
        QPackError::Corrupt(msg.trim().to_string())
    }
}

fn list_with_sevenz_cli(
    path: &Path,
    password: Option<&str>,
    entry_path: Option<&str>,
) -> QResult<Vec<ArchiveEntry>> {
    let output = read_command(&["l", "-slt", "-ba"], path, password, entry_path)?.output()?;
    if !output.status.success() {
        let error = super::volumes::incomplete_hint(path, read_error(&output.stderr));
        return Err(match error {
            QPackError::Corrupt(detail) if detail.is_empty() => {
                QPackError::Corrupt("无法读取目录，请检查文件是否已下载完整".into())
            }
            e => e,
        });
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut entries = Vec::new();

    let mut cur_path: Option<String> = None;
    let mut cur_size: u64 = 0;
    let mut cur_packed: u64 = 0;
    let mut cur_is_dir = false;
    let mut cur_modified: Option<String> = None;
    let mut cur_encrypted = false;

    let flush_entry = |entries: &mut Vec<ArchiveEntry>,
                       cur_path: &mut Option<String>,
                       cur_size: &mut u64,
                       cur_packed: &mut u64,
                       cur_is_dir: &mut bool,
                       cur_modified: &mut Option<String>,
                       cur_encrypted: &mut bool| {
        if let Some(p) = cur_path.take() {
            let normalized = p.replace('\\', "/");
            let name = normalized
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .unwrap_or(&normalized)
                .to_string();
            let index = entries.len();
            entries.push(ArchiveEntry {
                path: normalized,
                name,
                is_dir: *cur_is_dir,
                size: *cur_size,
                compressed_size: *cur_packed,
                modified: cur_modified.take(),
                encrypted: *cur_encrypted,
                index,
            });
        }
        *cur_size = 0;
        *cur_packed = 0;
        *cur_is_dir = false;
        *cur_modified = None;
        *cur_encrypted = false;
    };

    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            flush_entry(
                &mut entries,
                &mut cur_path,
                &mut cur_size,
                &mut cur_packed,
                &mut cur_is_dir,
                &mut cur_modified,
                &mut cur_encrypted,
            );
            continue;
        }
        if let Some((k, v)) = trimmed.split_once(" = ") {
            match k {
                "Path" => cur_path = Some(v.to_string()),
                "Size" => cur_size = v.parse().unwrap_or(0),
                "Packed Size" => cur_packed = v.parse().unwrap_or(0),
                "Folder" => cur_is_dir = v == "+",
                "Attributes" if v.starts_with('D') => cur_is_dir = true,
                "Modified" => cur_modified = Some(v.to_string()),
                "Encrypted" => cur_encrypted = v == "+",
                _ => {}
            }
        }
    }

    flush_entry(
        &mut entries,
        &mut cur_path,
        &mut cur_size,
        &mut cur_packed,
        &mut cur_is_dir,
        &mut cur_modified,
        &mut cur_encrypted,
    );

    Ok(entries)
}

/// 7-Zip 在未命中文件时也可能成功，命中多个条目时则会直接拼接输出。
pub(super) fn preview_with_sevenz_cli(
    path: &Path,
    entry_path: &str,
    password: Option<&str>,
    limit: u64,
    out: &mut dyn std::io::Write,
) -> QResult<u64> {
    let entries = list_with_sevenz_cli(path, password, Some(entry_path))?;
    let entry = match entries.as_slice() {
        [e] if e.path == entry_path && !e.is_dir => e,
        [] => return Err(QPackError::NotFound(entry_path.into())),
        _ => return Err(QPackError::ArchiveError("无法定位唯一的预览文件".into())),
    };
    super::preview::check_size(entry.size, limit)?;
    if entry.encrypted && password.unwrap_or_default().is_empty() {
        return Err(QPackError::InvalidPassword);
    }

    let mut child = read_command(&["x", "-so", "-bd", "-y"], path, password, Some(entry_path))?
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    // 同时消费两个管道，超限时立即停止解码并回收子进程。
    let stderr = child.stderr.take().unwrap();
    let errors = thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stderr.take(8192).read_to_end(&mut buf);
        buf
    });
    let result = super::preview::copy_limited(child.stdout.take().unwrap(), limit, out);
    if result.is_err() {
        let _ = child.kill();
    }
    let status = child.wait();
    let stderr = errors.join().unwrap_or_default();
    let bytes = result?;
    if !status?.success() {
        return Err(read_error(&stderr));
    }
    if bytes != entry.size {
        return Err(QPackError::ArchiveError(
            "预览文件大小与目录记录不符".into(),
        ));
    }
    Ok(bytes)
}

/// 使用内置 7-Zip 引擎解压（支持 RAR / ISO / CAB / DMG / WIM / RPM / DEB 等及中途取消）
pub fn extract_with_sevenz_cli(
    archive_path: &Path,
    output_dir: &Path,
    options: &ExtractOptions,
    tracker: &mut ProgressTracker,
) -> QResult<ExtractResult> {
    let started = Instant::now();
    let bin = find_sevenz_binary().ok_or_else(|| {
        QPackError::EngineUnavailable("未检测到内置 7-Zip 扩展引擎，请重新安装 QPack".into())
    })?;

    let entries = inspect_with_sevenz_cli(archive_path, options.password.as_deref())?;
    let selection = super::smart::build_selection_set(&options.selected_paths);
    let mut expected = Vec::new();
    let mut total = 0u64;
    for entry in &entries {
        if !super::smart::matches_selection(&entry.path, &selection) {
            continue;
        }
        let dest = super::smart::safe_join(output_dir, &entry.path)?;
        if entry.is_dir || (!options.overwrite && dest.exists()) {
            continue;
        }
        if entry.encrypted && options.password.as_deref().unwrap_or_default().is_empty() {
            return Err(QPackError::InvalidPassword);
        }
        total = total.saturating_add(entry.size);
        expected.push((dest, entry.size));
    }
    tracker.checkpoint()?;
    tracker.set_totals(expected.len(), total);
    tracker.begin_file("正在解压", total);
    fs::create_dir_all(output_dir)?;
    let mut cmd = new_hidden_command(&bin);
    cmd.args([
        "x",
        "-y",
        "-sccUTF-8",
        "-spd",
        "-ssc",
        "-r-",
        "-bsp1",
        "-bb1",
    ])
    .arg(if options.overwrite { "-aoa" } else { "-aos" })
    .arg(format!(
        "-p{}",
        options.password.as_deref().unwrap_or_default()
    ))
    .arg(format!("-o{}", output_dir.display()))
    .arg("--")
    .arg(archive_path);
    if let Some(paths) = &options.selected_paths {
        cmd.args(paths);
    }
    run_tracked(&mut cmd, tracker, total)?;
    for (path, size) in &expected {
        let meta = fs::symlink_metadata(path)?;
        if !meta.is_file() || meta.len() != *size {
            return Err(QPackError::Corrupt(format!(
                "输出文件不完整，{}",
                path.display()
            )));
        }
    }
    tracker.finish_file();
    tracker.finish();
    Ok(ExtractResult {
        output_dir: output_dir.to_string_lossy().into_owned(),
        extracted_files: expected.len(),
        total_bytes: total,
        elapsed_ms: started.elapsed().as_millis() as u64,
        primary_target_is_dir: true,
        ..Default::default()
    })
}

// 并行排空两个管道，限制诊断内存。外部引擎只提供真实可用的取消操作。
pub(super) fn run_tracked(
    cmd: &mut Command,
    tracker: &mut ProgressTracker,
    total: u64,
) -> QResult<()> {
    use std::sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    };
    tracker.set_pausable(false)?;
    tracker.checkpoint()?;
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let percent = Arc::new(AtomicU64::new(0));
    let drain = |mut pipe: Box<dyn Read + Send>| {
        let value = percent.clone();
        thread::spawn(move || {
            let mut tail = Vec::new();
            let mut chunk = [0; 8192];
            while let Ok(n) = pipe.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                tail.extend_from_slice(&chunk[..n]);
                if let Some(idx) = tail.iter().rposition(|c| *c == b'%') {
                    let s = String::from_utf8_lossy(&tail[idx.saturating_sub(3)..idx]);
                    if let Ok(v) = s.trim().parse::<u64>() {
                        if v <= 100 {
                            value.fetch_max(v, Ordering::Relaxed);
                        }
                    }
                }
                if tail.len() > 16384 {
                    tail.drain(..tail.len() - 16384);
                }
            }
            tail
        })
    };
    let a = drain(Box::new(child.stdout.take().unwrap()));
    let b = drain(Box::new(child.stderr.take().unwrap()));
    let mut sent = 0;
    let status = loop {
        if tracker.is_cancelled() {
            let _ = child.kill();
            break child.wait();
        }
        match child.try_wait() {
            Ok(Some(s)) => break Ok(s),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(e);
            }
            _ => {}
        }
        let now = total.saturating_mul(percent.load(Ordering::Relaxed)) / 100;
        if now > sent {
            tracker.add_bytes(now - sent);
            sent = now;
        }
        thread::sleep(Duration::from_millis(60));
    };
    let out = a.join().unwrap_or_default();
    let err = b.join().unwrap_or_default();
    if tracker.is_cancelled() {
        return Err(QPackError::Cancelled);
    }
    if !status?.success() {
        return Err(read_error(if err.is_empty() { &out } else { &err }));
    }
    if total > sent {
        tracker.add_bytes(total - sent);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    #[test]
    fn preview_cli_matches_one_literal_file() {
        if find_sevenz_binary().is_none() {
            return;
        }
        let path = std::env::temp_dir().join(format!("qpack-{}.zip", uuid::Uuid::new_v4()));
        let mut zip = zip::ZipWriter::new(fs::File::create(&path).unwrap());
        let opts = SimpleFileOptions::default();
        for name in ["@说明*.txt", "@说明1.txt", "item", "item/child"] {
            zip.start_file(name, opts).unwrap();
            zip.write_all(name.as_bytes()).unwrap();
        }
        zip.finish().unwrap();

        let read = |name| {
            let mut data = Vec::new();
            preview_with_sevenz_cli(&path, name, None, 1024, &mut data).map(|_| data)
        };
        let literal = read("@说明*.txt");
        let missing = read("missing.txt");
        let ambiguous = read("item");
        fs::remove_file(path).unwrap();
        assert_eq!(literal.unwrap(), "@说明*.txt".as_bytes());
        assert!(matches!(missing, Err(QPackError::NotFound(_))));
        assert!(ambiguous.is_err());
    }
}
