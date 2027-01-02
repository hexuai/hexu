//! Deterministic simulation tests (DST) for installer executable replacement recovery,
//! release selection parity with `updates.selection` v1, and bounded backoff power hygiene.

use hexu_installer::{
    backoff::{BackoffPolicy, MIN_BACKOFF_DELAY, RetryState, seed_from_str},
    fs_ops::{
        self, COMMAND_WAIT_BACKOFF, RENAME_RETRY_MAX_DELAY, backup_slots, recover_executable,
        rename_retry_delay, retry_scanned_with, select_recovery_backup, set_aside, slot_path,
        swap_executable_with,
    },
    net::{
        HTTP_RETRY_BACKOFF, PACKAGES_REPO, ReleaseTarget, SERVER_REPO, UI_REPO,
        compare_release_rank, compare_release_tags, is_canonical_component_tag, is_desktop_package,
        is_hexu_tag, is_installer_tag, is_packages_tag, is_server_tag, is_ui_tag,
        is_valid_release_tag, resolve_ui_latest_fallback, safe_tag, select_daemon_from_list,
        select_from_list, select_ui_from_lists,
    },
    win_system,
};
use hexu_updates_replacement_api::{
    BackupSlot, DEFAULT_NUMBERED_SLOT_COUNT, RETRY_DEADLINE_MS, ReplacementState,
    WIN_ERROR_ACCESS_DENIED, WIN_ERROR_LOCK_VIOLATION, WIN_ERROR_SHARING_VIOLATION,
};
use serde_json::{Value as Json, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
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

    fn next_bool(&mut self, num: u64, den: u64) -> bool {
        (self.next_u64() % den) < num
    }

    fn next_range(&mut self, bound: u64) -> u64 {
        self.next_u64() % bound
    }
}

fn write_file_with_mtime(path: &Path, content: &[u8], mtime_secs: u64) {
    let mut file = File::create(path).unwrap();
    file.write_all(content).unwrap();
    file.set_modified(UNIX_EPOCH + Duration::from_secs(mtime_secs))
        .unwrap();
}

/// Independent reference oracle for `updates.replacement` v1 backup recovery selection.
fn oracle_select_recovery(target: &Path) -> Option<PathBuf> {
    let mut best: Option<(SystemTime, usize, PathBuf)> = None;
    for slot in backup_slots() {
        let path = slot_path(target, slot);
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let Ok(mtime) = meta.modified() else {
            continue;
        };
        let rank = match slot {
            BackupSlot::Numbered(n) => n as usize,
            BackupSlot::Legacy => usize::MAX,
        };
        let replace = match &best {
            None => true,
            Some((best_mtime, best_rank, _)) => {
                mtime > *best_mtime || (mtime == *best_mtime && rank < *best_rank)
            }
        };
        if replace {
            best = Some((mtime, rank, path));
        }
    }
    best.map(|(_, _, path)| path)
}

#[derive(Debug, PartialEq, Eq)]
struct SeedTrace {
    final_binary: Vec<u8>,
    recoveries: Vec<Option<String>>,
    completed_swaps: u32,
    aborted_swaps: u32,
}

