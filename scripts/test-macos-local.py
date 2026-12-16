"""通过应用本身的命令行入口，在独立目录做往返测试，不更改用户偏好或文件关联。"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time
import zipfile


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def check(name, passed, **details):
    print(json.dumps(dict(name=name, passed=passed, **details), ensure_ascii=False), flush=True)
    if not passed:
        raise RuntimeError(name)


def invoke(flag, source, expected):
    before = time.monotonic()
    proc = subprocess.Popen([binary, flag, source], env=env, cwd=root)
    try:
        for _ in range(900):
            pid, status, usage = os.wait4(proc.pid, os.WNOHANG)
            if pid:
                proc.returncode = os.waitstatus_to_exitcode(status)
                break
            time.sleep(0.05)
        else:
            raise TimeoutError(f"{flag} 未在 45 秒内正常退出")
    finally:
        if proc.returncode is None:
            proc.terminate()
            proc.wait(timeout=5)
    check(flag + " " + source.name, proc.returncode == 0 and expected.is_file(),
          elapsed_ms=round((time.monotonic()-before)*1000),
          max_rss=usage.ru_maxrss, exit_code=proc.returncode)


def test(fmt):
    trial = root / fmt
    trial.mkdir()
    source = trial / "安装 说明 🔍.txt"
    source.write_text("QPack 多语言文件 雪 臺灣 日本語 한글 🔎\n"*6000)
    sha = digest(source)
    archive = source.with_suffix("." + fmt)
    invoke("--compress-"+fmt, source, archive)
    archive_sha = digest(archive)
    check(fmt+" 内置引擎测试", subprocess.run([engine, "t", "-y", "--", archive], stdout=subprocess.DEVNULL).returncode == 0)
    output = trial / source.stem / source.name
    invoke("--extract-subfolder", archive, output)
    check(fmt+" 压缩解压 SHA-256", digest(output) == sha == digest(source), sha256=sha)
    check(fmt+" 源包保留", digest(archive) == archive_sha)
    if args.baseline:
        return
    part_dir = trial / "parts"
    part_dir.mkdir()
    target = part_dir / ("分卷."+fmt)
    subprocess.run([engine, "a", "-t"+fmt, "-v64k", "-mx=0", "-y", "--", target, source],
                   stdout=subprocess.DEVNULL, check=True)
    part = Path(str(target)+".002")
    stored = {p: digest(p) for p in part_dir.iterdir()}
    invoke("--extract-here", part, part_dir/source.name)
    check(fmt+" 第二卷提取并保留全部原卷", digest(part_dir/source.name) == sha and all(digest(p) == h for p,h in stored.items()))


parser = argparse.ArgumentParser()
parser.add_argument("app", type=Path)
parser.add_argument("--cove", type=Path)
parser.add_argument("--baseline", action="store_true")
args=parser.parse_args()
binary = args.app.resolve() / "Contents/MacOS/qpack"
engine = args.app.resolve() / "Contents/Resources/binaries/7zz"
with tempfile.TemporaryDirectory(prefix="QPack-mac-cli-") as work:
    root = Path(work)
    env = dict(os.environ, HOME=work, QPACK_NO_SHELL_INTEGRATION="1")
    settings = root/"Library/Application Support/com.qpack.app/settings.json"
    settings.parent.mkdir(parents=True)
    settings.write_text(json.dumps(dict(closeToTray=False, openFolderAfterExtract=False,
        openFolderAfterCompress=False, autoCloseProgressWindow=True)))
    for fmt in ["zip", "7z"]:
        test(fmt)
    if args.cove:
        copy = root/"CovePanel.zip"
        shutil.copyfile(args.cove,copy)
        output = root/"CovePanel 2.2.74"
        invoke("--extract-smart",copy,output/"安装与试用说明.txt")
        check("中文说明",len((output/"安装与试用说明.txt").read_bytes())==1976)
        sums = (output/"SHA256SUMS.txt").read_text().strip().splitlines()
        check("两项校验清单",len(sums)==2)
        for row in sums:
            sha,name=row.split(maxsplit=1)
            f = output/name.lstrip("*")
            check("校验 "+f.name,digest(f)==sha.lower(),sha256=sha)
        with zipfile.ZipFile(next(output.glob("*.zip"))) as child:
            check("内层 ZIP 46 条目及 CRC",len(child.infolist())==46 and child.testzip() is None)
        check("原文件与工作副本 SHA-256 一致",digest(copy)==digest(args.cove))
    check("临时目录无残留",not any(root.rglob(".qpack-job-*")))
