//! Whether the active GitHub CLI account has starred HyprCode, and starring it.
use std::path::PathBuf;

fn star_endpoint() -> Option<String> {
    crate::links::REPOSITORY.map(|name| format!("/user/starred/{name}"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StarStatus {
    Starred,
    NotStarred,
    /// `gh` is missing, signed out or offline; the prompt stays out of the way.
    Unavailable,
}

/// Blocks on `gh`; call from a background task.
pub fn status() -> StarStatus {
    let Some(endpoint) = star_endpoint() else {
        return StarStatus::Unavailable;
    };
    status_from_result(crate::inbox::run_gh(
        &root(),
        &["api", "--silent", &endpoint],
        true,
    ))
}

/// Blocks on `gh`; call from a background task.
pub fn star() -> Result<(), String> {
    let endpoint = star_endpoint().ok_or("HyprCode has no public repository yet")?;
    crate::inbox::run_gh(
        &root(),
        &["api", "--silent", "--method", "PUT", &endpoint],
        true,
    )
    .map(|_| ())
}

fn root() -> PathBuf {
    crate::scm::shell::dirs_home()
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

fn status_from_result(result: Result<String, String>) -> StarStatus {
    match result {
        Ok(_) => StarStatus::Starred,
        Err(error) if error.contains("HTTP 404") => StarStatus::NotStarred,
        Err(_) => StarStatus::Unavailable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_a_missing_star_from_an_unavailable_check() {
        assert_eq!(status_from_result(Ok(String::new())), StarStatus::Starred);
        assert_eq!(
            status_from_result(Err("gh: Not Found (HTTP 404)".into())),
            StarStatus::NotStarred
        );
        assert_eq!(
            status_from_result(Err("GitHub CLI is not installed".into())),
            StarStatus::Unavailable
        );
    }
}
