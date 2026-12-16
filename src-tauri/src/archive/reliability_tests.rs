use super::*;
use crate::models::CompressFormat;
use std::io::Write;
use std::path::PathBuf;
use zip::write::SimpleFileOptions;

struct Work(PathBuf);
impl Work {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("qpack_reliability_{}", uuid::Uuid::new_v4()));
        fs::create_dir(&root).unwrap();
        Self(root)
    }
}
impl Drop for Work {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn pack(src: &Path, dst: &Path, format: CompressFormat) -> CompressOptions {
    CompressOptions {
        input_paths: vec![src.to_string_lossy().into_owned()],
        output_path: dst.to_string_lossy().into_owned(),
        format,
        level: 1,
        overwrite: true,
        ..Default::default()
    }
}
fn unpack(src: &Path, dst: &Path) -> ExtractOptions {
    ExtractOptions {
        archive_path: src.to_string_lossy().into_owned(),
        dest_dir: dst.to_string_lossy().into_owned(),
        overwrite: true,
        ..Default::default()
    }
}
fn sample_zip(path: &Path, entries: &[(&str, &[u8])]) {
    let mut writer = zip::ZipWriter::new(fs::File::create(path).unwrap());
    for &(name, bytes) in entries {
        writer
            .start_file(name, SimpleFileOptions::default())
            .unwrap();
        writer.write_all(bytes).unwrap();
    }
    writer.finish().unwrap();
}

#[test]
fn failure_before_compress_keeps_previous_output() {
    let dir = Work::new();
    let old = dir.0.join("old.zip");
    fs::write(&old, b"old").unwrap();
    let opts = pack(&dir.0.join("missing"), &old, CompressFormat::Zip);
    assert!(compress_files(&opts, TaskController::noop(), &mut |_| {}).is_err());
    assert_eq!(fs::read(old).unwrap(), b"old");
}

#[test]
fn cancelled_compress_keeps_previous_output() {
    let dir = Work::new();
    let old = dir.0.join("old.zip");
    let src = dir.0.join("input");
    fs::write(&old, b"old").unwrap();
    fs::write(&src, b"new").unwrap();
    let opts = pack(&src, &old, CompressFormat::Zip);
    let control = TaskController::new();
    control.cancel();
    assert!(matches!(
        compress_files(&opts, control, &mut |_| {}),
        Err(QPackError::Cancelled)
    ));
    assert_eq!(fs::read(old).unwrap(), b"old");
}

#[test]
fn later_extraction_error_restores_old_files() {
    let dir = Work::new();
    let path = dir.0.join("old.zip");
    let output = dir.0.join("out");
    sample_zip(
        &path,
        &[("old.txt", b"overwritten"), ("block/a.txt", b"new")],
    );
    fs::create_dir(&output).unwrap();
    fs::write(output.join("old.txt"), b"old").unwrap();
    fs::write(output.join("block"), b"unchanged").unwrap();
    let opts = unpack(&path, &output);
    assert!(extract_archive(&opts, TaskController::noop(), &mut |_| {}).is_err());
    assert_eq!(fs::read(output.join("old.txt")).unwrap(), b"old");
    assert_eq!(fs::read(output.join("block")).unwrap(), b"unchanged");
}

fn digest(path: &Path) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    std::io::copy(&mut fs::File::open(path).unwrap(), &mut hash).unwrap();
    hash.finalize().into()
}

