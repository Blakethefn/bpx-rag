use super::parent_stat_alive;

const START: u64 = 987_654;

/// Builds a /proc/<pid>/stat line with the fields up to starttime (field 22) in place.
fn stat_line(pid: u32, comm: &str, state: char, starttime: u64) -> String {
    format!(
        "{pid} ({comm}) {state} 1 {pid} {pid} 0 -1 4194560 100 0 0 0 5 3 0 0 20 0 1 0 {starttime} 12345678 1500 18446744073709551615"
    )
}

#[test]
fn running_process_with_matching_start_time_is_alive() {
    let line = stat_line(1234, "bpx-rag usagewatch", 'S', START);
    assert!(parent_stat_alive(&line, START));
}

#[test]
fn runnable_and_sleeping_states_are_alive() {
    for state in ['R', 'S', 'D'] {
        let line = stat_line(1234, "bpx-rag usagewatch", state, START);
        assert!(parent_stat_alive(&line, START), "state {state} should be alive");
    }
}

#[test]
fn zombie_process_is_not_alive() {
    let line = stat_line(1234, "bpx-rag usagewatch", 'Z', START);
    assert!(!parent_stat_alive(&line, START));
}

#[test]
fn dead_process_is_not_alive() {
    let line = stat_line(1234, "bpx-rag usagewatch", 'X', START);
    assert!(!parent_stat_alive(&line, START));
}

#[test]
fn reused_pid_with_a_different_start_time_is_not_alive() {
    let line = stat_line(1234, "bpx-rag usagewatch", 'S', START + 1);
    assert!(!parent_stat_alive(&line, START));
}

#[test]
fn comm_with_spaces_and_parentheses_is_parsed_after_the_last_paren() {
    let line = stat_line(1234, "my )prog name)", 'S', START);
    assert!(parent_stat_alive(&line, START));
}

#[test]
fn state_token_inside_comm_does_not_override_the_real_state() {
    // The comm contains " Z " and a ')'; the real state after the last ')' is 'S'.
    let alive = stat_line(1234, "x) Z (y", 'S', START);
    assert!(parent_stat_alive(&alive, START));

    let zombie = stat_line(1234, "x) S (y", 'Z', START);
    assert!(!parent_stat_alive(&zombie, START));
}

#[test]
fn malformed_stat_line_is_not_alive() {
    assert!(!parent_stat_alive("", START));
    assert!(!parent_stat_alive("1234", START));
    assert!(!parent_stat_alive("1234 (bpx-rag usagewatch", START));
}
