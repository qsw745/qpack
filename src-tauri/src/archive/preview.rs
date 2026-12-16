//! 单条目只读预览。使用列表中的索引和文件名编码定位，再核对路径，避免打开同名文件。
use super::{encoding, native, sevenz, smart};
use crate::error::{QPackError, QResult};
use crate::models::ArchiveFormat;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

const MIB: u64 = 1024 * 1024;
const PREVIEW_LIMIT: u64 = 16 * MIB;
const PDF_LIMIT: u64 = 64 * MIB;

pub(super) fn check_size(size: u64, limit: u64) -> QResult<()> {
    if size > limit {
        return Err(QPackError::PreviewTooLarge(limit / MIB));
    }
    Ok(())
}

// 不依赖目录给出的大小。内层压缩包直接从受限流写入临时文件，不在内存复制整包。
pub(super) fn copy_limited(
    mut reader: impl Read,
    limit: u64,
    out: &mut dyn io::Write,
) -> QResult<u64> {
    let copied = io::copy(&mut reader.by_ref().take(limit), out)?;
    if copied == limit && reader.read(&mut [0; 1])? > 0 {
        return Err(QPackError::PreviewTooLarge(limit / MIB));
    }
    Ok(copied)
}

pub fn read_entry(
    path: &Path,
    name: &str,
    index: usize,
    filename_encoding: &str,
    password: Option<&str>,
) -> QResult<Vec<u8>> {
    let is_pdf = name
        .rsplit_once('.')
        .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("pdf"));
    let limit = if is_pdf { PDF_LIMIT } else { PREVIEW_LIMIT };
    let mut bytes = Vec::new();
    copy_entry(
        path,
        name,
        index,
        filename_encoding,
        password,
        limit,
        &mut bytes,
    )?;
    if bytes.len() as u64 > PREVIEW_LIMIT && !bytes.starts_with(b"%PDF-") {
        return Err(QPackError::PreviewTooLarge(PREVIEW_LIMIT / MIB));
    }
    Ok(bytes)
}

pub(super) fn copy_entry(
    path: &Path,
    name: &str,
    index: usize,
    filename_encoding: &str,
    password: Option<&str>,
    limit: u64,
    out: &mut dyn io::Write,
) -> QResult<u64> {
    let missing = || QPackError::NotFound(name.to_owned());
    if name.is_empty() || name.ends_with('/') || name.contains('\0') {
        return Err(missing());
    }
    smart::safe_join(Path::new(""), name)?;

    let enc = encoding::detect_best_encoding(&[], Some(filename_encoding));
    let volumes = super::volumes::resolve(path)?;
    let path = Path::new(&volumes.first_path);
    let format = volumes.format;
    let fallback =
        |out: &mut dyn io::Write| sevenz::preview_with_sevenz_cli(path, name, password, limit, out);
    if volumes.multipart && !super::volumes::numbered_zip(path) {
        return sevenz::preview_with_sevenz_cli(
            Path::new(&volumes.first_path),
            name,
            password,
            limit,
            out,
        );
    }
    match format {
        ArchiveFormat::Zip => {
            let mut zip = match zip::ZipArchive::new(super::volumes::ZipReader::open(path)?) {
                Ok(zip) => zip,
                Err(_) => return fallback(out),
            };
            let raw = zip.by_index_raw(index).map_err(|_| missing())?;
            if !raw.is_file() || encoding::decode_entry_path(raw.name_raw(), enc) != name {
                return Err(missing());
            }
            check_size(raw.size(), limit)?;
            let encrypted = raw.encrypted();
            drop(raw);
            let file = if encrypted {
                let pwd = password
                    .filter(|p| !p.is_empty())
                    .ok_or(QPackError::InvalidPassword)?;
                zip.by_index_decrypt(index, pwd.as_bytes())
            } else {
                zip.by_index(index)
            };
            match file {
                Ok(entry) => copy_limited(entry, limit, out),
                Err(zip::result::ZipError::InvalidPassword) => Err(QPackError::InvalidPassword),
                Err(zip::result::ZipError::UnsupportedArchive(_)) => fallback(out),
                Err(e) => Err(QPackError::ArchiveError(e.to_string())),
            }
        }
        ArchiveFormat::Tar
        | ArchiveFormat::TarGz
        | ArchiveFormat::TarBz2
        | ArchiveFormat::TarXz
        | ArchiveFormat::TarZst => {
            let mut tar = tar::Archive::new(native::open_stream_reader(path, format)?);
            let entry = tar.entries()?.nth(index).ok_or_else(missing)??;
            if !entry.header().entry_type().is_file()
                || encoding::decode_entry_path(&entry.path_bytes(), enc) != name
            {
                return Err(missing());
            }
            check_size(entry.size(), limit)?;
            copy_limited(entry, limit, out)
        }
        ArchiveFormat::Gz | ArchiveFormat::Bz2 | ArchiveFormat::Xz | ArchiveFormat::Zst => {
            let (entries, _) = native::inspect_single_stream(path)?;
            if index != 0 || entries[0].path != name {
                return Err(missing());
            }
            copy_limited(native::open_stream_reader(path, format)?, limit, out)
        }
        ArchiveFormat::SevenZ => match read_sevenz(path, name, index, password, limit, out) {
            Err(QPackError::ArchiveError(_)) => fallback(out),
            result => result,
        },
        #[cfg(target_os = "macos")]
        ArchiveFormat::Dmg => super::dmg::preview_dmg_macos(path, name, limit, out),
        ArchiveFormat::Unknown => Err(QPackError::UnsupportedFormat(path.display().to_string())),
        _ => fallback(out),
    }
}

fn read_sevenz(
    path: &Path,
    name: &str,
    index: usize,
    password: Option<&str>,
    limit: u64,
    out: &mut dyn io::Write,
) -> QResult<u64> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    let pwd = sevenz_rust::Password::from(password.unwrap_or_default());
    let archive = sevenz_rust::Archive::read(&mut file, len, pwd.as_ref())
        .map_err(native::map_sevenz_error)?;
    let missing = || QPackError::NotFound(name.to_owned());
    let target = archive
        .files
        .get(index)
        .filter(|entry| !entry.is_directory() && entry.name().replace('\\', "/") == name)
        .ok_or_else(missing)?;
    check_size(target.size(), limit)?;
    if !target.has_stream {
        return Ok(0);
    }
    // 固实压缩只需顺序解码目标所在块中排在它之前的文件。
    let block = archive.stream_map.file_folder_index[index].ok_or_else(missing)?;
    let decoder = sevenz_rust::BlockDecoder::new(block, &archive, pwd.as_ref(), &mut file);
    let mut result = Err(missing());
    decoder
        .for_each_entries(&mut |entry, data| {
            if std::ptr::eq(entry, target) {
                result = copy_limited(data, limit, out);
                return Ok(false);
            }
            io::copy(data, &mut io::sink()).map_err(sevenz_rust::Error::io)?;
            Ok(true)
        })
        .map_err(native::map_sevenz_error)?;
    match result {
        Err(QPackError::Io(_) | QPackError::Corrupt(_)) if !pwd.is_empty() => {
            Err(QPackError::InvalidPassword)
        }
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_actual_output_even_with_unknown_length() {
        let mut stream = io::repeat(0).take(PREVIEW_LIMIT + 100);
        assert!(matches!(
            copy_limited(&mut stream, PREVIEW_LIMIT, &mut io::sink()),
            Err(QPackError::PreviewTooLarge(_))
        ));
        assert_eq!(stream.limit(), 99);
    }
}
