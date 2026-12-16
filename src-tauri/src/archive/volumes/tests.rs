use super::*;
use crate::archive::{self, task_control::TaskController};
use crate::models::{ExtractMode, ExtractOptions};
use sha2::{Digest, Sha256};
use tempfile::tempdir;

macro_rules! volume_case{
    ($id:ident,$member:expr,$first:expr,$($name:expr),+)=>{
        #[test]
        fn $id(){
            let d=tempdir().unwrap();
            let names=[$($name),+];
            for name in names {fs::write(d.path().join(name),b"x").unwrap();}
            let info=resolve(&d.path().join($member)).unwrap();
            assert_eq!(Path::new(&info.first_path),d.path().join($first));
            assert_eq!(info.multipart,names.len()>1);
            assert_eq!(info.total_bytes,names.len() as u64);
            assert_eq!(info.paths.len(),names.len());
        }
    };
}
volume_case!(
    numbered_zip,
    "数据.zip.002",
    "数据.zip.001",
    "数据.zip.001",
    "数据.zip.002"
);
volume_case!(
    numbered_sevenz,
    "a.7Z.003",
    "a.7Z.001",
    "a.7Z.003",
    "a.7Z.001",
    "a.7Z.002"
);
volume_case!(
    rar_parts,
    "图.part02.rar",
    "图.part01.rar",
    "图.part01.rar",
    "图.part02.rar"
);
volume_case!(rar_classic, "a.r01", "a.rar", "a.rar", "a.r00", "a.r01");
volume_case!(rar_first, "a.rar", "a.rar", "a.rar", "a.r00");
volume_case!(zip_classic, "a.z02", "a.zip", "a.z01", "a.z02", "a.zip");
volume_case!(zip_first, "a.zip", "a.zip", "a.z01", "a.zip");
volume_case!(single_zip, "a.zip", "a.zip", "a.zip");
volume_case!(single_rar, "a.rar", "a.rar", "a.rar");
volume_case!(single_7z, "a.7z", "a.7z", "a.7z");
volume_case!(single_tar, "a.tar.gz", "a.tar.gz", "a.tar.gz");
volume_case!(
    case_insensitive,
    "A.PART2.RAR",
    "A.PART1.RAR",
    "A.PART1.RAR",
    "A.PART2.RAR"
);

macro_rules! gap {
    ($id:ident,$member:expr,$missing:expr,$($name:expr),+)=>{
        #[test]
        fn $id(){
            let d=tempdir().unwrap();
            for name in [$($name),+]{fs::write(d.path().join(name),b"x").unwrap();}
            assert!(matches!(resolve(&d.path().join($member)),Err(QPackError::MissingVolume(s)) if s==$missing));
        }
    }
}
gap!(missing_first, "a.zip.002", "a.zip.001", "a.zip.002");
gap!(
    missing_middle,
    "b.7z.001",
    "b.7z.002",
    "b.7z.001",
    "b.7z.003"
);
gap!(zip_without_first, "a.zip", "a.z01", "a.zip", "a.z02");
gap!(rar_without_first, "a.rar", "a.r00", "a.rar", "a.r01");
gap!(missing_z01, "a.z02", "a.z01", "a.zip", "a.z02");
gap!(missing_tail, "a.z01", "a.zip", "a.z01");
gap!(missing_rar, "a.r00", "a.rar", "a.r00");
gap!(
    missing_part,
    "a.part03.rar",
    "a.part02.rar",
    "a.part01.rar",
    "a.part03.rar"
);

#[test]
fn ordinary_numeric_extension() {
    assert!(!supported(Path::new("report.001")));
}
#[test]
fn preserve_title() {
    for s in [
        "试用说明.zip.001",
        "试用说明.part001.rar",
        "试用说明.7z.002",
    ] {
        assert_eq!(ArchiveFormat::strip_archive_extension(s), "试用说明");
    }
}

fn roundtrip(format: CompressFormat, ext: &str, password: Option<&str>) {
    let d = tempdir().unwrap();
    let src = d.path().join("说明.txt");
    let mut seed = 3759u32;
    let bytes: Vec<u8> = (0..182395)
        .map(|_| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 24) as u8
        })
        .collect();
    fs::write(&src, &bytes).unwrap();
    let archive = d.path().join(format!("压缩文件.{ext}"));
    let result = archive::compress_files(
        &CompressOptions {
            input_paths: vec![src.display().to_string()],
            output_path: archive.display().to_string(),
            format,
            level: 1,
            password: password.map(str::to_owned),
            volume_size: Some(65536),
            verify: true,
            ..Default::default()
        },
        TaskController::noop(),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(result.output_paths.len(), 3);
    assert!(!archive.exists());
    let member = Path::new(&result.output_paths[1]);
    let info = archive::inspect_archive(member, None, password).unwrap();
    assert_eq!(info.file_count, 1);
    assert_eq!(info.entries[0].path, "说明.txt");
    let preview = archive::preview::read_entry(member, "说明.txt", 0, "UTF-8", password).unwrap();
    assert_eq!(Sha256::digest(preview), Sha256::digest(&bytes));
    let dest = d.path().join("restore");
    let r = archive::extract_archive(
        &ExtractOptions {
            archive_path: member.display().to_string(),
            dest_dir: dest.display().to_string(),
            overwrite: false,
            password: password.map(str::to_owned),
            extract_mode: Some(ExtractMode::Here),
            ..Default::default()
        },
        TaskController::noop(),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(r.total_bytes, bytes.len() as u64);
    assert!(!r.source_removable);
    fs::remove_file(&result.output_paths[2]).unwrap();
    let err = archive::inspect_archive(member, None, password)
        .unwrap_err()
        .to_string();
    assert!(err.contains(".003"), "{err}");
    assert_eq!(
        Sha256::digest(fs::read(dest.join("说明.txt")).unwrap()),
        Sha256::digest(&bytes)
    );
}
#[test]
fn split_zip() {
    roundtrip(CompressFormat::Zip, "zip", None);
}
#[test]
fn split_7z() {
    roundtrip(CompressFormat::SevenZ, "7z", None);
}
#[test]
fn split_aes_zip() {
    roundtrip(CompressFormat::Zip, "zip", Some("输入测试"));
}
#[test]
fn split_aes_7z() {
    roundtrip(CompressFormat::SevenZ, "7z", Some("输入测试"));
}
#[test]
fn reject_wrong_data() {
    let d = tempdir().unwrap();
    let p = d.path().join("损坏.zip");
    fs::write(&p, b"not a zip").unwrap();
    let mut cb = |_: &archive::task_control::ProgressSnapshot| {};
    let mut tracker = ProgressTracker::new(TaskController::noop(), &mut cb);
    assert!(matches!(
        archive::verify::check(&p, None, &mut tracker),
        Err(QPackError::Corrupt(_))
    ));
}
