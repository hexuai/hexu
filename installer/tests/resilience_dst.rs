//! 128-seed deterministic simulation tests (DST) and live loopback fault tests for
//! installer atomic staging/rollback, archive traversal & symlink-escape rejection,
//! partial staging-dir cleanup, zero secret leakage, HTTP retry classification,
//! bounded `Retry-After` clamping, redirect-host validation, and byte-limit enforcement.
#![forbid(unsafe_code)]

use hexu_installer::{
    backoff::{BackoffPolicy, MIN_BACKOFF_DELAY},
    fs_ops::{
        InstallerError, MAX_EXTRACT_DEPTH, StagingDir, cleanup_stale_staging_dirs,
        ensure_within_root, has_secret_pattern, is_safe_archive_entry_path, redact_secrets,
        replace_executable, sanitize_url_for_error, sync_tree, validate_archive_entry_path,
        verify_staging_tree,
    },
    net::{
        AttemptOutcome, HTTP_RETRY_BACKOFF, MAX_CHECKSUM_BYTES, MAX_REDIRECTS,
        MAX_RETRY_AFTER_DELAY, Net, RedirectRejectReason, RetryClass, check_response_byte_limit,
        clamp_retry_delay, classify_http_status, classify_io_error_kind, parse_retry_after_at,
        read_bounded_bytes, resolve_and_validate_redirect, run_retry_schedule_with,
        validate_redirect_target,
    },
};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    io::{self, Cursor, Read, Write},
    net::TcpListener,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

struct SplitMix64(u64);

impl SplitMix64 {
    const fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn next_range(&mut self, bound: u64) -> u64 {
        self.next_u64() % bound
    }

    fn next_bool(&mut self, num: u64, den: u64) -> bool {
        (self.next_u64() % den) < num
    }
}

fn count_staging_dirs(parent: &Path, prefix: &str) -> usize {
    fs::read_dir(parent)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| {
            e.file_name()
                .to_str()
                .is_some_and(|name| name.starts_with(prefix))
        })
        .count()
}

#[derive(Debug, PartialEq, Eq)]
struct StagingSeedTrace {
    final_version: String,
    commits: u32,
    aborted: u32,
    traversal_rejections: u32,
    symlink_rejections: u32,
    rollbacks: u32,
}

const STAGE_PREFIX: &str = ".installer-stage-dst-";

const ADVERSARIAL_PATHS: &[&str] = &[
    "",
    ".",
    "..",
    "../escape",
    "a/../../escape",
    "a/b/../../../etc/passwd",
    "/etc/passwd",
    "/tmp/evil",
    "C:\\Windows\\System32\\cmd.exe",
    "C:relative_drive",
    "foo\\..\\bar",
    "sub\\file.bin",
    "bad\x01name",
    "nested/\x7f/file",
];

