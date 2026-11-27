#![forbid(unsafe_code)]

use std::path::PathBuf;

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
