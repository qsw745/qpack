//! 卸载器与启动时的注册共用同一组文件类型。不修改系统 UserChoice 或 MSIX 的注册。
pub(crate) mod update_cache;
use super::{
    current_exe_str, is_microsoft_store_build, notify_shell_assoc_changed,
    resolve_windows_file_icon, QResult, WINDOWS_FORMATS,
};
use std::io;
use tauri::utils::{config::BundleType, platform::bundle_type};
use winreg::{
    enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_NONE},
    RegKey, RegValue,
};

fn is_msi() -> bool {
    matches!(bundle_type(), Some(BundleType::Msi))
}

pub(super) fn menu_id() -> &'static str {
    if is_msi() {
        "QPackMsiMenu"
    } else {
        "QPackNsisMenu"
    }
}

fn prog_id(legacy: &str) -> String {
    legacy.replacen(
        "QPack.",
        if is_msi() { "QPackMsi." } else { "QPackNsis." },
        1,
    )
}

fn classes() -> io::Result<RegKey> {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(r"Software\Classes", KEY_READ | KEY_WRITE)
}

fn matches_value(key: &RegKey, name: &str, expected: &str) -> bool {
    key.get_value::<String, _>(name)
        .is_ok_and(|s| s.eq_ignore_ascii_case(expected))
}

