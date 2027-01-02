//! Release zero-allocation gate for `hexu-installer` across Wave 5 Core scalar
//! policy kernels and borrowed/redacted diagnostic formatters:
//! - `hexu-paseo-home-plugin` (`paths_policy::*`, `policy::*`, borrowed path
//!   predicates, bound `PASEO_HOME` / `HEXU_HOME` parity)
//! - `hexu-home-api` (`env_policy::*`, `policy::*`, borrowed env sanitizers,
//!   `HexuHomeEnv`, `HomeEnvDiagnostic`, `HomeResolutionDiagnostic`)
//! - `hexu-network` (`pacer_policy::*`, `policy::*`, `BackoffPolicy`,
//!   `RetryState`, `ConnectBurstPacer`, `PacerSnapshot`, secret-free formatting)
//! - `hexu-updates-selection-plugin` & `hexu-updates-selection-api`
//!   (`component_policy::*`, `policy::*`, `diagnostic_policy::*`, bound
//!   `UPDATES_SELECTION`, borrowed tag inspectors, redacted selection summaries)
//! - `hexu-updates-replacement-plugin` (`staging_policy::*`, `policy::*`,
//!   `staging::*`, `ReplacementDiagnostic`, `StagingPathError`,
//!   `UpdatesReplacementPlugin`)
//! - `hexu-updates-replacement-api` (`policy::*`, `handover::*`,
//!   `FencedHandoverState`, `DurableOwnerRecord`, `DurableCommitReceipt`,
//!   bound `UPDATES_REPLACEMENT`, secret-free state/handover diagnostics)
//! - `hexu-plugin-api` (`lease_policy::*`, `policy::*`, `Registry`, `PlanError`,
//!   `ResolutionDiagnostic`, `Blocker`, `HostErrorDiagnostic`, `DshCall`,
//!   `adapters::discover`, `surfaces::visible`)

use hexu_home_api::{
    ConflictProbe, HEXU_HOME, HexuHomeEnv, HexuHomeSource, HomeEnvDiagnostic, HomeEnvError,
    HomeEnvErrorKind, HomeEnvSource, HomeEnvVar, HomePlatform, HomeProbe, HomeResolution,
    HomeResolutionDiagnostic, HomeSelection, PASEO_HOME, PreflightStatus, REDACTED_HOME_VALUE,
    contains_control_char, contains_nul_byte, env_policy, policy as home_api_policy,
    resolve_home_env, sanitize_env_value, sanitize_optional_env_value,
};
use hexu_network::{
    BackoffPolicy, BurstPacerConfig, ConnectBurstPacer, FAIR_TARGET_SLOTS, MAX_JITTER_BPS,
    MAX_PACER_JITTER_BPS, MIN_BACKOFF_DELAY, PaceDecision, RetryState, pacer_policy,
    policy as net_policy,
};
use hexu_paseo_home_plugin::{
    PaseoHomePlugin,
    paths::{is_windows_drive_root, non_blank, same_windows_path, strip_verbatim_prefix},
    paths_policy, policy as home_plugin_policy,
};
use hexu_plugin_api::{
    REDACTED as PLUGIN_REDACTED,
    adapters::{self, Client, ManifestError, Roles, Server},
    guest::{self, DshCall, Role},
    host::{Catalog, Context, Contract, ContractDisposition, Exports, HostErrorDiagnostic, Plugin},
    is_valid_name,
    lease_policy::{
        LEASE_RELEASE_OK, LEASE_RELEASE_STALE, can_unload_slot, is_valid_contract_version,
        is_valid_name_byte, lease_release_disposition,
    },
    lifecycle::{self, ActiveInstance, Blocker},
    policy as plugin_policy,
    registry::{
        Deployment, Instance, LeaseError, LookupDisposition, Need, PlanError, Registry,
        ResolutionErrorKind,
    },
    surfaces::{self, Contribution, Slot},
};
use hexu_updates_replacement_api::{
    BackupCandidate, BackupSlot, DEFAULT_NUMBERED_SLOT_COUNT, RETRY_DEADLINE_MS, RETRY_INTERVAL_MS,
    ReplacementEvent, ReplacementState, RetryDecision, SlotProbe, StepEffect, UPDATES_REPLACEMENT,
    WIN_ERROR_ACCESS_DENIED, WIN_ERROR_LOCK_VIOLATION, WIN_ERROR_SHARING_VIOLATION,
    handover::{
        self, DurableCommitOutcome, DurableCommitReceipt, DurableOwnerObservation,
        DurableOwnerRecord, DurableOwnerResolution, DurableRecordStatus, EVENT_ACTIVATE_STANDBY,
        EVENT_BEGIN_QUIESCE, EVENT_COMMIT_OWNER_SWAP, EVENT_FAIL_CLOSED, EVENT_PREPARE_STANDBY,
        EVENT_QUIESCE_FAILED, EVENT_QUIESCE_TIMED_OUT, EVENT_ROLLBACK_VERIFIED,
        FencedHandoverState, HandoverEvent, HandoverPhase, OWNER_RESOLUTION_FAIL_CLOSED,
        OWNER_RESOLUTION_OLD_STILL_OWNS_FENCED, OWNER_RESOLUTION_PENDING_FENCE_REQUIRED,
        OWNER_RESOLUTION_STANDBY_WINS, PHASE_FAILED_CLOSED, PHASE_IDLE,
        PHASE_OWNER_SWAP_COMMITTED, PHASE_QUIESCING_OLD, PHASE_ROLLED_BACK_VERIFIED,
        PHASE_STANDBY_ACTIVE, PHASE_STANDBY_PREPARED, RECORD_STATUS_ABORTED,
        RECORD_STATUS_CLAIMING, RECORD_STATUS_COMMITTED, TaggedOwnerEvidence,
    },
    policy as replacement_api_policy,
};
use hexu_updates_replacement_plugin::{
    PosixRenameError, RenameFallbackAction, ReplacementDiagnostic, ReplacementPlatform,
    RollbackDisposition, StagingPathError, UpdatesReplacementPlugin,
    policy as replacement_plugin_policy, staging, staging_policy,
};
use hexu_updates_selection_api::{
    AssetLookupOutcome, NextAssetAction, PackageFeed, ReleaseCandidate, ReleaseChannel,
    ReleaseComponent, ReleaseSelectionSummary, TagInspection, TagRejectionReason,
    UPDATES_SELECTION, compare_release_rank, compare_release_tags,
    diagnostic_policy as selection_diag_policy, inspect_candidate_for_component,
    inspect_tag_for_component, is_canonical_component_tag, is_hexu_tag, is_installer_tag,
    is_packages_tag, is_safe_tag, is_server_tag, is_ui_tag, is_valid_release_tag,
    policy as selection_api_policy, resolve_next_asset_action, select_component_release,
    select_component_release_with_summary, summarize_component_selection,
};
use hexu_updates_selection_plugin::{
    UpdatesSelectionPlugin, component_policy, policy as selection_plugin_policy,
};
use serde_json::{Value, json};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    borrow::Cow,
    cell::Cell,
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet},
    fmt::{self, Write as _},
    hint::black_box,
    io,
    num::NonZeroU32,
    sync::Arc,
    time::Duration,
};

struct StackFmtBuf<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> StackFmtBuf<N> {
    const fn new() -> Self {
        Self {
            buf: [0; N],
            len: 0,
        }
    }

    fn clear(&mut self) {
        self.len = 0;
    }

    fn as_str(&self) -> &str {
        std::str::from_utf8(&self.buf[..self.len]).unwrap()
    }
}

impl<const N: usize> fmt::Write for StackFmtBuf<N> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let bytes = s.as_bytes();
        let end = self.len.checked_add(bytes.len()).ok_or(fmt::Error)?;
        if end > N {
            return Err(fmt::Error);
        }
        self.buf[self.len..end].copy_from_slice(bytes);
        self.len = end;
        Ok(())
    }
}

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

const REPLAYS: usize = 1_024;
const SWEEP_REPLAYS: usize = 512;

fn assert_allocator_counts_requests() {
    let activity = measure(|| drop(black_box(Box::new(black_box(42_u64)))));
    assert_eq!(activity, Allocations { calls: 1, bytes: 8 });
}

