pub fn metric_help(name: &str) -> Option<&'static str> {
    let name = name.strip_prefix("runsc_").unwrap_or(name);
    Some(match name {
        "fs_opens" => "File opens made by the application. Each one goes through the Sentry's virtual filesystem, and may go on to the gofer.",
        "fs_reads" => "File reads made by the application. A high count with few host reads means data is being served from the Sentry's own caches.",
        "gofer_opens_host" => "Opens that the gofer (the file-access helper process) served by handing the Sentry a real host file descriptor. These are the cheap kind of open.",
        "gofer_reads_host" => "Reads performed directly on host file descriptors obtained from the gofer, without a round trip through it.",
        "in_memory_file_opens_ro" => "Opens of files that live in the Sentry's memory (such as tmpfs or an overlay's upper layer) for reading. No host I/O is involved.",
        "in_memory_file_opens_w" => "Opens of in-memory files for writing. A large value shows writes landing in sandbox memory rather than on the host disk.",
        "in_memory_file_reads" => "Reads served from in-memory files. They never reach the host filesystem.",
        "netstack_nic_rx_bytes" => "Bytes the sandbox's own network stack (netstack) received on its network interface.",
        "netstack_nic_tx_bytes" => "Bytes the sandbox's own network stack (netstack) transmitted on its network interface.",
        "netstack_ip_packets_received" => "IP packets that arrived at netstack from the link layer, before any filtering.",
        "netstack_ip_packets_sent" => "IP packets netstack sent out.",
        "netstack_tcp_active_connection_openings" => "Outgoing TCP connections the application opened successfully with connect().",
        "netstack_tcp_passive_connection_openings" => "Incoming TCP connections the application accepted on a listening socket.",
        "netstack_tcp_current_established" => "TCP connections in the ESTABLISHED state right now. This is a gauge, not a running total.",
        "netstack_tcp_segments_sent" => "TCP segments netstack sent. Dividing the byte counters by this hints at the average segment size.",
        "unimplemented_syscalls" => "How many times the application called a system call gVisor does not implement, with the syscall number in the sysno label. The app got ENOSYS back.",
        "sentry_entry_point" => "How the Sentry process was started. Normally this is 1 for the runsc entry point.",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::metric_help;

    const DUMP: &str = include_str!("../../../fixtures/metrics.txt");

    #[test]
    fn known_names_resolve_with_or_without_prefix() {
        assert!(metric_help("runsc_fs_opens").unwrap().contains("opens"));
        assert_eq!(metric_help("fs_opens"), metric_help("runsc_fs_opens"));
        assert_eq!(metric_help("runsc_nope"), None);
        assert_eq!(metric_help(""), None);
    }

    #[test]
    fn every_documented_name_exists_in_real_dump() {
        let names: Vec<&str> = DUMP
            .lines()
            .filter_map(|l| l.strip_prefix("# TYPE "))
            .filter_map(|l| l.split_whitespace().next())
            .collect();
        let documented: Vec<&str> = names
            .iter()
            .copied()
            .filter(|n| metric_help(n).is_some())
            .collect();
        assert!(documented.len() >= 15, "{}", documented.len());
        for probe in [
            "fs_opens",
            "unimplemented_syscalls",
            "sentry_entry_point",
            "netstack_tcp_segments_sent",
        ] {
            assert!(names.contains(&format!("runsc_{probe}").as_str()), "{probe}");
        }
        let all = names.len();
        assert_eq!(documented.len(), 17.min(all));
    }
}