fn run_recovery_schedule(seed: u64) -> SeedTrace {
    let mut rng = SplitMix64::new(seed.wrapping_mul(0x517c_c1b7_2722_0a95) ^ 0xa5a5_5a5a);
    let tmp = tempfile::tempdir().unwrap();
    let target = tmp.path().join("hexu.exe");

    // Seed initial installed binary at FAT32 2-second aligned mtime.
    let mut clock_secs: u64 = 1_700_000_000;
    let initial_payload = format!("hexu-bin-seed{seed}-v0").into_bytes();
    write_file_with_mtime(&target, &initial_payload, clock_secs);

    let mut valid_payloads: BTreeSet<Vec<u8>> = BTreeSet::from([initial_payload]);
    let mut recoveries = Vec::new();
    let mut completed_swaps = 0u32;
    let mut aborted_swaps = 0u32;

    for step in 1u32..=14 {
        // Quantize time to FAT32 2s granularity half the time to force equal-mtime ties.
        if rng.next_bool(1, 2) {
            clock_secs += 2;
        }

        // Occasionally place a pre-existing legacy `{name}.old` backup to stress tie-breaking.
        if rng.next_bool(1, 4) {
            let legacy = slot_path(&target, BackupSlot::Legacy);
            if !legacy.exists() {
                let legacy_payload = format!("hexu-bin-seed{seed}-legacy-{step}").into_bytes();
                let legacy_mtime = if rng.next_bool(2, 3) {
                    clock_secs
                } else {
                    clock_secs.saturating_sub(2)
                };
                write_file_with_mtime(&legacy, &legacy_payload, legacy_mtime);
                valid_payloads.insert(legacy_payload);
            }
        }

        // Random subset of numbered slots currently held open by running old processes.
        let mut held_slots: BTreeSet<PathBuf> = BTreeSet::new();
        let force_exhaustion = rng.next_bool(1, 16);
        for n in 0..DEFAULT_NUMBERED_SLOT_COUNT {
            let slot = slot_path(&target, BackupSlot::Numbered(n));
            if force_exhaustion || rng.next_bool(1, 3) {
                if !slot.exists() {
                    let old_payload =
                        format!("hexu-bin-seed{seed}-old-{step}-slot{n}").into_bytes();
                    let old_mtime = if rng.next_bool(1, 2) {
                        clock_secs
                    } else {
                        clock_secs.saturating_sub(2 * (1 + rng.next_range(3)))
                    };
                    write_file_with_mtime(&slot, &old_payload, old_mtime);
                    valid_payloads.insert(old_payload);
                }
                held_slots.insert(slot);
            }
        }

        // Recover before starting a replacement (matching production `swap`).
        if !target.exists() {
            let expected = oracle_select_recovery(&target);
            let actual = select_recovery_backup(&target);
            assert_eq!(
                actual, expected,
                "seed={seed} step={step}: select_recovery_backup drifted from oracle"
            );
            recoveries.push(
                actual
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned()),
            );
            recover_executable(&target).unwrap();
        }
        assert!(
            target.is_file(),
            "seed={seed} step={step}: target must exist after pre-swap recovery"
        );
        let pre_swap_bytes = fs::read(&target).unwrap();
        assert!(
            valid_payloads.contains(&pre_swap_bytes),
            "seed={seed} step={step}: corrupted target before swap"
        );

        let staged = tmp.path().join(format!("staged-{step}.exe"));
        let next_payload = format!("hexu-bin-seed{seed}-v{step}").into_bytes();
        write_file_with_mtime(&staged, &next_payload, clock_secs);
        valid_payloads.insert(next_payload.clone());

        let hard_link_supported = rng.next_bool(1, 2);
        let fault_mode = rng.next_range(5);
        // 0: clean swap
        // 1: power loss right after rename(target -> aside) (FAT32 two-rename window)
        // 2: install rename fails, rollback rename succeeds
        // 3: install rename fails AND rollback rename fails (backup retained for next-start recovery)
        // 4: move-original rename fails (original intact)

        let swap_clock = clock_secs;
        let swap_result = swap_executable_with(
            &staged,
            &target,
            |p| p.try_exists(),
            |old| {
                if held_slots.contains(old) {
                    return false;
                }
                old.symlink_metadata().is_err() || fs::remove_file(old).is_ok()
            },
            |src, dst| {
                if !hard_link_supported {
                    return Err(io::Error::new(
                        io::ErrorKind::Unsupported,
                        "FAT32 does not support hard links",
                    ));
                }
                fs::hard_link(src, dst)
            },
            |from, to| {
                let moving_target_to_backup = from == target;
                let installing_staged = from == staged && to == target;
                let restoring_backup = to == target && from != staged;

                if moving_target_to_backup && fault_mode == 4 {
                    return Err(io::Error::from_raw_os_error(
                        WIN_ERROR_SHARING_VIOLATION as i32,
                    ));
                }
                if installing_staged && matches!(fault_mode, 1..=3) {
                    return Err(io::Error::from_raw_os_error(WIN_ERROR_ACCESS_DENIED as i32));
                }
                if restoring_backup && matches!(fault_mode, 1 | 3) {
                    // Mode 1 simulates abrupt power loss between the two renames (no rollback ran).
                    // Mode 3 simulates rollback rename blocked by scanner/lock.
                    return Err(io::Error::from_raw_os_error(
                        WIN_ERROR_LOCK_VIOLATION as i32,
                    ));
                }
                fs::rename(from, to)?;
                // Pin quantized FAT32 mtime on the moved backup to test equal-mtime ties.
                if moving_target_to_backup {
                    let file = fs::OpenOptions::new().write(true).open(to)?;
                    file.set_modified(UNIX_EPOCH + Duration::from_secs(swap_clock))?;
                }
                Ok(())
            },
            |p| fs::remove_file(p),
        );

        match swap_result {
            Ok(state) => {
                assert_eq!(state, ReplacementState::Completed);
                completed_swaps += 1;
                assert_eq!(
                    fs::read(&target).unwrap(),
                    next_payload,
                    "seed={seed} step={step}: completed swap must install staged binary"
                );
                // Sweep unheld backups after a successful swap, matching `replace_executable`.
                for old in set_aside(&target) {
                    if !held_slots.contains(&old) {
                        let _ = fs::remove_file(old);
                    }
                }
            }
            Err(_) => {
                aborted_swaps += 1;
                let _ = fs::remove_file(&staged);
                // If target was left absent (power loss or failed restore), next startup must
                // recover deterministically without losing the binary!
                if !target.exists() {
                    let expected = oracle_select_recovery(&target);
                    let actual = select_recovery_backup(&target);
                    assert_eq!(
                        actual, expected,
                        "seed={seed} step={step}: post-crash backup selection mismatch"
                    );
                    assert!(
                        actual.is_some(),
                        "seed={seed} step={step}: binary lost after interrupted replacement!"
                    );
                    recoveries.push(
                        actual
                            .as_ref()
                            .and_then(|p| p.file_name())
                            .map(|n| n.to_string_lossy().into_owned()),
                    );
                    recover_executable(&target).unwrap();
                }
            }
        }

        // Invariant: target MUST exist and hold a valid, uncorrupted binary after every step.
        assert!(
            target.is_file(),
            "seed={seed} step={step}: target missing after step + recovery"
        );
        let current_bytes = fs::read(&target).unwrap();
        assert!(
            valid_payloads.contains(&current_bytes),
            "seed={seed} step={step}: target binary corrupted"
        );
    }

    SeedTrace {
        final_binary: fs::read(&target).unwrap(),
        recoveries,
        completed_swaps,
        aborted_swaps,
    }
}

