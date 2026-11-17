//! Where Serux keeps its data: `<SERUX_HOME>` (DESIGN.md 4.13).

use std::ffi::OsString;
use std::path::PathBuf;

use crate::StoreError;

/// Pure form of the lookup, so tests do not touch the process environment.
/// `serux_home` is the `SERUX_HOME` value, `user_home` the user's home directory.
pub fn resolve_home(
    serux_home: Option<OsString>,
    user_home: Option<OsString>,
) -> Result<PathBuf, StoreError> {
    // An empty value is treated as unset: `SERUX_HOME=` in a shell is a mistake,
    // not a request for the current directory.
    let non_empty = |v: Option<OsString>| v.filter(|s| !s.is_empty());
    if let Some(dir) = non_empty(serux_home) {
        return Ok(PathBuf::from(dir));
    }
    match non_empty(user_home) {
        Some(home) => Ok(PathBuf::from(home).join(".serux")),
        None => Err(StoreError::HomeUnavailable),
    }
}

/// `<SERUX_HOME>` for this process: `SERUX_HOME`, else `<user home>/.serux`.
pub fn serux_home() -> Result<PathBuf, StoreError> {
    // `USERPROFILE` on Windows, `HOME` elsewhere. No extra crate needed.
    let user_home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"));
    resolve_home(std::env::var_os("SERUX_HOME"), user_home)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(s: &str) -> Option<OsString> {
        Some(OsString::from(s))
    }

    #[test]
    fn serux_home_overrides_the_default() {
        let got = resolve_home(os("/data/serux"), os("/home/fae")).unwrap();

        assert_eq!(got, PathBuf::from("/data/serux"));
    }

    #[test]
    fn default_is_dot_serux_under_the_user_home() {
        let got = resolve_home(None, os("/home/fae")).unwrap();

        assert_eq!(got, PathBuf::from("/home/fae").join(".serux"));
    }

    #[test]
    fn an_empty_override_counts_as_unset() {
        let got = resolve_home(os(""), os("/home/fae")).unwrap();

        assert_eq!(got, PathBuf::from("/home/fae").join(".serux"));
    }

    #[test]
    fn fails_when_nothing_is_available() {
        assert!(matches!(
            resolve_home(None, None),
            Err(StoreError::HomeUnavailable)
        ));
        assert!(matches!(
            resolve_home(os(""), os("")),
            Err(StoreError::HomeUnavailable)
        ));
    }
}