fn large_roundtrip(size: u64) {
    use std::io::{Seek, SeekFrom};
    let dir = Work::new();
    let input = dir.0.join("大文件.dat");
    let output = dir.0.join("output");
    let archive = dir.0.join("large.zip");
    let mut f = fs::File::create(&input).unwrap();
    f.set_len(size).unwrap();
    for pos in [0, size / 2, size - 8] {
        f.seek(SeekFrom::Start(pos)).unwrap();
        f.write_all(&pos.to_le_bytes()).unwrap();
    }
    drop(f);
    let start = std::time::Instant::now();
    let packed = compress_files(
        &pack(&input, &archive, CompressFormat::Zip),
        TaskController::noop(),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(packed.original_bytes, size);
    let t1 = start.elapsed();
    let info = inspect_archive(&archive, None, None).unwrap();
    assert_eq!(info.total_uncompressed_size, size);
    let extracted = extract_archive(
        &unpack(&archive, &output),
        TaskController::noop(),
        &mut |_| {},
    )
    .unwrap();
    let t2 = start.elapsed();
    assert_eq!(extracted.total_bytes, size);
    let sha = digest(&input);
    assert_eq!(digest(&output.join("大文件.dat")), sha);
    println!("原始字节 {size}，压缩字节 {}，压缩 {t1:.2?}，解压 {:.2?}，双向 SHA-256 比对 {:.2?}，相同 {:02x?}", packed.archive_bytes, t2 - t1, start.elapsed()-t2, sha);
}

#[test]
#[ignore = "需要至少 6 GiB 可用磁盘空间"]
fn stress_zip64_below_limit() {
    large_roundtrip((1_u64 << 32) - 1);
}

#[test]
#[ignore = "需要至少 6 GiB 可用磁盘空间"]
fn stress_zip64_above_limit() {
    large_roundtrip((1_u64 << 32) + 1);
}

#[test]
#[ignore = "需要至少 12 GiB 可用磁盘空间"]
fn stress_zip64_ten_gib() {
    large_roundtrip(10_u64 << 30);
}

#[test]
#[ignore = "创建和比对十万个小文件"]
fn stress_many_files() {
    let dir = Work::new();
    let root = dir.0.join("files");
    fs::create_dir(&root).unwrap();
    let archive = dir.0.join("many.zip");
    let output = dir.0.join("out");
    let start = std::time::Instant::now();
    for i in 0..100_000u32 {
        let parent = root.join(format!("d{:03}", i / 1000));
        if i % 1000 == 0 {
            fs::create_dir(&parent).unwrap();
        }
        fs::write(parent.join(format!("f{i}.dat")), i.to_le_bytes()).unwrap();
    }
    let t0 = start.elapsed();
    let opts = CompressOptions {
        level: 0,
        ..pack(&root, &archive, CompressFormat::Zip)
    };
    let packed = compress_files(&opts, TaskController::noop(), &mut |_| {}).unwrap();
    assert_eq!(packed.input_files, 100_000);
    let t1 = start.elapsed();
    let info = inspect_archive(&archive, None, None).unwrap();
    assert_eq!(
        (info.file_count, info.total_uncompressed_size),
        (100_000, 400_000)
    );
    let t2 = start.elapsed();
    let extracted = extract_archive(
        &unpack(&archive, &output),
        TaskController::noop(),
        &mut |_| {},
    )
    .unwrap();
    let t3 = start.elapsed();
    assert_eq!(extracted.extracted_files, 100_000);
    assert_eq!(extracted.written_paths.len(), 100_000);
    for i in 0..100_000u32 {
        let relative = format!("d{:03}/f{i}.dat", i / 1000);
        assert_eq!(
            digest(&root.join(&relative)),
            digest(&output.join("files").join(&relative))
        );
    }
    println!("10 万文件创建 {t0:.2?}，打包 {:.2?}，目录读取 {:.2?}，解压 {:.2?}，逐文件 SHA-256 比对 {:.2?}，共 {} 字节", t1 - t0, t2 - t1, t3 - t2, start.elapsed() - t3, extracted.total_bytes);
}

/// 每种可写格式执行相同的验收标准。每项测试都有独立工作区，失败不会跳过其他格式。
macro_rules! matrix {
    ($module:ident, $format:ident, $suffix:literal) => {
        mod $module {
            use super::*;

            struct Fixture {
                _dir: Work,
                source: PathBuf,
                archive: PathBuf,
                output: PathBuf,
            }
            impl Fixture {
                fn new() -> Self {
                    let dir = Work::new();
                    let source = dir.0.join("输入 目录");
                    let archive = dir.0.join(concat!("文档.", $suffix));
                    let output = dir.0.join("输出");
                    fs::create_dir_all(source.join("子目录/空目录")).unwrap();
                    fs::write(source.join("脚本.sh"), b"example\n").unwrap();
                    fs::write(source.join("子目录/脚本.sh"), b"nested\n").unwrap();
                    fs::write(source.join("繁體・日本語・한글・🗂️.txt"), "跨平台").unwrap();
                    fs::write(source.join("空.txt"), b"").unwrap();
                    fs::write(source.join(".DS_Store"), b"junk").unwrap();
                    filetime::set_file_mtime(
                        &source.join("脚本.sh"),
                        filetime::FileTime::from_unix_time(1_704_067_200, 0),
                    )
                    .unwrap();
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        fs::set_permissions(
                            source.join("脚本.sh"),
                            fs::Permissions::from_mode(0o751),
                        )
                        .unwrap();
                    }
                    let opts = CompressOptions {
                        exclude_junk: true,
                        ..pack(&source, &archive, CompressFormat::$format)
                    };
                    let packed =
                        compress_files(&opts, TaskController::noop(), &mut |_| {}).unwrap();
                    assert_eq!(packed.input_files, 4);
                    assert_eq!(
                        packed.output_paths,
                        vec![archive.to_string_lossy().to_string()]
                    );
                    Self {
                        _dir: dir,
                        source,
                        archive,
                        output,
                    }
                }
                fn options(&self) -> ExtractOptions {
                    unpack(&self.archive, &self.output)
                }
                fn extract(&self) -> ExtractResult {
                    extract_archive(&self.options(), TaskController::noop(), &mut |_| {}).unwrap()
                }
            }

            #[test]
            fn unicode_empty_and_nested_roundtrip() {
                let sample = Fixture::new();
                let result = sample.extract();
                assert_eq!(
                    (
                        result.extracted_files,
                        result.skipped_files,
                        result.failed_files
                    ),
                    (4, 0, 0)
                );
                assert!(result.source_removable);
                let root = sample.output.join("输入 目录");
                for entry in [
                    "脚本.sh",
                    "子目录/脚本.sh",
                    "繁體・日本語・한글・🗂️.txt",
                    "空.txt",
                ] {
                    assert_eq!(
                        digest(&sample.source.join(entry)),
                        digest(&root.join(entry)),
                        "{entry}"
                    );
                }
                assert!(root.join("子目录/空目录").is_dir());
                assert!(!root.join(".DS_Store").exists());
            }

            #[test]
            fn file_time_and_execute_mode() {
                let sample = Fixture::new();
                sample.extract();
                let meta = fs::metadata(sample.output.join("输入 目录/脚本.sh")).unwrap();
                assert_eq!(
                    filetime::FileTime::from_last_modification_time(&meta).unix_seconds(),
                    1_704_067_200
                );
                #[cfg(unix)]
                assert_eq!(native::unix_mode(&meta), Some(0o751));
            }

            #[test]
            fn selective_directory_keeps_source() {
                let sample = Fixture::new();
                let opts = ExtractOptions {
                    selected_paths: Some(vec!["输入 目录/子目录".to_owned()]),
                    ..sample.options()
                };
                let result = extract_archive(&opts, TaskController::noop(), &mut |_| {}).unwrap();
                assert_eq!((result.extracted_files, result.total_bytes), (1, 7));
                assert!(!result.source_removable);
                assert!(!sample.output.join("输入 目录/脚本.sh").exists());
                assert!(sample.output.join("输入 目录/子目录/空目录").is_dir());
            }

            #[test]
            fn skip_updates_actual_totals() {
                let sample = Fixture::new();
                let existing = sample.output.join("输入 目录/脚本.sh");
                fs::create_dir_all(existing.parent().unwrap()).unwrap();
                fs::write(&existing, b"keep").unwrap();
                let opts = ExtractOptions {
                    overwrite: false,
                    ..sample.options()
                };
                let result = extract_archive(&opts, TaskController::noop(), &mut |_| {}).unwrap();
                assert_eq!(
                    (
                        result.extracted_files,
                        result.skipped_files,
                        result.total_bytes
                    ),
                    (3, 1, 7 + "跨平台".len() as u64)
                );
                assert_eq!(fs::read(existing).unwrap(), b"keep");
                assert!(!result.source_removable);
                assert_eq!(result.conflicts.len(), 1);
                assert_eq!(result.written_paths.len(), 3);
                let all = extract_archive(&opts, TaskController::noop(), &mut |_| {}).unwrap();
                assert_eq!(
                    (all.extracted_files, all.skipped_files, all.total_bytes),
                    (0, 4, 0)
                );
                assert!(!all.source_removable);
            }

            #[test]
            fn rename_retains_both_files() {
                let sample = Fixture::new();
                let root = sample.output.join("输入 目录");
                fs::create_dir_all(&root).unwrap();
                fs::write(root.join("脚本.sh"), b"keep").unwrap();
                fs::write(root.join("脚本 (2).sh"), b"also").unwrap();
                let opts = ExtractOptions {
                    auto_rename: true,
                    overwrite: false,
                    ..sample.options()
                };
                let result = extract_archive(&opts, TaskController::noop(), &mut |_| {}).unwrap();
                assert_eq!(result.extracted_files, 4);
                assert_eq!(fs::read(root.join("脚本.sh")).unwrap(), b"keep");
                assert_eq!(fs::read(root.join("脚本 (2).sh")).unwrap(), b"also");
                assert_eq!(fs::read(root.join("脚本 (3).sh")).unwrap(), b"example\n");
            }

            #[test]
            fn overwrite_only_matching_files() {
                let sample = Fixture::new();
                let root = sample.output.join("输入 目录");
                fs::create_dir_all(&root).unwrap();
                fs::write(root.join("脚本.sh"), b"old").unwrap();
                fs::write(root.join("保留"), b"unrelated").unwrap();
                let result = sample.extract();
                assert_eq!(result.conflicts.len(), 1);
                assert_eq!(fs::read(root.join("脚本.sh")).unwrap(), b"example\n");
                assert_eq!(fs::read(root.join("保留")).unwrap(), b"unrelated");
            }

            #[test]
            fn archive_target_requires_explicit_overwrite() {
                let sample = Fixture::new();
                let before = digest(&sample.archive);
                let mut opts = pack(&sample.source, &sample.archive, CompressFormat::$format);
                opts.overwrite = false;
                let result = compress_files(&opts, TaskController::noop(), &mut |_| {});
                assert!(matches!(result, Err(QPackError::Conflict(_))));
                assert_eq!(digest(&sample.archive), before);
                opts.overwrite = true;
                compress_files(&opts, TaskController::noop(), &mut |_| {}).unwrap();
                assert_eq!(
                    inspect_archive(&sample.archive, None, None)
                        .unwrap()
                        .file_count,
                    5
                );
            }

            #[test]
            fn duplicate_input_names_require_resolution() {
                let sample = Fixture::new();
                let dst = sample.source.with_extension($suffix);
                let mut opts = pack(
                    &sample.source.join("脚本.sh"),
                    &dst,
                    CompressFormat::$format,
                );
                opts.input_paths.push(
                    sample
                        .source
                        .join("子目录/脚本.sh")
                        .to_string_lossy()
                        .into_owned(),
                );
                assert!(matches!(
                    compress_files(&opts, TaskController::noop(), &mut |_| {}),
                    Err(QPackError::Conflict(_))
                ));
                assert!(!dst.exists());
                opts.auto_rename = true;
                compress_files(&opts, TaskController::noop(), &mut |_| {}).unwrap();
                extract_archive(
                    &unpack(&dst, &sample.output),
                    TaskController::noop(),
                    &mut |_| {},
                )
                .unwrap();
                assert_eq!(
                    fs::read(sample.output.join("脚本.sh")).unwrap(),
                    b"example\n"
                );
                assert_eq!(
                    fs::read(sample.output.join("脚本 (2).sh")).unwrap(),
                    b"nested\n"
                );
            }
        }
    };
}

