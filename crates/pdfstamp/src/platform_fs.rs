use std::io;
use std::path::PathBuf;

#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub(crate) use unix::*;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(crate) use windows::*;

#[cfg(test)]
pub(crate) mod test_support;

pub(crate) enum CommitError {
    Exists,
    #[cfg_attr(
        windows,
        allow(dead_code, reason = "Windows uses a single exclusive rename method")
    )]
    Unsupported(io::Error),
    Write(io::Error),
}

#[cfg(windows)]
pub(crate) fn redirected_user_font_directory() -> Option<PathBuf> {
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    let default = std::env::var_os("USERPROFILE")
        .map(|profile| PathBuf::from(profile).join("AppData").join("Local"));
    // fontdb already scans the usual location under USERPROFILE.
    (default.as_ref() != Some(&local))
        .then(|| local.join("Microsoft").join("Windows").join("Fonts"))
}

#[cfg(not(windows))]
pub(crate) fn redirected_user_font_directory() -> Option<PathBuf> {
    None
}
