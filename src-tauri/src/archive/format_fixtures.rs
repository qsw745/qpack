//! 本地真实样本回归。设置 QPACK_FORMAT_FIXTURES 为样本目录，QPACK_COVEPANEL_ZIP
//! 为完整安装包路径，执行 cargo test --lib archive::format_fixtures -- --ignored。
//! RAR / CAB 使用 libarchive v3.8.1 的 libarchive/test 同名 .uu 功能样本。
//! 样本不随应用分发，测试不访问网络、不执行包内内容，解压目标仅限独立临时目录。
use super::*;
use crate::models::ArchiveEntry;
use sha2::{Digest, Sha256};
use std::path::PathBuf;

const SAMPLE: &[u8] = b"QPack integration sample\n";
const RAR5_TEXT: &[u8] = b"hello libarchive test suite!\n";
const RAR_PARTS: &str = "test_rar_multivolume_single_file";

fn sample(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("QPACK_FORMAT_FIXTURES").expect("需要提供本地样本目录"))
        .join(name)
}

fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

fn read(info: &ArchiveInfo, entry: &ArchiveEntry) -> Vec<u8> {
    preview::read_entry(
        Path::new(&info.path),
        &entry.path,
        entry.index,
        &info.detected_encoding,
        None,
    )
    .unwrap_or_else(|e| panic!("预览 {} 失败，{}", entry.path, e))
}

fn test_archive(path: &Path) -> verify::TestReport {
    let mut callback = |_: &task_control::ProgressSnapshot| {};
    let mut tracker = ProgressTracker::new(TaskController::noop(), &mut callback);
    verify::check(path, None, &mut tracker).unwrap()
}

fn extract(path: &Path, dest: &Path, selected: Option<Vec<String>>) -> ExtractResult {
    extract_archive(
        &ExtractOptions {
            archive_path: path.to_string_lossy().into_owned(),
            dest_dir: dest.to_string_lossy().into_owned(),
            selected_paths: selected,
            extract_mode: Some(ExtractMode::Here),
            ..Default::default()
        },
        TaskController::noop(),
        &mut |_| {},
    )
    .unwrap()
}

fn check_content(name: &str, data: &[u8]) {
    match name {
        "sample.txt" => assert_eq!(data, SAMPLE),
        "part-data.bin" => assert_eq!(data, (0u8..=255).collect::<Vec<_>>().repeat(600)),
        "test.txt" => assert_eq!(data, b"test text document\r\n"),
        "helloworld.txt" => assert_eq!(data, RAR5_TEXT),
        "LibarchiveAddingTest.html" => {
            assert_eq!(data.len(), 20111);
            assert_eq!(
                digest(data),
                "ee16390e87152d7dec632ae2b37566da6135966e46b5166e6f40a1c827fa61ad"
            );
        }
        "empty" => assert!(data.is_empty()),
        "zero" => assert_eq!(data, vec![0; 33000]),
        "file1" | "file2" => {
            let id = if name == "file1" { 1 } else { 2 };
            let expected = format!(
                "{}file {id} contents\n{}",
                " ".repeat(26),
                "hello\n".repeat(3 * id)
            );
            assert_eq!(data, expected.as_bytes());
        }
        _ if name.starts_with("test") && name.ends_with(".bin") => {
            let number = name[4..name.len() - 4].parse::<i32>().unwrap_or(0);
            let words = if number == 0 { 300 } else { 1024 };
            let expected: Vec<u8> = (1..=words)
                .flat_map(|i| (i * i - 3 * i + 1 + number).max(0).to_le_bytes())
                .collect();
            assert_eq!(digest(data), digest(&expected));
        }
        other => panic!("出现非预期文件 {other}"),
    }
}

fn check(path: &Path, file_count: usize, volumes: usize) {
    let info = inspect_archive(path, None, None).unwrap();
    assert_eq!(info.file_count, file_count);
    let report = test_archive(path);
    assert_eq!(report.checked_files, file_count);
    assert_eq!(report.volumes, volumes);
    let temp = tempfile::tempdir().unwrap();
    let result = extract(path, temp.path(), None);
    assert_eq!(result.extracted_files, file_count);
    assert_eq!((result.failed_files, result.skipped_files), (0, 0));
    let mut bytes = 0;
    for entry in info.entries.iter().filter(|e| !e.is_dir) {
        let expected = read(&info, entry);
        let written = fs::read(temp.path().join(&entry.path)).unwrap();
        check_content(&entry.name, &written);
        assert_eq!(digest(&written), digest(&expected));
        bytes += written.len() as u64;
    }
    assert_eq!(result.total_bytes, bytes);
    assert_eq!(
        report.total_bytes, bytes,
        "完整性测试与实际输出的字节数应当一致"
    );
    println!(
        "{} · {} 个文件 · {} 字节 · {} 卷 · {}",
        info.file_name, file_count, bytes, volumes, info.engine
    );
}