matrix!(zip_tests, Zip, "zip");
matrix!(seven_z, SevenZ, "7z");
matrix!(tar_tests, Tar, "tar");
matrix!(gzip, TarGz, "tar.gz");
matrix!(xz, TarXz, "tar.xz");
matrix!(bzip, TarBz2, "tar.bz2");
matrix!(zstd, TarZst, "tar.zst");

#[test]
fn cancellation_after_generation_never_announces_success() {
    let dir = Work::new();
    let src = dir.0.join("test.txt");
    let dst = dir.0.join("old.zip");
    fs::write(&src, b"new").unwrap();
    fs::write(&dst, b"old").unwrap();
    let control = TaskController::new();
    let result = compress_files(
        &pack(&src, &dst, CompressFormat::Zip),
        control.clone(),
        &mut |progress| {
            assert!(!progress.done, "提交前不能标为成功");
            if progress.current_file.starts_with("正在保存") {
                control.cancel();
            }
        },
    );
    assert!(matches!(result, Err(QPackError::Cancelled)));
    assert_eq!(fs::read(dst).unwrap(), b"old");
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 2);
}

#[test]
fn cancelled_extraction_leaves_existing_file_intact() {
    let dir = Work::new();
    let src = dir.0.join("test.zip");
    sample_zip(&src, &[("old.txt", b"new"), ("added", b"additional")]);
    fs::write(dir.0.join("old.txt"), b"old").unwrap();
    let control = TaskController::new();
    let result = extract_archive(&unpack(&src, &dir.0), control.clone(), &mut |progress| {
        assert!(!progress.done);
        if progress.current_file.starts_with("正在保存") {
            control.cancel();
        }
    });
    assert!(matches!(result, Err(QPackError::Cancelled)));
    assert_eq!(fs::read(dir.0.join("old.txt")).unwrap(), b"old");
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 2);
}

