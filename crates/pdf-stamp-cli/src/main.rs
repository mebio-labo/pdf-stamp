#![deny(unsafe_code)]

mod args;
#[allow(unsafe_code)]
mod library;
mod output;
mod password;
#[path = "../../settings_values.rs"]
mod settings_values;

use std::process::ExitCode;

use args::Action;
use clap::error::ErrorKind;
use library::Library;
use output::ClientError;

fn main() -> ExitCode {
    let code = match run() {
        Ok(code) => code,
        Err(error) => output::client_error(error),
    };
    code.into()
}

fn run() -> Result<u8, ClientError> {
    let action = match args::parse() {
        Ok(action) => action,
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::DisplayHelp | ErrorKind::DisplayVersion
            ) =>
        {
            return Ok(output::write_stdout(error.to_string().as_bytes()));
        }
        Err(error) => return Err(ClientError::InvalidArguments(error.to_string())),
    };
    match action {
        Action::Apply(mut apply) => {
            let (password, source) = password::read(
                apply.owner_password.take(),
                apply.owner_password_file.take(),
            )?;
            let request = apply.request(password)?;
            let library = Library::open()?;
            output::apply(library.process(&request), source)
        }
        Action::Fonts(options) => {
            let library = Library::open()?;
            output::fonts(library.fonts(), options)
        }
    }
}
