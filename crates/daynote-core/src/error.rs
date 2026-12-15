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
}
