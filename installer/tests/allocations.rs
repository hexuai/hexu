//! Release zero-allocation gate for the Windows installer (`hexu-installer`).
//!
//! Proves with a counting `#[global_allocator]` and a positive `Box` control
//! that 4,096 warmed replays of every Core-bound hot policy path perform
//! 0 Rust allocation calls and request 0 bytes:
//! - `updates.selection` v1 (`package_feed`, `next_asset_source`,
//!   `is_desktop_package`, `safe_tag`, `is_hexu_tag`, `is_packages_tag`,
//!   `is_server_tag`, release selection & rank comparisons)
//! - `updates.replacement` v1 (`select_backup_slot`, `select_recovery_backup`,
//!   `transition`/`effect` stepping, `should_retry_rename`, `retry_decision`,
//!   `rename_retry_delay`, `retry_scanned_with`, direct `swap_executable_with`)
//! - `host.paseo-home` v1 (`same_windows_path`, `is_windows_drive_root`,
//!   `non_blank`, borrowed `strip_verbatim_prefix`, `resolve`, `preflight`,
//!   `evaluate`)
//! - `host.hexu-home` v1 (`resolve_source`, `resolve_paseo_home`,
//!   `preflight_paseo_home`, `evaluate_paseo_home`)
//! - `hexu_network::{BackoffPolicy, RetryState, policy}` delay & retryability
//!   calculations (`HTTP_RETRY_BACKOFF`, `COMMAND_WAIT_BACKOFF`,
//!   `RENAME_RETRY_MAX_DELAY`, overflow/floor bounds, scalar policy rules)

use hexu_home_api::{
    ConflictProbe, HEXU_HOME, HexuHomeService, HexuHomeSource, HomeProbe, HomeSelection,
    PASEO_HOME, PaseoHomeService, PreflightStatus,
};
use hexu_installer::{
    backoff::{BackoffPolicy, MAX_JITTER_BPS, MIN_BACKOFF_DELAY, RetryState, seed_from_str},
    fs_ops::{
        COMMAND_WAIT_BACKOFF, RENAME_RETRY_MAX_DELAY, backup_slots, has_secret_pattern,
        is_safe_archive_entry_path, paseo_home, rename_retry_delay, retry_scanned_with,
        swap_executable_with,
    },
    init_core_services,
    net::{
        HTTP_RETRY_BACKOFF, MAX_DOWNLOAD_BYTES, MAX_RETRY_AFTER_DELAY, RedirectRejectReason,
        RetryClass, check_response_byte_limit, clamp_retry_delay, classify_http_status,
        classify_io_error_kind, compare_release_rank, compare_release_tags,
        is_canonical_component_tag, is_desktop_package, is_hexu_tag, is_installer_tag,
        is_packages_tag, is_server_tag, is_ui_tag, is_valid_release_tag, parse_retry_after_at,
        safe_tag, validate_redirect_target,
    },
};
use hexu_network::policy as net_policy;
use hexu_paseo_home_plugin::{
    PaseoHomePlugin,
    paths::{is_windows_drive_root, non_blank, strip_verbatim_prefix},
};
use hexu_plugin_api::{
    host::{Catalog, Context, Exports, Plugin},
    registry::{Deployment, Instance, Need, Registry},
};
use hexu_updates_replacement_api::{
    BackupCandidate, BackupSlot, DEFAULT_NUMBERED_SLOT_COUNT, RETRY_DEADLINE_MS, RETRY_INTERVAL_MS,
    ReplacementEvent, ReplacementState, RetryDecision, SlotProbe, StepEffect, UPDATES_REPLACEMENT,
    UpdatesReplacementService, WIN_ERROR_ACCESS_DENIED, WIN_ERROR_LOCK_VIOLATION,
    WIN_ERROR_SHARING_VIOLATION,
};
use hexu_updates_replacement_plugin::UpdatesReplacementPlugin;
use hexu_updates_selection_api::{
    AssetLookupOutcome, NextAssetAction, PackageFeed, ReleaseCandidate, ReleaseChannel,
    ReleaseComponent, UPDATES_SELECTION, UpdatesSelectionService,
};
use hexu_updates_selection_plugin::UpdatesSelectionPlugin;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    borrow::Cow,
    cell::Cell,
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet},
    hint::black_box,
    io,
    num::NonZeroU32,
    path::Path,
    sync::{Arc, OnceLock},
    time::Duration,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Allocations {
    calls: usize,
    bytes: usize,
}

thread_local! {
    static COUNTS: Cell<Option<Allocations>> = const { Cell::new(None) };
}

fn record(bytes: usize) {
    let _ = COUNTS.try_with(|counts| {
        if let Some(mut sample) = counts.get() {
            sample.calls += 1;
            sample.bytes += bytes;
            counts.set(Some(sample));
        }
    });
}

fn measure(operation: impl FnOnce()) -> Allocations {
    struct StopCounting;
    impl Drop for StopCounting {
        fn drop(&mut self) {
            COUNTS.set(None);
        }
    }

    assert!(COUNTS.get().is_none(), "nested allocation measurement");
    COUNTS.set(Some(Allocations::default()));
    let _stop = StopCounting;
    operation();
    COUNTS.get().unwrap()
}

struct Counting;