#[test]
fn extract_cannot_replace_the_source_archive() {
    let dir = Work::new();
    let src = dir.0.join("sample.zip");
    sample_zip(
        &src,
        &[("a", b"before"), ("sample.zip", b"different bytes")],
    );
    let before = digest(&src);
    let result = extract_archive(&unpack(&src, &dir.0), TaskController::noop(), &mut |_| {});
    assert!(matches!(result, Err(QPackError::Conflict(_))));
    assert_eq!(digest(&src), before);
    assert!(!dir.0.join("a").exists());
}

#[test]
fn compress_cannot_replace_its_single_input() {
    let dir = Work::new();
    let src = dir.0.join("old.zip");
    fs::write(&src, b"old").unwrap();
    let result = compress_files(
        &pack(&src, &src, CompressFormat::Zip),
        TaskController::noop(),
        &mut |_| {},
    );
    assert!(matches!(result, Err(QPackError::Conflict(_))));
    assert_eq!(fs::read(src).unwrap(), b"old");
}

#[test]
fn damaged_zip_preserves_previous_destination() {
    use std::io::{Seek, SeekFrom};
    let dir = Work::new();
    let src = dir.0.join("test.zip");
    sample_zip(&src, &[("old.txt", b"file data")]);
    let mut zip = zip::ZipArchive::new(fs::File::open(&src).unwrap()).unwrap();
    let offset = zip.by_index_raw(0).unwrap().data_start();
    drop(zip);
    let mut f = fs::OpenOptions::new().write(true).open(&src).unwrap();
    f.seek(SeekFrom::Start(offset)).unwrap();
    f.write_all(&[0xff, 0xff, 0xff]).unwrap();
    drop(f);
    fs::write(dir.0.join("old.txt"), b"original").unwrap();
    let result = extract_archive(&unpack(&src, &dir.0), TaskController::noop(), &mut |_| {});
    assert!(result.is_err());
    assert_eq!(fs::read(dir.0.join("old.txt")).unwrap(), b"original");
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 2);
}

