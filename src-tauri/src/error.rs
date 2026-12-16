use serde::Serialize;
use thiserror::Error;

/// QPack 统一错误类型
#[derive(Debug, Error)]
pub enum QPackError {
    #[error("文件或目录不存在: {0}")]
    NotFound(String),

    #[error("不支持的压缩包格式: {0}")]
    UnsupportedFormat(String),

    #[error("密码错误或压缩包已加密，请输入正确密码")]
    InvalidPassword,

    #[error("检测到不安全的压缩包路径（路径穿越）: {0}")]
    UnsafePath(String),

    #[error("此格式需要内置或系统安装 7zz 引擎支持: {0}")]
    EngineUnavailable(String),

    #[error("压缩/解压处理失败: {0}")]
    ArchiveError(String),

    #[error("文件超过 {0} MB，无法在窗口内预览")]
    PreviewTooLarge(u64),

    #[error("文件冲突，{0}")]
    Conflict(String),
    #[error("磁盘可用空间不足，{0}")]
    InsufficientSpace(String),
    #[error("缺少分卷，请将「{0}」放在同一文件夹")]
    MissingVolume(String),
    #[error("压缩包损坏或不完整，{0}")]
    Corrupt(String),

    #[error("操作已取消")]
    Cancelled,

    #[error("I/O 错误: {0}")]
    Io(#[source] std::io::Error),
}

impl From<std::io::Error> for QPackError {
    fn from(e: std::io::Error) -> Self {
        use std::io::ErrorKind;
        match e.kind() {
            ErrorKind::UnexpectedEof => {
                Self::Corrupt("数据提前结束，请检查文件是否已下载完整".into())
            }
            ErrorKind::InvalidData if e.to_string().to_ascii_lowercase().contains("checksum") => {
                Self::Corrupt("文件校验值不匹配".into())
            }
            ErrorKind::InvalidData => Self::Corrupt("无法解码文件内容".into()),
            _ => Self::Io(e),
        }
    }
}

impl Serialize for QPackError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let (code, message) = match self {
            Self::Io(e) if e.kind() == std::io::ErrorKind::PermissionDenied => (
                "permission_denied",
                "没有读写权限，请检查文件权限或选择其他目录".to_owned(),
            ),
            Self::Io(e) if e.kind() == std::io::ErrorKind::StorageFull => (
                "insufficient_space",
                "磁盘可用空间不足，请更换保存位置".to_owned(),
            ),
            _ => (self.code(), self.to_string()),
        };
        serde_json::json!({ "code": code, "message": message }).serialize(serializer)
    }
}

pub type QResult<T> = Result<T, QPackError>;

impl QPackError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidPassword => "password_required",
            Self::NotFound(_) => "not_found",
            Self::UnsupportedFormat(_) => "unsupported",
            Self::EngineUnavailable(_) => "engine_unavailable",
            Self::UnsafePath(_) => "unsafe_path",
            Self::PreviewTooLarge(_) => "preview_too_large",
            Self::Conflict(_) => "conflict",
            Self::InsufficientSpace(_) => "insufficient_space",
            Self::MissingVolume(_) => "missing_volume",
            Self::Cancelled => "cancelled",
            Self::Corrupt(_) => "corrupt",
            Self::ArchiveError(_) => "archive",
            Self::Io(_) => "io",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Error, ErrorKind};

    #[test]
    fn damaged_stream_uses_chinese_corruption_message() {
        for kind in [ErrorKind::InvalidData, ErrorKind::UnexpectedEof] {
            let e = QPackError::from(Error::new(kind, "Invalid checksum"));
            assert_eq!(e.code(), "corrupt");
            assert!(e.to_string().contains("损坏"));
        }
    }

    #[test]
    fn preserves_permission_and_disk_error_codes() {
        for (kind, code) in [
            (ErrorKind::PermissionDenied, "permission_denied"),
            (ErrorKind::StorageFull, "insufficient_space"),
        ] {
            let e = QPackError::from(Error::from(kind));
            assert_eq!(serde_json::to_value(&e).unwrap()["code"], code);
        }
    }
}
