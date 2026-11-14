//! `Get-McpConfigPaths`: the `--mcp-config` files for a launch, the configured extras that exist.

use std::path::Path;

/// A missing extra is skipped silently.
pub(crate) fn config_paths(extras: &[String]) -> Vec<String> {
    extras.iter().filter(|e| !e.is_empty() && Path::new(e).exists()).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_existing_non_empty_extras_are_passed() {
        let dir = std::env::temp_dir().join(format!("claude-auto-rs-mcp-{}", crate::log::new_run_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let extra = dir.join("extra.json");
        std::fs::write(&extra, "{}").unwrap();
        let present = extra.to_string_lossy().into_owned();
        let extras = vec![present.clone(), r"C:\nope\absent.json".to_owned(), String::new()];
        assert_eq!(config_paths(&extras), vec![present]);
        assert_eq!(config_paths(&[]), Vec::<String>::new());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