fn assert_allocation_free_n(path: &str, replays: usize, mut replay: impl FnMut()) {
    replay();
    let sample = measure(|| {
        for _ in 0..replays {
            replay();
        }
    });
    assert_eq!(sample, Allocations::default(), "{path}");
    println!(
        "{replays} {path} replays: {} Rust allocation calls, {} requested bytes",
        sample.calls, sample.bytes,
    );
}

fn assert_no_canaries(rendered: &str, canaries: &[&str], context: &str) {
    assert!(!rendered.is_empty(), "{context}: empty diagnostic output");
    for &canary in canaries {
        assert!(
            !rendered.contains(canary),
            "{context}: canary {canary:?} leaked in {rendered:?}"
        );
    }
}

fn assert_no_control_or_bidi(rendered: &str, context: &str) {
    for ch in rendered.chars() {
        assert!(
            !ch.is_control(),
            "{context}: control scalar U+{:04X} leaked",
            ch as u32
        );
        let code = ch as u32;
        assert!(
            !matches!(
                code,
                0x061C | 0x200E | 0x200F | 0x202A..=0x202E | 0x2066..=0x2069
            ),
            "{context}: BiDi scalar U+{code:04X} leaked"
        );
    }
}

trait PolicyService: Send + Sync {
    fn decide(&self, input: u64) -> u64;
}

trait WrongService: Send + Sync {}

struct ConstPolicy(u64);

impl PolicyService for ConstPolicy {
    fn decide(&self, input: u64) -> u64 {
        input.wrapping_mul(31).wrapping_add(self.0)
    }
}

const SVC_MAIN_V1: Contract<dyn PolicyService> = Contract::new("svc.main", 1);
const SVC_MAIN_V2: Contract<dyn PolicyService> = Contract::new("svc.main", 2);
const SVC_MAIN_V0: Contract<dyn PolicyService> = Contract::new("svc.main", 0);
const SVC_BAD_NAME: Contract<dyn PolicyService> = Contract::new("bad\nname", 1);
const SVC_MAIN_WRONG: Contract<dyn WrongService> = Contract::new("svc.main", 1);
const SVC_OPT_V1: Contract<dyn PolicyService> = Contract::new("svc.opt", 1);

struct MainProvider;

impl Plugin for MainProvider {
    fn id(&self) -> &'static str {
        "inst-w5-main-provider"
    }

    fn mount(&self, _: Context<'_>) -> io::Result<Exports> {
        let mut exports = Exports::default();
        let imp: Arc<dyn PolicyService> = Arc::new(ConstPolicy(7));
        exports.provide(SVC_MAIN_V1, imp)?;
        Ok(exports)
    }
}

struct OptProvider;

impl Plugin for OptProvider {
    fn id(&self) -> &'static str {
        "inst-w5-opt-provider"
    }

    fn mount(&self, _: Context<'_>) -> io::Result<Exports> {
        let mut exports = Exports::default();
        let imp: Arc<dyn PolicyService> = Arc::new(ConstPolicy(41));
        exports.provide(SVC_OPT_V1, imp)?;
        Ok(exports)
    }
}

struct PolicyConsumer;

impl Plugin for PolicyConsumer {
    fn id(&self) -> &'static str {
        "inst-w5-consumer"
    }

    fn mount(&self, context: Context<'_>) -> io::Result<Exports> {
        let _ = context.require(SVC_MAIN_V1)?;
        Ok(Exports::default())
    }
}

const INSTALLER_CLIENT: &str = "inst-w5-core-client";

struct InstallerCoreClient;

impl Plugin for InstallerCoreClient {
    fn id(&self) -> &'static str {
        INSTALLER_CLIENT
    }

    fn mount(&self, context: Context<'_>) -> io::Result<Exports> {
        context.require(PASEO_HOME)?;
        context.require(HEXU_HOME)?;
        context.require(UPDATES_SELECTION)?;
        context.require(UPDATES_REPLACEMENT)?;
        Ok(Exports::default())
    }
}

fn nz(v: u32) -> NonZeroU32 {
    NonZeroU32::new(v).unwrap()
}

fn build_plugin_api_deployment() -> Deployment {
    Deployment {
        instances: vec![
            Instance {
                id: "main".into(),
                plugin: "inst-w5-main-provider".into(),
                provides: BTreeMap::from([("svc.main".into(), nz(1))]),
                needs: BTreeMap::new(),
            },
            Instance {
                id: "opt".into(),
                plugin: "inst-w5-opt-provider".into(),
                provides: BTreeMap::from([("svc.opt".into(), nz(1))]),
                needs: BTreeMap::new(),
            },
            Instance {
                id: "app".into(),
                plugin: "inst-w5-consumer".into(),
                provides: BTreeMap::new(),
                needs: BTreeMap::from([
                    (
                        "svc.main".into(),
                        Need {
                            version: nz(1),
                            provider: Some("main".into()),
                            optional: false,
                        },
                    ),
                    (
                        "svc.opt".into(),
                        Need {
                            version: nz(1),
                            provider: Some("opt".into()),
                            optional: true,
                        },
                    ),
                ]),
            },
        ],
        pins: BTreeSet::from(["main".into()]),
    }
}

fn build_plugin_api_registry() -> Registry<Exports> {
    let mut catalog = Catalog::default();
    catalog.register(MainProvider).unwrap();
    catalog.register(OptProvider).unwrap();
    catalog.register(PolicyConsumer).unwrap();
    catalog.start(build_plugin_api_deployment()).unwrap()
}

fn build_installer_core_registry() -> Registry<Exports> {
    let mut catalog = Catalog::default();
    catalog.register(PaseoHomePlugin).unwrap();
    catalog.register(UpdatesSelectionPlugin).unwrap();
    catalog.register(UpdatesReplacementPlugin).unwrap();
    catalog.register(InstallerCoreClient).unwrap();
    let deployment = Deployment {
        instances: vec![
            Instance {
                id: "paseo-home".into(),
                plugin: "paseo-home".into(),
                provides: BTreeMap::from([
                    ("host.paseo-home".into(), nz(1)),
                    ("host.hexu-home".into(), nz(1)),
                ]),
                needs: BTreeMap::new(),
            },
            Instance {
                id: "updates-selection".into(),
                plugin: "updates-selection".into(),
                provides: BTreeMap::from([("updates.selection".into(), nz(1))]),
                needs: BTreeMap::new(),
            },
            Instance {
                id: "updates-replacement".into(),
                plugin: "updates-replacement".into(),
                provides: BTreeMap::from([("updates.replacement".into(), nz(1))]),
                needs: BTreeMap::new(),
            },
            Instance {
                id: INSTALLER_CLIENT.into(),
                plugin: INSTALLER_CLIENT.into(),
                provides: BTreeMap::new(),
                needs: BTreeMap::from([
                    (
                        "host.paseo-home".into(),
                        Need {
                            version: nz(1),
                            provider: Some("paseo-home".into()),
                            optional: false,
                        },
                    ),
                    (
                        "host.hexu-home".into(),
                        Need {
                            version: nz(1),
                            provider: Some("paseo-home".into()),
                            optional: false,
                        },
                    ),
                    (
                        "updates.selection".into(),
                        Need {
                            version: nz(1),
                            provider: Some("updates-selection".into()),
                            optional: false,
                        },
                    ),
                    (
                        "updates.replacement".into(),
                        Need {
                            version: nz(1),
                            provider: Some("updates-replacement".into()),
                            optional: false,
                        },
                    ),
                ]),
            },
        ],
        pins: BTreeSet::new(),
    };
    catalog.start(deployment).unwrap()
}