fn owned(root: &RegKey, id: &str, exe: &str) -> bool {
    root.open_subkey(format!(r"{id}\shell\open\command"))
        .is_ok_and(|cmd| matches_value(&cmd, "", &format!(r#""{exe}" "%1""#)))
}

pub(super) fn registered() -> bool {
    let (Ok(root), Ok(exe)) = (classes(), current_exe_str()) else {
        return false;
    };
    WINDOWS_FORMATS
        .iter()
        .all(|(old, ..)| owned(&root, &prog_id(old), &exe))
}

fn prune(parent: &RegKey, name: &str) -> io::Result<()> {
    let info = parent.open_subkey(name)?.query_info()?;
    if info.sub_keys == 0 && info.values == 0 {
        parent.delete_subkey(name)?;
    }
    Ok(())
}

fn remove_value(key: &RegKey, name: &str) -> io::Result<()> {
    match key.delete_value(name) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

// 旧 NSIS 在升级时会把原备份覆盖成 QPack 本身。仅恢复有效的第三方值。
fn remove_association(
    root: &RegKey,
    id: &str,
    exts: &[&str],
    exe: &str,
    legacy: bool,
) -> io::Result<()> {
    let ours = owned(root, id, exe);
    let backup = format!("{id}_backup");
    // 旧卸载器可能已经删除了 ProgID，但保留了扩展名和 *_backup。
    let orphan = legacy
        && root
            .open_subkey(id)
            .is_err_and(|e| e.kind() == io::ErrorKind::NotFound);
    if !ours && !orphan {
        return Ok(());
    }
    for ext in exts {
        let name = format!(".{ext}");
        let Ok(key) = root.open_subkey_with_flags(&name, KEY_READ | KEY_WRITE) else {
            continue;
        };
        let previous = key.get_value::<String, _>(&backup).ok();
        if !ours && previous.is_none() {
            continue;
        }
        if matches_value(&key, "", id) {
            match previous.as_deref() {
                Some(v) if !v.is_empty() && !v.eq_ignore_ascii_case(id) => key.set_value("", &v)?,
                _ => remove_value(&key, "")?,
            }
        }
        if legacy {
            remove_value(&key, &backup)?;
        }
        if let Ok(list) = key.open_subkey_with_flags("OpenWithProgids", KEY_READ | KEY_WRITE) {
            remove_value(&list, id)?;
            prune(&key, "OpenWithProgids")?;
        }
        prune(root, &name)?;
    }
    if ours {
        root.delete_subkey_all(id)?;
    }
    Ok(())
}

pub(super) fn register(exe: &str) -> QResult<()> {
    let root = classes()?;
    for &(old, desc, icon, exts) in WINDOWS_FORMATS {
        let id = prog_id(old);
        remove_association(&root, old, exts, exe, true)?;
        let key = root.create_subkey(&id)?.0;
        key.set_value("", &desc)?;
        key.create_subkey("DefaultIcon")?
            .0
            .set_value("", &resolve_windows_file_icon(exe, icon))?;
        let open = key.create_subkey(r"shell\open")?.0;
        open.set_value("", &"使用 QPack 打开")?;
        open.create_subkey("command")?
            .0
            .set_value("", &format!(r#""{exe}" "%1""#))?;
        for ext in exts {
            let ext_key = root.create_subkey(format!(".{ext}"))?.0;
            // 已有默认值始终保留，包括安装后用户重新指定的其他软件。
            if ext_key
                .get_raw_value("")
                .is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
            {
                ext_key.set_value("", &id)?;
            }
            ext_key.create_subkey("OpenWithProgids")?.0.set_raw_value(
                &id,
                &RegValue {
                    bytes: Default::default(),
                    vtype: REG_NONE,
                },
            )?;
        }
    }
    notify_shell_assoc_changed();
    Ok(())
}

fn remove_menu(root: &RegKey, path: &str, exe: &str) -> io::Result<()> {
    let Ok(menu) = root.open_subkey(path) else {
        return Ok(());
    };
    let prefix = format!("\"{exe}\" ").to_lowercase();
    let owned_command = |key: &RegKey| {
        key.open_subkey("command")
            .and_then(|k| k.get_value::<String, _>(""))
            .is_ok_and(|cmd| cmd.to_lowercase().starts_with(&prefix))
    };
    if let Ok(shell) = menu.open_subkey("shell") {
        if !matches_value(&menu, "Icon", &format!("\"{exe}\",0")) {
            return Ok(());
        }
        for name in shell.enum_keys() {
            if !owned_command(&shell.open_subkey(name?)?) {
                return Ok(());
            }
        }
    } else if !owned_command(&menu) {
        return Ok(());
    }
    root.delete_subkey_all(path)
}

pub(super) fn remove_menus(exe: &str) -> QResult<()> {
    let root = classes()?;
    for kind in ["*", "Directory"] {
        for id in [menu_id(), "QPackMenu", "QPackCompress", "QPackExtract"] {
            remove_menu(&root, &format!(r"{kind}\shell\{id}"), exe)?;
        }
    }
    Ok(())
}

// 仅由正式离线安装器调用。在 WebView、托盘和后台注册线程启动前退出。
pub fn installer_action() -> Option<QResult<()>> {
    let mut args = std::env::args_os().skip(1);
    let arg = args.next()?;
    let source = args.next();
    if args.next().is_some()
        || is_microsoft_store_build()
        || !matches!(bundle_type(), Some(BundleType::Nsis | BundleType::Msi))
    {
        return None;
    }
    match arg.to_str()? {
        "--register-offline-files" => Some(current_exe_str().and_then(|exe| {
            register(&exe)?;
            if let Some(source) = source {
                update_cache::remember(std::path::Path::new(&source));
            }
            Ok(())
        })),
        "--unregister-offline-shell" if source.is_none() => Some(unregister()),
        _ => None,
    }
}

fn unregister() -> QResult<()> {
    let exe = current_exe_str()?;
    let root = classes()?;
    remove_menus(&exe)?;
    for &(old, _, _, exts) in WINDOWS_FORMATS {
        remove_association(&root, &prog_id(old), exts, &exe, false)?;
        remove_association(&root, old, exts, &exe, true)?;
    }
    notify_shell_assoc_changed();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = r"C:\QPack\qpack.exe";
    const STORE: &str = r"C:\Program Files\WindowsApps\QPack\qpack.exe";
    const OPEN: &str = r"QPack.zip\shell\open\command";

    // 每例使用独立子树，不读写真实的 Classes。
    fn fixture(test: impl FnOnce(&RegKey) -> io::Result<()>) -> io::Result<()> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let path = format!(r"Software\QPackTest-{}", uuid::Uuid::new_v4());
        let (root, _) = hkcu.create_subkey(&path)?;
        let result = test(&root);
        hkcu.delete_subkey_all(&path)?;
        result
    }

    #[test]
    fn legacy_upgrade_restores_previous_handler_only_if_still_owned() -> io::Result<()> {
        fixture(|root| {
            root.create_subkey(OPEN)?
                .0
                .set_value("", &format!(r#""{EXE}" "%1""#))?;
            for (ext, default) in [(".zip", "QPack.zip"), (".jar", "NewChoice")] {
                let key = root.create_subkey(ext)?.0;
                key.set_value("", &default)?;
                key.set_value("QPack.zip_backup", &"CompressedFolder")?;
            }
            let list = root.create_subkey(r".zip\OpenWithProgids")?.0;
            list.set_value("QPack.zip", &"")?;
            list.set_value("AppXOther", &"")?;
            remove_association(root, "QPack.zip", &["zip", "jar"], EXE, true)?;
            assert!(matches_value(
                &root.open_subkey(".zip")?,
                "",
                "CompressedFolder"
            ));
            assert!(matches_value(&root.open_subkey(".jar")?, "", "NewChoice"));
            assert!(root.open_subkey("QPack.zip").is_err());
            assert!(list.get_raw_value("QPack.zip").is_err());
            assert!(list.get_raw_value("AppXOther").is_ok());
            Ok(())
        })
    }

    #[test]
    fn stale_self_backup_cannot_restore_a_deleted_class() -> io::Result<()> {
        fixture(|root| {
            let key = root.create_subkey(".zip")?.0;
            key.set_value("", &"QPack.zip")?;
            key.set_value("QPack.zip_backup", &"QPack.zip")?;
            key.set_value("Other", &"preserved")?;
            remove_association(root, "QPack.zip", &["zip"], EXE, true)?;
            assert!(key.get_raw_value("").is_err());
            assert!(key.get_raw_value("QPack.zip_backup").is_err());
            assert!(matches_value(&key, "Other", "preserved"));
            Ok(())
        })
    }

    #[test]
    fn store_and_other_installations_keep_their_keys() -> io::Result<()> {
        fixture(|root| {
            let cmd = root.create_subkey(OPEN)?.0;
            let menu = root.create_subkey(r"QPackMenu\shell\open\command")?.0;
            for exe in [STORE, r"C:\QPack\qpack.exe.other"] {
                let command = format!(r#""{exe}" "%1""#);
                cmd.set_value("", &command)?;
                menu.set_value("", &command)?;
                root.open_subkey_with_flags("QPackMenu", KEY_WRITE)?
                    .set_value("Icon", &format!(r#""{EXE}",0"#))?;
                remove_menu(root, "QPackMenu", EXE)?;
                remove_association(root, "QPack.zip", &["zip"], EXE, true)?;
                assert!(matches_value(&cmd, "", &command));
                assert!(matches_value(&menu, "", &command));
            }
            Ok(())
        })
    }
}