#[test]
fn recovery_dst_64_seeds_zero_binary_loss_and_deterministic_backup_selection() {
    let mut total_completed = 0u32;
    let mut total_aborted = 0u32;
    let mut total_recoveries = 0usize;

    for seed in 0u64..64 {
        let trace_a = run_recovery_schedule(seed);
        let trace_b = run_recovery_schedule(seed);
        assert_eq!(
            trace_a, trace_b,
            "seed={seed}: recovery schedule must be 100% deterministic across replays"
        );
        total_completed += trace_a.completed_swaps;
        total_aborted += trace_a.aborted_swaps;
        total_recoveries += trace_a.recoveries.len();
    }

    assert!(
        total_completed > 0,
        "expected completed swaps across 64 seeds"
    );
    assert!(total_aborted > 0, "expected faulted swaps across 64 seeds");
    assert!(
        total_recoveries > 0,
        "expected interrupted power-loss recoveries across 64 seeds"
    );
}

#[test]
fn fat32_equal_mtime_tiebreak_and_directory_safety() {
    let tmp = tempfile::tempdir().unwrap();
    let target = tmp.path().join("hexu.exe");
    let fat32_ts = 1_700_000_000u64;

    // Create every slot (Legacy + 0..10) with the exact same 2-second FAT32 timestamp.
    let legacy = slot_path(&target, BackupSlot::Legacy);
    write_file_with_mtime(&legacy, b"legacy", fat32_ts);
    for n in (0..DEFAULT_NUMBERED_SLOT_COUNT).rev() {
        let slot = slot_path(&target, BackupSlot::Numbered(n));
        write_file_with_mtime(&slot, format!("slot-{n}").as_bytes(), fat32_ts);
        assert_eq!(
            select_recovery_backup(&target),
            Some(slot),
            "equal mtime must pick ascending numbered slot {n}"
        );
    }

    // Removing slots 0..9 in order must walk strictly 0 -> 1 -> ... -> 9 -> Legacy.
    for n in 0..DEFAULT_NUMBERED_SLOT_COUNT {
        let slot = slot_path(&target, BackupSlot::Numbered(n));
        assert_eq!(select_recovery_backup(&target), Some(slot.clone()));
        fs::remove_file(&slot).unwrap();
    }
    assert_eq!(select_recovery_backup(&target), Some(legacy.clone()));

    // A stray directory at `.hexu.exe.0.old` with a newer mtime must NOT be picked over a real file.
    let stray_dir = slot_path(&target, BackupSlot::Numbered(0));
    fs::create_dir(&stray_dir).unwrap();
    assert_eq!(select_recovery_backup(&target), Some(legacy.clone()));

    // Recovering brings the legacy binary back and preserves its payload.
    recover_executable(&target).unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"legacy");
    assert!(!legacy.exists());
}

