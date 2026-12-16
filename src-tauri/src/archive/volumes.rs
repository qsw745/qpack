//! 从任一卷定位入口。只按完整文件名匹配同组卷，不接管普通数字扩展名。
mod zip_reader;
use super::task_control::ProgressTracker;
use crate::error::{QPackError, QResult};
use crate::models::{ArchiveFormat, CompressFormat, CompressOptions};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};
pub(super) use zip_reader::{numbered_zip, ZipReader};

#[derive(serde::Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct VolumeInfo {
    pub first_path: String,
    pub paths: Vec<String>,
    pub format: ArchiveFormat,
    pub multipart: bool,
    pub total_bytes: u64,
}

#[derive(Debug, PartialEq, Eq)]
enum Group {
    Numbered,
    PartRar,
    ClassicZip,
    ClassicRar,
}

fn part(name: &str) -> Option<(Group, &str, usize, usize)> {
    let (base, ext) = name.rsplit_once('.')?;
    let lower = ext.to_ascii_lowercase();
    let (kind, stem, digits) = if lower == "rar" {
        let (prefix, part) = base.rsplit_once('.')?;
        if !part.get(..4)?.eq_ignore_ascii_case("part") {
            return None;
        }
        (Group::PartRar, prefix, &part[4..])
    } else if lower.len() >= 3 && lower.starts_with('z') {
        (Group::ClassicZip, base, &ext[1..])
    } else if lower.len() >= 3 && lower.starts_with('r') {
        (Group::ClassicRar, base, &ext[1..])
    } else if lower.len() >= 3
        && matches!(
            ArchiveFormat::from_path(Path::new(base)),
            ArchiveFormat::Zip | ArchiveFormat::SevenZ
        )
    {
        (Group::Numbered, base, ext)
    } else {
        return None;
    };
    if stem.is_empty() || digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let number = digits.parse().ok()?;
    Some((kind, stem, number, digits.len()))
}

pub fn supported(path: &Path) -> bool {
    ArchiveFormat::from_path(path) != ArchiveFormat::Unknown
        || path
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(part)
            .is_some()
}

pub fn resolve(path: &Path) -> QResult<VolumeInfo> {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| QPackError::NotFound(path.display().to_string()))?;
    let format = ArchiveFormat::from_path(path);
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut group = part(name);
    if group.is_none() && matches!(format, ArchiveFormat::Zip | ArchiveFormat::Rar) {
        let (base, ext) = name.rsplit_once('.').unwrap();
        let (kind, start, candidates) = if ext.eq_ignore_ascii_case("zip") {
            (Group::ClassicZip, 1, ["z01", "z02"])
        } else {
            (Group::ClassicRar, 0, ["r00", "r01"])
        };
        if (ext.eq_ignore_ascii_case("zip") || ext.eq_ignore_ascii_case("rar"))
            && candidates.iter().any(|first| {
                path.with_extension(first).is_file()
                    || path.with_extension(first.to_uppercase()).is_file()
            })
        {
            group = Some((kind, base, start, 2));
        }
    }
    let Some((kind, stem, _, width)) = group else {
        if !path.is_file() {
            return Err(QPackError::NotFound(path.display().to_string()));
        }
        if format == ArchiveFormat::Unknown {
            return Err(QPackError::UnsupportedFormat(name.into()));
        }
        let p = path.display().to_string();
        return Ok(VolumeInfo {
            first_path: p.clone(),
            paths: vec![p],
            format,
            multipart: false,
            total_bytes: path.metadata()?.len(),
        });
    };
    let mut parts = BTreeMap::new();
    let (first_index, anchor, format) = match kind {
        Group::Numbered => (1, None, ArchiveFormat::from_path(Path::new(stem))),
        Group::PartRar => (1, None, ArchiveFormat::Rar),
        Group::ClassicZip => (1, Some(format!("{stem}.zip")), ArchiveFormat::Zip),
        Group::ClassicRar => (0, Some(format!("{stem}.rar")), ArchiveFormat::Rar),
    };
    let mut anchor_path = None;
    for item in fs::read_dir(parent)? {
        let item = item?;
        let filename = item.file_name();
        let Some(s) = filename.to_str() else { continue };
        if !s.starts_with(stem)
            && !s
                .get(..stem.len())
                .is_some_and(|a| a.eq_ignore_ascii_case(stem))
        {
            continue;
        }
        if anchor.as_ref().is_some_and(|a| a.eq_ignore_ascii_case(s)) {
            anchor_path = Some(item.path());
            continue;
        }
        if let Some((g, b, n, _)) = part(s) {
            if g == kind
                && b.eq_ignore_ascii_case(stem)
                && item.path().is_file()
                && parts.insert(n, item.path()).is_some()
            {
                return Err(QPackError::Conflict(format!("存在同一卷的多个副本，{s}")));
            }
        }
    }
    let expected = |i| match kind {
        Group::Numbered => format!("{stem}.{i:0width$}"),
        Group::PartRar => format!("{stem}.part{i:0width$}.rar"),
        Group::ClassicZip => format!("{stem}.z{i:02}"),
        Group::ClassicRar => format!("{stem}.r{i:02}"),
    };
    if parts.is_empty() {
        return Err(QPackError::MissingVolume(expected(first_index)));
    }
    for (n, i) in (first_index..).zip(parts.keys()) {
        if n != *i {
            return Err(QPackError::MissingVolume(expected(n)));
        }
    }
    let mut paths = Vec::new();
    if let Some(anchor) = anchor {
        paths.push(anchor_path.ok_or(QPackError::MissingVolume(anchor))?);
    }
    paths.extend(parts.into_values());
    let total_bytes = paths
        .iter()
        .try_fold(0u64, |a, p| p.metadata().map(|m| a.saturating_add(m.len())))?;
    Ok(VolumeInfo {
        first_path: paths[0].display().to_string(),
        paths: paths.iter().map(|p| p.display().to_string()).collect(),
        format,
        multipart: true,
        total_bytes,
    })
}

