use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("YAML serialization error: {0}")]
    Yaml(#[from] serde_yaml::Error),
    #[error("Invalid note id: {0}")]
    InvalidId(String),
    #[error("Note not found: {0}")]
    NotFound(String),
    #[error("便签名称无效：{0}")]
    InvalidTitle(String),
    #[error("已存在同名便签：{0}")]
    DuplicateTitle(String),
    #[error("剪贴板图片内容为空")]
    EmptyImage,
    #[error("图片体积不能超过 20 MB")]
    ImageTooLarge,
    #[error("不支持的图片格式：{0}")]
    UnsupportedImageFormat(String),
    #[error("无效的图片路径")]
    InvalidImagePath,
    #[error("图片路径超出当前数据目录范围")]
    ImagePathOutOfBounds,
    #[error("不支持的图片文件类型")]
    UnsupportedImageFileType,
}