macro_rules! fixture {
    ($name:ident, $file:literal, $count:expr, $volumes:expr) => {
        #[test]
        #[ignore = "需另备 QPACK_FORMAT_FIXTURES 中的归档样本"]
        fn $name() {
            check(&sample($file), $count, $volumes);
        }
    };
}

fixture!(rar_single, "test_read_format_rar_subblock.rar", 1, 1);
fixture!(rar5_stored, "test_read_format_rar5_stored.rar", 1, 1);
fixture!(
    rar5_compressed,
    "test_read_format_rar5_compressed.rar",
    1,
    1
);
fixture!(
    rar5_multiple,
    "test_read_format_rar5_multiple_files.rar",
    4,
    1
);
fixture!(
    rar_parts,
    "test_rar_multivolume_single_file.part1.rar",
    1,
    3
);
fixture!(
    rar_last_volume,
    "test_rar_multivolume_single_file.part3.rar",
    1,
    3
);
fixture!(rar_legacy_names, "legacy.r00", 1, 3);
fixture!(classic_zip_z01, "Classic.z01", 1, 3);
fixture!(classic_zip_central_directory, "Classic.zip", 1, 3);
fixture!(cab_store, "test_read_format_cab_1.cab", 3, 1);
fixture!(cab_mszip, "test_read_format_cab_2.cab", 4, 1);
fixture!(cab_lzx, "test_read_format_cab_3.cab", 4, 1);
fixture!(iso_joliet, "QPack.iso", 1, 1);
fixture!(dmg_hfs, "QPack.dmg", 1, 1);
fixture!(single_gzip, "sample.txt.gz", 1, 1);
fixture!(single_bzip2, "sample.txt.bz2", 1, 1);
fixture!(single_xz, "sample.txt.xz", 1, 1);
fixture!(single_zstd, "sample.txt.zst", 1, 1);

#[test]
#[ignore = "需另备 QPACK_FORMAT_FIXTURES 中的 RAR 分卷"]
fn rar_middle_volume_missing() {
    let out = tempfile::tempdir().unwrap();
    for id in [1, 3] {
        fs::copy(
            sample(&format!("{RAR_PARTS}.part{id}.rar")),
            out.path().join(format!("档案.part{id}.rar")),
        )
        .unwrap();
    }
    let err = inspect_archive(&out.path().join("档案.part3.rar"), None, None).unwrap_err();
    assert!(matches!(err, QPackError::MissingVolume(ref missing) if missing=="档案.part2.rar"));
}

#[test]
#[ignore = "需另备 QPACK_FORMAT_FIXTURES 中的 ZIP 分卷"]
fn classic_zip_first_missing() {
    let out = tempfile::tempdir().unwrap();
    for name in ["Classic.z02", "Classic.zip"] {
        fs::copy(sample(name), out.path().join(name)).unwrap();
    }
    let err = inspect_archive(&out.path().join("Classic.z02"), None, None).unwrap_err();
    assert!(matches!(err, QPackError::MissingVolume(ref missing) if missing=="Classic.z01"));
}

async fn open_inner(archive: &ArchiveInfo, entry: &ArchiveEntry) -> String {
    nested::open_nested_archive(
        archive.path.clone(),
        entry.path.clone(),
        entry.index,
        archive.detected_encoding.clone(),
        None,
    )
    .await
    .unwrap()
}

#[tokio::test]
#[ignore = "需另备 QPACK_FORMAT_FIXTURES 中的嵌套归档"]
async fn nested_rar_sevenz_tar() {
    let info = inspect_archive(&sample("outer.zip"), None, None).unwrap();
    assert_eq!(info.file_count, 3);
    for entry in &info.entries {
        let inner = open_inner(&info, entry).await;
        check(Path::new(&inner), 1, 1);
        nested::close_archive_session(inner.clone()).await.unwrap();
        assert!(!Path::new(&inner).exists());
    }
}

#[tokio::test]
#[ignore = "需另备 QPACK_COVEPANEL_ZIP 指向的 2.2.74 完整安装包"]
async fn covepanel_2274() {
    let original = PathBuf::from(std::env::var_os("QPACK_COVEPANEL_ZIP").unwrap());
    let before = digest(&fs::read(&original).unwrap());
    let archive = inspect_archive(&original, None, None).unwrap();
    assert_eq!(archive.file_count, 4);
    assert_eq!(test_archive(&original).checked_files, 4);
    let by_name = |name: &str| archive.entries.iter().find(|e| e.name == name).unwrap();
    let instructions = read(&archive, by_name("安装与试用说明.txt"));
    assert!(std::str::from_utf8(&instructions)
        .unwrap()
        .contains("CovePanel 2.2.74"));
    let sums = read(&archive, by_name("SHA256SUMS.txt"));
    let hashes = std::str::from_utf8(&sums)
        .unwrap()
        .lines()
        .collect::<Vec<_>>();
    assert_eq!(hashes.len(), 2);
    for row in hashes {
        let (hash, name) = row.split_once("  ").unwrap();
        assert_eq!(digest(&read(&archive, by_name(name))), hash);
    }
    let inner = open_inner(&archive, by_name("CovePanel-Atmosphere-0.4.0-7-arm64.zip")).await;
    let path = Path::new(&inner);
    let contents = inspect_archive(path, None, None).unwrap();
    assert_eq!(contents.entries.len(), 46);
    assert_eq!(test_archive(path).checked_files, contents.file_count);
    let png = contents
        .entries
        .iter()
        .find(|e| e.name == "blue.png")
        .unwrap();
    let bytes = read(&contents, png);
    assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    let temp = tempfile::tempdir().unwrap();
    let result = extract(path, temp.path(), Some(vec![png.path.clone()]));
    assert_eq!(result.extracted_files, 1);
    assert!(!result.source_removable);
    assert_eq!(
        digest(&fs::read(temp.path().join(&png.path)).unwrap()),
        digest(&bytes)
    );
    nested::close_archive_session(inner.clone()).await.unwrap();
    assert!(!path.exists());
    assert_eq!(digest(&fs::read(&original).unwrap()), before);
    println!("CovePanel 2.2.74 · 外层 {} 个文件 · 说明 {} 字节 · 校验清单 {} 字节 · 内层 {} 条 · 单独提取 {} 字节 · 源包 SHA-256 {}", archive.file_count, instructions.len(), sums.len(), contents.entries.len(), bytes.len(), before);
}