fn run_staging_rollback_schedule(seed: u64) -> StagingSeedTrace {
    let mut rng = SplitMix64::new(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0xc0de_cafe);
    let workspace = tempfile::tempdir().unwrap();
    let parent = workspace.path().join("opt");
    let outside = workspace.path().join("outside-secret.txt");
    fs::create_dir_all(&parent).unwrap();
    fs::write(&outside, b"top-secret-outside-root").unwrap();

    let target_dir = parent.join("active-release");
    let target_bin = parent.join("hexu-bin");

    // Initial committed version v0 (exercise full fsync on seeds 0..4, no-op sync on rest for fast DST).
    let use_real_fsync = seed < 4;
    let v0_stage = StagingDir::new_in(&parent, STAGE_PREFIX).unwrap();
    let v0_payload = format!("release-seed{seed}-v0");
    v0_stage
        .write_file(Path::new("bin/hexu"), v0_payload.as_bytes(), 0o755)
        .unwrap();
    v0_stage
        .write_file(Path::new("version.txt"), v0_payload.as_bytes(), 0o600)
        .unwrap();
    if use_real_fsync {
        v0_stage.commit_dir(&target_dir).unwrap();
    } else {
        v0_stage
            .commit_dir_with(
                &target_dir,
                verify_staging_tree,
                |_| Ok(()),
                |from, to| fs::rename(from, to),
                |p| fs::remove_dir_all(p),
            )
            .unwrap();
    }
    assert_eq!(count_staging_dirs(&parent, STAGE_PREFIX), 0);

    if use_real_fsync {
        let bin_stage0 = StagingDir::new_in(&parent, STAGE_PREFIX).unwrap();
        bin_stage0
            .write_file(Path::new("hexu"), v0_payload.as_bytes(), 0o755)
            .unwrap();
        bin_stage0
            .commit_file(Path::new("hexu"), &target_bin)
            .unwrap();
        assert_eq!(count_staging_dirs(&parent, STAGE_PREFIX), 0);
    }

    let mut valid_versions: BTreeSet<String> = BTreeSet::from([v0_payload.clone()]);
    let mut active_version = v0_payload;
    let mut commits = 0u32;
    let mut aborted = 0u32;
    let mut traversal_rejections = 0u32;
    let mut symlink_rejections = 0u32;
    let mut rollbacks = 0u32;

    for step in 1u32..=12 {
        let next_version = format!("release-seed{seed}-v{step}");
        let stage = StagingDir::new_in(&parent, STAGE_PREFIX).unwrap();
        let stage_path = stage.path().to_path_buf();

        // 1. Always probe an adversarial traversal path against the live staging dir.
        let bad_idx = rng.next_range(ADVERSARIAL_PATHS.len() as u64) as usize;
        let bad_path = Path::new(ADVERSARIAL_PATHS[bad_idx]);
        let bad_err = stage
            .write_file(bad_path, b"malicious", 0o600)
            .expect_err("adversarial traversal path must be rejected");
        assert_eq!(bad_err.kind, "path_escape");
        traversal_rejections += 1;

        // Stage legitimate payload files.
        stage
            .write_file(Path::new("bin/hexu"), next_version.as_bytes(), 0o755)
            .unwrap();
        stage
            .write_file(Path::new("version.txt"), next_version.as_bytes(), 0o600)
            .unwrap();

        // Optionally stage a valid internal relative symlink.
        #[cfg(unix)]
        if rng.next_bool(1, 3) {
            stage
                .stage_symlink(Path::new("bin/hexu-alias"), Path::new("hexu"))
                .unwrap();
        }

        // Choose fault mode for this step:
        // 0: clean commit_dir
        // 1: inject escaping symlink directly inside staging dir (simulating hostile self-unpacker)
        // 2: inject sync failure
        // 3: inject backup-rename failure (original target untouched)
        // 4: inject install-rename failure (rollback restores original target)
        // 5: inject install-rename AND rollback-rename failure (backup retained; recover cleanly)
        // 6: drop staging dir mid-flight after partial write / reader overflow
        let mode = rng.next_range(7);

        match mode {
            0 => {
                if use_real_fsync {
                    stage.commit_dir(&target_dir).unwrap();
                } else {
                    stage
                        .commit_dir_with(
                            &target_dir,
                            verify_staging_tree,
                            |_| Ok(()),
                            |from, to| fs::rename(from, to),
                            |p| fs::remove_dir_all(p),
                        )
                        .unwrap();
                }
                valid_versions.insert(next_version.clone());
                active_version = next_version.clone();
                commits += 1;

                // Exercise real atomic file replacement via StagingDir::commit_file on real-fsync seeds.
                if use_real_fsync {
                    let fstage = StagingDir::new_in(&parent, STAGE_PREFIX).unwrap();
                    fstage
                        .write_file(Path::new("hexu"), next_version.as_bytes(), 0o755)
                        .unwrap();
                    fstage.commit_file(Path::new("hexu"), &target_bin).unwrap();
                    assert_eq!(
                        fs::read_to_string(&target_bin).unwrap(),
                        next_version,
                        "seed={seed} step={step}: commit_file content mismatch"
                    );
                }
            }
            1 => {
                #[cfg(unix)]
                {
                    let escape_link = stage.path().join("bin/escape");
                    if rng.next_bool(1, 2) {
                        std::os::unix::fs::symlink("../../../../outside-secret.txt", &escape_link)
                            .unwrap();
                    } else {
                        std::os::unix::fs::symlink(&outside, &escape_link).unwrap();
                    }
                    let err = stage
                        .commit_dir_with(
                            &target_dir,
                            verify_staging_tree,
                            |_| Ok(()),
                            |from, to| fs::rename(from, to),
                            |p| fs::remove_dir_all(p),
                        )
                        .expect_err("symlink escape must abort commit_dir");
                    assert_eq!(err.kind, "path_escape");
                    symlink_rejections += 1;
                    aborted += 1;
                }
                #[cfg(not(unix))]
                {
                    drop(stage);
                    aborted += 1;
                }
            }
            2 => {
                let err = stage
                    .commit_dir_with(
                        &target_dir,
                        verify_staging_tree,
                        |_| Err(InstallerError::new("io", "injected sync failure")),
                        |from, to| fs::rename(from, to),
                        |p| fs::remove_dir_all(p),
                    )
                    .expect_err("injected sync failure must abort");
                assert_eq!(err.kind, "io");
                aborted += 1;
            }
            3 => {
                let err = stage
                    .commit_dir_with(
                        &target_dir,
                        verify_staging_tree,
                        |_| Ok(()),
                        |from, _to| {
                            if from == target_dir {
                                Err(io::Error::new(
                                    io::ErrorKind::PermissionDenied,
                                    "injected backup rename failure",
                                ))
                            } else {
                                unreachable!("install rename must not run after backup failure");
                            }
                        },
                        |p| fs::remove_dir_all(p),
                    )
                    .expect_err("backup rename failure must abort");
                assert_eq!(err.kind, "io");
                aborted += 1;
            }
            4 => {
                let err = stage
                    .commit_dir_with(
                        &target_dir,
                        verify_staging_tree,
                        |_| Ok(()),
                        |from, to| {
                            if from == stage_path && to == target_dir {
                                Err(io::Error::new(
                                    io::ErrorKind::StorageFull,
                                    "injected install rename failure",
                                ))
                            } else {
                                fs::rename(from, to)
                            }
                        },
                        |p| fs::remove_dir_all(p),
                    )
                    .expect_err("install rename failure must rollback");
                assert_eq!(err.kind, "io");
                rollbacks += 1;
                aborted += 1;
            }
            5 => {
                let err = stage
                    .commit_dir_with(
                        &target_dir,
                        verify_staging_tree,
                        |_| Ok(()),
                        |from, to| {
                            if from == stage_path && to == target_dir {
                                Err(io::Error::new(
                                    io::ErrorKind::PermissionDenied,
                                    "injected install rename failure",
                                ))
                            } else if to == target_dir && from != stage_path {
                                Err(io::Error::new(
                                    io::ErrorKind::PermissionDenied,
                                    "injected rollback failure",
                                ))
                            } else {
                                fs::rename(from, to)
                            }
                        },
                        |p| fs::remove_dir_all(p),
                    )
                    .expect_err("double failure must retain backup");
                assert!(
                    err.message.contains("could not restore backup"),
                    "unexpected error: {err}"
                );
                // Verify the retained backup is intact and recover it back to target_dir.
                let backups: Vec<_> = fs::read_dir(&parent)
                    .unwrap()
                    .filter_map(|e| e.ok())
                    .map(|e| e.path())
                    .filter(|p| {
                        p.file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|n| n.starts_with(".active-release.backup-"))
                    })
                    .collect();
                assert_eq!(backups.len(), 1, "expected exactly 1 retained backup");
                fs::rename(&backups[0], &target_dir).unwrap();
                rollbacks += 1;
                aborted += 1;
            }
            _ => {
                let mut huge = Cursor::new(vec![b'x'; 2048]);
                let err = stage
                    .write_file_from_reader(Path::new("big.bin"), &mut huge, 512, 0o600)
                    .expect_err("oversized staged write must fail");
                assert_eq!(err.kind, "response_too_large");
                assert!(!stage.path().join("big.bin").exists());
                drop(stage);
                aborted += 1;
            }
        }

        // Invariant 1: ZERO leftover staging directories after every step (success or failure).
        assert!(
            !stage_path.exists(),
            "seed={seed} step={step}: staging dir leaked at {}",
            stage_path.display()
        );
        assert_eq!(
            count_staging_dirs(&parent, STAGE_PREFIX),
            0,
            "seed={seed} step={step}: partial staging dirs leaked"
        );

        // Invariant 2: Target directory is always present, valid, and matches expected version.
        let current = fs::read_to_string(target_dir.join("version.txt")).unwrap();
        assert_eq!(
            current, active_version,
            "seed={seed} step={step}: target version corrupted"
        );
        assert!(valid_versions.contains(&current));
        assert_eq!(
            fs::read_to_string(target_dir.join("bin/hexu")).unwrap(),
            active_version
        );

        // Invariant 3: File outside staging root was NEVER touched or modified.
        assert_eq!(fs::read(&outside).unwrap(), b"top-secret-outside-root");
    }

    StagingSeedTrace {
        final_version: active_version,
        commits,
        aborted,
        traversal_rejections,
        symlink_rejections,
        rollbacks,
    }
}