fn for_each_permutation<T: Clone>(items: &[T], mut visit: impl FnMut(&[T])) {
    let mut buf = items.to_vec();
    let n = buf.len();
    let mut c = vec![0usize; n];
    visit(&buf);
    let mut i = 0;
    while i < n {
        if c[i] < i {
            if i % 2 == 0 {
                buf.swap(0, i);
            } else {
                buf.swap(c[i], i);
            }
            visit(&buf);
            c[i] += 1;
            i = 0;
        } else {
            c[i] = 0;
            i += 1;
        }
    }
}

fn rel(tag: &str, draft: bool, prerelease: bool, assets: &[&str]) -> Json {
    json!({
        "tag_name": tag,
        "draft": draft,
        "prerelease": prerelease,
        "assets": assets.iter().map(|a| json!({ "name": a })).collect::<Vec<_>>(),
    })
}

#[test]
fn release_selection_ranking_overflow_and_feed_routing_parity() {
    // 1. Canonical updates.selection v1 vectors: 6! = 720 permutations on UI track.
    let ui_asset = "hexu-ui-windows-x64.exe";
    let ui_mixed = [
        rel("v0.23.0-hexu-12", false, false, &[ui_asset]),
        rel("hexu-ui-v1.0.0", false, false, &[ui_asset]),
        rel("hexu-ui-v1.0.1", false, false, &["other-asset"]),
        rel("hexu-ui-v1.0.2-rc1", false, true, &[ui_asset]),
        rel("hexu-ui-v9.9.9", true, false, &[ui_asset]),
        rel(
            "hexu-ui-v18446744073709551616.0.0",
            false,
            false,
            &[ui_asset],
        ),
    ];
    let mut perms = 0usize;
    for_each_permutation(&ui_mixed, |perm| {
        perms += 1;
        assert_eq!(
            select_from_list(perm, ui_asset, "ui"),
            Some("hexu-ui-v1.0.0"),
            "UI track mismatch on perm {perms}"
        );
    });
    assert_eq!(perms, 720);

    // 2. Equal-rank byte-order tie breaking (5! = 120 permutations, feed-order independent).
    let tie_entries = [
        rel("hexu-ui-v1.2.3", false, false, &[ui_asset]),
        rel("hexu-ui-v01.2.3", false, false, &[ui_asset]),
        rel("hexu-ui-v1.02.3", false, false, &[ui_asset]),
        rel("hexu-ui-v1.2.3-rc", false, false, &[ui_asset]),
        rel("hexu-ui-v1.2.3", false, false, &[ui_asset]),
    ];
    for_each_permutation(&tie_entries, |perm| {
        assert_eq!(
            select_from_list(perm, ui_asset, "ui"),
            Some("hexu-ui-v01.2.3")
        );
    });

    // 3. u64::MAX acceptance vs u64::MAX + 1 overflow rejection across all 5 tracks + Any.
    assert!(safe_tag("hexu-v18446744073709551615.0.0"));
    assert!(is_hexu_tag("hexu-v18446744073709551615.0.0"));
    assert!(is_ui_tag("hexu-ui-v18446744073709551615.0.0"));
    assert!(is_packages_tag("hexu-packages-v18446744073709551615.0.0"));
    assert!(is_server_tag("hexu-server-v18446744073709551615.0.0"));
    assert!(is_installer_tag("hexu-installer-v18446744073709551615.0.0"));
    assert!(is_valid_release_tag("hexu-v18446744073709551615.0.0"));
    assert!(is_canonical_component_tag("hexu-v18446744073709551615.0.0"));
    assert!(is_canonical_component_tag("hexu-installer-v1.0.6"));
    assert!(!is_canonical_component_tag("v1.0.6"));
    assert!(!is_valid_release_tag("hexu-v18446744073709551616.0.0"));
    assert!(!is_valid_release_tag(
        "hexu-packages-v18446744073709551616.0.0"
    ));
    assert!(!is_valid_release_tag(
        "hexu-server-v18446744073709551616.0.0"
    ));
    assert!(!is_valid_release_tag(
        "hexu-installer-v18446744073709551616.0.0"
    ));
    assert!(!is_valid_release_tag("v1.0.0-99999999999999999999999"));
    assert!(!is_valid_release_tag("hexu-v"));
    assert!(!is_valid_release_tag("../hexu-v1.0.0"));
    assert_eq!(
        compare_release_rank("hexu-v18446744073709551615.0.0", "hexu-v1.0.0"),
        Some(std::cmp::Ordering::Greater)
    );
    assert_eq!(
        compare_release_rank("hexu-v18446744073709551616.0.0", "hexu-v1.0.0"),
        None
    );
    assert_eq!(
        compare_release_tags("hexu-installer-v01.0.6", "hexu-installer-v1.0.6"),
        Some(std::cmp::Ordering::Greater)
    );

    let cli_boundary = [
        rel(
            "hexu-v18446744073709551616.0.0",
            false,
            false,
            &["hexu-windows-x64.exe"],
        ),
        rel(
            "hexu-v18446744073709551615.0.0",
            false,
            false,
            &["hexu-windows-x64.exe"],
        ),
        rel("hexu-v1.2.3-0", false, false, &["hexu-windows-x64.exe"]),
    ];
    for_each_permutation(&cli_boundary, |perm| {
        assert_eq!(
            select_from_list(perm, "hexu-windows-x64.exe", "hexu"),
            Some("hexu-v18446744073709551615.0.0")
        );
    });

    let installer_boundary = [
        rel(
            "hexu-installer-v18446744073709551616.0.0",
            false,
            false,
            &["hexu-installer.exe"],
        ),
        rel(
            "hexu-installer-v1.0.6",
            false,
            false,
            &["hexu-installer.exe"],
        ),
        rel("v99.0.0", false, false, &["hexu-installer.exe"]),
    ];
    for_each_permutation(&installer_boundary, |perm| {
        assert_eq!(
            select_from_list(perm, "hexu-installer.exe", "installer"),
            Some("hexu-installer-v1.0.6")
        );
        assert_eq!(
            select_from_list(perm, "hexu-installer.exe", "any"),
            Some("hexu-installer-v1.0.6")
        );
    });

    // 4. Daemon track selects canonical hexu-server-v* over legacy v* and ignores drafts/overflow.
    let daemon_candidates = vec![
        "hexu-server-windows-x64.exe".to_owned(),
        "hexud-windows-x64.exe".to_owned(),
    ];
    let daemon_entries = [
        rel("v99.0.0-hexu-1", false, false, &["hexud-windows-x64.exe"]),
        rel(
            "hexu-server-v0.24.0-2",
            false,
            false,
            &["hexu-server-windows-x64.exe", "hexud-windows-x64.exe"],
        ),
        rel(
            "hexu-server-v0.24.0-10",
            false,
            false,
            &["hexu-server-windows-x64.exe"],
        ),
        rel(
            "hexu-server-v18446744073709551616.0.0",
            false,
            false,
            &["hexu-server-windows-x64.exe"],
        ),
        rel(
            "hexu-server-v9.9.9",
            true,
            false,
            &["hexu-server-windows-x64.exe"],
        ),
    ];
    for_each_permutation(&daemon_entries, |perm| {
        assert_eq!(
            select_daemon_from_list(perm, &daemon_candidates),
            Some(ReleaseTarget {
                repo: SERVER_REPO.to_owned(),
                tag: "hexu-server-v0.24.0-10".to_owned(),
                asset: "hexu-server-windows-x64.exe".to_owned(),
            })
        );
    });

    // 5. Desktop package inventory & PACKAGES_REPO vs UI_REPO routing parity.
    for pkg_asset in [
        "hexu-ui-linux-x64.AppImage",
        "hexu-ui-linux-x64.flatpak",
        "hexu-ui-macos.dmg",
    ] {
        assert!(is_desktop_package(pkg_asset), "{pkg_asset}");
        assert!(
            !is_desktop_package(&format!("{pkg_asset}.sha256")),
            "checksum sidecar must not match desktop package inventory directly"
        );
    }
    for non_pkg in [
        "hexu-ui-windows-x64.exe",
        "hexu-ui-linux-x64",
        "hexu-windows-x64.exe",
        "custom.AppImage",
        "",
    ] {
        assert!(!is_desktop_package(non_pkg), "{non_pkg}");
    }

    let pkg_v18 = [rel(
        "hexu-packages-v1.1.18",
        false,
        false,
        &["hexu-ui-linux-x64.AppImage"],
    )];
    let ui_v18 = [rel(
        "hexu-ui-v1.1.18",
        false,
        false,
        &["hexu-ui-linux-x64.AppImage"],
    )];
    let ui_v19 = [rel(
        "hexu-ui-v1.1.19",
        false,
        false,
        &["hexu-ui-linux-x64.AppImage"],
    )];
    assert_eq!(
        select_ui_from_lists(&pkg_v18, &ui_v18, "hexu-ui-linux-x64.AppImage"),
        Some(ReleaseTarget {
            repo: PACKAGES_REPO.to_owned(),
            tag: "hexu-packages-v1.1.18".to_owned(),
            asset: "hexu-ui-linux-x64.AppImage".to_owned(),
        })
    );
    assert_eq!(
        select_ui_from_lists(&pkg_v18, &ui_v19, "hexu-ui-linux-x64.AppImage"),
        Some(ReleaseTarget {
            repo: UI_REPO.to_owned(),
            tag: "hexu-ui-v1.1.19".to_owned(),
            asset: "hexu-ui-linux-x64.AppImage".to_owned(),
        })
    );

    // Integrity error in PACKAGES_REPO surfaces immediately (no fallback to UI_REPO).
    let mut probed = Vec::new();
    let err =
        resolve_ui_latest_fallback("hexu-ui-linux-x64.flatpak", "hexu-ui-v1.1.18", |r, t, _| {
            probed.push((r.to_owned(), t.to_owned()));
            Err(fs_ops::InstallerError::new("checksum", "bad sha256"))
        })
        .unwrap_err();
    assert_eq!(err.kind, "checksum");
    assert_eq!(
        probed,
        vec![(PACKAGES_REPO.to_owned(), "hexu-packages-v1.1.18".to_owned())]
    );

    // Unsafe tag is rejected without probing either repo.
    let mut probed = Vec::new();
    assert_eq!(
        resolve_ui_latest_fallback("hexu-ui-macos.dmg", "../bad", |r, t, _| {
            probed.push((r.to_owned(), t.to_owned()));
            Ok(Some("0".repeat(64)))
        })
        .unwrap(),
        None
    );
    assert!(probed.is_empty());
}