#[test]
fn rollback_restores_replaced_file_and_removes_created_file() {
    let dir = Work::new();
    let src = dir.0.join("sample.zip");
    sample_zip(
        &src,
        &[("a", b"new"), ("b", b"first write"), ("z", b"blocked")],
    );
    fs::write(dir.0.join("a"), b"old").unwrap();
    fs::create_dir(dir.0.join("z")).unwrap();
    let result = extract_archive(&unpack(&src, &dir.0), TaskController::noop(), &mut |_| {});
    assert!(matches!(result, Err(QPackError::Conflict(_))));
    assert_eq!(fs::read(dir.0.join("a")).unwrap(), b"old");
    assert!(!dir.0.join("b").exists());
    assert!(dir.0.join("z").is_dir());
    assert_eq!(fs::read_dir(dir.0.join("z")).unwrap().count(), 0);
}

#[test]
fn skip_directory_conflict_preserves_source() {
    let dir = Work::new();
    let src = dir.0.join("test.zip");
    sample_zip(&src, &[("blocked/sub/a.txt", b"new"), ("other", b"other")]);
    fs::write(dir.0.join("blocked"), b"keep").unwrap();
    let options = ExtractOptions {
        overwrite: false,
        ..unpack(&src, &dir.0)
    };
    let result = extract_archive(&options, TaskController::noop(), &mut |_| {}).unwrap();
    assert_eq!(
        (
            result.extracted_files,
            result.skipped_files,
            result.source_removable
        ),
        (1, 1, false)
    );
    assert_eq!(fs::read(dir.0.join("blocked")).unwrap(), b"keep");
}