#[test]
fn staging_rollback_dst_128_seeds() {
    let mut total_commits = 0u32;
    let mut total_aborted = 0u32;
    let mut total_rollbacks = 0u32;
    let mut total_traversals = 0u32;

    for seed in 0u64..128 {
        let trace_a = run_staging_rollback_schedule(seed);
        let trace_b = run_staging_rollback_schedule(seed);
        assert_eq!(
            trace_a, trace_b,
            "seed={seed}: staging/rollback schedule must be deterministic across replays"
        );
        total_commits += trace_a.commits;
        total_aborted += trace_a.aborted;
        total_rollbacks += trace_a.rollbacks;
        total_traversals += trace_a.traversal_rejections;
    }

    assert!(total_commits > 0, "expected commits across 128 seeds");
    assert!(total_aborted > 0, "expected aborted steps across 128 seeds");
    assert!(total_rollbacks > 0, "expected rollbacks across 128 seeds");
    assert_eq!(total_traversals, 128 * 12);
}

#[derive(Debug, PartialEq, Eq)]
struct RetrySeedTrace {
    succeeded: bool,
    attempts: u32,
    sleeps_ms: Vec<u128>,
    terminal_code: u16,
}

fn run_retry_schedule_seed(seed: u64) -> RetrySeedTrace {
    let mut rng = SplitMix64::new(seed.wrapping_mul(0x517c_c1b7_2722_0a95) ^ 0xbeef_1234);
    let now_secs = 1_750_000_000u64;

    // Build a deterministic 5-step fault scenario for this seed.
    let scenario_kind = rng.next_range(5);
    let policy = BackoffPolicy {
        max_attempts: Some(4),
        ..HTTP_RETRY_BACKOFF
    };

    let mut events = Vec::new();
    for step in 0..4u32 {
        let ev = match scenario_kind {
            // 0: fail-fast 4xx on first attempt (400/401/403/404)
            0 => {
                let code = [400u16, 401, 403, 404][rng.next_range(4) as usize];
                (code, None)
            }
            // 1: 429 with various Retry-After headers (including extreme values & IMF-fixdate)
            1 => {
                if step == 3 && rng.next_bool(1, 2) {
                    (200u16, None)
                } else {
                    let ra = match rng.next_range(6) {
                        0 => parse_retry_after_at("0", now_secs),
                        1 => parse_retry_after_at("2", now_secs),
                        2 => parse_retry_after_at("999999999999", now_secs),
                        3 => parse_retry_after_at("Wed, 21 Oct 2037 07:28:00 GMT", now_secs),
                        4 => parse_retry_after_at("not-a-valid-header", now_secs),
                        _ => None,
                    };
                    (429u16, ra)
                }
            }
            // 2: 5xx transient server errors recovering before exhaustion
            2 => {
                let recover_at = 1 + rng.next_range(3) as u32;
                if step >= recover_at {
                    (200u16, None)
                } else {
                    let code = [500u16, 502, 503, 504, 408][rng.next_range(5) as usize];
                    let ra = if code == 503 && rng.next_bool(1, 2) {
                        parse_retry_after_at("5", now_secs)
                    } else {
                        None
                    };
                    (code, ra)
                }
            }
            // 3: mixed transient I/O vs fail-fast I/O
            3 => {
                if step == 0 && rng.next_bool(1, 2) {
                    // Sentinel 1 = ConnectionRefused (fail-fast)
                    (1u16, None)
                } else if step < 2 {
                    // Sentinel 2 = ConnectionReset / TimedOut (transient)
                    (2u16, None)
                } else {
                    (200u16, None)
                }
            }
            // 4: 503 then fail-fast 403 mid-schedule
            _ => {
                if step == 0 {
                    (503u16, parse_retry_after_at("1", now_secs))
                } else {
                    (403u16, None)
                }
            }
        };
        events.push(ev);
    }

    let mut attempts = 0u32;
    let mut sleeps = Vec::new();
    let result = run_retry_schedule_with(
        policy,
        seed.wrapping_mul(0x9e37_79b9_7f4a_7c15),
        |attempt_idx| {
            attempts += 1;
            let (code, retry_after) = events[attempt_idx as usize];
            match code {
                200 => AttemptOutcome::Ok(200u16),
                1 => {
                    assert_eq!(
                        classify_io_error_kind(io::ErrorKind::ConnectionRefused),
                        RetryClass::FailFast
                    );
                    AttemptOutcome::FailFast(1u16)
                }
                2 => {
                    assert_eq!(
                        classify_io_error_kind(io::ErrorKind::ConnectionReset),
                        RetryClass::Retryable
                    );
                    AttemptOutcome::Retryable {
                        error: 2u16,
                        retry_after: None,
                    }
                }
                status => match classify_http_status(status) {
                    RetryClass::Retryable => AttemptOutcome::Retryable {
                        error: status,
                        retry_after,
                    },
                    RetryClass::FailFast => AttemptOutcome::FailFast(status),
                },
            }
        },
        |delay| {
            assert!(
                delay >= MIN_BACKOFF_DELAY,
                "seed={seed}: delay below MIN_BACKOFF_DELAY: {delay:?}"
            );
            assert!(
                delay <= policy.max_delay,
                "seed={seed}: delay exceeded policy.max_delay: {delay:?}"
            );
            sleeps.push(delay.as_millis());
        },
    );

    // Enforce core invariants per scenario.
    match scenario_kind {
        0 => {
            assert!(result.is_err());
            assert_eq!(attempts, 1, "seed={seed}: 4xx must fail fast in 1 attempt");
            assert!(sleeps.is_empty(), "seed={seed}: 4xx must perform 0 sleeps");
        }
        4 => {
            assert_eq!(result, Err(403));
            assert_eq!(
                attempts, 2,
                "seed={seed}: 503 then 403 must stop immediately on 403"
            );
            assert_eq!(sleeps.len(), 1);
            assert!(sleeps[0] >= 1_000, "Retry-After: 1 must be honored");
        }
        _ => {
            assert!(attempts <= 4);
            assert_eq!(sleeps.len() as u32, attempts - 1);
        }
    }

    RetrySeedTrace {
        succeeded: result.is_ok(),
        attempts,
        sleeps_ms: sleeps,
        terminal_code: result.unwrap_or_else(|e| e),
    }
}

