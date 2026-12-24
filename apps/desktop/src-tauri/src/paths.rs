//! Data-directory resolution, including portable `--data-dir` support.

use std::path::{Path, PathBuf};

/// Extract a `--data-dir <path>` / `--data-dir=<path>` override from CLI args.
pub fn data_dir_override<I, S>(args: I) -> Option<PathBuf>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        let arg = arg.as_ref();
        if arg == "--data-dir" {
            return iter
                .next()
                .map(|value| value.as_ref().to_string())
                .filter(|value| !value.is_empty())
                .map(PathBuf::from);
        }
        if let Some(value) = arg.strip_prefix("--data-dir=")
            && !value.is_empty()
        {
            return Some(PathBuf::from(value));
        }
    }
    None
}

/// Resolve the data directory: CLI override wins, otherwise the platform
/// default supplied by Tauri (`app_data_dir`).
pub fn resolve_data_dir(cli_args: &[String], default_dir: &Path) -> PathBuf {
    data_dir_override(cli_args).unwrap_or_else(|| default_dir.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn parses_both_data_dir_forms() {
        assert_eq!(
            data_dir_override(args(&["app.exe", "--data-dir", "D:/portable/data"])),
            Some(PathBuf::from("D:/portable/data"))
        );
        assert_eq!(
            data_dir_override(args(&["app.exe", "--data-dir=E:/senara-mail-data"])),
            Some(PathBuf::from("E:/senara-mail-data"))
        );
        assert_eq!(data_dir_override(args(&["app.exe", "--other"])), None);
        assert_eq!(data_dir_override(args(&["app.exe", "--data-dir"])), None);
        assert_eq!(data_dir_override(args(&["app.exe", "--data-dir="])), None);
    }

    #[test]
    fn falls_back_to_the_platform_default() {
        let default = PathBuf::from("C:/Users/me/AppData/Roaming/com.senaramail.app");
        assert_eq!(resolve_data_dir(&args(&["app.exe"]), &default), default);
        assert_eq!(
            resolve_data_dir(&args(&["app.exe", "--data-dir", "portable"]), &default),
            PathBuf::from("portable")
        );
    }
}