#[test]
fn wave5_installer_home_api_and_paseo_home_plugin_zero_alloc_gate() {
    assert_allocator_counts_requests();

    assert_allocation_free_n(
        "installer hexu-home-api and hexu-paseo-home-plugin scalar policy kernels",
        SWEEP_REPLAYS,
        || {
            let mut forbidden_in_latin1 = 0usize;
            for cp in 0u32..=0x200 {
                let expected = cp <= 0x1F || (0x7F..=0x9F).contains(&cp);
                let actual = env_policy::is_forbidden_env_scalar(black_box(cp));
                assert_eq!(actual, expected);
                if cp <= 0xFF && actual {
                    forbidden_in_latin1 += 1;
                }
            }
            assert_eq!(black_box(forbidden_in_latin1), 65);

            for bits in 0u8..8 {
                let disp = env_policy::env_value_disposition(
                    black_box((bits & 1) != 0),
                    black_box((bits & 2) != 0),
                    black_box((bits & 4) != 0),
                );
                assert!(disp <= env_policy::ENV_DISPOSITION_CONTAINS_NUL);
                let src = env_policy::select_home_source_code(
                    black_box((bits & 1) != 0),
                    black_box((bits & 2) != 0),
                    black_box((bits & 4) != 0),
                );
                assert!(src <= env_policy::HOME_SOURCE_NONE);
            }

            let mut drive_letters = 0usize;
            for byte in 0u8..=u8::MAX {
                if black_box(paths_policy::is_windows_drive_letter_byte(black_box(byte))) {
                    drive_letters += 1;
                }
            }
            assert_eq!(black_box(drive_letters), 52);

            for bits in 0u8..16 {
                assert_eq!(
                    paths_policy::is_valid_junction_target_flags(
                        black_box((bits & 1) != 0),
                        black_box((bits & 2) != 0),
                        black_box((bits & 4) != 0),
                        black_box((bits & 8) != 0),
                    ),
                    bits == 8
                );
                let p_sel = home_plugin_policy::select_paseo_home(
                    black_box((bits & 1) != 0),
                    black_box((bits & 2) != 0),
                    black_box((bits & 4) != 0),
                    black_box((bits & 8) != 0),
                );
                let api_sel = home_api_policy::resolve_home_selection(
                    black_box((bits & 1) != 0),
                    black_box((bits & 2) != 0),
                    black_box((bits & 4) != 0),
                    black_box((bits & 8) != 0),
                );
                assert_eq!(p_sel, api_sel);
            }

            for bits in 0u8..32 {
                let p_pre = home_plugin_policy::preflight_conflict(
                    black_box((bits & 1) != 0),
                    black_box((bits & 2) != 0),
                    black_box((bits & 4) != 0),
                    black_box((bits & 8) != 0),
                    black_box((bits & 16) != 0),
                );
                let api_pre = home_api_policy::evaluate_preflight(
                    black_box((bits & 1) != 0),
                    black_box((bits & 2) != 0),
                    black_box((bits & 4) != 0),
                    black_box((bits & 8) != 0),
                    black_box((bits & 16) != 0),
                );
                assert_eq!(p_pre, api_pre);
                assert_eq!(
                    home_api_policy::preflight_allows_write(api_pre),
                    !home_api_policy::preflight_is_blocking(api_pre)
                );
            }
            assert!(black_box(home_api_policy::preflight_is_blocking(
                black_box(u8::MAX)
            )));
        },
    );

    const CANARY_HEXU: &str = "CANARY_INST_HEXU_5381";
    const CANARY_PASEO: &str = "CANARY_INST_PASEO_5382";
    const CANARY_USER: &str = "CANARY_INST_USER_5383";
    const CANARY_NUL: &str = "CANARY_INST_NUL_5384";
    const CANARY_CTRL: &str = "CANARY_INST_CTRL_5385";
    let canaries = [
        CANARY_HEXU,
        CANARY_PASEO,
        CANARY_USER,
        CANARY_NUL,
        CANARY_CTRL,
    ];

    let hexu_clean = format!(" C:\\Users\\{CANARY_HEXU}\\.hexu ");
    let paseo_clean = format!(" C:\\Users\\{CANARY_PASEO}\\.paseo ");
    let user_clean = format!("C:\\Users\\{CANARY_USER}");
    let hexu_nul = format!("C:\\Users\\{CANARY_NUL}\0injected");
    let paseo_ctrl = format!("C:\\Users\\{CANARY_CTRL}\u{0085}nel");

    let valid_env = HexuHomeEnv {
        platform: HomePlatform::Windows,
        user_home: user_clean.as_str(),
        cwd: r"C:\work\installer",
        cli_home: Some(hexu_clean.as_str()),
        hexu_home: Some(hexu_clean.as_str()),
        paseo_home: Some(paseo_clean.as_str()),
    };

    let registry = build_installer_core_registry();
    let paseo = registry.lookup(INSTALLER_CLIENT, PASEO_HOME).unwrap();
    let hexu = registry.lookup(INSTALLER_CLIENT, HEXU_HOME).unwrap();

    let mut stack_buf = StackFmtBuf::<1024>::new();
    let mut reused_str = String::with_capacity(1024);
    let reused_cap = reused_str.capacity();

    assert_allocation_free_n(
        "installer hexu-home-api and hexu-paseo-home-plugin borrowed paths, services, and redacted diagnostics",
        REPLAYS,
        || {
            assert!(black_box(same_windows_path(
                black_box(r"\\?\UNC\fileserver\homes\Alice\.paseo\"),
                black_box(r"\\FILESERVER/Homes/alice/.paseo"),
            )));
            assert!(!black_box(same_windows_path(
                black_box("C:\\Users\\Alice\0\\CANARY_INST_NUL_5384"),
                black_box(r"C:\Users\Alice"),
            )));
            assert!(black_box(is_windows_drive_root(black_box(r"D:\"))));
            assert!(!black_box(is_windows_drive_root(black_box("D:/"))));
            let stripped = black_box(strip_verbatim_prefix(black_box(r"\\?\C:\Users\Alice")));
            assert!(matches!(stripped, Cow::Borrowed(_)));
            assert_eq!(black_box(non_blank(black_box(Some("  \t\u{3000} ")))), None);
            assert_eq!(
                black_box(non_blank(black_box(Some(hexu_nul.as_str())))),
                None
            );

            assert!(contains_nul_byte(black_box(hexu_nul.as_str())));
            assert!(contains_control_char(black_box(paseo_ctrl.as_str())));
            assert_eq!(
                sanitize_env_value(black_box(hexu_nul.as_str())),
                Err(HomeEnvErrorKind::ContainsNul)
            );
            assert_eq!(
                sanitize_optional_env_value(black_box(Some(paseo_ctrl.as_str()))),
                Err(HomeEnvErrorKind::ContainsControlChar)
            );

            let resolved = black_box(valid_env.resolve_env_precedence().unwrap());
            assert_eq!(resolved.source(), HomeEnvSource::HexuHome);
            let env_diag = black_box(valid_env.diagnose_env());
            assert!(env_diag.is_ok());
            let res_diag = black_box(valid_env.diagnose_resolution(
                HomeProbe {
                    server_paseo_present: true,
                    ..HomeProbe::default()
                },
                ConflictProbe::default(),
            ));
            assert!(res_diag.allows_write());

            let nul_err = black_box(resolve_home_env(
                Some(hexu_nul.as_str()),
                Some(paseo_clean.as_str()),
                Some(user_clean.as_str()),
            ))
            .unwrap_err();
            assert_eq!(
                nul_err,
                HomeEnvError::new(HomeEnvVar::HexuHome, HomeEnvErrorKind::ContainsNul)
            );
            let ctrl_diag = black_box(HomeEnvDiagnostic::evaluate(
                None,
                Some(paseo_ctrl.as_str()),
                Some(user_clean.as_str()),
            ));
            assert!(!ctrl_diag.is_ok());
            let blocked_res = black_box(HomeResolutionDiagnostic::evaluate_env(
                HomePlatform::Windows,
                Some(hexu_nul.as_str()),
                Some(paseo_ctrl.as_str()),
                Some(user_clean.as_str()),
                HomeProbe::default(),
                ConflictProbe {
                    conflicting_writer_lock: true,
                    ..ConflictProbe::default()
                },
            ));
            assert!(blocked_res.is_blocking());
            let raw_res = HomeResolution {
                selection: HomeSelection::DefaultServerPaseo,
                preflight: PreflightStatus::RefuseSplitHome,
            }
            .diagnostic(HomePlatform::Windows, None);

            stack_buf.clear();
            write!(
                &mut stack_buf,
                "{resolved}|{env_diag}|{res_diag}|{nul_err}|{ctrl_diag}|{blocked_res}|{raw_res}"
            )
            .unwrap();
            assert!(stack_buf.as_str().contains(REDACTED_HOME_VALUE));
            assert_no_canaries(stack_buf.as_str(), &canaries, "installer home Display");
            assert_no_control_or_bidi(stack_buf.as_str(), "installer home Display");

            reused_str.clear();
            write!(
                &mut reused_str,
                "{resolved:?}|{env_diag:?}|{res_diag:?}|{nul_err:?}|{ctrl_diag:?}|{blocked_res:?}|{raw_res:?}"
            )
            .unwrap();
            assert_no_canaries(reused_str.as_str(), &canaries, "installer home Debug");
            assert_no_control_or_bidi(reused_str.as_str(), "installer home Debug");
            assert_eq!(reused_str.capacity(), reused_cap);

            assert_eq!(
                black_box(hexu.resolve_source(Some(hexu_nul.as_str()), Some(hexu_clean.as_str()))),
                HexuHomeSource::HexuHomeEnv
            );
            let probe = HomeProbe {
                has_override: false,
                server_paseo_present: true,
                legacy_paseo_present: false,
                upstream_present: false,
            };
            let conflict = ConflictProbe {
                needs_alias_link: true,
                ..ConflictProbe::default()
            };
            assert_eq!(
                black_box(paseo.evaluate(probe, conflict)),
                black_box(hexu.evaluate_paseo_home(probe, conflict))
            );
        },
    );
}

#[test]
fn wave5_installer_network_zero_alloc_gate() {
    assert_allocator_counts_requests();

    assert_allocation_free_n(
        "installer hexu-network pacer_policy and policy scalar kernels",
        REPLAYS,
        || {
            for &(req, expected) in &[
                (0u16, 0u16),
                (2_500, 2_500),
                (MAX_PACER_JITTER_BPS, MAX_PACER_JITTER_BPS),
                (u16::MAX, MAX_PACER_JITTER_BPS),
            ] {
                assert_eq!(
                    pacer_policy::clamp_pacer_jitter_bps(black_box(req)),
                    expected
                );
            }

            for &(now_ms, last_ms, expected) in &[
                (0u64, 0u64, 0u64),
                (100, 500, 0),
                (500, 100, 400),
                (u64::MAX, 0, u64::MAX),
            ] {
                assert_eq!(
                    pacer_policy::refill_elapsed_ms(black_box(now_ms), black_box(last_ms)),
                    expected
                );
            }

            for &(cur, added, cap, expected) in &[
                (0u64, 0u64, 0u64, 0u64),
                (10, 20, 40, 30),
                (10, u64::MAX, 40, 40),
                (u64::MAX - 1, 10, u64::MAX, u64::MAX),
            ] {
                assert_eq!(
                    pacer_policy::clamped_burst_tokens(
                        black_box(cur),
                        black_box(added),
                        black_box(cap),
                    ),
                    expected
                );
            }

            assert!(!pacer_policy::fair_grant_permitted(0, 0, 0));
            assert!(pacer_policy::fair_grant_permitted(1, 5, 5));
            assert!(!pacer_policy::fair_grant_permitted(1, 6, 5));

            for &max_ns in &[
                0u128,
                net_policy::MIN_BACKOFF_DELAY_NS - 1,
                net_policy::MIN_BACKOFF_DELAY_NS,
                30_000_000_000,
                u128::MAX,
            ] {
                let cap = net_policy::effective_cap_ns(black_box(max_ns));
                assert!(cap >= net_policy::MIN_BACKOFF_DELAY_NS);
                let floor = net_policy::effective_floor_ns(black_box(250_000_000), max_ns);
                assert!(floor >= net_policy::MIN_BACKOFF_DELAY_NS && floor <= cap);
                for &attempt in &[0u32, 1, 10, net_policy::MAX_BACKOFF_SHIFT, u32::MAX] {
                    let base = net_policy::bounded_exponential_delay_ns(
                        black_box(floor),
                        black_box(cap),
                        black_box(attempt),
                    );
                    assert!(base >= floor && base <= cap);
                    let jittered = net_policy::apply_jitter_offset_ns(
                        black_box(base),
                        black_box(base / 2),
                        black_box(max_ns),
                    );
                    assert!(jittered >= net_policy::MIN_BACKOFF_DELAY_NS && jittered <= cap);
                }
            }

            assert_eq!(
                net_policy::clamp_jitter_bps(black_box(u16::MAX)),
                MAX_JITTER_BPS
            );
            assert_eq!(net_policy::saturating_next_attempt(u32::MAX), u32::MAX);
            assert!(net_policy::is_attempt_exhausted(6, true, 6));
            assert!(!net_policy::is_retryable_error_kind(
                net_policy::ERROR_KIND_ATTACK_ATTEMPT,
                503,
            ));
            assert!(net_policy::is_retryable_error_kind(
                net_policy::ERROR_KIND_HTTP,
                429,
            ));
            assert!(!net_policy::is_retryable_error_kind(
                net_policy::ERROR_KIND_HTTP,
                404,
            ));
            assert!(!net_policy::is_retryable_error_kind(u8::MAX, 503));
        },
    );

    const NET_CANARY: &str = "sk-FIXTUREAAC92";
    let canaries = [NET_CANARY];

    let default_backoff = BackoffPolicy::default();
    let adversarial_backoff = BackoffPolicy {
        initial_delay: Duration::ZERO,
        max_delay: Duration::ZERO,
        max_attempts: Some(4),
        jitter_ratio_bps: u16::MAX,
    };
    let mut retry_bounded = RetryState::new(adversarial_backoff, 0x7761_7665_3500_0538);
    let mut retry_unbounded = RetryState::new(default_backoff, 0x7761_7665_3500_0539);

    let cfg = BurstPacerConfig::new(4, 20).with_jitter_bps(u16::MAX);
    assert_eq!(cfg.clamped_jitter_bps(), MAX_PACER_JITTER_BPS);
    let mut pacer = ConnectBurstPacer::with_start_ms_and_seed(cfg, 10_000, 0x5061_6365_0000_0538);
    let mut zero_burst_pacer = ConnectBurstPacer::new(BurstPacerConfig::new(0, 20));

    let hosts = [
        "wss://alpha.internal.invalid",
        "wss://beta.internal.invalid?token=sk-FIXTUREAAC92",
        "https://ghp_user:sk-FIXTUREAAC92@gamma.internal.invalid/release",
    ];
    for target in 0..FAIR_TARGET_SLOTS {
        let _ = pacer.try_acquire_for(10_000, target as u64);
    }

    let mut stack_buf = StackFmtBuf::<1024>::new();
    let mut reused_str = String::with_capacity(1024);
    let reused_cap = reused_str.capacity();
    let mut now_ms = 10_500u64;
    let mut iter_count = 0usize;

    assert_allocation_free_n(
        "installer hexu-network BackoffPolicy, RetryState, ConnectBurstPacer, and secret-free formatting",
        REPLAYS,
        || {
            iter_count += 1;
            let attempt = (iter_count % 70) as u32;
            let sample = (iter_count as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);

            let d_ok = black_box(default_backoff.delay_for_attempt(black_box(attempt), sample));
            assert!(d_ok >= MIN_BACKOFF_DELAY && d_ok <= default_backoff.max_delay);
            assert_eq!(
                black_box(adversarial_backoff.delay_for_attempt(black_box(u32::MAX), u64::MAX)),
                MIN_BACKOFF_DELAY
            );

            if retry_bounded.next_delay().is_none() {
                retry_bounded.reset();
            }
            assert!(black_box(retry_unbounded.next_delay()).unwrap() >= MIN_BACKOFF_DELAY);
            if iter_count.is_multiple_of(32) {
                retry_unbounded.reset();
            }

            let target_id = black_box((iter_count % (FAIR_TARGET_SLOTS + 8)) as u64);
            let host = hosts[iter_count % hosts.len()];
            let _ = black_box(ConnectBurstPacer::hash_target(black_box(host)));
            let dec_fair = black_box(pacer.try_acquire_for(black_box(now_ms), target_id));
            let dec_host = black_box(pacer.try_acquire_host(black_box(now_ms), black_box(host)));
            assert!(black_box(pacer.next_reconnect_delay_for_ms(now_ms, target_id, 200)) >= 200);
            assert_eq!(
                black_box(zero_burst_pacer.try_acquire(now_ms)),
                PaceDecision::DelayMs(u64::MAX)
            );
            let _ = black_box(pacer.try_acquire_for(now_ms.saturating_sub(2_500), target_id));
            if iter_count.is_multiple_of(128) {
                let _ = black_box(pacer.try_acquire_for(u64::MAX, target_id));
                let sat_snap = black_box(pacer.snapshot(u64::MAX));
                assert!(sat_snap.saturated_timestamps >= 1);
                pacer.reset(now_ms);
            }

            let snap = black_box(pacer.snapshot(now_ms));
            assert!(snap.available_tokens <= cfg.max_burst);

            stack_buf.clear();
            write!(
                &mut stack_buf,
                "{default_backoff:?}|{retry_bounded:?}|{cfg:?}|{dec_fair:?}|{dec_host:?}|{snap:?}"
            )
            .unwrap();
            assert_no_canaries(stack_buf.as_str(), &canaries, "network Debug stack");
            assert_no_control_or_bidi(stack_buf.as_str(), "network Debug stack");

            reused_str.clear();
            write!(
                &mut reused_str,
                "{default_backoff:?}|{retry_bounded:?}|{cfg:?}|{dec_fair:?}|{dec_host:?}|{snap:?}"
            )
            .unwrap();
            assert_eq!(reused_str.as_str(), stack_buf.as_str());
            assert_eq!(reused_str.capacity(), reused_cap);

            now_ms = now_ms.saturating_add(75);
        },
    );
}

#[test]
fn wave5_installer_updates_selection_and_replacement_zero_alloc_gate() {
    assert_allocator_counts_requests();

    assert_allocation_free_n(
        "installer updates-selection and updates-replacement scalar policy & handover kernels",
        SWEEP_REPLAYS,
        || {
            // Selection policy + diagnostic_policy + component_policy.
            let mut safe_count = 0usize;
            for b in 0u8..=u8::MAX {
                let safe = selection_api_policy::is_safe_tag_byte(black_box(b));
                assert_eq!(safe, selection_diag_policy::is_safe_tag_byte(black_box(b)));
                if safe {
                    safe_count += 1;
                }
            }
            assert_eq!(black_box(safe_count), 65);

            for mask in 0u8..128 {
                let code = selection_diag_policy::classify_candidate_rejection(
                    black_box((mask & 1) != 0),
                    black_box((mask & 2) != 0),
                    black_box((mask & 4) != 0),
                    black_box((mask & 8) != 0),
                    black_box((mask & 16) != 0),
                    black_box((mask & 32) != 0),
                    black_box((mask & 64) != 0),
                );
                assert!(code <= selection_diag_policy::REJECT_INVALID_VERSION);
            }
            assert!(component_policy::component_matches_track(
                component_policy::TRACK_INSTALLER,
                component_policy::TRACK_INSTALLER,
            ));
            assert!(!component_policy::component_matches_track(
                component_policy::TRACK_INSTALLER,
                component_policy::TRACK_UI,
            ));
            assert_eq!(
                selection_plugin_policy::next_asset_source(
                    selection_plugin_policy::FEED_PACKAGES_REPO,
                    selection_plugin_policy::OUTCOME_NOT_FOUND,
                ),
                selection_plugin_policy::ACTION_FALLBACK_LEGACY_UI
            );

            // Replacement API policy + handover scalar kernels.
            let mut valid_states = 0usize;
            let mut valid_phases = 0usize;
            let mut valid_statuses = 0usize;
            for code in 0u8..=u8::MAX {
                if replacement_api_policy::state_code_valid(black_box(code)) {
                    valid_states += 1;
                }
                if handover::phase_code_valid(black_box(code)) {
                    valid_phases += 1;
                }
                if handover::record_status_code_valid(black_box(code)) {
                    valid_statuses += 1;
                }
                let rb = replacement_api_policy::rollback_outcome_state(black_box(code), false);
                assert!(replacement_api_policy::state_code_valid(rb));
                assert_ne!(rb, replacement_api_policy::STATE_COMPLETED);
            }
            assert_eq!(black_box(valid_states), 12);
            assert_eq!(black_box(valid_phases), 7);
            assert_eq!(black_box(valid_statuses), 3);

            for &phase in &[
                PHASE_IDLE,
                PHASE_STANDBY_PREPARED,
                PHASE_QUIESCING_OLD,
                PHASE_OWNER_SWAP_COMMITTED,
                PHASE_STANDBY_ACTIVE,
                PHASE_ROLLED_BACK_VERIFIED,
                PHASE_FAILED_CLOSED,
                u8::MAX,
            ] {
                for &event in &[
                    EVENT_PREPARE_STANDBY,
                    EVENT_BEGIN_QUIESCE,
                    EVENT_COMMIT_OWNER_SWAP,
                    EVENT_ACTIVATE_STANDBY,
                    EVENT_ROLLBACK_VERIFIED,
                    EVENT_QUIESCE_FAILED,
                    EVENT_QUIESCE_TIMED_OUT,
                    EVENT_FAIL_CLOSED,
                    u8::MAX,
                ] {
                    let next = handover::handover_next_phase(black_box(phase), black_box(event));
                    assert!(handover::phase_code_valid(next));
                }
            }
            assert!(handover::durable_commit_receipt_valid(
                7, 8, 101, 10, 8, 101, 11
            ));
            // Raw untagged tuple resolution is fail-closed for old-owner authority.
            assert_eq!(
                handover::resolve_durable_owner_record_code(7, 8, 101, 10, 8, 101, 11),
                OWNER_RESOLUTION_STANDBY_WINS
            );
            assert_eq!(
                handover::resolve_durable_owner_record_code(7, 8, 101, 10, 7, 1, 11),
                OWNER_RESOLUTION_PENDING_FENCE_REQUIRED
            );
            assert_eq!(
                handover::resolve_durable_owner_record_code(7, 8, 101, 10, 7, 1, 10),
                OWNER_RESOLUTION_PENDING_FENCE_REQUIRED
            );
            assert_eq!(
                handover::resolve_durable_owner_record_code(7, 8, 0, 10, 8, 0, 11),
                OWNER_RESOLUTION_FAIL_CLOSED
            );
            // Tagged ownership evidence: positive Aborted fence + Claiming/mismatched/unknown negatives.
            assert_eq!(
                handover::resolve_tagged_owner_evidence_code(
                    7,
                    8,
                    101,
                    10,
                    RECORD_STATUS_ABORTED,
                    7,
                    1,
                    11,
                    8,
                    101,
                    10,
                ),
                OWNER_RESOLUTION_OLD_STILL_OWNS_FENCED
            );
            assert_eq!(
                handover::resolve_tagged_owner_evidence_code(
                    7,
                    8,
                    101,
                    10,
                    RECORD_STATUS_CLAIMING,
                    7,
                    1,
                    11,
                    8,
                    101,
                    10,
                ),
                OWNER_RESOLUTION_PENDING_FENCE_REQUIRED
            );
            assert_eq!(
                handover::resolve_tagged_owner_evidence_code(
                    7,
                    8,
                    101,
                    10,
                    RECORD_STATUS_COMMITTED,
                    8,
                    101,
                    11,
                    8,
                    101,
                    10,
                ),
                OWNER_RESOLUTION_STANDBY_WINS
            );
            assert_eq!(
                handover::resolve_tagged_owner_evidence_code(
                    7,
                    8,
                    101,
                    10,
                    RECORD_STATUS_ABORTED,
                    7,
                    1,
                    11,
                    8,
                    102,
                    10,
                ),
                OWNER_RESOLUTION_FAIL_CLOSED
            );
            assert_eq!(
                handover::resolve_tagged_owner_evidence_code(
                    7,
                    8,
                    101,
                    10,
                    u8::MAX,
                    7,
                    1,
                    11,
                    8,
                    101,
                    10,
                ),
                OWNER_RESOLUTION_FAIL_CLOSED
            );

            // Replacement plugin staging_policy + policy scalar kernels.
            for bits in 0u8..16 {
                let code = staging_policy::rollback_disposition_code(
                    black_box((bits & 1) != 0),
                    black_box((bits & 2) != 0),
                    black_box((bits & 4) != 0),
                    black_box((bits & 8) != 0),
                );
                let disp = staging::classify_rollback_disposition(
                    black_box((bits & 1) != 0),
                    black_box((bits & 2) != 0),
                    black_box((bits & 4) != 0),
                    black_box((bits & 8) != 0),
                );
                assert_eq!(disp as u8, code);
                if (bits & 1) == 0 {
                    assert_ne!(disp, RollbackDisposition::CleanupBackup);
                }
            }
            assert!(staging_policy::is_valid_backup_slot_index(
                1,
                DEFAULT_NUMBERED_SLOT_COUNT
            ));
            assert!(!staging_policy::is_valid_backup_slot_index(
                0,
                DEFAULT_NUMBERED_SLOT_COUNT
            ));
            assert!(replacement_plugin_policy::should_retry_rename(
                WIN_ERROR_SHARING_VIOLATION,
                RETRY_DEADLINE_MS - 1,
            ));
            assert!(!replacement_plugin_policy::should_retry_rename(
                WIN_ERROR_ACCESS_DENIED,
                RETRY_DEADLINE_MS,
            ));
        },
    );

    const SEL_CANARY: &str = "ghp_FIXTURE6FD";
    const REP_CANARY: &str = "sk-FIXTURE485DF";
    const HANDOVER_CANARY: &str = "Bearer_CANARY_INST_HO_5389";
    let canaries = [SEL_CANARY, REP_CANARY, HANDOVER_CANARY];

    let registry = build_installer_core_registry();
    let selection = registry
        .lookup(INSTALLER_CLIENT, UPDATES_SELECTION)
        .unwrap();
    let replacement = registry
        .lookup(INSTALLER_CLIENT, UPDATES_REPLACEMENT)
        .unwrap();

    let candidates = [
        ReleaseCandidate {
            tag: "hexu-installer-v1.0.6",
            draft: false,
            prerelease: false,
            has_required_asset: true,
        },
        ReleaseCandidate {
            tag: "hexu-v1.2.3-10",
            draft: false,
            prerelease: false,
            has_required_asset: true,
        },
        ReleaseCandidate {
            tag: "hexu-packages-v1.1.18-2",
            draft: false,
            prerelease: false,
            has_required_asset: true,
        },
        ReleaseCandidate {
            tag: "hexu-ui-v1.2.3-2",
            draft: false,
            prerelease: false,
            has_required_asset: true,
        },
        ReleaseCandidate {
            tag: "hexu-server-v0.23.2-1",
            draft: false,
            prerelease: false,
            has_required_asset: true,
        },
        ReleaseCandidate {
            tag: "https://ghp_FIXTURE6FD@evil.invalid/hexu-installer-v9.9.9",
            draft: false,
            prerelease: false,
            has_required_asset: true,
        },
        ReleaseCandidate {
            tag: "hexu-installer-v9.9.9\u{202E}ghp_FIXTURE6FD",
            draft: false,
            prerelease: false,
            has_required_asset: true,
        },
    ];

    let probes = [
        SlotProbe {
            slot: BackupSlot::Legacy,
            reclaimable: true,
        },
        SlotProbe {
            slot: BackupSlot::Numbered(0),
            reclaimable: false,
        },
        SlotProbe {
            slot: BackupSlot::Numbered(2),
            reclaimable: true,
        },
    ];
    let recovery_candidates = [
        BackupCandidate {
            slot: BackupSlot::Legacy,
            readable: true,
            modified_at: 200,
        },
        BackupCandidate {
            slot: BackupSlot::Numbered(1),
            readable: true,
            modified_at: 200,
        },
    ];

    let mut stack_buf = StackFmtBuf::<4096>::new();
    let mut reused_str = String::with_capacity(4096);
    let reused_cap = reused_str.capacity();

    assert_allocation_free_n(
        "installer updates-selection, replacement-plugin, replacement-api handover, and redacted formatters",
        REPLAYS,
        || {
            // Selection parity + redacted summaries.
            let plugin_pick = black_box(selection.select_release_for_component(
                black_box(&candidates),
                ReleaseChannel::Stable,
                ReleaseComponent::Installer,
            ));
            let api_pick = black_box(select_component_release(
                black_box(&candidates),
                ReleaseChannel::Stable,
                ReleaseComponent::Installer,
            ));
            let (summary_pick, summary) = black_box(select_component_release_with_summary(
                black_box(&candidates),
                ReleaseChannel::Stable,
                ReleaseComponent::Installer,
            ));
            assert_eq!(plugin_pick, Some("hexu-installer-v1.0.6"));
            assert_eq!(plugin_pick, api_pick);
            assert_eq!(plugin_pick, summary_pick);
            assert!(summary.counts_consistent());

            assert!(is_safe_tag(black_box("hexu-installer-v1.0.6")));
            assert!(is_hexu_tag(black_box("hexu-v1.2.3-10")));
            assert!(is_packages_tag(black_box("hexu-packages-v1.1.18-2")));
            assert!(is_ui_tag(black_box("hexu-ui-v1.2.3-2")));
            assert!(is_server_tag(black_box("hexu-server-v0.23.2-1")));
            assert!(is_installer_tag(black_box("hexu-installer-v1.0.6")));
            assert!(is_canonical_component_tag(black_box(
                "hexu-installer-v1.0.6"
            )));
            assert!(is_valid_release_tag(black_box("hexu-installer-v1.0.6")));
            assert_eq!(
                compare_release_rank(black_box("hexu-installer-v1.0.6"), black_box("v9.9.9")),
                Some(Ordering::Greater)
            );
            assert_eq!(
                compare_release_tags(
                    black_box("hexu-installer-v1.0.6"),
                    black_box("hexu-installer-v1.0.5"),
                ),
                Some(Ordering::Greater)
            );
            assert_eq!(
                black_box(selection.package_feed(black_box(SEL_CANARY))),
                PackageFeed::LegacyUiRepo
            );
            assert_eq!(
                black_box(selection.next_asset_source(
                    PackageFeed::PackagesRepo,
                    AssetLookupOutcome::IntegrityError,
                )),
                NextAssetAction::SurfaceError
            );
            assert_eq!(
                resolve_next_asset_action(PackageFeed::PackagesRepo, AssetLookupOutcome::NotFound),
                NextAssetAction::FallbackLegacyUi
            );

            let ok_insp = inspect_tag_for_component(
                black_box("hexu-installer-v1.0.6"),
                ReleaseComponent::Installer,
            )
            .unwrap();
            assert_eq!(
                ok_insp,
                TagInspection {
                    component: ReleaseComponent::Installer,
                    canonical: true,
                    numeric_run_count: 3,
                    tag_len: 21,
                }
            );
            let bad_unsafe = inspect_candidate_for_component(
                black_box(candidates[5]),
                ReleaseChannel::Stable,
                ReleaseComponent::Installer,
            )
            .unwrap_err();
            assert_eq!(bad_unsafe, TagRejectionReason::UnsafeTag);
            let bad_summary = summarize_component_selection(
                black_box(&candidates[5..]),
                ReleaseChannel::Stable,
                ReleaseComponent::Installer,
            );
            assert!(!bad_summary.has_selection());
            let mut synth =
                ReleaseSelectionSummary::new(ReleaseChannel::Stable, ReleaseComponent::Installer);
            synth.record_rejection(TagRejectionReason::UnsafeTag);

            // Bound UPDATES_REPLACEMENT service + staging plugin.
            let mut st = ReplacementState::Start;
            st = replacement.transition(black_box(st), ReplacementEvent::TargetAbsent);
            assert_eq!(replacement.effect(st), StepEffect::RenameStagedToTarget);
            st = replacement.transition(black_box(st), ReplacementEvent::InstallOk);
            assert_eq!(st, ReplacementState::Completed);

            let chosen = replacement.select_backup_slot(black_box(&probes)).unwrap();
            assert_eq!(chosen, BackupSlot::Numbered(2));
            let recovered = replacement
                .select_recovery_backup(black_box(&recovery_candidates))
                .unwrap();
            assert_eq!(recovered, BackupSlot::Numbered(1));
            let retry = replacement.retry_decision(WIN_ERROR_LOCK_VIOLATION, 1_000);
            assert_eq!(
                retry,
                RetryDecision::Retry {
                    delay_ms: RETRY_INTERVAL_MS
                }
            );

            assert_eq!(
                staging::classify_posix_errno(black_box(26)),
                PosixRenameError::TextFileBusy
            );
            assert_eq!(
                staging::plan_posix_rename_fallback(PosixRenameError::TextFileBusy, true, true, 0),
                RenameFallbackAction::FallbackTwoStepBackup
            );
            assert_eq!(
                staging::validate_staging_pair(
                    black_box(r"C:\Bin\hexu.exe"),
                    black_box(r"c:/bin/.hexu.exe.staged"),
                    ReplacementPlatform::WindowsExe,
                ),
                Ok(())
            );
            let staging_err = staging::validate_staging_pair(
                black_box(r"C:\sk-FIXTURE485DF\CON.exe"),
                black_box(r"C:\sk-FIXTURE485DF\hexu.tmp"),
                ReplacementPlatform::WindowsExe,
            )
            .unwrap_err();
            assert_eq!(staging_err, StagingPathError::ReservedDeviceName);
            let rb_state = staging::safe_rollback_state(ReplacementState::InstallAfterMove, false);
            let rep_diag = ReplacementDiagnostic {
                platform: ReplacementPlatform::WindowsExe,
                state: rb_state,
                effect: replacement.effect(rb_state),
                allocated_slot: Some(chosen),
                retry_decision: Some(RetryDecision::SurfaceError),
                staging_error: Some(staging_err),
                posix_fallback: Some(RenameFallbackAction::SurfaceError),
            };

            // Replacement API fenced handover state machine (valid + CAS conflict + adversarial).
            let matched_record: DurableOwnerObservation = DurableOwnerRecord {
                epoch: 11,
                owner_candidate_id: 101,
                cas_version: 51,
            };
            let receipt: DurableCommitReceipt = matched_record.to_commit_receipt();
            let mut happy = FencedHandoverState::new(10, 11, 101, 50);
            assert_eq!(happy.prepare_standby(), HandoverPhase::StandbyPrepared);
            assert_eq!(happy.begin_quiesce(), HandoverPhase::QuiescingOld);
            assert_eq!(
                happy.commit_owner_swap(true, false, DurableCommitOutcome::Confirmed(receipt)),
                HandoverPhase::OwnerSwapCommitted
            );
            assert!(happy.mark_pending_rebuilt_after_flush());
            assert_eq!(happy.activate_standby(), HandoverPhase::StandbyActive);

            let mut conflict = FencedHandoverState::new(10, 11, 101, 50);
            let _ = conflict.prepare_standby();
            let _ = conflict.begin_quiesce();
            let _ = conflict.commit_owner_swap(true, false, DurableCommitOutcome::CasConflict);
            // Untagged raw tuple stays fail-closed (PendingFenceRequired), never authorizing rollback.
            assert_eq!(
                conflict.resolve_durable_owner_record(DurableOwnerRecord {
                    epoch: 10,
                    owner_candidate_id: 1,
                    cas_version: 51,
                }),
                DurableOwnerResolution::PendingFenceRequired
            );
            assert!(!conflict.can_reactivate_old_owner());
            // In-flight tagged Claiming stays fenced.
            let claiming_evidence = TaggedOwnerEvidence {
                status: DurableRecordStatus::Claiming,
                owner_epoch: 10,
                owner_candidate_id: 1,
                cas_version: 51,
                attempt_epoch: 11,
                attempt_candidate_id: 101,
                attempt_predecessor_cas_version: 50,
            };
            assert_eq!(
                conflict.resolve_tagged_owner_evidence(claiming_evidence),
                DurableOwnerResolution::PendingFenceRequired
            );
            assert!(!conflict.can_reactivate_old_owner());
            // Positive tagged Aborted fence authorizes verified old-owner rollback.
            let aborted_evidence = TaggedOwnerEvidence {
                status: DurableRecordStatus::Aborted,
                owner_epoch: 10,
                owner_candidate_id: 1,
                cas_version: 51,
                attempt_epoch: 11,
                attempt_candidate_id: 101,
                attempt_predecessor_cas_version: 50,
            };
            assert_eq!(
                conflict.resolve_tagged_owner_evidence(aborted_evidence),
                DurableOwnerResolution::OldStillOwnsFenced
            );
            assert!(conflict.can_reactivate_old_owner());
            assert_eq!(
                conflict.report_rollback(true, true),
                HandoverPhase::RolledBackVerified
            );
            // Mismatched tagged Aborted evidence fails closed.
            let mut mismatched = FencedHandoverState::new(10, 11, 101, 50);
            let _ = mismatched.prepare_standby();
            let _ = mismatched.begin_quiesce();
            let _ = mismatched.commit_owner_swap(true, false, DurableCommitOutcome::CasConflict);
            assert_eq!(
                mismatched.resolve_tagged_owner_evidence(TaggedOwnerEvidence {
                    attempt_candidate_id: 102,
                    ..aborted_evidence
                }),
                DurableOwnerResolution::FailClosed
            );
            assert_eq!(mismatched.phase(), HandoverPhase::FailedClosed);
            let invalid_bind = FencedHandoverState::new(10, 11, 0, 50);
            assert_eq!(invalid_bind.phase(), HandoverPhase::FailedClosed);

            let _hostile = black_box(HANDOVER_CANARY);

            stack_buf.clear();
            write!(
                &mut stack_buf,
                "{summary}|{bad_summary}|{ok_insp}|{bad_unsafe}|{synth}|{:?}|{:?}|{rep_diag}|{rep_diag:?}|{staging_err:?}|{}|{}|{}|{happy:?}|{conflict:?}|{invalid_bind:?}|{receipt:?}|{aborted_evidence:?}",
                candidates[5],
                candidates[6],
                happy.phase(),
                HandoverEvent::CommitOwnerSwap,
                aborted_evidence.status,
            )
            .unwrap();
            assert_no_canaries(stack_buf.as_str(), &canaries, "installer sel+rep+ho stack");
            assert_no_control_or_bidi(stack_buf.as_str(), "installer sel+rep+ho stack");

            reused_str.clear();
            write!(
                &mut reused_str,
                "{summary}|{bad_summary}|{ok_insp}|{bad_unsafe}|{synth}|{:?}|{:?}|{rep_diag}|{rep_diag:?}|{staging_err:?}|{}|{}|{}|{happy:?}|{conflict:?}|{invalid_bind:?}|{receipt:?}|{aborted_evidence:?}",
                candidates[5],
                candidates[6],
                happy.phase(),
                HandoverEvent::CommitOwnerSwap,
                aborted_evidence.status,
            )
            .unwrap();
            assert_eq!(reused_str.as_str(), stack_buf.as_str());
            assert_eq!(reused_str.capacity(), reused_cap);
        },
    );
}

#[test]
fn wave5_installer_plugin_api_zero_alloc_gate() {
    assert_allocator_counts_requests();

    assert_allocation_free_n(
        "installer hexu-plugin-api scalar lease_policy and policy kernels",
        SWEEP_REPLAYS,
        || {
            let mut valid_bytes = 0usize;
            for b in 0u8..=u8::MAX {
                let ok = is_valid_name_byte(black_box(b));
                assert_eq!(ok, b > 0x20 && b != 0x7F);
                if ok {
                    valid_bytes += 1;
                }
            }
            assert_eq!(black_box(valid_bytes), 222);

            assert!(!black_box(is_valid_contract_version(black_box(0))));
            assert!(black_box(is_valid_contract_version(black_box(1))));

            for bits in 0u8..16 {
                let disp = lease_release_disposition(
                    black_box((bits & 1) != 0),
                    black_box((bits & 2) != 0),
                    black_box((bits & 4) != 0),
                    black_box((bits & 8) != 0),
                );
                assert_eq!(
                    disp,
                    if bits == 15 {
                        LEASE_RELEASE_OK
                    } else {
                        LEASE_RELEASE_STALE
                    }
                );
            }

            for pinned in [false, true] {
                for deps in [0usize, 1] {
                    for leases in [0usize, 1] {
                        assert_eq!(
                            can_unload_slot(black_box(pinned), black_box(deps), black_box(leases),),
                            !pinned && deps == 0 && leases == 0
                        );
                    }
                }
            }

            assert!(is_valid_name(black_box("updates.replacement")));
            assert!(!is_valid_name(black_box("bad\0name")));
            assert!(!is_valid_name(black_box("\u{00a0}nbsp")));

            assert!(plugin_policy::version_matches(1, 1));
            assert!(!plugin_policy::version_matches(0, 0));
            assert_eq!(
                plugin_policy::select_provider_disposition(false, false, 2, false),
                plugin_policy::SELECT_AMBIGUOUS
            );
            assert_eq!(
                plugin_policy::unload_blocker_mask(false, false, false, false),
                plugin_policy::BLOCKER_UNKNOWN
            );
            assert!(plugin_policy::slot_available(true, false));
            assert!(plugin_policy::can_begin_drain(true, false, false));
            assert!(plugin_policy::can_unload(true, false, false, false));
            assert_eq!(
                plugin_policy::wasm_discovery_disposition(true, true, 2, false, false, true, false),
                plugin_policy::WASM_UNSUPPORTED_ABI
            );
        },
    );

    const SECRET_CANARY: &str = "sk-FIXTURE3AAC8";
    let canaries = [SECRET_CANARY];

    let plan_errors = [
        PlanError::InvalidName(SECRET_CANARY.into()),
        PlanError::DuplicateInstance(SECRET_CANARY.into()),
        PlanError::UnknownPin(SECRET_CANARY.into()),
        PlanError::Missing {
            consumer: SECRET_CANARY.into(),
            service: format!("svc.{SECRET_CANARY}"),
            version: nz(2),
            provider: Some(format!("prov.{SECRET_CANARY}")),
        },
        PlanError::Ambiguous {
            consumer: SECRET_CANARY.into(),
            service: format!("svc.{SECRET_CANARY}"),
            candidates: vec![format!("c1.{SECRET_CANARY}"), format!("c2.{SECRET_CANARY}")],
        },
        PlanError::Cycle(vec![
            format!("n1.{SECRET_CANARY}"),
            format!("n2.{SECRET_CANARY}"),
        ]),
    ];
    let expected_kinds = [
        ResolutionErrorKind::InvalidName,
        ResolutionErrorKind::DuplicateInstance,
        ResolutionErrorKind::UnknownPin,
        ResolutionErrorKind::Missing,
        ResolutionErrorKind::Ambiguous,
        ResolutionErrorKind::Cycle,
    ];

    let mut registry = build_plugin_api_registry();
    let mut foreign_registry = build_plugin_api_registry();
    let pinned_lease = registry.acquire("main", SECRET_CANARY).unwrap();
    let mut stale_released = registry.acquire("opt", "tmp-inst-lease").unwrap();
    registry.release(&mut stale_released).unwrap();
    let mut foreign_lease = foreign_registry.acquire("main", SECRET_CANARY).unwrap();

    let active_map = BTreeMap::from([(
        "main".to_owned(),
        ActiveInstance {
            pinned: true,
            required: BTreeSet::new(),
            leases: BTreeSet::from([SECRET_CANARY.to_owned()]),
        },
    )]);
    let plan_summary = build_plugin_api_deployment()
        .resolve()
        .unwrap()
        .diagnostic();
    let host_diag = HostErrorDiagnostic::Start {
        cause_kind: io::ErrorKind::PermissionDenied,
    };
    let dsh_call = DshCall::Fetch {
        url: "https://secret.invalid/sk-FIXTURE3AAC8",
        method: "POST",
        body: Some(SECRET_CANARY),
    };
    let wasm_accept = json!({"wasm": {"abi": 1, "ui": "ui.wasm", "server": "srv.wasm"}});
    let wasm_bad_mod = json!({"wasm": {"abi": 1, "ui": "../escape.wasm"}});
    let files = ["README.md", "package.json"];
    let supported = BTreeSet::from([Slot::Message]);
    let permitted = BTreeSet::from([Slot::Inspector]);
    let surface_ids = ["hexu.slot.v1.message.a", "hexu.slot.v1.unknown_slot.b"];

    let mut stack_buf = StackFmtBuf::<4096>::new();
    let mut reused_str = String::with_capacity(4096);
    let reused_cap = reused_str.capacity();

    assert_allocation_free_n(
        "installer hexu-plugin-api registry, lease fencing, and redacted diagnostics",
        SWEEP_REPLAYS,
        || {
            for (err, expected_kind) in plan_errors.iter().zip(expected_kinds.iter()) {
                let diag = black_box(err.diagnostic());
                assert_eq!(diag.kind, *expected_kind);

                stack_buf.clear();
                write!(&mut stack_buf, "{diag}|{diag:?}|{err}|{err:?}").unwrap();
                assert_no_canaries(stack_buf.as_str(), &canaries, "installer PlanError stack");
                if *expected_kind != ResolutionErrorKind::Cycle {
                    assert!(stack_buf.as_str().contains(PLUGIN_REDACTED));
                }

                reused_str.clear();
                write!(&mut reused_str, "{diag}|{diag:?}|{err}|{err:?}").unwrap();
                assert_eq!(reused_str.as_str(), stack_buf.as_str());
                assert_eq!(reused_str.capacity(), reused_cap);
            }

            let svc = registry.lookup(black_box("app"), SVC_MAIN_V1).unwrap();
            assert_eq!(black_box(svc.decide(black_box(2))), 69);
            assert!(black_box(registry.lookup("app", SVC_MAIN_V2)).is_none());
            assert!(black_box(registry.lookup("app", SVC_MAIN_V0)).is_none());
            assert!(black_box(registry.lookup("app", SVC_BAD_NAME)).is_none());
            assert!(black_box(registry.lookup("app", SVC_MAIN_WRONG)).is_none());
            assert_eq!(
                black_box(registry.diagnose_service("app", "svc.main")),
                LookupDisposition::Available
            );
            let d_ver = black_box(registry.diagnose_lookup("app", SVC_MAIN_V2));
            assert_eq!(d_ver.disposition, ContractDisposition::VersionMismatch);

            let blocked = black_box(registry.blocker_summary(black_box("main")));
            assert!(blocked.is_pinned());
            assert!(
                black_box(lifecycle::blocker_summary(&active_map, black_box("main"))).has_leases()
            );
            assert!(black_box(registry.is_lease_live(&pinned_lease)));
            assert_eq!(
                black_box(registry.release(&mut stale_released)),
                Err(LeaseError::Stale)
            );
            assert_eq!(
                black_box(registry.release(&mut foreign_lease)),
                Err(LeaseError::Stale)
            );

            let reg_summary = black_box(registry.diagnostic());
            let lease_blocker = Blocker::Lease(SECRET_CANARY);
            let adapter_diag = black_box(Role::Server(Server::WasmV1).diagnose_adapter_version(2));
            let guest_diag = black_box(guest::diagnose_guest_version(0));
            assert!(adapter_diag.is_version_mismatch());
            assert!(guest_diag.is_version_mismatch());

            stack_buf.clear();
            write!(
                &mut stack_buf,
                "{blocked}|{lease_blocker}|{lease_blocker:?}|{reg_summary}|{plan_summary}|{host_diag}|{pinned_lease}|{}|{d_ver}|{dsh_call}|{}",
                pinned_lease.id(),
                ManifestError::UnsupportedAbi,
            )
            .unwrap();
            assert_no_canaries(stack_buf.as_str(), &canaries, "installer plugin stack");

            reused_str.clear();
            write!(
                &mut reused_str,
                "{blocked}|{lease_blocker}|{lease_blocker:?}|{reg_summary}|{plan_summary}|{host_diag}|{pinned_lease}|{}|{d_ver}|{dsh_call}|{}",
                pinned_lease.id(),
                ManifestError::UnsupportedAbi,
            )
            .unwrap();
            assert_eq!(reused_str.as_str(), stack_buf.as_str());
            assert_eq!(reused_str.capacity(), reused_cap);

            assert_eq!(
                black_box(adapters::discover(&wasm_accept, &Value::Null, &files)).unwrap(),
                Roles {
                    client: Some(Client::WasmV1),
                    server: Some(Server::WasmV1),
                }
            );
            assert_eq!(
                black_box(adapters::discover(&wasm_bad_mod, &Value::Null, &files)),
                Err(ManifestError::InvalidModule)
            );
            assert!(black_box(Contribution::parse("hexu.slot.v1.unknown_slot.b")).is_none());
            assert!(black_box(surfaces::visible(surface_ids, &supported, &permitted)).is_empty());
        },
    );

    drop(pinned_lease);
    drop(foreign_lease);
}