#[test]
fn power_hygiene_bounded_backoff_and_rename_retry_budget() {
    // 1. Command wait backoff reduces 30s wait wakeups by >95% vs fixed 10ms (3,000 wakeups).
    let mut cmd_backoff = RetryState::new(COMMAND_WAIT_BACKOFF, 0);
    let mut simulated = Duration::ZERO;
    let mut wakeups = 0usize;
    let budget = Duration::from_secs(30);
    while simulated < budget {
        let remaining = budget - simulated;
        let delay = cmd_backoff.next_delay().unwrap().min(remaining);
        assert!(delay >= MIN_BACKOFF_DELAY);
        assert!(delay <= COMMAND_WAIT_BACKOFF.max_delay);
        simulated += delay;
        wakeups += 1;
    }
    assert!(
        wakeups <= 130,
        "expected bounded backoff <= 130 wakeups over 30s (vs 3,000 fixed 10ms), got {wakeups}"
    );

    // 2. Rename retry backoff obeys updates.replacement v1 codes (5, 32, 33) and 5,000ms deadline.
    for code in [
        WIN_ERROR_ACCESS_DENIED,
        WIN_ERROR_SHARING_VIOLATION,
        WIN_ERROR_LOCK_VIOLATION,
    ] {
        let mut elapsed = Duration::ZERO;
        let mut sleeps = Vec::new();
        for attempt in 0..64u32 {
            let Some(delay) = rename_retry_delay(Some(code as i32), elapsed, attempt) else {
                break;
            };
            assert!(delay >= MIN_BACKOFF_DELAY);
            assert!(delay <= RENAME_RETRY_MAX_DELAY);
            assert!(elapsed + delay <= Duration::from_millis(RETRY_DEADLINE_MS));
            sleeps.push(delay);
            elapsed += delay;
        }
        assert_eq!(elapsed, Duration::from_millis(RETRY_DEADLINE_MS));
        assert_eq!(sleeps[0], Duration::from_millis(100));
        assert_eq!(sleeps[1], Duration::from_millis(200));
        assert_eq!(sleeps[2], Duration::from_millis(400));
        assert_eq!(sleeps[3], Duration::from_millis(500));
        assert!(
            sleeps.len() <= 13,
            "bounded rename backoff must stay <= 13 wakeups over 5s (vs 50 fixed 100ms), got {}",
            sleeps.len()
        );
        // Exclusive deadline boundary: elapsed == 5_000ms surfaces error immediately.
        assert_eq!(
            rename_retry_delay(
                Some(code as i32),
                Duration::from_millis(RETRY_DEADLINE_MS),
                0
            ),
            None
        );
    }

    // Non-retryable error code (e.g. ERROR_FILE_NOT_FOUND = 2) surfaces immediately with 0 sleeps.
    assert_eq!(rename_retry_delay(Some(2), Duration::ZERO, 0), None);
    let mut attempts = 0u32;
    let mut slept = Vec::new();
    let err = retry_scanned_with::<()>(
        || {
            attempts += 1;
            Err(io::Error::from_raw_os_error(2))
        },
        |d| slept.push(d),
    )
    .unwrap_err();
    assert_eq!(err.raw_os_error(), Some(2));
    assert_eq!(attempts, 1);
    assert!(slept.is_empty());

    // Transient sharing violation resolves cleanly after bounded retries.
    let mut tries = 0u32;
    let mut delays = Vec::new();
    let ok = retry_scanned_with(
        || {
            tries += 1;
            if tries < 3 {
                Err(io::Error::from_raw_os_error(
                    WIN_ERROR_SHARING_VIOLATION as i32,
                ))
            } else {
                Ok("renamed")
            }
        },
        |d| delays.push(d),
    )
    .unwrap();
    assert_eq!(ok, "renamed");
    assert_eq!(
        delays,
        vec![Duration::from_millis(100), Duration::from_millis(200)]
    );

    // 3. HTTP_RETRY_BACKOFF matches hexu-network::BackoffPolicy hygiene.
    let mut http_a = RetryState::new(
        HTTP_RETRY_BACKOFF,
        seed_from_str("https://github.com/hexuai"),
    );
    let mut http_b = RetryState::new(
        HTTP_RETRY_BACKOFF,
        seed_from_str("https://github.com/hexuai"),
    );
    let mut http_delays = Vec::new();
    while let Some(d) = http_a.next_delay() {
        assert_eq!(http_b.next_delay(), Some(d));
        assert!(d >= MIN_BACKOFF_DELAY && d <= HTTP_RETRY_BACKOFF.max_delay);
        http_delays.push(d);
    }
    assert_eq!(http_delays.len(), 2);
    assert!(
        http_delays[0] >= Duration::from_millis(200)
            && http_delays[0] <= Duration::from_millis(250)
    );
    assert!(
        http_delays[1] >= Duration::from_millis(400)
            && http_delays[1] <= Duration::from_millis(500)
    );

    // Extreme shift / zero-floor safety check.
    let extreme = BackoffPolicy {
        initial_delay: Duration::ZERO,
        max_delay: Duration::ZERO,
        max_attempts: None,
        jitter_ratio_bps: u16::MAX,
    };
    assert_eq!(
        extreme.delay_for_attempt(u32::MAX, u64::MAX),
        MIN_BACKOFF_DELAY
    );
}

