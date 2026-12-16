//! 7-Zip 编号 ZIP 是同一字节流的分片。提供随机访问，不复制整包，
//! 任意时刻最多打开一卷，目录、预览、测试和解压复用相同的 UTF-8 密码处理。
use super::{part, resolve, Group};
use crate::error::QResult;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

struct Part {
    end: u64,
    path: PathBuf,
}

pub(crate) struct ZipReader {
    file: File,
    parts: Vec<Part>,
    index: usize,
    position: u64,
    needs_seek: bool,
}

pub(crate) fn numbered_zip(path: &Path) -> bool {
    matches!(path.file_name().and_then(|n| n.to_str()).and_then(part),
        Some((Group::Numbered,base,_,_)) if crate::models::ArchiveFormat::from_path(Path::new(base)) == crate::models::ArchiveFormat::Zip)
}

impl ZipReader {
    pub(crate) fn open(path: &Path) -> QResult<Self> {
        let mut parts = Vec::new();
        let mut end = 0u64;
        if numbered_zip(path) {
            for name in resolve(path)?.paths {
                let path = PathBuf::from(name);
                end = end
                    .checked_add(path.metadata()?.len())
                    .ok_or_else(|| io::Error::other("分卷长度溢出"))?;
                parts.push(Part { path, end });
            }
        }
        let file = File::open(parts.first().map(|p| p.path.as_path()).unwrap_or(path))?;
        Ok(Self {
            file,
            parts,
            index: 0,
            position: 0,
            needs_seek: false,
        })
    }
}

impl Read for ZipReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.parts.is_empty() {
            return self.file.read(buf);
        }
        if buf.is_empty() {
            return Ok(0);
        }
        let index = self.parts.partition_point(|p| p.end <= self.position);
        let Some(part) = self.parts.get(index) else {
            return Ok(0);
        };
        if self.index != index {
            self.file = File::open(&part.path)?;
            self.index = index;
            self.needs_seek = true;
        }
        if self.needs_seek {
            let start = if index == 0 {
                0
            } else {
                self.parts[index - 1].end
            };
            self.file.seek(SeekFrom::Start(self.position - start))?;
            self.needs_seek = false;
        }
        let max = (part.end - self.position).min(buf.len() as u64) as usize;
        let n = self.file.read(&mut buf[..max])?;
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                part.path.display().to_string(),
            ));
        }
        self.position += n as u64;
        Ok(n)
    }
}
impl Seek for ZipReader {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let Some(last) = self.parts.last() else {
            return self.file.seek(to);
        };
        let pos = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(offset) => last.end.checked_add_signed(offset),
            SeekFrom::Current(offset) => self.position.checked_add_signed(offset),
        }
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "分卷偏移无效"))?;
        self.needs_seek |= pos != self.position;
        self.position = pos;
        Ok(pos)
    }
}
