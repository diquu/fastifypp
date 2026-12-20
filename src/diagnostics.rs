//! Opt-in local diagnostics for troubleshooting memory and cache use.
//!
//! Nothing here runs unless `FASTIFYPP_DIAGNOSTICS=1` (or another truthy
//! value) is set in the environment. No preference or setting is added.

/// Whether local diagnostics were requested for this run.
pub fn enabled() -> bool {
    enabled_value(
        std::env::var_os(ENV)
            .as_deref()
            .and_then(|value| value.to_str()),
    )
}

/// The log filter used when diagnostics are on.
pub const DIAGNOSTICS_FILTER: &str =
    "info,librespot=info,fastifypp=debug,spotifast=debug,fastframe_fonts=info";

/// The environment variable that turns diagnostics on.
pub const ENV: &str = "FASTIFYPP_DIAGNOSTICS";

fn enabled_value(value: Option<&str>) -> bool {
    matches!(
        value.map(str::trim).map(str::to_ascii_lowercase).as_deref(),
        Some("1" | "true" | "on" | "yes")
    )
}

/// How often the memory snapshot is logged while diagnostics are on.
pub const SNAPSHOT_INTERVAL: std::time::Duration = std::time::Duration::from_secs(60);

/// Current process working set and virtual memory, in bytes.
pub fn process_memory() -> Option<(u64, u64)> {
    let pid = sysinfo::get_current_pid().ok()?;
    let mut system = sysinfo::System::new();
    system.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[pid]), true);
    let process = system.process(pid)?;
    Some((process.memory(), process.virtual_memory()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostics_are_opt_in() {
        assert!(!enabled_value(None));
        assert!(!enabled_value(Some("")));
        assert!(!enabled_value(Some("0")));
        assert!(!enabled_value(Some("off")));
        assert!(enabled_value(Some("1")));
        assert!(enabled_value(Some(" true ")));
        assert!(enabled_value(Some("YES")));
        assert!(enabled_value(Some("on")));
    }

    #[test]
    fn current_process_memory_is_readable() {
        let (working_set, virtual_memory) = process_memory().expect("this process");
        assert!(working_set > 0);
        assert!(virtual_memory > 0);
    }
}