#[test]
fn http_retry_schedule_dst_128_seeds() {
    let mut saw_fail_fast = 0u32;
    let mut saw_retry_recovery = 0u32;
    let mut saw_clamped_cap = 0u32;

    for seed in 0u64..128 {
        let trace_a = run_retry_schedule_seed(seed);
        let trace_b = run_retry_schedule_seed(seed);
        assert_eq!(
            trace_a, trace_b,
            "seed={seed}: retry schedule must be deterministic across replays"
        );
        if trace_a.attempts == 1 && !trace_a.succeeded {
            saw_fail_fast += 1;
        }
        if trace_a.succeeded && trace_a.attempts > 1 {
            saw_retry_recovery += 1;
        }
        if trace_a
            .sleeps_ms
            .contains(&MAX_RETRY_AFTER_DELAY.as_millis())
        {
            saw_clamped_cap += 1;
        }
    }

    assert!(saw_fail_fast > 0, "expected fail-fast scenarios");
    assert!(saw_retry_recovery > 0, "expected retry recovery scenarios");
    assert!(
        saw_clamped_cap > 0,
        "expected clamped Retry-After cap hits across 128 seeds"
    );
}

#[test]
fn traversal_symlink_escape_cleanup_and_secret_redaction_matrix() {
    // 1. Path traversal matrix.
    for safe in ["bin/hexu", "a/b/c.bin", "./bin/hexu", "version.txt"] {
        assert!(is_safe_archive_entry_path(Path::new(safe)), "{safe}");
        assert!(
            validate_archive_entry_path(Path::new(safe)).is_ok(),
            "{safe}"
        );
    }
    for unsafe_path in ADVERSARIAL_PATHS {
        assert!(
            !is_safe_archive_entry_path(Path::new(unsafe_path)),
            "must reject {unsafe_path:?}"
        );
        assert_eq!(
            validate_archive_entry_path(Path::new(unsafe_path))
                .unwrap_err()
                .kind,
            "path_escape"
        );
    }
    // Excessive nesting depth (> MAX_EXTRACT_DEPTH).
    let too_deep = vec!["a"; MAX_EXTRACT_DEPTH + 1].join("/");
    assert!(!is_safe_archive_entry_path(Path::new(&too_deep)));

    // 2. Symlink escape & cyclic symlink detection.
    #[cfg(unix)]
    {
        let tmp = tempfile::tempdir().unwrap();
        let outside = tmp.path().join("outside.txt");
        fs::write(&outside, b"secret").unwrap();
        let stage = StagingDir::new_in(tmp.path(), ".stage-").unwrap();
        stage
            .write_file(Path::new("bin/app"), b"binary", 0o755)
            .unwrap();

        // Direct escaping symlink via stage_symlink rejected immediately.
        assert_eq!(
            stage
                .stage_symlink(Path::new("bin/bad"), Path::new("../../outside.txt"))
                .unwrap_err()
                .kind,
            "path_escape"
        );
        assert_eq!(
            stage
                .stage_symlink(Path::new("bin/abs"), &outside)
                .unwrap_err()
                .kind,
            "path_escape"
        );

        // Symlink loop planted inside staging tree rejected by verify_staging_tree & sync_tree.
        std::os::unix::fs::symlink("loop_b", stage.path().join("loop_a")).unwrap();
        std::os::unix::fs::symlink("loop_a", stage.path().join("loop_b")).unwrap();
        assert_eq!(stage.verify_tree().unwrap_err().kind, "path_escape");
        assert_eq!(sync_tree(stage.path()).unwrap_err().kind, "path_escape");
        fs::remove_file(stage.path().join("loop_a")).unwrap();
        fs::remove_file(stage.path().join("loop_b")).unwrap();

        // Chained symlink escape (a -> b -> ../../outside.txt) rejected.
        std::os::unix::fs::symlink("../../outside.txt", stage.path().join("hop2")).unwrap();
        std::os::unix::fs::symlink("hop2", stage.path().join("hop1")).unwrap();
        assert_eq!(
            ensure_within_root(stage.path(), Path::new("hop1"))
                .unwrap_err()
                .kind,
            "path_escape"
        );
        assert_eq!(stage.verify_tree().unwrap_err().kind, "path_escape");
        fs::remove_file(stage.path().join("hop1")).unwrap();
        fs::remove_file(stage.path().join("hop2")).unwrap();

        // replace_executable refuses a symlink as staged input.
        let sym_staged = stage.path().join("bin/link_to_outside");
        std::os::unix::fs::symlink(&outside, &sym_staged).unwrap();
        let target = tmp.path().join("installed-bin");
        assert_eq!(
            replace_executable(&sym_staged, &target).unwrap_err().kind,
            "path_escape"
        );
        assert!(!target.exists());
    }

    // 3. Stale staging dir cleanup skips symlinks and removes real partial dirs.
    {
        let tmp = tempfile::tempdir().unwrap();
        let outside_dir = tmp.path().join("keep-me");
        fs::create_dir(&outside_dir).unwrap();
        fs::write(outside_dir.join("data"), b"precious").unwrap();

        let parent = tmp.path().join("opt");
        fs::create_dir(&parent).unwrap();
        fs::create_dir(parent.join(".installer-stage-orphan1")).unwrap();
        fs::write(parent.join(".installer-stage-orphan1/partial"), b"junk").unwrap();
        fs::create_dir(parent.join("keep-release")).unwrap();

        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside_dir, parent.join(".installer-stage-symlink")).unwrap();

        let removed = cleanup_stale_staging_dirs(&parent, ".installer-stage-").unwrap();
        assert_eq!(removed, 1);
        assert!(!parent.join(".installer-stage-orphan1").exists());
        assert!(parent.join("keep-release").exists());
        assert_eq!(fs::read(outside_dir.join("data")).unwrap(), b"precious");
    }

    // 4. Zero secret leakage in error messages & idempotency.
    let secret_cases = [
        (
            "https://alice:SuperSecretPass99@github.com/hexuai/hexu/bin?X-Amz-Signature=deadbeef1234&token=ghp_1234567890abcdef#frag",
            &[
                "alice",
                "SuperSecretPass99",
                "deadbeef1234",
                "ghp_1234567890abcdef",
                "frag",
            ][..],
        ),
        (
            "request failed with Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.secretpayload",
            &["eyJhbGciOiJIUzI1NiJ9", "secretpayload"][..],
        ),
        (
            "proxy failed: socks5h://bob:p%40ssword!@proxy.corp:1080/x password=hunter2 api_key=sk-live123456789",
            &["bob", "p%40ssword!", "hunter2", "sk-live123456789"][..],
        ),
        (
            "token leaked: github_pat_11ABCDEF1234567890 and ghp_secret987654321",
            &["github_pat_11ABCDEF1234567890", "ghp_secret987654321"][..],
        ),
    ];

    for (raw, forbidden) in secret_cases {
        assert!(has_secret_pattern(raw), "must detect secret in {raw}");
        let err = InstallerError::new("unavailable", raw).hint(raw);
        let rendered = err.to_string();
        for secret in forbidden {
            assert!(
                !err.message.contains(secret)
                    && !err.hint.as_deref().unwrap_or("").contains(secret)
                    && !rendered.contains(secret),
                "secret {secret:?} leaked in {rendered:?}"
            );
        }
        // Idempotent redaction.
        let once = redact_secrets(raw);
        let twice = redact_secrets(&once);
        assert_eq!(once, twice, "redact_secrets must be idempotent");
        assert!(!has_secret_pattern(&once));
    }

    assert_eq!(
        sanitize_url_for_error(
            "https://user:pass@objects.githubusercontent.com/a/b?token=secret#frag"
        ),
        "https://objects.githubusercontent.com/a/b"
    );
    assert!(!has_secret_pattern(
        "https://github.com/hexuai/hexu-cli/releases"
    ));
}

