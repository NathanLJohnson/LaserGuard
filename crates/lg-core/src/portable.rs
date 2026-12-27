use std::path::{Path, PathBuf};

/// Resolved filesystem layout supporting both self-contained Portable Mode (thumb drive)
/// and standard workspace/system invocations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortablePaths {
    pub is_portable: bool,
    pub root_dir: PathBuf,
    pub profiles_dir: PathBuf,
    pub data_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub pending_sync_dir: PathBuf,
    pub synced_dir: PathBuf,
}

impl PortablePaths {
    /// Detect portable layout relative to the current executable, falling back to `cwd`.
    #[must_use]
    pub fn detect() -> Self {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        match std::env::current_exe() {
            Ok(exe) => Self::from_exe_path(&exe, &cwd),
            Err(_) => Self::non_portable(cwd),
        }
    }

    /// Pure, testable portable root detector given an executable path and fallback working dir.
    ///
    /// Activates Portable Mode if `profiles/` exists beside the executable (`<exe_dir>/profiles`)
    /// or one level above it (`<exe_dir>/../profiles`, e.g., `bin/lg-cli` -> `../profiles`).
    #[must_use]
    pub fn from_exe_path(exe_path: &Path, fallback_cwd: &Path) -> Self {
        if let Some(exe_dir) = exe_path.parent() {
            if exe_dir.join("profiles").is_dir() {
                return Self::from_portable_root(exe_dir.to_path_buf());
            }
            if let Some(parent_dir) = exe_dir.parent()
                && parent_dir.join("profiles").is_dir()
            {
                return Self::from_portable_root(parent_dir.to_path_buf());
            }
        }
        Self::non_portable(fallback_cwd.to_path_buf())
    }

    fn from_portable_root(root_dir: PathBuf) -> Self {
        let profiles_dir = root_dir.join("profiles");
        let data_dir = root_dir.join("data");
        let logs_dir = root_dir.join("logs");
        let pending_sync_dir = logs_dir.join("pending_sync");
        let synced_dir = logs_dir.join("synced");
        Self {
            is_portable: true,
            root_dir,
            profiles_dir,
            data_dir,
            logs_dir,
            pending_sync_dir,
            synced_dir,
        }
    }

    fn non_portable(cwd: PathBuf) -> Self {
        let profiles_dir = cwd.join("profiles");
        let data_dir = cwd.join("data");
        let logs_dir = cwd.join("logs");
        let pending_sync_dir = logs_dir.join("pending_sync");
        let synced_dir = logs_dir.join("synced");
        Self {
            is_portable: false,
            root_dir: cwd,
            profiles_dir,
            data_dir,
            logs_dir,
            pending_sync_dir,
            synced_dir,
        }
    }

    /// Resolve a user-supplied profile path: returns `raw` if it exists directly,
    /// otherwise checks `<profiles_dir>/<raw>` for convenient portable invocation.
    #[must_use]
    pub fn resolve_profile_path(&self, raw: &Path) -> PathBuf {
        if raw.exists() {
            raw.to_path_buf()
        } else {
            let candidate = self.profiles_dir.join(raw);
            if candidate.exists() {
                candidate
            } else {
                raw.to_path_buf()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    fn make_temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "lg_portable_test_{tag}_{}_{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn detects_portable_root_beside_executable() {
        let root = make_temp_dir("beside");
        std::fs::create_dir_all(root.join("profiles")).unwrap();
        let exe = root.join("lg-cli");
        let cwd = std::env::temp_dir();

        let paths = PortablePaths::from_exe_path(&exe, &cwd);
        assert!(paths.is_portable);
        assert_eq!(paths.root_dir, root);
        assert_eq!(paths.profiles_dir, root.join("profiles"));
        assert_eq!(paths.data_dir, root.join("data"));
        assert_eq!(paths.logs_dir, root.join("logs"));
        assert_eq!(
            paths.pending_sync_dir,
            root.join("logs").join("pending_sync")
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn detects_portable_root_one_level_up_from_bin_dir() {
        let root = make_temp_dir("bin_parent");
        std::fs::create_dir_all(root.join("profiles")).unwrap();
        std::fs::create_dir_all(root.join("bin")).unwrap();
        let exe = root.join("bin").join("lg-cli");
        let cwd = std::env::temp_dir();

        let paths = PortablePaths::from_exe_path(&exe, &cwd);
        assert!(paths.is_portable);
        assert_eq!(paths.root_dir, root);
        assert_eq!(paths.profiles_dir, root.join("profiles"));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn falls_back_to_cwd_when_no_profiles_dir_near_exe() {
        let root = make_temp_dir("fallback");
        let exe = root.join("lg-cli");
        let cwd = root.join("workspace");

        let paths = PortablePaths::from_exe_path(&exe, &cwd);
        assert!(!paths.is_portable);
        assert_eq!(paths.root_dir, cwd);
        assert_eq!(paths.profiles_dir, cwd.join("profiles"));

        let _ = std::fs::remove_dir_all(&root);
    }
}