#[test]
fn windows_path_junction_and_paseo_home_core_parity() {
    use hexu_installer::fs_ops::paseo_home;
    use hexu_paseo_home_plugin::paths as core_paths;

    let samples = [
        (r"C:\Windows\System32", r"C:\Users\Ada Lovelace\.local\bin\"),
        (
            r#"c:\users\ada lovelace\.local\bin\"#,
            r"C:/Users/Ada Lovelace/.local/bin",
        ),
        (";; ;", r"D:/"),
        (r"d:\", r"D:\"),
        (r"C:\Tools", ""),
    ];
    for (existing, bin_dir) in samples {
        assert_eq!(
            win_system::merge_windows_path(existing, bin_dir),
            core_paths::merge_windows_path(existing, bin_dir)
        );
        assert_eq!(
            win_system::normalize_windows_path_key(bin_dir),
            core_paths::normalize_windows_path_key(bin_dir)
        );
        assert_eq!(
            win_system::format_windows_path_entry(bin_dir),
            core_paths::format_windows_path_entry(bin_dir)
        );
    }

    for raw in [
        r"\\?\C:\Users\Jane\.paseo\",
        r"\\?\UNC\server\share\dir\",
        r"C:/Users/Jane & !Bob%/.paseo/",
        r"\\?\D:\",
    ] {
        assert_eq!(
            paseo_home::strip_verbatim_prefix_str(raw),
            core_paths::strip_verbatim_prefix(raw).as_ref()
        );
        assert_eq!(
            paseo_home::normalize_windows_path(raw),
            core_paths::normalize_windows_path(raw)
        );
    }

    let mut seen = BTreeMap::new();
    for target in [r"C:/Users/Jane & !Bob%/.paseo/", r"\\?\D:\"] {
        let inst = paseo_home::build_junction_reparse_buffer(target).unwrap();
        let core = core_paths::build_junction_reparse_buffer(target).unwrap();
        assert_eq!(inst, core);
        seen.insert(target, inst.len());
    }
    assert_eq!(seen.len(), 2);
}