#[test]
fn redirect_validation_and_retry_after_unit_invariants() {
    // Allowed GitHub CDN redirect.
    assert_eq!(
        validate_redirect_target(
            "https://github.com/hexuai/hexu/releases/download/v1/hexu",
            "https://objects.githubusercontent.com/github-production-release-asset/hexu?sig=abc"
        ),
        Ok(())
    );
    assert_eq!(
        validate_redirect_target(
            "https://github.com/hexuai/hexu/releases/latest",
            "/hexuai/hexu/releases/tag/hexu-v1.0.0"
        ),
        Ok(())
    );
    // Disallowed hosts, downgrades, credentials, schemes.
    assert_eq!(
        validate_redirect_target(
            "https://github.com/hexuai/hexu",
            "https://evil.example/hexu"
        ),
        Err(RedirectRejectReason::DisallowedHost)
    );
    assert_eq!(
        validate_redirect_target(
            "https://github.com/hexuai/hexu",
            "https://github.com.evil.com/hexu"
        ),
        Err(RedirectRejectReason::DisallowedHost)
    );
    assert_eq!(
        validate_redirect_target(
            "https://github.com/hexuai/hexu",
            "https://notgithubusercontent.com/hexu"
        ),
        Err(RedirectRejectReason::DisallowedHost)
    );
    assert_eq!(
        validate_redirect_target(
            "https://github.com/hexuai/hexu",
            "http://objects.githubusercontent.com/hexu"
        ),
        Err(RedirectRejectReason::SchemeDowngrade)
    );
    assert_eq!(
        validate_redirect_target(
            "https://github.com/hexuai/hexu",
            "https://github.com@evil.example/hexu"
        ),
        Err(RedirectRejectReason::EmbeddedCredentials)
    );
    assert_eq!(
        validate_redirect_target("https://github.com/hexuai/hexu", "file:///etc/passwd"),
        Err(RedirectRejectReason::DisallowedScheme)
    );
    assert_eq!(
        validate_redirect_target(
            "http://127.0.0.1:8080/start",
            "http://169.254.169.254/latest/meta-data"
        ),
        Err(RedirectRejectReason::DisallowedHost)
    );
    assert_eq!(
        resolve_and_validate_redirect("http://127.0.0.1:8080/a/b", "/c/d").unwrap(),
        "http://127.0.0.1:8080/c/d"
    );

    // Retry-After parsing and clamping invariants.
    let now = 1_700_000_000u64;
    assert_eq!(parse_retry_after_at("0", now), Some(Duration::ZERO));
    assert_eq!(
        parse_retry_after_at(" 42 ", now),
        Some(Duration::from_secs(42))
    );
    assert_eq!(
        parse_retry_after_at("Sun, 06 Nov 1994 08:49:37 GMT", now),
        Some(Duration::ZERO)
    );
    // 2023-11-14 22:13:20 GMT == 1_700_000_000; +15s == 22:13:35 GMT.
    assert_eq!(
        parse_retry_after_at("Tue, 14 Nov 2023 22:13:35 GMT", now),
        Some(Duration::from_secs(15))
    );
    assert_eq!(parse_retry_after_at("garbage", now), None);
    assert_eq!(parse_retry_after_at("-5", now), None);

    assert_eq!(
        clamp_retry_delay(
            Duration::from_millis(250),
            Some(Duration::from_secs(86_400)),
            MAX_RETRY_AFTER_DELAY
        ),
        MAX_RETRY_AFTER_DELAY
    );
    assert_eq!(
        clamp_retry_delay(
            Duration::from_millis(250),
            Some(Duration::ZERO),
            MAX_RETRY_AFTER_DELAY
        ),
        Duration::from_millis(250)
    );
    assert_eq!(
        clamp_retry_delay(Duration::ZERO, Some(Duration::ZERO), Duration::ZERO),
        MIN_BACKOFF_DELAY
    );

    // Bounded reader checks.
    assert!(check_response_byte_limit(100, 100));
    assert!(!check_response_byte_limit(101, 100));
    let mut small = Cursor::new(b"hello");
    assert_eq!(read_bounded_bytes(&mut small, 5, "ok").unwrap(), b"hello");
    let mut big = Cursor::new(b"hello!");
    assert_eq!(
        read_bounded_bytes(&mut big, 5, "big").unwrap_err().kind,
        "response_too_large"
    );
}