#[global_allocator]
static ALLOCATOR: Counting = Counting;

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(layout.size());
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record(layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record(new_size);
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

const REPLAYS: usize = 4_096;

const HOST_CONSUMER_ID: &str = "hexu-installer-alloc-host";
const PASEO_HOME_INSTANCE_ID: &str = "paseo-home";
const UPDATES_SELECTION_INSTANCE_ID: &str = "updates-selection";
const UPDATES_REPLACEMENT_INSTANCE_ID: &str = "updates-replacement";

const HEXU_HOME_SERVICE: &str = "host.hexu-home";
const PASEO_HOME_SERVICE: &str = "host.paseo-home";
const UPDATES_SELECTION_SERVICE: &str = "updates.selection";
const UPDATES_REPLACEMENT_SERVICE: &str = "updates.replacement";

struct BoundHandles {
    hexu_home: Arc<dyn HexuHomeService>,
    paseo_home: Arc<dyn PaseoHomeService>,
    updates_selection: Arc<dyn UpdatesSelectionService>,
    updates_replacement: Arc<dyn UpdatesReplacementService>,
}

struct BoundCoreHarness {
    _registry: Registry<Exports>,
    handles: BoundHandles,
}

impl BoundCoreHarness {
    fn mount() -> Self {
        struct HostPlugin {
            slot: Arc<OnceLock<BoundHandles>>,
        }

        impl Plugin for HostPlugin {
            fn id(&self) -> &'static str {
                HOST_CONSUMER_ID
            }

            fn mount(&self, context: Context<'_>) -> io::Result<Exports> {
                let handles = BoundHandles {
                    hexu_home: context.require(HEXU_HOME)?,
                    paseo_home: context.require(PASEO_HOME)?,
                    updates_selection: context.require(UPDATES_SELECTION)?,
                    updates_replacement: context.require(UPDATES_REPLACEMENT)?,
                };
                self.slot.set(handles).map_err(|_| {
                    io::Error::new(io::ErrorKind::AlreadyExists, "alloc host already mounted")
                })?;
                Ok(Exports::default())
            }
        }

        let v1 = NonZeroU32::new(1).unwrap();
        let need = |provider: &str| Need {
            version: v1,
            provider: Some(provider.into()),
            optional: false,
        };
        let provider = |id: &str, plugin: &str, service: &str| Instance {
            id: id.into(),
            plugin: plugin.into(),
            provides: BTreeMap::from([(service.into(), v1)]),
            needs: BTreeMap::new(),
        };

        let slot = Arc::new(OnceLock::new());
        let mut catalog = Catalog::default();
        catalog
            .register(PaseoHomePlugin)
            .expect("register paseo-home");
        catalog
            .register(UpdatesSelectionPlugin)
            .expect("register updates-selection");
        catalog
            .register(UpdatesReplacementPlugin)
            .expect("register updates-replacement");
        catalog
            .register(HostPlugin {
                slot: Arc::clone(&slot),
            })
            .expect("register alloc host");

        let deployment = Deployment {
            instances: vec![
                Instance {
                    id: PASEO_HOME_INSTANCE_ID.into(),
                    plugin: "paseo-home".into(),
                    provides: BTreeMap::from([
                        (HEXU_HOME_SERVICE.into(), v1),
                        (PASEO_HOME_SERVICE.into(), v1),
                    ]),
                    needs: BTreeMap::new(),
                },
                provider(
                    UPDATES_SELECTION_INSTANCE_ID,
                    "updates-selection",
                    UPDATES_SELECTION_SERVICE,
                ),
                provider(
                    UPDATES_REPLACEMENT_INSTANCE_ID,
                    "updates-replacement",
                    UPDATES_REPLACEMENT_SERVICE,
                ),
                Instance {
                    id: HOST_CONSUMER_ID.into(),
                    plugin: HOST_CONSUMER_ID.into(),
                    provides: BTreeMap::new(),
                    needs: BTreeMap::from([
                        (HEXU_HOME_SERVICE.into(), need(PASEO_HOME_INSTANCE_ID)),
                        (PASEO_HOME_SERVICE.into(), need(PASEO_HOME_INSTANCE_ID)),
                        (
                            UPDATES_SELECTION_SERVICE.into(),
                            need(UPDATES_SELECTION_INSTANCE_ID),
                        ),
                        (
                            UPDATES_REPLACEMENT_SERVICE.into(),
                            need(UPDATES_REPLACEMENT_INSTANCE_ID),
                        ),
                    ]),
                },
            ],
            pins: BTreeSet::from([
                PASEO_HOME_INSTANCE_ID.into(),
                UPDATES_SELECTION_INSTANCE_ID.into(),
                UPDATES_REPLACEMENT_INSTANCE_ID.into(),
                HOST_CONSUMER_ID.into(),
            ]),
        };

        let registry = catalog
            .start(deployment)
            .expect("built-in hexu-core services must bind");
        drop(catalog);
        let handles = Arc::into_inner(slot)
            .expect("host plugin dropped with catalog")
            .into_inner()
            .expect("host plugin mounted");
        Self {
            _registry: registry,
            handles,
        }
    }

    fn hexu_home(&self) -> &dyn HexuHomeService {
        self.handles.hexu_home.as_ref()
    }

    fn paseo_home(&self) -> &dyn PaseoHomeService {
        self.handles.paseo_home.as_ref()
    }

    fn updates_selection(&self) -> &dyn UpdatesSelectionService {
        self.handles.updates_selection.as_ref()
    }

    fn updates_replacement(&self) -> &dyn UpdatesReplacementService {
        self.handles.updates_replacement.as_ref()
    }
}

fn assert_positive_box_control() -> Allocations {
    let probe = measure(|| drop(black_box(Box::new(black_box(42_u64)))));
    assert_eq!(
        probe,
        Allocations { calls: 1, bytes: 8 },
        "positive Box control must observe 1 allocation call of 8 bytes"
    );
    probe
}

fn assert_zero_allocations(label: &str, mut replay: impl FnMut()) {
    // Warm up caches, static tables, and branch predictors before measuring.
    replay();
    let sample = measure(|| {
        for _ in 0..REPLAYS {
            replay();
        }
    });
    assert_eq!(
        sample,
        Allocations::default(),
        "{label} must perform 0 Rust allocation calls and 0 requested bytes across {REPLAYS} replays"
    );
    println!(
        "{REPLAYS} {label} replays: {} Rust allocation calls, {} requested bytes",
        sample.calls, sample.bytes,
    );
}