// 没有后续卷时，只有解码器能够发现文件被截断。保留“损坏”和“缺卷”两种可能。
pub(super) fn incomplete_hint(path: &Path, err: QPackError) -> QPackError {
    let QPackError::Corrupt(ref detail) = err else {
        return err;
    };
    if !detail.is_empty() && !detail.to_ascii_lowercase().contains("unexpected end") {
        return err;
    }
    let Ok(info) = resolve(path) else { return err };
    let Some((kind, stem, _, width)) = path.file_name().and_then(|n| n.to_str()).and_then(part)
    else {
        return err;
    };
    let next = info.paths.len() + 1;
    let name = match kind {
        Group::Numbered => format!("{stem}.{next:0width$}"),
        Group::PartRar => format!("{stem}.part{next:0width$}.rar"),
        _ => return err,
    };
    QPackError::Corrupt(format!("请检查是否缺少分卷「{name}」或末卷未下载完整"))
}

pub fn finish_compression(
    archive: &Path,
    options: &CompressOptions,
    tracker: &mut ProgressTracker,
) -> QResult<Vec<PathBuf>> {
    let mut files = Vec::new();
    if let Some(limit) = options.volume_size {
        if !matches!(options.format, CompressFormat::Zip | CompressFormat::SevenZ) || limit < 65536
        {
            return Err(QPackError::UnsupportedFormat(
                "仅 ZIP、7z 支持分卷，单卷至少 64 KB".into(),
            ));
        }
        let mut input = File::open(archive)?;
        let mut remaining = input.metadata()?.len();
        if fs2::available_space(archive.parent().unwrap_or(Path::new(".")))? < remaining {
            return Err(QPackError::InsufficientSpace(
                "分卷需要额外的暂存空间".into(),
            ));
        }
        tracker.set_totals(remaining.div_ceil(limit) as usize, remaining);
        let mut buf = vec![0u8; 1024 * 1024];
        while remaining > 0 {
            let mut name = archive.as_os_str().to_owned();
            name.push(format!(".{:03}", files.len() + 1));
            let path = PathBuf::from(name);
            let mut out = File::create_new(&path)?;
            let mut left = remaining.min(limit);
            tracker.begin_file(&format!("正在写入第 {} 卷", files.len() + 1), left);
            while left > 0 {
                tracker.checkpoint()?;
                let size = left.min(buf.len() as u64) as usize;
                input.read_exact(&mut buf[..size])?;
                out.write_all(&buf[..size])?;
                tracker.add_bytes(size as u64);
                remaining -= size as u64;
                left -= size as u64;
            }
            out.sync_all()?;
            tracker.finish_file();
            files.push(path);
        }
        if files.is_empty() {
            return Err(QPackError::Corrupt("压缩结果为空".into()));
        }
    } else {
        files.push(archive.to_path_buf());
    }
    if options.verify || options.volume_size.is_some() {
        super::verify::check(&files[0], options.password.as_deref(), tracker)?;
    }
    tracker.checkpoint()?;
    Ok(files)
}

#[cfg(test)]
mod tests;