fn spawn_scripted_http(
    responses: Vec<Vec<u8>>,
) -> (String, Arc<AtomicUsize>, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_srv = Arc::clone(&hits);
    let handle = thread::spawn(move || {
        for resp in responses {
            let (mut stream, _) = listener.accept().unwrap();
            hits_srv.fetch_add(1, Ordering::SeqCst);
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            let _ = stream.write_all(&resp);
            let _ = stream.flush();
        }
    });
    (format!("http://{addr}"), hits, handle)
}

#[test]
fn live_http_retry_fail_fast_redirects_and_byte_limits() {
    let net = Net { timeout_secs: 5 };

    // 1. Fail-fast on 400, 401, 403, 404: MUST hit server exactly once even via download_url_verified_with_limit.
    for (status, expected_kind) in [
        (400u16, "bad_request"),
        (401, "unauthorized"),
        (403, "forbidden"),
        (404, "not_found"),
    ] {
        let resp =
            format!("HTTP/1.1 {status} Err\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .into_bytes();
        let (base, hits, srv) = spawn_scripted_http(vec![resp]);
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("bin");
        let cancelled = AtomicBool::new(false);
        let err = net
            .download_url_verified_with_limit(
                &format!("{base}/asset?token=ghp_supersecret12345"),
                "asset",
                &"0".repeat(64),
                &dest,
                1024,
                &cancelled,
                |_| {},
            )
            .unwrap_err();
        assert_eq!(err.kind, expected_kind, "status={status}");
        assert!(
            !err.to_string().contains("ghp_supersecret12345"),
            "secret leaked in error: {err}"
        );
        assert_eq!(
            hits.load(Ordering::SeqCst),
            1,
            "status={status} must not retry"
        );
        assert!(!dest.exists());
        srv.join().unwrap();
    }

    // 2. Retryable 429 (with Retry-After: 0) then 503 then 200 succeeds!
    let (base, hits, srv) = spawn_scripted_http(vec![
        b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 0\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
        b"HTTP/1.1 503 Service Unavailable\r\nRetry-After: 0\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
        b"HTTP/1.1 200 OK\r\nContent-Length: 7\r\nConnection: close\r\n\r\nsuccess".to_vec(),
    ]);
    let mut resp = net.get(&format!("{base}/retry"), true, false).unwrap();
    assert_eq!(resp.body_mut().read_to_string().unwrap(), "success");
    assert_eq!(hits.load(Ordering::SeqCst), 3);
    srv.join().unwrap();

    // 3. Cross-host redirect rejected fail-fast (1 hit, no retry).
    let (base, hits, srv) = spawn_scripted_http(vec![
        b"HTTP/1.1 302 Found\r\nLocation: http://evil.example/payload\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
    ]);
    let err = net.get(&format!("{base}/start"), true, false).unwrap_err();
    assert_eq!(err.kind, "redirect_rejected");
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    srv.join().unwrap();

    // 4. Same-host redirect succeeds; exceeding MAX_REDIRECTS fails fast.
    let (base, hits, srv) = spawn_scripted_http(vec![
        b"HTTP/1.1 302 Found\r\nLocation: /final\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            .to_vec(),
        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".to_vec(),
    ]);
    let mut resp = net.get(&format!("{base}/start"), true, false).unwrap();
    assert_eq!(resp.body_mut().read_to_string().unwrap(), "ok");
    assert_eq!(hits.load(Ordering::SeqCst), 2);
    srv.join().unwrap();

    let loop_resps = vec![
        b"HTTP/1.1 302 Found\r\nLocation: /loop\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            .to_vec();
        MAX_REDIRECTS + 1
    ];
    let (base, hits, srv) = spawn_scripted_http(loop_resps);
    let err = net.get(&format!("{base}/loop"), true, false).unwrap_err();
    assert_eq!(err.kind, "redirect_rejected");
    assert_eq!(hits.load(Ordering::SeqCst), MAX_REDIRECTS + 1);
    srv.join().unwrap();

    // 5. Oversized checksum rejected fail-fast (> MAX_CHECKSUM_BYTES).
    let oversized_len = MAX_CHECKSUM_BYTES as usize + 64;
    let mut oversized_checksum =
        format!("HTTP/1.1 200 OK\r\nContent-Length: {oversized_len}\r\nConnection: close\r\n\r\n")
            .into_bytes();
    oversized_checksum.resize(oversized_checksum.len() + oversized_len, b'a');
    let (base, hits, srv) = spawn_scripted_http(vec![oversized_checksum]);
    let err = net
        .fetch_checksum_from_url(&format!("{base}/asset.sha256"), "asset")
        .unwrap_err();
    assert_eq!(err.kind, "response_too_large");
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    srv.join().unwrap();

    // 6. Oversized streamed download (no Content-Length) rejected fail-fast AND partial file deleted.
    let mut streamed_big = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_vec();
    streamed_big.extend_from_slice(&vec![b'Z'; 4096]);
    let (base, hits, srv) = spawn_scripted_http(vec![streamed_big]);
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("oversized.bin");
    let cancelled = AtomicBool::new(false);
    let err = net
        .download_url_verified_with_limit(
            &format!("{base}/oversized"),
            "oversized",
            &format!("{:x}", Sha256::digest(vec![b'Z'; 4096])),
            &dest,
            1024,
            &cancelled,
            |_| {},
        )
        .unwrap_err();
    assert_eq!(err.kind, "response_too_large");
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    assert!(
        !dest.exists(),
        "partial oversized download must be deleted on failure"
    );
    srv.join().unwrap();
}