#[test]
fn windows_installer_core_bound_hot_policy_paths_allocate_nothing() {
    let control = assert_positive_box_control();
    println!(
        "positive Box control: {} Rust allocation call, {} requested bytes",
        control.calls, control.bytes,
    );

    // Initialize both the installer's internal Core service bindings and a matching
    // registry-bound harness for direct contract trait verification.
    init_core_services();
    let core = BoundCoreHarness::mount();

    // 1. UPDATES_SELECTION v1 (`package_feed`, `next_asset_source`,
    //    `is_desktop_package`, `safe_tag`, `is_hexu_tag`, `is_packages_tag`,
    //    `is_server_tag`, release selection & rank comparison).
    let selection = core.updates_selection();
    let release_candidates = [
        ReleaseCandidate {
            tag: "hexu-v1.0.0",
            draft: false,
            prerelease: false,
            has_required_asset: true,
        },
        ReleaseCandidate {
            tag: "hexu-v1.0.0-10",
            draft: false,
            prerelease: false,
            has_required_asset: true,
        },
        ReleaseCandidate {
            tag: "hexu-v18446744073709551616.0.0",
            draft: false,
            prerelease: false,
            has_required_asset: true,
        },
        ReleaseCandidate {
            tag: "hexu-v9.9.9",
            draft: true,
            prerelease: false,
            has_required_asset: true,
        },
        ReleaseCandidate {
            tag: "hexu-packages-v1.1.18",
            draft: false,
            prerelease: false,
            has_required_asset: true,
        },
        ReleaseCandidate {
            tag: "hexu-ui-v1.2.0",
            draft: false,
            prerelease: false,
            has_required_asset: true,
        },
        ReleaseCandidate {
            tag: "hexu-ui-v1.3.0-rc1",
            draft: false,
            prerelease: true,
            has_required_asset: true,
        },
        ReleaseCandidate {
            tag: "hexu-server-v0.23.2-1",
            draft: false,
            prerelease: false,
            has_required_asset: true,
        },
        ReleaseCandidate {
            tag: "hexu-installer-v1.0.6",
            draft: false,
            prerelease: false,
            has_required_asset: true,
        },
        ReleaseCandidate {
            tag: "hexu-installer-v1.0.7",
            draft: true,
            prerelease: false,
            has_required_asset: true,
        },
        ReleaseCandidate {
            tag: "v99.0.0-hexu-1",
            draft: false,
            prerelease: false,
            has_required_asset: true,
        },
    ];
    let max_u64_candidates = [
        ReleaseCandidate {
            tag: "hexu-v18446744073709551616.0.0",
            draft: false,
            prerelease: false,
            has_required_asset: true,
        },
        ReleaseCandidate {
            tag: "hexu-v18446744073709551615.0.0",
            draft: false,
            prerelease: false,
            has_required_asset: true,
        },
        ReleaseCandidate {
            tag: "hexu-v1.0.0",
            draft: false,
            prerelease: false,
            has_required_asset: true,
        },
    ];
    let feed_cases = [
        ("hexu-ui-linux-x64.AppImage", PackageFeed::PackagesRepo),
        ("hexu-ui-linux-x64.flatpak", PackageFeed::PackagesRepo),
        ("hexu-ui-macos.dmg", PackageFeed::PackagesRepo),
        (
            "hexu-ui-linux-x64.AppImage.sha256",
            PackageFeed::LegacyUiRepo,
        ),
        ("hexu-ui-windows-x64.exe", PackageFeed::LegacyUiRepo),
        ("hexu-ui-linux-x64", PackageFeed::LegacyUiRepo),
        ("hexu-windows-x64.exe", PackageFeed::LegacyUiRepo),
        ("", PackageFeed::LegacyUiRepo),
    ];
    let routing_matrix = [
        (
            PackageFeed::PackagesRepo,
            AssetLookupOutcome::Found,
            NextAssetAction::UseResult,
        ),
        (
            PackageFeed::PackagesRepo,
            AssetLookupOutcome::NotFound,
            NextAssetAction::FallbackLegacyUi,
        ),
        (
            PackageFeed::PackagesRepo,
            AssetLookupOutcome::TransientError,
            NextAssetAction::SurfaceError,
        ),
        (
            PackageFeed::PackagesRepo,
            AssetLookupOutcome::IntegrityError,
            NextAssetAction::SurfaceError,
        ),
        (
            PackageFeed::LegacyUiRepo,
            AssetLookupOutcome::Found,
            NextAssetAction::UseResult,
        ),
        (
            PackageFeed::LegacyUiRepo,
            AssetLookupOutcome::NotFound,
            NextAssetAction::SurfaceError,
        ),
        (
            PackageFeed::LegacyUiRepo,
            AssetLookupOutcome::TransientError,
            NextAssetAction::SurfaceError,
        ),
        (
            PackageFeed::LegacyUiRepo,
            AssetLookupOutcome::IntegrityError,
            NextAssetAction::SurfaceError,
        ),
    ];

    assert_zero_allocations("UPDATES_SELECTION v1", || {
        for &(asset, expected_feed) in &feed_cases {
            assert_eq!(selection.package_feed(black_box(asset)), expected_feed);
            assert_eq!(
                is_desktop_package(black_box(asset)),
                expected_feed == PackageFeed::PackagesRepo
            );
        }
        for &(feed, outcome, expected_action) in &routing_matrix {
            assert_eq!(
                selection.next_asset_source(black_box(feed), black_box(outcome)),
                expected_action
            );
        }

        assert!(safe_tag(black_box("hexu-v1.0.0-10")));
        assert!(safe_tag(black_box("v0.23.2_hexu-1")));
        assert!(!safe_tag(black_box("")));
        assert!(!safe_tag(black_box("..")));
        assert!(!safe_tag(black_box("v1/../../etc")));

        assert!(is_hexu_tag(black_box("hexu-v1.0.0-10")));
        assert!(!is_hexu_tag(black_box("hexu-v1.0.0-0")));
        assert!(!is_hexu_tag(black_box("hexu-ui-v1.0.0")));

        assert!(is_packages_tag(black_box("hexu-packages-v1.1.18-2")));
        assert!(!is_packages_tag(black_box("hexu-packages-v1.1.18-01")));
        assert!(!is_packages_tag(black_box("hexu-ui-v1.1.18")));

        assert!(is_server_tag(black_box("hexu-server-v0.23.2-1")));
        assert!(is_server_tag(black_box("v0.23.2-hexu-2")));
        assert!(!is_server_tag(black_box("hexu-v0.23.2-1")));

        assert!(is_ui_tag(black_box("hexu-ui-v1.2.0")));
        assert!(is_ui_tag(black_box("v0.23.2-hexu-2")));
        assert!(!is_ui_tag(black_box("hexu-v1.2.0")));

        assert!(is_installer_tag(black_box("hexu-installer-v1.0.6")));
        assert!(!is_installer_tag(black_box("v1.0.6")));

        assert!(is_canonical_component_tag(black_box(
            "hexu-installer-v1.0.6"
        )));
        assert!(!is_canonical_component_tag(black_box("v99.0.0-hexu-1")));

        assert!(is_valid_release_tag(black_box(
            "hexu-v18446744073709551615.0.0"
        )));
        assert!(!is_valid_release_tag(black_box(
            "hexu-v18446744073709551616.0.0"
        )));

        assert_eq!(
            selection.select_release(
                black_box(&release_candidates),
                black_box(ReleaseChannel::Stable),
            ),
            Some("hexu-ui-v1.2.0")
        );
        assert_eq!(
            compare_release_rank(
                black_box("hexu-ui-v1.1.18"),
                black_box("hexu-packages-v1.1.18"),
            ),
            Some(Ordering::Equal)
        );
        assert_eq!(
            compare_release_tags(black_box("hexu-ui-v01.2.3"), black_box("hexu-ui-v1.2.3")),
            Some(Ordering::Greater)
        );
    });

    assert_zero_allocations("UPDATES_SELECTION v1 select_release_for_component", || {
        assert_eq!(
            selection.select_release_for_component(
                black_box(&release_candidates),
                black_box(ReleaseChannel::Stable),
                black_box(ReleaseComponent::Cli),
            ),
            Some("hexu-v1.0.0-10")
        );
        assert_eq!(
            selection.select_release_for_component(
                black_box(&release_candidates),
                black_box(ReleaseChannel::Stable),
                black_box(ReleaseComponent::Ui),
            ),
            Some("hexu-ui-v1.2.0")
        );
        assert_eq!(
            selection.select_release_for_component(
                black_box(&release_candidates),
                black_box(ReleaseChannel::Prerelease),
                black_box(ReleaseComponent::Ui),
            ),
            Some("hexu-ui-v1.3.0-rc1")
        );
        assert_eq!(
            selection.select_release_for_component(
                black_box(&release_candidates),
                black_box(ReleaseChannel::Stable),
                black_box(ReleaseComponent::Server),
            ),
            Some("hexu-server-v0.23.2-1")
        );
        assert_eq!(
            selection.select_release_for_component(
                black_box(&release_candidates),
                black_box(ReleaseChannel::Stable),
                black_box(ReleaseComponent::Packages),
            ),
            Some("hexu-packages-v1.1.18")
        );
        assert_eq!(
            selection.select_release_for_component(
                black_box(&release_candidates),
                black_box(ReleaseChannel::Stable),
                black_box(ReleaseComponent::Installer),
            ),
            Some("hexu-installer-v1.0.6")
        );
        assert_eq!(
            selection.select_release_for_component(
                black_box(&release_candidates),
                black_box(ReleaseChannel::Stable),
                black_box(ReleaseComponent::Any),
            ),
            Some("hexu-ui-v1.2.0")
        );
        assert_eq!(
            selection.select_release_for_component(
                black_box(&max_u64_candidates),
                black_box(ReleaseChannel::Stable),
                black_box(ReleaseComponent::Cli),
            ),
            Some("hexu-v18446744073709551615.0.0")
        );
    });

    // 2. UPDATES_REPLACEMENT v1 (`select_backup_slot`, `select_recovery_backup`,
    //    `transition`/`effect` stepping, `should_retry_rename`, `retry_decision`,
    //    `rename_retry_delay`, `retry_scanned_with`, direct `swap_executable_with`).
    let replacement = core.updates_replacement();
    let slot_probes_available = [
        SlotProbe {
            slot: BackupSlot::Legacy,
            reclaimable: true,
        },
        SlotProbe {
            slot: BackupSlot::Numbered(0),
            reclaimable: false,
        },
        SlotProbe {
            slot: BackupSlot::Numbered(5),
            reclaimable: true,
        },
        SlotProbe {
            slot: BackupSlot::Numbered(2),
            reclaimable: true,
        },
    ];
    let slot_probes_exhausted = [
        SlotProbe {
            slot: BackupSlot::Legacy,
            reclaimable: true,
        },
        SlotProbe {
            slot: BackupSlot::Numbered(0),
            reclaimable: false,
        },
        SlotProbe {
            slot: BackupSlot::Numbered(1),
            reclaimable: false,
        },
    ];
    let recovery_candidates_tie = [
        BackupCandidate {
            slot: BackupSlot::Legacy,
            readable: true,
            modified_at: 1_700_000_000,
        },
        BackupCandidate {
            slot: BackupSlot::Numbered(9),
            readable: true,
            modified_at: 1_700_000_000,
        },
        BackupCandidate {
            slot: BackupSlot::Numbered(2),
            readable: true,
            modified_at: 1_700_000_000,
        },
        BackupCandidate {
            slot: BackupSlot::Numbered(0),
            readable: false,
            modified_at: 1_700_000_099,
        },
    ];
    let recovery_candidates_newer = [
        BackupCandidate {
            slot: BackupSlot::Numbered(0),
            readable: true,
            modified_at: 1_700_000_000,
        },
        BackupCandidate {
            slot: BackupSlot::Legacy,
            readable: true,
            modified_at: 1_700_000_002,
        },
    ];
    let staged_path = Path::new("staged.exe");
    let target_path = Path::new("hexu.exe");

    assert_zero_allocations("UPDATES_REPLACEMENT v1", || {
        // Choose backup slot (ascending numbered, never legacy).
        assert_eq!(
            replacement.select_backup_slot(black_box(&slot_probes_available)),
            Some(BackupSlot::Numbered(2))
        );
        assert_eq!(
            replacement.select_backup_slot(black_box(&slot_probes_exhausted)),
            None
        );

        // Select recovery backup (newest mtime wins; FAT32 ties prefer ascending numbered, legacy last).
        assert_eq!(
            replacement.select_recovery_backup(black_box(&recovery_candidates_tie)),
            Some(BackupSlot::Numbered(2))
        );
        assert_eq!(
            replacement.select_recovery_backup(black_box(&recovery_candidates_newer)),
            Some(BackupSlot::Legacy)
        );
        assert_eq!(
            backup_slots().count(),
            DEFAULT_NUMBERED_SLOT_COUNT as usize + 1
        );

        // State machine stepping across direct, hard-link, FAT32 fallback, rollback, and failure paths.
        let s = replacement.transition(ReplacementState::Start, ReplacementEvent::TargetAbsent);
        assert_eq!(s, ReplacementState::DirectInstall);
        assert_eq!(replacement.effect(s), StepEffect::RenameStagedToTarget);
        let s = replacement.transition(s, ReplacementEvent::InstallOk);
        assert_eq!(s, ReplacementState::Completed);
        assert_eq!(replacement.effect(s), StepEffect::FinishOk);

        let s = replacement.transition(ReplacementState::Start, ReplacementEvent::SlotAllocated);
        assert_eq!(s, ReplacementState::TryHardLink);
        assert_eq!(replacement.effect(s), StepEffect::TryHardLink);

        // Hard-link install error cleans up backup.
        let hl = replacement.transition(s, ReplacementEvent::HardLinkOk);
        assert_eq!(hl, ReplacementState::InstallAfterHardLink);
        let hl_err = replacement.transition(hl, ReplacementEvent::InstallErr);
        assert_eq!(hl_err, ReplacementState::FailedCleanupBackup);
        assert_eq!(replacement.effect(hl_err), StepEffect::RemoveBackupAndFail);

        // FAT32 move-to-backup -> install error -> restore ok / restore err.
        let mv = replacement.transition(s, ReplacementEvent::HardLinkErr);
        assert_eq!(mv, ReplacementState::MoveOriginalToBackup);
        assert_eq!(replacement.effect(mv), StepEffect::RenameTargetToBackup);
        let mv_err = replacement.transition(mv, ReplacementEvent::MoveOriginalErr);
        assert_eq!(mv_err, ReplacementState::FailedOriginalIntact);
        assert_eq!(replacement.effect(mv_err), StepEffect::FailOriginalIntact);

        let inst = replacement.transition(mv, ReplacementEvent::MoveOriginalOk);
        assert_eq!(inst, ReplacementState::InstallAfterMove);
        let restore = replacement.transition(inst, ReplacementEvent::InstallErr);
        assert_eq!(restore, ReplacementState::RestoreOriginal);
        assert_eq!(
            replacement.effect(restore),
            StepEffect::RenameBackupToTarget
        );
        assert_eq!(
            replacement.transition(restore, ReplacementEvent::RestoreOk),
            ReplacementState::FailedRestored
        );
        assert_eq!(
            replacement.transition(restore, ReplacementEvent::RestoreErr),
            ReplacementState::FailedBackupRetained
        );

        // Retry decision & bounded retry_delay_ms through both Core trait and installer wrapper.
        for code in [
            WIN_ERROR_ACCESS_DENIED,
            WIN_ERROR_SHARING_VIOLATION,
            WIN_ERROR_LOCK_VIOLATION,
        ] {
            assert!(replacement.should_retry_rename(black_box(code), black_box(0)));
            assert_eq!(
                replacement.retry_decision(black_box(code), black_box(4_999)),
                RetryDecision::Retry {
                    delay_ms: RETRY_INTERVAL_MS,
                }
            );
            assert_eq!(
                replacement.retry_decision(black_box(code), black_box(RETRY_DEADLINE_MS)),
                RetryDecision::SurfaceError
            );
            assert_eq!(
                rename_retry_delay(Some(code as i32), Duration::ZERO, 0),
                Some(Duration::from_millis(100))
            );
            assert_eq!(
                rename_retry_delay(Some(code as i32), Duration::from_millis(100), 1),
                Some(Duration::from_millis(200))
            );
            assert_eq!(
                rename_retry_delay(Some(code as i32), Duration::from_millis(300), 2),
                Some(Duration::from_millis(400))
            );
            assert_eq!(
                rename_retry_delay(Some(code as i32), Duration::from_millis(700), 3),
                Some(RENAME_RETRY_MAX_DELAY)
            );
            assert_eq!(
                rename_retry_delay(Some(code as i32), Duration::from_millis(4_950), 3),
                Some(Duration::from_millis(50))
            );
            assert_eq!(
                rename_retry_delay(
                    Some(code as i32),
                    Duration::from_millis(RETRY_DEADLINE_MS),
                    0,
                ),
                None
            );
        }
        assert_eq!(rename_retry_delay(Some(2), Duration::ZERO, 0), None);
        assert_eq!(rename_retry_delay(None, Duration::ZERO, 0), None);

        // Installer `retry_scanned_with` & `swap_executable_with` hitting installer's bound service.
        let mut tries = 0u32;
        let mut slept = Duration::ZERO;
        let ok = retry_scanned_with(
            || {
                tries += 1;
                if tries < 3 {
                    Err(io::Error::from_raw_os_error(
                        WIN_ERROR_SHARING_VIOLATION as i32,
                    ))
                } else {
                    Ok(tries)
                }
            },
            |d| slept += d,
        )
        .unwrap();
        assert_eq!(ok, 3);
        assert_eq!(slept, Duration::from_millis(300));

        let direct_ok = swap_executable_with(
            black_box(staged_path),
            black_box(target_path),
            |_| Ok(false),
            |_| false,
            |_, _| Ok(()),
            |_, _| Ok(()),
            |_| Ok(()),
        )
        .unwrap();
        assert_eq!(direct_ok, ReplacementState::Completed);

        let direct_err = swap_executable_with(
            black_box(staged_path),
            black_box(target_path),
            |_| Ok(false),
            |_| false,
            |_, _| Ok(()),
            |_, _| Err(io::Error::from_raw_os_error(2)),
            |_| Ok(()),
        )
        .unwrap_err();
        assert_eq!(direct_err.raw_os_error(), Some(2));
    });

    // 3. PASEO_HOME v1 (`same_windows_path`, `is_windows_drive_root`,
    //    `non_blank`, borrowed `strip_verbatim_prefix`, `resolve`, `preflight`,
    //    `evaluate`).
    let home_service = core.paseo_home();
    let windows_path_pairs = [
        (
            r"\\?\C:\Users\Alice\.paseo\",
            "  c:/users/alice/.paseo///  ",
            true,
        ),
        (
            r"\\?\UNC\fileserver\homes\Alice\.paseo\",
            r"\\FILESERVER/Homes/alice/.paseo",
            true,
        ),
        (r"\\?\D:\", "d:///", true),
        (
            r"\\?\Volume{01234567-89ab-cdef-0123-456789abcdef}\.paseo\",
            r"\\?\volume{01234567-89ab-cdef-0123-456789abcdef}/.paseo",
            true,
        ),
        (r"C:\Users\Alice\.paseo", r"C:\Users\Bob\.paseo", false),
        (r"C:\", r"D:\", false),
    ];
    let drive_root_cases = [
        (r"C:\", true),
        (r"z:\", true),
        ("C:/", false),
        ("C:", false),
        (r"C:\\", false),
        (r"C:\Users", false),
        (r"\\?\C:\", false),
        (r"1:\", false),
        ("", false),
    ];
    let path_a = Path::new(r"C:\Users\Alice\.hexu\server\paseo");
    let path_b = Path::new(r"C:\Users\Alice\.hexu\server\paseo");

    assert_zero_allocations("PASEO_HOME v1", || {
        for &(a, b, expected) in &windows_path_pairs {
            assert_eq!(
                paseo_home::same_windows_path(black_box(a), black_box(b)),
                expected
            );
        }
        assert!(paseo_home::same_path(black_box(path_a), black_box(path_b)));

        for &(candidate, expected) in &drive_root_cases {
            assert_eq!(is_windows_drive_root(black_box(candidate)), expected);
        }

        assert_eq!(
            non_blank(black_box(Some(r"C:\Users\Alice\.paseo"))),
            Some(r"C:\Users\Alice\.paseo")
        );
        assert_eq!(
            non_blank(black_box(Some("  path with spaces  "))),
            Some("  path with spaces  ")
        );
        assert_eq!(non_blank(black_box(Some(""))), None);
        assert_eq!(non_blank(black_box(Some(" \t\r\n "))), None);
        assert_eq!(non_blank(black_box(None)), None);

        assert!(matches!(
            strip_verbatim_prefix(black_box(r"\\?\C:\Users\Alice\.paseo")),
            Cow::Borrowed(r"C:\Users\Alice\.paseo")
        ));
        assert!(matches!(
            strip_verbatim_prefix(black_box("/home/alice/.paseo")),
            Cow::Borrowed("/home/alice/.paseo")
        ));
        assert!(matches!(
            strip_verbatim_prefix(black_box(
                r"\\?\Volume{01234567-89ab-cdef-0123-456789abcdef}\.paseo"
            )),
            Cow::Borrowed(r"\\?\Volume{01234567-89ab-cdef-0123-456789abcdef}\.paseo")
        ));

        // Exhaustive 16 HomeProbe states for `resolve_home` policy.
        for bits in 0u8..16 {
            let probe = HomeProbe {
                has_override: bits & 1 != 0,
                server_paseo_present: bits & 2 != 0,
                legacy_paseo_present: bits & 4 != 0,
                upstream_present: bits & 8 != 0,
            };
            let expected = if probe.has_override {
                HomeSelection::ExplicitOverride
            } else if probe.server_paseo_present {
                HomeSelection::ServerPaseo
            } else if probe.legacy_paseo_present {
                HomeSelection::LegacyPaseo
            } else if probe.upstream_present {
                HomeSelection::UpstreamFallback
            } else {
                HomeSelection::DefaultServerPaseo
            };
            assert_eq!(home_service.resolve(black_box(probe)), expected);
        }

        // Exhaustive 32 ConflictProbe states for `preflight` + combined `evaluate`.
        for bits in 0u8..32 {
            let conflict = ConflictProbe {
                conflicting_writer_lock: bits & 1 != 0,
                broken_link: bits & 2 != 0,
                split_homes: bits & 4 != 0,
                identity_mismatch: bits & 8 != 0,
                needs_alias_link: bits & 16 != 0,
            };
            let expected = if conflict.conflicting_writer_lock {
                PreflightStatus::RefuseConflictingWriter
            } else if conflict.broken_link {
                PreflightStatus::RefuseBrokenLink
            } else if conflict.split_homes {
                PreflightStatus::RefuseSplitHome
            } else if conflict.identity_mismatch {
                PreflightStatus::RefuseIdentityMismatch
            } else if conflict.needs_alias_link {
                PreflightStatus::NeedsLink
            } else {
                PreflightStatus::Ready
            };
            let status = home_service.preflight(black_box(conflict));
            assert_eq!(status, expected);
            assert_eq!(status.allows_write(), !status.is_blocking());

            let res = home_service.evaluate(
                black_box(HomeProbe {
                    server_paseo_present: bits & 1 != 0,
                    ..HomeProbe::default()
                }),
                black_box(conflict),
            );
            assert_eq!(res.preflight, expected);
            assert_eq!(res.allows_write(), !res.is_blocking());
        }
    });

    // 4. HEXU_HOME v1 (`resolve_source`, `resolve_paseo_home`,
    //    `preflight_paseo_home`, `evaluate_paseo_home`).
    let hexu_service = core.hexu_home();
    let hexu_source_cases = [
        (
            Some("/cli/home"),
            Some("/env/hexu"),
            HexuHomeSource::CliOverride,
        ),
        (
            Some(r"C:\hexu\cli"),
            Some(r"C:\hexu\env"),
            HexuHomeSource::CliOverride,
        ),
        (
            Some(" \t\r\n "),
            Some("/env/hexu"),
            HexuHomeSource::HexuHomeEnv,
        ),
        (
            None,
            Some(r"C:\Users\Alice\.hexu"),
            HexuHomeSource::HexuHomeEnv,
        ),
        (Some(""), Some("   "), HexuHomeSource::DefaultUserHome),
        (None, Some(""), HexuHomeSource::DefaultUserHome),
        (None, None, HexuHomeSource::DefaultUserHome),
    ];

    assert_zero_allocations("HEXU_HOME v1", || {
        for &(cli_home, env_hexu, expected) in &hexu_source_cases {
            let bound_source =
                hexu_service.resolve_source(black_box(cli_home), black_box(env_hexu));
            assert_eq!(bound_source, expected);
            assert_eq!(
                paseo_home::resolve_hexu_home_source(black_box(cli_home), black_box(env_hexu)),
                expected
            );
            assert_eq!(
                bound_source.is_explicit(),
                expected != HexuHomeSource::DefaultUserHome
            );
            assert!(!bound_source.as_str().is_empty());
        }

        // Exhaustive 16 HomeProbe states for delegated `resolve_paseo_home`.
        for bits in 0u8..16 {
            let probe = HomeProbe {
                has_override: bits & 1 != 0,
                server_paseo_present: bits & 2 != 0,
                legacy_paseo_present: bits & 4 != 0,
                upstream_present: bits & 8 != 0,
            };
            let delegated = hexu_service.resolve_paseo_home(black_box(probe));
            assert_eq!(delegated, home_service.resolve(black_box(probe)));
        }

        // Exhaustive 32 ConflictProbe states for delegated `preflight_paseo_home` + `evaluate_paseo_home`.
        for bits in 0u8..32 {
            let conflict = ConflictProbe {
                conflicting_writer_lock: bits & 1 != 0,
                broken_link: bits & 2 != 0,
                split_homes: bits & 4 != 0,
                identity_mismatch: bits & 8 != 0,
                needs_alias_link: bits & 16 != 0,
            };
            let status = hexu_service.preflight_paseo_home(black_box(conflict));
            assert_eq!(status, home_service.preflight(black_box(conflict)));
            assert_eq!(status.allows_write(), !status.is_blocking());

            let home_probe = HomeProbe {
                server_paseo_present: bits & 1 != 0,
                legacy_paseo_present: bits & 2 != 0,
                upstream_present: bits & 4 != 0,
                has_override: bits & 8 != 0,
            };
            let res = hexu_service.evaluate_paseo_home(black_box(home_probe), black_box(conflict));
            assert_eq!(
                res,
                home_service.evaluate(black_box(home_probe), black_box(conflict))
            );
            assert_eq!(res.allows_write(), !res.is_blocking());
        }
    });

    // 5. `hexu_network::BackoffPolicy` / `RetryState` / `policy` delay & retryability calculations.
    let zero_floor_policy = hexu_network::BackoffPolicy {
        initial_delay: Duration::ZERO,
        max_delay: Duration::ZERO,
        max_attempts: None,
        jitter_ratio_bps: u16::MAX,
    };
    let rename_policy = BackoffPolicy {
        initial_delay: Duration::from_millis(RETRY_INTERVAL_MS),
        max_delay: RENAME_RETRY_MAX_DELAY,
        max_attempts: None,
        jitter_ratio_bps: 0,
    };

    assert_zero_allocations("hexu_network::BackoffPolicy / RetryState / policy", || {
        let seed = seed_from_str(black_box("https://github.com/hexuai/hexu"));
        let mut http_a = hexu_network::RetryState::new(black_box(HTTP_RETRY_BACKOFF), seed);
        let mut http_b = RetryState::new(black_box(HTTP_RETRY_BACKOFF), seed);

        let d0 = http_a.next_delay().unwrap();
        let d1 = http_a.next_delay().unwrap();
        assert_eq!(http_b.next_delay(), Some(d0));
        assert_eq!(http_b.next_delay(), Some(d1));
        assert!(d0 >= Duration::from_millis(200) && d0 <= Duration::from_millis(250));
        assert!(d1 >= Duration::from_millis(400) && d1 <= Duration::from_millis(500));
        assert_eq!(http_a.next_delay(), None);
        assert!(http_a.is_exhausted());
        assert_eq!(http_a.attempts(), 3);
        assert_eq!(http_a.policy(), HTTP_RETRY_BACKOFF);
        http_a.reset();
        assert_eq!(http_a.attempts(), 0);
        assert!(!http_a.is_exhausted());
        assert!(http_a.next_delay().is_some());

        let default_policy = hexu_network::BackoffPolicy::default();
        assert_eq!(
            default_policy.delay_for_attempt(black_box(0), black_box(0)),
            Duration::from_millis(250)
        );
        assert_eq!(
            default_policy.delay_for_attempt(black_box(u32::MAX), black_box(0)),
            Duration::from_secs(30)
        );

        let mut cmd = RetryState::new(black_box(COMMAND_WAIT_BACKOFF), 0);
        assert_eq!(cmd.next_delay(), Some(Duration::from_millis(10)));
        assert_eq!(cmd.next_delay(), Some(Duration::from_millis(20)));
        assert_eq!(cmd.next_delay(), Some(Duration::from_millis(40)));
        assert_eq!(cmd.next_delay(), Some(Duration::from_millis(80)));
        assert_eq!(cmd.next_delay(), Some(Duration::from_millis(160)));
        assert_eq!(cmd.next_delay(), Some(Duration::from_millis(250)));
        assert_eq!(cmd.next_delay(), Some(Duration::from_millis(250)));

        assert_eq!(
            rename_policy.delay_for_attempt(black_box(0), 0),
            Duration::from_millis(100)
        );
        assert_eq!(
            rename_policy.delay_for_attempt(black_box(3), 0),
            RENAME_RETRY_MAX_DELAY
        );
        assert_eq!(
            rename_policy.delay_for_attempt(black_box(u32::MAX), black_box(u64::MAX)),
            RENAME_RETRY_MAX_DELAY
        );
        assert_eq!(
            zero_floor_policy.delay_for_attempt(black_box(u32::MAX), black_box(u64::MAX)),
            MIN_BACKOFF_DELAY
        );

        // Direct `hexu_network::policy` scalar rules.
        assert_eq!(
            net_policy::effective_cap_ns(black_box(0)),
            net_policy::MIN_BACKOFF_DELAY_NS
        );
        assert_eq!(
            net_policy::effective_cap_ns(black_box(30_000_000_000)),
            30_000_000_000
        );
        assert_eq!(
            net_policy::effective_floor_ns(black_box(0), black_box(30_000_000_000)),
            net_policy::MIN_BACKOFF_DELAY_NS
        );
        assert_eq!(
            net_policy::effective_floor_ns(black_box(50_000_000_000), black_box(30_000_000_000)),
            30_000_000_000
        );
        assert_eq!(
            net_policy::bounded_exponential_delay_ns(
                black_box(250_000_000),
                black_box(30_000_000_000),
                black_box(0),
            ),
            250_000_000
        );
        assert_eq!(
            net_policy::bounded_exponential_delay_ns(
                black_box(250_000_000),
                black_box(30_000_000_000),
                black_box(u32::MAX),
            ),
            30_000_000_000
        );
        assert_eq!(net_policy::clamp_jitter_bps(black_box(2_000)), 2_000);
        assert_eq!(
            net_policy::clamp_jitter_bps(black_box(u16::MAX)),
            MAX_JITTER_BPS
        );
        assert_eq!(
            net_policy::apply_jitter_offset_ns(
                black_box(250_000_000),
                black_box(50_000_000),
                black_box(30_000_000_000),
            ),
            200_000_000
        );
        assert_eq!(
            net_policy::apply_jitter_offset_ns(
                black_box(250_000_000),
                black_box(u128::MAX),
                black_box(30_000_000_000),
            ),
            net_policy::MIN_BACKOFF_DELAY_NS
        );
        assert_eq!(net_policy::saturating_next_attempt(black_box(2)), 3);
        assert_eq!(
            net_policy::saturating_next_attempt(black_box(u32::MAX)),
            u32::MAX
        );
        assert!(net_policy::is_attempt_exhausted(
            black_box(3),
            black_box(true),
            black_box(3),
        ));
        assert!(!net_policy::is_attempt_exhausted(
            black_box(u32::MAX),
            black_box(false),
            black_box(0),
        ));
        assert!(net_policy::is_retryable_error_kind(
            black_box(net_policy::ERROR_KIND_IO),
            black_box(0),
        ));
        assert!(net_policy::is_retryable_error_kind(
            black_box(net_policy::ERROR_KIND_HTTP),
            black_box(429),
        ));
        assert!(net_policy::is_retryable_error_kind(
            black_box(net_policy::ERROR_KIND_HTTP),
            black_box(503),
        ));
        assert!(!net_policy::is_retryable_error_kind(
            black_box(net_policy::ERROR_KIND_HTTP),
            black_box(404),
        ));
        assert!(!net_policy::is_retryable_error_kind(
            black_box(net_policy::ERROR_KIND_URL),
            black_box(0),
        ));
    });

    // 6. Hardened fs_ops & net hot policy paths (path traversal, secret pattern scan,
    //    HTTP/IO retry classification, Retry-After parsing & clamping, redirect validation,
    //    and byte-limit enforcement).
    let safe_entry = Path::new("bin/hexu");
    let traversal_entry = Path::new("bin/../../etc/passwd");
    let abs_entry = Path::new("/etc/passwd");
    let win_drive_entry = Path::new("C:Windows/cmd.exe");
    assert_zero_allocations("fs_ops & net resilience policies", || {
        assert!(is_safe_archive_entry_path(black_box(safe_entry)));
        assert!(!is_safe_archive_entry_path(black_box(traversal_entry)));
        assert!(!is_safe_archive_entry_path(black_box(abs_entry)));
        assert!(!is_safe_archive_entry_path(black_box(win_drive_entry)));

        assert!(!has_secret_pattern(black_box(
            "https://github.com/hexuai/hexu-cli/releases"
        )));
        assert!(has_secret_pattern(black_box(
            "https://user:pass@github.com/hexuai/hexu?token=abc"
        )));
        assert!(has_secret_pattern(black_box(
            "Authorization: Bearer ghp_1234567890abcdef"
        )));

        assert_eq!(classify_http_status(black_box(429)), RetryClass::Retryable);
        assert_eq!(classify_http_status(black_box(503)), RetryClass::Retryable);
        assert_eq!(classify_http_status(black_box(408)), RetryClass::Retryable);
        assert_eq!(classify_http_status(black_box(400)), RetryClass::FailFast);
        assert_eq!(classify_http_status(black_box(401)), RetryClass::FailFast);
        assert_eq!(classify_http_status(black_box(403)), RetryClass::FailFast);
        assert_eq!(classify_http_status(black_box(404)), RetryClass::FailFast);

        assert_eq!(
            classify_io_error_kind(black_box(io::ErrorKind::TimedOut)),
            RetryClass::Retryable
        );
        assert_eq!(
            classify_io_error_kind(black_box(io::ErrorKind::ConnectionReset)),
            RetryClass::Retryable
        );
        assert_eq!(
            classify_io_error_kind(black_box(io::ErrorKind::ConnectionRefused)),
            RetryClass::FailFast
        );

        assert_eq!(
            parse_retry_after_at(black_box("15"), black_box(1_700_000_000)),
            Some(Duration::from_secs(15))
        );
        assert_eq!(
            parse_retry_after_at(
                black_box("Tue, 14 Nov 2023 22:13:35 GMT"),
                black_box(1_700_000_000)
            ),
            Some(Duration::from_secs(15))
        );
        assert_eq!(
            clamp_retry_delay(
                black_box(Duration::from_millis(250)),
                black_box(Some(Duration::from_secs(99_999))),
                black_box(MAX_RETRY_AFTER_DELAY),
            ),
            MAX_RETRY_AFTER_DELAY
        );

        assert_eq!(
            validate_redirect_target(
                black_box("https://github.com/hexuai/hexu/releases/download/v1/bin"),
                black_box("https://objects.githubusercontent.com/asset/bin?sig=123"),
            ),
            Ok(())
        );
        assert_eq!(
            validate_redirect_target(
                black_box("https://github.com/hexuai/hexu"),
                black_box("https://evil.example/bin"),
            ),
            Err(RedirectRejectReason::DisallowedHost)
        );
        assert_eq!(
            validate_redirect_target(
                black_box("https://github.com/hexuai/hexu"),
                black_box("http://objects.githubusercontent.com/bin"),
            ),
            Err(RedirectRejectReason::SchemeDowngrade)
        );

        assert!(check_response_byte_limit(
            black_box(1024),
            black_box(MAX_DOWNLOAD_BYTES)
        ));
        assert!(!check_response_byte_limit(
            black_box(MAX_DOWNLOAD_BYTES + 1),
            black_box(MAX_DOWNLOAD_BYTES)
        ));
    });
}
