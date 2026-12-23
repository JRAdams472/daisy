use std::error::Error;
use std::fmt::{Display, Formatter};

#[derive(Clone, Debug, PartialEq)]
pub enum KernelError {
    Parse { message: String, position: usize },
    UnknownParameter { name: String },
    UnknownPoint { name: String },
    UnknownEntity { name: String },
    UnknownLayer { id: String },
    Cycle { chain: Vec<String> },
    Evaluation { message: String },
    Validation { message: String },
}

impl KernelError {
    pub fn parse(message: impl Into<String>, position: usize) -> Self {
        Self::Parse {
            message: message.into(),
            position,
        }
    }

    pub fn evaluation(message: impl Into<String>) -> Self {
        Self::Evaluation {
            message: message.into(),
        }
    }

    pub fn validation(message: impl Into<String>) -> Self {
        Self::Validation {
            message: message.into(),
        }
    }
}

impl Display for KernelError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Parse { message, position } => write!(f, "{message} at position {position}"),
            Self::UnknownParameter { name } => write!(f, "Unknown parameter: \"{name}\""),
            Self::UnknownPoint { name } => write!(f, "Unknown point: \"{name}\""),
            Self::UnknownEntity { name } => write!(f, "Unknown segment or curve: \"{name}\""),
            Self::UnknownLayer { id } => write!(f, "Unknown layer: \"{id}\""),
            Self::Cycle { chain } => write!(f, "Dependency cycle: {}", chain.join(" -> ")),
            Self::Evaluation { message } | Self::Validation { message } => f.write_str(message),
        }
    }
}

impl Error for KernelError {}

pub type KernelResult<T> = Result<T, KernelError>;