// 仅模拟长度和文件头，PDF 页面渲染另用真实 PDF 验证。
fn preview_fixture(name: &str, magic: &[u8], size: u64) -> QResult<Vec<u8>> {
    use std::io::{self, Read, Write};
    use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("预览限制.zip");
    let mut writer = ZipWriter::new(fs::File::create(&path).unwrap());
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(1));
    writer.start_file(name, options).unwrap();
    writer.write_all(magic).unwrap();
    io::copy(
        &mut io::repeat(0).take(size - magic.len() as u64),
        &mut writer,
    )
    .unwrap();
    writer.finish().unwrap();
    preview::read_entry(&path, name, 0, "UTF-8", None)
}

#[test]
#[ignore = "本地预览大文件边界验证"]
fn preview_text_limit() {
    let limit = 16 * 1024 * 1024;
    assert_eq!(
        preview_fixture("说明.txt", b"", limit).unwrap().len() as u64,
        limit
    );
    assert!(matches!(
        preview_fixture("说明.txt", b"", limit + 1),
        Err(QPackError::PreviewTooLarge(16))
    ));
}

#[test]
#[ignore = "本地预览大文件边界验证"]
fn preview_pdf_limit() {
    let limit = 64 * 1024 * 1024;
    assert_eq!(
        preview_fixture("说明.PDF", b"%PDF-1.7\n", limit)
            .unwrap()
            .len() as u64,
        limit
    );
    assert!(matches!(
        preview_fixture("说明.pdf", b"%PDF-1.7\n", limit + 1),
        Err(QPackError::PreviewTooLarge(64))
    ));
}

#[test]
#[ignore = "本地预览大文件边界验证"]
fn preview_mislabeled_pdf_does_not_extend_limit() {
    let over = 16 * 1024 * 1024 + 1;
    assert!(matches!(
        preview_fixture("说明.pdf", b"ordinary bytes", over),
        Err(QPackError::PreviewTooLarge(16))
    ));
}

#[tokio::test]
async fn nested_zip_keeps_inner_and_outer_passwords_separate() {
    use std::io::{Cursor, Write};
    use zip::{write::SimpleFileOptions, AesMode, ZipWriter};
    fn locked(name: &str, plaintext: &[u8], password: &str) -> Vec<u8> {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        let opts = SimpleFileOptions::default().with_aes_encryption(AesMode::Aes256, password);
        writer.start_file(name, opts).unwrap();
        writer.write_all(plaintext).unwrap();
        writer.finish().unwrap().into_inner()
    }
    let temp = tempfile::tempdir().unwrap();
    let outer = temp.path().join("外层.zip");
    let inner = locked("说明.txt", SAMPLE, "内层密码");
    fs::write(&outer, locked("内层.zip", &inner, "外层密码")).unwrap();
    let info = inspect_archive(&outer, None, None).unwrap();
    let entry = &info.entries[0];
    let open = |password: &str| {
        nested::open_nested_archive(
            info.path.clone(),
            entry.path.clone(),
            entry.index,
            info.detected_encoding.clone(),
            Some(password.to_owned()),
        )
    };
    assert!(matches!(
        open("内层密码").await,
        Err(QPackError::InvalidPassword)
    ));
    let child = open("外层密码").await.unwrap();
    let path = Path::new(&child);
    assert_eq!(fs::read(path).unwrap(), inner);
    assert!(matches!(
        preview::read_entry(path, "说明.txt", 0, "UTF-8", Some("外层密码")),
        Err(QPackError::InvalidPassword)
    ));
    assert_eq!(
        preview::read_entry(path, "说明.txt", 0, "UTF-8", Some("内层密码")).unwrap(),
        SAMPLE
    );
    nested::close_archive_session(child.clone()).await.unwrap();
    assert!(!path.exists() && outer.is_file());
}
