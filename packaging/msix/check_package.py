"""Validate QPack's local Windows packages and compare all architecture-dependent files."""

import argparse
import hashlib
import json
from pathlib import Path
import plistlib
import struct
import xml.etree.ElementTree as ET
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[2]
TAURI = ROOT / "src-tauri"
ARCHITECTURES = {"arm64": ("aarch64", 0xAA64), "x64": ("x86_64", 0x8664)}


def verify(ok, label):
    if not ok:
        raise ValueError(label)
    print(f"PASS {label}")


def associations(tree):
    return [node.text.removeprefix(".") for node in tree.findall(".//{*}FileType")]


def machine(data):
    if data[:2] != b"MZ":
        return 0
    offset = struct.unpack_from("<I", data, 60)[0]
    if data[offset:offset + 4] != b"PE\0\0":
        return 0
    return struct.unpack_from("<H", data, offset + 4)[0]


def check_sources():
    config = json.loads((TAURI / "tauri.conf.json").read_text(encoding="utf8"))
    mac = plistlib.loads((TAURI / "Info.plist").read_bytes())
    types = [ext for group in config["bundle"]["fileAssociations"] for ext in group["ext"]]
    desktop = [ext for group in mac["CFBundleDocumentTypes"] for ext in group["CFBundleTypeExtensions"]]
    msix = associations(ET.parse(ROOT / "packaging/msix/AppxManifest.xml"))
    verify(len(types) == len(set(types)) and "001" not in types, "仅关联明确的归档扩展名")
    verify(sorted(types) == sorted(desktop) == sorted(msix), f"跨平台 {len(types)} 项文件关联一致")
    windows = json.loads((TAURI / "tauri.windows.conf.json").read_text())["bundle"]["resources"]
    arm = json.loads((TAURI / "tauri.windows.arm64.conf.json").read_text())["bundle"]["resources"]
    for arch, (_, expected) in ARCHITECTURES.items():
        sources = windows if arch == "x64" else {**windows, **arm}
        for name in ["7z.exe", "7z.dll"]:
            src = f"binaries/windows/{arch}/{name}"
            keys = [k for k, v in sources.items() if v == f"binaries/{name}"]
            verify(keys == [src] and machine((TAURI / src).read_bytes()) == expected,
                   f"{arch} Tauri 引擎路径与架构 {name}")
    return config["version"], types


def check_msix(directory, arch, version, types):
    cpu, expected = ARCHITECTURES[arch]
    filename = directory / f"QPack_{version}_{arch}.msix"
    target = Path("target") / f"{cpu}-pc-windows-msvc" / "release"
    with ZipFile(filename) as z:
        verify(z.testzip() is None, f"{arch} MSIX 文件完整性")
        root = ET.fromstring(z.read("AppxManifest.xml"))
        identity = root.find("{*}Identity")
        verify(identity.get("ProcessorArchitecture") == arch and
               identity.get("Name") == "qsw745.QPack" and identity.get("Version") == version + ".0",
               f"{arch} 包身份、版本和架构")
        classes = root.findall(".//{*}Class")
        items = root.findall(".//{*}ItemType")
        verify(len(classes) == 1 and classes[0].get("Path") == "qpack_shell_ext.dll"
               and [item.get("Type") for item in items] == ["*", "Directory"]
               and all(len(item) == 1 and item[0].get("Clsid") == classes[0].get("Id") for item in items),
               f"{arch} 右键菜单单入口和 COM 类标识")
        verify(sorted(associations(root)) == sorted(types), f"{arch} 包内关联格式一致")
        for key, source in {
            "qpack.exe": TAURI / target / "qpack.exe",
            "qpack_shell_ext.dll": TAURI / "win-shell-ext" / target / "qpack_shell_ext.dll",
            "binaries/7z.exe": TAURI / "binaries/windows" / arch / "7z.exe",
            "binaries/7z.dll": TAURI / "binaries/windows" / arch / "7z.dll",
        }.items():
            data = z.read(key)
            verify(machine(data) == expected and data == source.read_bytes(),
                   f"{arch} {key} PE 架构和文件内容")
        license_dir = TAURI / "binaries/licenses"
        notices = [f for f in license_dir.rglob("*") if f.is_file() and f.name != ".DS_Store"]
        verify({"7-Zip.txt", "7-Zip-Sources.txt", "pdfjs/LICENSE"}.issubset(
               {p.relative_to(license_dir).as_posix() for p in notices}) and
               all(z.read("licenses/" + p.relative_to(license_dir).as_posix()) == p.read_bytes()
                   for p in notices), f"{arch} 第三方许可证 {len(notices)} 项")
        verify({"icons/file-types/file-zip.ico", "Assets/StoreLogo.png"} <= set(z.namelist()),
               f"{arch} 包图标")
        verify("AppxSignature.p7x" not in z.namelist(), f"{arch} 本地未签名测试包")
    print(f"SHA256 {hashlib.sha256(filename.read_bytes()).hexdigest()}  {filename.name}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--packages", type=Path, help="同时核验此目录下的 ARM64 与 x64 MSIX")
    args = parser.parse_args()
    product_version, expected_types = check_sources()
    if args.packages:
        for architecture in ARCHITECTURES:
            check_msix(args.packages, architecture, product_version, expected_types)