#[test]
fn renamed_conflicting_directory_keeps_descendant_structure() {
    let dir = Work::new();
    let src = dir.0.join("test.zip");
    sample_zip(&src, &[("blocked/sub/a.txt", b"new")]);
    fs::write(dir.0.join("blocked"), b"keep").unwrap();
    let options = ExtractOptions {
        overwrite: false,
        auto_rename: true,
        ..unpack(&src, &dir.0)
    };
    let result = extract_archive(&options, TaskController::noop(), &mut |_| {}).unwrap();
    assert_eq!(result.extracted_files, 1);
    assert_eq!(
        fs::read(dir.0.join("blocked (2)/sub/a.txt")).unwrap(),
        b"new"
    );
    assert_eq!(fs::read(dir.0.join("blocked")).unwrap(), b"keep");
}

#[test]
fn selected_entry_missing_is_not_success() {
    let dir = Work::new();
    let src = dir.0.join("test.zip");
    sample_zip(&src, &[("one", b"data")]);
    let opts = ExtractOptions {
        selected_paths: Some(vec!["missing".into()]),
        ..unpack(&src, &dir.0)
    };
    assert!(matches!(
        extract_archive(&opts, TaskController::noop(), &mut |_| {}),
        Err(QPackError::NotFound(_))
    ));
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
}

#[test]
fn explicit_space_preflight_rejects_impossible_size() {
    let dir = Work::new();
    assert!(matches!(
        transaction::ensure_space(&dir.0, u64::MAX),
        Err(QPackError::InsufficientSpace(_))
    ));
}

#[test]
fn pause_then_cancel_unblocks_waiter() {
    let control = TaskController::new();
    control.pause();
    let (tx, rx) = std::sync::mpsc::channel();
    let child = control.clone();
    let worker = std::thread::spawn(move || {
        let mut cb = |snap: &super::task_control::ProgressSnapshot| {
            if snap.paused {
                tx.send(()).unwrap();
            }
        };
        ProgressTracker::new(child, &mut cb).checkpoint()
    });
    rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap();
    control.cancel();
    assert!(matches!(worker.join().unwrap(), Err(QPackError::Cancelled)));
}

