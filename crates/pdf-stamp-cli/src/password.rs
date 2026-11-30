#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::{env, fs};

use crate::output::ClientError;

pub(crate) const ENV_NAME: &str = "PDF_STAMP_OWNER_PASSWORD";

#[derive(Clone, Copy)]
pub(crate) enum Source {
    Argument,
    File,
    Environment,
}

impl Source {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Argument => "--owner-password",
            Self::File => "--owner-password-file",
            Self::Environment => ENV_NAME,
        }
    }
}

pub(crate) fn read(
    direct: Option<String>,
    file: Option<PathBuf>,
) -> Result<(String, Source), ClientError> {
    if let Some(password) = direct {
        return Ok((password, Source::Argument));
    }
    if let Some(path) = file {
        let mut password = fs::read_to_string(&path).map_err(|error| {
            ClientError::PasswordFileReadFailed(format!("{}\n{error}", path.display()))
        })?;
        if password.ends_with('\n') {
            password.pop();
            if password.ends_with('\r') {
                password.pop();
            }
        }
        return Ok((password, Source::File));
    }
    match env::var(ENV_NAME) {
        Ok(password) => Ok((password, Source::Environment)),
        Err(env::VarError::NotPresent) => Err(ClientError::PasswordNotSpecified),
        Err(env::VarError::NotUnicode(_)) => Err(ClientError::InvalidArguments(format!(
            "{ENV_NAME} を UTF-8 として読み取れません。"
        ))),
    }
}