#[test]
fn pause_then_resume_does_not_mark_cancelled() {
    let control = TaskController::new();
    control.pause();
    let child = control.clone();
    let worker = std::thread::spawn(move || child.check_state());
    control.resume();
    assert!(worker.join().unwrap().is_ok());
    assert!(!control.is_cancelled());
    assert!(!control.is_paused());
}

fn single_stream_roundtrip(suffix: &str, compressed: Vec<u8>) {
    let dir = Work::new();
    let path = dir.0.join(format!("text.txt.{suffix}"));
    fs::write(&path, compressed).unwrap();
    let result =
        extract_archive(&unpack(&path, &dir.0), TaskController::noop(), &mut |_| {}).unwrap();
    assert_eq!((result.extracted_files, result.total_bytes), (1, 5));
    assert_eq!(fs::read(dir.0.join("text.txt")).unwrap(), b"hello");
}
#[test]
fn single_gz_reports_uncompressed_size() {
    let mut w = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    w.write_all(b"hello").unwrap();
    single_stream_roundtrip("gz", w.finish().unwrap());
}
#[test]
fn single_bz2_reports_uncompressed_size() {
    let mut w = ::bzip2::write::BzEncoder::new(Vec::new(), ::bzip2::Compression::default());
    w.write_all(b"hello").unwrap();
    single_stream_roundtrip("bz2", w.finish().unwrap());
}
#[test]
fn single_xz_reports_uncompressed_size() {
    let mut w = xz2::write::XzEncoder::new(Vec::new(), 1);
    w.write_all(b"hello").unwrap();
    single_stream_roundtrip("xz", w.finish().unwrap());
}
#[test]
fn single_zstd_reports_uncompressed_size() {
    single_stream_roundtrip("zst", ::zstd::encode_all(&b"hello"[..], 1).unwrap());
}

#[test]
fn pause_enabled_only_during_native_engine_phase() {
    use super::task_control::TaskRegistry;
    let dir = Work::new();
    let input = dir.0.join("sample.txt");
    let output = dir.0.join("sample.zip");
    fs::write(&input, b"payload").unwrap();
    let opts = CompressOptions {
        verify: true,
        ..pack(&input, &output, CompressFormat::Zip)
    };
    let registry = TaskRegistry::default();
    let task = registry.register("stages");
    assert!(!registry.pause("stages"));
    let mut engine = false;
    let mut verify = false;
    let mut saving = false;
    let mut completed = 0;
    compress_files(&opts, task, &mut |p| {
        assert_eq!(registry.pause("stages"), p.can_pause);
        if p.can_pause {
            assert!(registry.resume("stages"));
            engine = true;
        }
        if p.current_file.starts_with("正在测试") {
            assert!(!p.can_pause);
            verify = true;
        }
        if p.current_file.starts_with("正在保存") {
            assert!(!p.can_pause);
            saving = true;
        }
        if p.done {
            assert!(output.exists());
            assert!(engine && verify && saving);
            completed += 1;
        }
    })
    .unwrap();
    assert_eq!(completed, 1);
}

#[test]
fn target_created_after_check_is_kept_on_rename() {
    let dir = Work::new();
    let src = dir.0.join("test.zip");
    let dst = dir.0.join("result.txt");
    sample_zip(&src, &[("result.txt", b"new")]);
    let opts = ExtractOptions {
        auto_rename: true,
        overwrite: false,
        ..unpack(&src, &dir.0)
    };
    assert!(!check_extract_conflict(&opts).unwrap().has_conflict);
    let result = extract_archive(&opts, TaskController::noop(), &mut |p| {
        if p.current_file.starts_with("正在保存") && !p.done {
            fs::write(&dst, b"arrived later").unwrap();
        }
    })
    .unwrap();
    assert_eq!(fs::read(dst).unwrap(), b"arrived later");
    assert_eq!(fs::read(dir.0.join("result (2).txt")).unwrap(), b"new");
    assert_eq!(result.conflicts.len(), 1);
    assert_eq!(result.written_paths.len(), 1);
    assert_eq!(result.primary_target, result.written_paths.first().cloned());
}

#[test]
fn empty_zip_does_not_authorize_source_removal() {
    let dir = Work::new();
    let src = dir.0.join("empty.zip");
    sample_zip(&src, &[]);
    let result =
        extract_archive(&unpack(&src, &dir.0), TaskController::noop(), &mut |_| {}).unwrap();
    assert_eq!(result.extracted_files, 0);
    assert!(!result.source_removable);
}

#[test]
fn encrypted_recheck_detects_existing_output() {
    let dir = Work::new();
    let input = dir.0.join("数据.txt");
    let archive = dir.0.join("数据.zip");
    fs::write(&input, b"new").unwrap();
    let options = CompressOptions {
        password: Some("中文密码".into()),
        ..pack(&input, &archive, CompressFormat::Zip)
    };
    compress_files(&options, TaskController::noop(), &mut |_| {}).unwrap();
    fs::write(&input, b"old").unwrap();
    let mut extraction = ExtractOptions {
        overwrite: false,
        password: Some("wrong".into()),
        ..unpack(&archive, &dir.0)
    };
    assert!(matches!(
        extract_archive(&extraction, TaskController::noop(), &mut |_| {}),
        Err(QPackError::InvalidPassword)
    ));
    extraction.password = options.password;
    assert!(check_extract_conflict(&extraction).unwrap().has_conflict);
    let result = extract_archive(&extraction, TaskController::noop(), &mut |_| {}).unwrap();
    assert_eq!((result.skipped_files, result.extracted_files), (1, 0));
    assert!(!result.source_removable);
    assert_eq!(fs::read(input).unwrap(), b"old");
}

#[test]
fn unencrypted_sevenz_crc_is_not_a_password_prompt() {
    for e in [
        sevenz_rust::Error::ChecksumVerificationFailed,
        sevenz_rust::Error::NextHeaderCrcMismatch,
    ] {
        assert_eq!(
            crate::archive::native::map_sevenz_error(e).code(),
            "corrupt"
        );
    }
}

#[cfg(windows)]
#[test]
fn commit_windows_deep_unicode_path_without_overwriting() {
    let work = Work::new();
    let zip = work.0.join("deep.zip");
    let out = work.0.join("目标");
    let mut names: Vec<_> = (0..18)
        .map(|i| format!("测试归档-{i:02}-abcdefghij"))
        .collect();
    names.push("中文 深层路径 📄.txt".into());
    let relative = names.join("/");
    sample_zip(&zip, &[(&relative, b"deep archive")]);
    let mut opts = unpack(&zip, &out);
    opts.overwrite = false;
    let child = names.iter().fold(out, |p, name| p.join(name));
    assert!(child.to_string_lossy().encode_utf16().count() > 350);
    let result = extract_archive(&opts, TaskController::noop(), &mut |_| {}).unwrap();
    assert_eq!(result.extracted_files, 1);
    assert_eq!(fs::read(&child).unwrap(), b"deep archive");
    fs::write(&child, b"keep").unwrap();
    let skipped = extract_archive(&opts, TaskController::noop(), &mut |_| {}).unwrap();
    assert_eq!(skipped.skipped_files, 1);
    assert_eq!(fs::read(&child).unwrap(), b"keep");
    opts.overwrite = true;
    extract_archive(&opts, TaskController::noop(), &mut |_| {}).unwrap();
    assert_eq!(fs::read(&child).unwrap(), b"deep archive");
    assert!(zip.is_file());
}
