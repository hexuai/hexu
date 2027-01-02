//! Host plugin registry binding for trusted built-in `hexu-core` services.
//!
//! All required services (`HEXU_HOME`, `PASEO_HOME`, `UPDATES_SELECTION`,
//! `UPDATES_REPLACEMENT`) are declared in one host deployment profile, resolved
//! and verified once through `hexu-plugin-api`, and cached as bound `Arc<dyn ...>`
//! handles so hot paths perform zero registry lookups and zero direct
//! concrete-plugin bypasses.

use hexu_home_api::{HEXU_HOME, HexuHomeService, PASEO_HOME, PaseoHomeService};
use hexu_paseo_home_plugin::PaseoHomePlugin;
use hexu_plugin_api::{
    host::{Catalog, Context, Exports, HostError, Plugin},
    registry::{Deployment, Instance, Need, Registry},
};
use hexu_updates_replacement_api::{UPDATES_REPLACEMENT, UpdatesReplacementService};
use hexu_updates_replacement_plugin::UpdatesReplacementPlugin;
use hexu_updates_selection_api::{UPDATES_SELECTION, UpdatesSelectionService};
use hexu_updates_selection_plugin::UpdatesSelectionPlugin;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    num::NonZeroU32,
    sync::{Arc, LazyLock, OnceLock},
};

const HOST_CONSUMER_ID: &str = "hexu-installer-host";
const PASEO_HOME_INSTANCE_ID: &str = "paseo-home";
const UPDATES_SELECTION_INSTANCE_ID: &str = "updates-selection";
const UPDATES_REPLACEMENT_INSTANCE_ID: &str = "updates-replacement";

const HEXU_HOME_SERVICE: &str = HEXU_HOME.name();
const PASEO_HOME_SERVICE: &str = PASEO_HOME.name();
const UPDATES_SELECTION_SERVICE: &str = "updates.selection";
const UPDATES_REPLACEMENT_SERVICE: &str = "updates.replacement";

struct BoundServices {
    hexu_home: Arc<dyn HexuHomeService>,
    paseo_home: Arc<dyn PaseoHomeService>,
    updates_selection: Arc<dyn UpdatesSelectionService>,
    updates_replacement: Arc<dyn UpdatesReplacementService>,
}

pub(crate) struct CoreServices {
    _registry: Registry<Exports>,
    hexu_home: Arc<dyn HexuHomeService>,
    paseo_home: Arc<dyn PaseoHomeService>,
    updates_selection: Arc<dyn UpdatesSelectionService>,
    updates_replacement: Arc<dyn UpdatesReplacementService>,
}

impl CoreServices {
    pub(crate) fn hexu_home(&self) -> &dyn HexuHomeService {
        self.hexu_home.as_ref()
    }

    pub(crate) fn paseo_home(&self) -> &dyn PaseoHomeService {
        self.paseo_home.as_ref()
    }

    pub(crate) fn updates_selection(&self) -> &dyn UpdatesSelectionService {
        self.updates_selection.as_ref()
    }

    pub(crate) fn updates_replacement(&self) -> &dyn UpdatesReplacementService {
        self.updates_replacement.as_ref()
    }
}

struct InstallerHostPlugin {
    slot: Arc<OnceLock<BoundServices>>,
}

impl Plugin for InstallerHostPlugin {
    fn id(&self) -> &'static str {
        HOST_CONSUMER_ID
    }

    fn mount(&self, context: Context<'_>) -> io::Result<Exports> {
        let bound = BoundServices {
            hexu_home: context.require(HEXU_HOME)?,
            paseo_home: context.require(PASEO_HOME)?,
            updates_selection: context.require(UPDATES_SELECTION)?,
            updates_replacement: context.require(UPDATES_REPLACEMENT)?,
        };
        self.slot.set(bound).map_err(|_| {
            io::Error::new(
                io::ErrorKind::AlreadyExists,
                "installer host already mounted",
            )
        })?;
        Ok(Exports::default())
    }
}

fn v(version: u32) -> NonZeroU32 {
    NonZeroU32::new(version).expect("service version must be non-zero")
}

fn provider_instance(id: &str, plugin: &str, service: &str, version: u32) -> Instance {
    provider_instance_services(id, plugin, &[(service, version)])
}

fn provider_instance_services(id: &str, plugin: &str, services: &[(&str, u32)]) -> Instance {
    Instance {
        id: id.into(),
        plugin: plugin.into(),
        provides: services
            .iter()
            .map(|&(service, version)| (service.into(), v(version)))
            .collect(),
        needs: BTreeMap::new(),
    }
}

fn need(provider: &str, version: u32) -> Need {
    Need {
        version: v(version),
        provider: Some(provider.into()),
        optional: false,
    }
}

fn default_deployment() -> Deployment {
    Deployment {
        instances: vec![
            provider_instance_services(
                PASEO_HOME_INSTANCE_ID,
                "paseo-home",
                &[
                    (HEXU_HOME_SERVICE, HEXU_HOME.version()),
                    (PASEO_HOME_SERVICE, PASEO_HOME.version()),
                ],
            ),
            provider_instance(
                UPDATES_SELECTION_INSTANCE_ID,
                "updates-selection",
                UPDATES_SELECTION_SERVICE,
                1,
            ),
            provider_instance(
                UPDATES_REPLACEMENT_INSTANCE_ID,
                "updates-replacement",
                UPDATES_REPLACEMENT_SERVICE,
                1,
            ),
            Instance {
                id: HOST_CONSUMER_ID.into(),
                plugin: HOST_CONSUMER_ID.into(),
                provides: BTreeMap::new(),
                needs: BTreeMap::from([
                    (
                        HEXU_HOME_SERVICE.into(),
                        need(PASEO_HOME_INSTANCE_ID, HEXU_HOME.version()),
                    ),
                    (
                        PASEO_HOME_SERVICE.into(),
                        need(PASEO_HOME_INSTANCE_ID, PASEO_HOME.version()),
                    ),
                    (
                        UPDATES_SELECTION_SERVICE.into(),
                        need(UPDATES_SELECTION_INSTANCE_ID, 1),
                    ),
                    (
                        UPDATES_REPLACEMENT_SERVICE.into(),
                        need(UPDATES_REPLACEMENT_INSTANCE_ID, 1),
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
    }
}

fn default_catalog() -> Catalog {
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
}

fn start_with_catalog(
    mut catalog: Catalog,
    deployment: Deployment,
) -> Result<CoreServices, HostError> {
    let slot = Arc::new(OnceLock::new());
    catalog
        .register(InstallerHostPlugin {
            slot: Arc::clone(&slot),
        })
        .expect("register hexu-installer-host");

    let registry = catalog.start(deployment)?;
    drop(catalog);
    let bound = Arc::into_inner(slot)
        .expect("installer host plugin dropped with catalog")
        .into_inner()
        .expect("hexu-installer-host must mount");
    Ok(CoreServices {
        _registry: registry,
        hexu_home: bound.hexu_home,
        paseo_home: bound.paseo_home,
        updates_selection: bound.updates_selection,
        updates_replacement: bound.updates_replacement,
    })
}

fn start_with_deployment(deployment: Deployment) -> Result<CoreServices, HostError> {
    start_with_catalog(default_catalog(), deployment)
}

static SERVICES: LazyLock<CoreServices> = LazyLock::new(|| {
    start_with_deployment(default_deployment()).expect("built-in hexu-core services failed to bind")
});

pub(crate) fn init() {
    let _ = services();
}

pub(crate) fn services() -> &'static CoreServices {
    &SERVICES
}

pub(crate) fn hexu_home() -> &'static dyn HexuHomeService {
    services().hexu_home()
}

pub(crate) fn paseo_home() -> &'static dyn PaseoHomeService {
    services().paseo_home()
}

pub(crate) fn updates_selection() -> &'static dyn UpdatesSelectionService {
    services().updates_selection()
}

pub(crate) fn updates_replacement() -> &'static dyn UpdatesReplacementService {
    services().updates_replacement()
}

#[cfg(test)]
mod tests {
    use super::*;
    use hexu_home_api::{ConflictProbe, HexuHomeSource, HomeProbe};
    use hexu_plugin_api::{lifecycle::Blocker, registry::PlanError};

    #[test]
    fn binds_all_builtin_services_and_rejects_missing_provider() {
        init();
        assert_eq!(
            hexu_home().resolve_source(None, None),
            HexuHomeSource::DefaultUserHome
        );

        // Removing any provider instance fails planning with the first missing service.
        for (instance_id, service_name) in [
            (PASEO_HOME_INSTANCE_ID, HEXU_HOME_SERVICE),
            (UPDATES_SELECTION_INSTANCE_ID, UPDATES_SELECTION_SERVICE),
            (UPDATES_REPLACEMENT_INSTANCE_ID, UPDATES_REPLACEMENT_SERVICE),
        ] {
            let mut deployment = default_deployment();
            deployment.instances.retain(|inst| inst.id != instance_id);
            deployment.pins.remove(instance_id);
            match start_with_deployment(deployment) {
                Err(HostError::Plan(PlanError::Missing {
                    consumer,
                    service,
                    version,
                    provider,
                })) => {
                    assert_eq!(consumer, HOST_CONSUMER_ID);
                    assert_eq!(service, service_name);
                    assert_eq!(version, v(1));
                    assert_eq!(provider.as_deref(), Some(instance_id));
                }
                other => panic!(
                    "expected PlanError::Missing for {service_name}, got {:?}",
                    other.err()
                ),
            }
        }

        // Removing either individual home contract from the unified provider also fails planning.
        for service_name in [HEXU_HOME_SERVICE, PASEO_HOME_SERVICE] {
            let mut deployment = default_deployment();
            let provider = deployment
                .instances
                .iter_mut()
                .find(|inst| inst.id == PASEO_HOME_INSTANCE_ID)
                .unwrap();
            provider.provides.remove(service_name);
            match start_with_deployment(deployment) {
                Err(HostError::Plan(PlanError::Missing {
                    consumer,
                    service,
                    version,
                    provider,
                })) => {
                    assert_eq!(consumer, HOST_CONSUMER_ID);
                    assert_eq!(service, service_name);
                    assert_eq!(version, v(1));
                    assert_eq!(provider.as_deref(), Some(PASEO_HOME_INSTANCE_ID));
                }
                other => panic!(
                    "expected PlanError::Missing for {service_name}, got {:?}",
                    other.err()
                ),
            }
        }
    }

    #[test]
    fn bound_hexu_home_and_paseo_home_have_full_delegation_parity() {
        let core = start_with_deployment(default_deployment()).unwrap();
        let hexu = core.hexu_home();
        let paseo = core.paseo_home();

        for home_bits in 0u8..16 {
            let home = HomeProbe {
                has_override: home_bits & 1 != 0,
                server_paseo_present: home_bits & 2 != 0,
                legacy_paseo_present: home_bits & 4 != 0,
                upstream_present: home_bits & 8 != 0,
            };
            assert_eq!(hexu.resolve_paseo_home(home), paseo.resolve(home));
            for conflict_bits in 0u8..32 {
                let conflict = ConflictProbe {
                    conflicting_writer_lock: conflict_bits & 1 != 0,
                    broken_link: conflict_bits & 2 != 0,
                    split_homes: conflict_bits & 4 != 0,
                    identity_mismatch: conflict_bits & 8 != 0,
                    needs_alias_link: conflict_bits & 16 != 0,
                };
                assert_eq!(
                    hexu.preflight_paseo_home(conflict),
                    paseo.preflight(conflict)
                );
                assert_eq!(
                    hexu.evaluate_paseo_home(home, conflict),
                    paseo.evaluate(home, conflict)
                );
            }
        }
    }

    #[test]
    fn version_mismatch_is_rejected_at_plan_and_mount() {
        for service_name in [HEXU_HOME_SERVICE, UPDATES_SELECTION_SERVICE] {
            let mut plan_mismatch = default_deployment();
            let host = plan_mismatch
                .instances
                .iter_mut()
                .find(|inst| inst.id == HOST_CONSUMER_ID)
                .unwrap();
            host.needs.get_mut(service_name).unwrap().version = v(2);
            assert!(matches!(
                start_with_deployment(plan_mismatch),
                Err(HostError::Plan(PlanError::Missing {
                    service,
                    version,
                    ..
                })) if service == service_name && version == v(2)
            ));
        }

        for (instance_id, service_name) in [
            (PASEO_HOME_INSTANCE_ID, HEXU_HOME_SERVICE),
            (UPDATES_REPLACEMENT_INSTANCE_ID, UPDATES_REPLACEMENT_SERVICE),
        ] {
            let mut export_mismatch = default_deployment();
            let provider = export_mismatch
                .instances
                .iter_mut()
                .find(|inst| inst.id == instance_id)
                .unwrap();
            provider.provides.insert(service_name.into(), v(2));
            let host = export_mismatch
                .instances
                .iter_mut()
                .find(|inst| inst.id == HOST_CONSUMER_ID)
                .unwrap();
            host.needs.get_mut(service_name).unwrap().version = v(2);
            assert!(matches!(
                start_with_deployment(export_mismatch),
                Err(HostError::Start(err))
                    if err.instance == instance_id
                        && err.cause.kind() == io::ErrorKind::InvalidData
            ));
        }
    }

    #[test]
    fn bound_providers_reject_unload_and_drain() {
        let mut core = start_with_deployment(default_deployment()).unwrap();
        for provider in [
            PASEO_HOME_INSTANCE_ID,
            UPDATES_SELECTION_INSTANCE_ID,
            UPDATES_REPLACEMENT_INSTANCE_ID,
        ] {
            let blockers = core._registry.blockers(provider);
            assert!(
                blockers.contains(&Blocker::Pinned),
                "{provider} should be pinned: {blockers:?}"
            );
            assert!(
                blockers.contains(&Blocker::RequiredBy(HOST_CONSUMER_ID)),
                "{provider} should be required by host: {blockers:?}"
            );
            assert!(
                !core._registry.begin_drain(provider),
                "{provider} must not drain while bound"
            );
            assert!(
                !core._registry.unload(provider),
                "{provider} must not unload while bound"
            );
        }
    }

    #[test]
    fn custom_updates_selection_provider_substitution_drives_installer_selection() {
        use crate::net::{
            PACKAGES_REPO, ReleaseTarget, SERVER_REPO, UI_REPO, resolve_ui_latest_fallback_with,
            select_daemon_from_list_with, select_from_list_with, select_ui_from_lists_with,
        };
        use hexu_updates_selection_api::{
            AssetLookupOutcome, NextAssetAction, PackageFeed, ReleaseCandidate, ReleaseChannel,
            ReleaseComponent,
        };
        use serde_json::json;
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct CustomSelectionService {
            component_calls: Arc<AtomicUsize>,
        }

        impl UpdatesSelectionService for CustomSelectionService {
            fn select_release<'a>(
                &self,
                candidates: &[ReleaseCandidate<'a>],
                _channel: ReleaseChannel,
            ) -> Option<&'a str> {
                candidates.first().map(|c| c.tag)
            }

            fn select_release_for_component<'a>(
                &self,
                candidates: &[ReleaseCandidate<'a>],
                channel: ReleaseChannel,
                component: ReleaseComponent,
            ) -> Option<&'a str> {
                self.component_calls.fetch_add(1, Ordering::Relaxed);
                // Invert the normal highest-tag order by picking the first eligible matching tag
                // in feed order so the test proves this substituted provider—not the built-in
                // plugin—decided every component track.
                candidates
                    .iter()
                    .find(|cand| cand.is_eligible(channel) && component.matches_tag(cand.tag))
                    .map(|cand| cand.tag)
            }

            fn package_feed(&self, asset_name: &str) -> PackageFeed {
                if asset_name == "custom-pkg.bin" {
                    PackageFeed::PackagesRepo
                } else {
                    PackageFeed::LegacyUiRepo
                }
            }

            fn next_asset_source(
                &self,
                feed: PackageFeed,
                outcome: AssetLookupOutcome,
            ) -> NextAssetAction {
                match (feed, outcome) {
                    (_, AssetLookupOutcome::Found) => NextAssetAction::UseResult,
                    (PackageFeed::PackagesRepo, AssetLookupOutcome::NotFound) => {
                        NextAssetAction::FallbackLegacyUi
                    }
                    _ => NextAssetAction::SurfaceError,
                }
            }
        }

        struct CustomSelectionPlugin {
            component_calls: Arc<AtomicUsize>,
        }

        impl Plugin for CustomSelectionPlugin {
            fn id(&self) -> &'static str {
                "custom-updates-selection"
            }

            fn mount(&self, _: Context<'_>) -> io::Result<Exports> {
                let mut exports = Exports::default();
                exports.provide(
                    UPDATES_SELECTION,
                    Arc::new(CustomSelectionService {
                        component_calls: Arc::clone(&self.component_calls),
                    }),
                )?;
                Ok(exports)
            }
        }

        let component_calls = Arc::new(AtomicUsize::new(0));
        let mut catalog = Catalog::default();
        catalog
            .register(PaseoHomePlugin)
            .expect("register paseo-home");
        catalog
            .register(CustomSelectionPlugin {
                component_calls: Arc::clone(&component_calls),
            })
            .expect("register custom updates-selection");
        catalog
            .register(UpdatesReplacementPlugin)
            .expect("register updates-replacement");

        let mut deployment = default_deployment();
        deployment
            .instances
            .iter_mut()
            .find(|inst| inst.id == UPDATES_SELECTION_INSTANCE_ID)
            .unwrap()
            .plugin = "custom-updates-selection".into();

        let core = start_with_catalog(catalog, deployment).unwrap();
        let svc = core.updates_selection();

        // Feed places older tags BEFORE newer tags; the substituted provider picks first-eligible
        // rather than highest-ranked, proving dispatch goes through the bound UPDATES_SELECTION
        // contract across all 5 tracks + Any.
        let list = json!([
            {"tag_name": "hexu-v1.0.0", "draft": false, "prerelease": false, "assets": [{"name": "a"}]},
            {"tag_name": "hexu-v9.0.0", "draft": false, "prerelease": false, "assets": [{"name": "a"}]},
            {"tag_name": "hexu-ui-v1.0.0", "draft": false, "prerelease": false, "assets": [{"name": "a"}]},
            {"tag_name": "hexu-ui-v9.0.0", "draft": false, "prerelease": false, "assets": [{"name": "a"}]},
            {"tag_name": "hexu-server-v0.1.0", "draft": false, "prerelease": false, "assets": [{"name": "a"}]},
            {"tag_name": "hexu-server-v9.0.0", "draft": false, "prerelease": false, "assets": [{"name": "a"}]},
            {"tag_name": "hexu-packages-v1.0.0", "draft": false, "prerelease": false, "assets": [{"name": "a"}]},
            {"tag_name": "hexu-packages-v9.0.0", "draft": false, "prerelease": false, "assets": [{"name": "a"}]},
            {"tag_name": "hexu-installer-v1.0.0", "draft": false, "prerelease": false, "assets": [{"name": "a"}]},
            {"tag_name": "hexu-installer-v9.0.0", "draft": false, "prerelease": false, "assets": [{"name": "a"}]}
        ]);
        let entries = list.as_array().unwrap();
        assert_eq!(
            select_from_list_with(svc, entries, "a", "hexu"),
            Some("hexu-v1.0.0")
        );
        assert_eq!(
            select_from_list_with(svc, entries, "a", "ui"),
            Some("hexu-ui-v1.0.0")
        );
        assert_eq!(
            select_from_list_with(svc, entries, "a", "server"),
            Some("hexu-server-v0.1.0")
        );
        assert_eq!(
            select_from_list_with(svc, entries, "a", "packages"),
            Some("hexu-packages-v1.0.0")
        );
        assert_eq!(
            select_from_list_with(svc, entries, "a", "installer"),
            Some("hexu-installer-v1.0.0")
        );
        assert_eq!(
            select_from_list_with(svc, entries, "a", "any"),
            Some("hexu-v1.0.0")
        );

        // Daemon selection honors the substituted provider.
        assert_eq!(
            select_daemon_from_list_with(svc, entries, &["a".to_owned()]),
            Some(ReleaseTarget {
                repo: SERVER_REPO.to_owned(),
                tag: "hexu-server-v0.1.0".to_owned(),
                asset: "a".to_owned(),
            })
        );

        // UI multi-list selection and fallback routing honor custom `package_feed`.
        let pkg_list = json!([
            {"tag_name": "hexu-packages-v1.1.0", "draft": false, "prerelease": false, "assets": [{"name": "custom-pkg.bin"}]}
        ]);
        let ui_list = json!([
            {"tag_name": "hexu-ui-v1.1.0", "draft": false, "prerelease": false, "assets": [{"name": "custom-pkg.bin"}]}
        ]);
        assert_eq!(
            select_ui_from_lists_with(
                svc,
                pkg_list.as_array().unwrap(),
                ui_list.as_array().unwrap(),
                "custom-pkg.bin"
            ),
            Some(ReleaseTarget {
                repo: PACKAGES_REPO.to_owned(),
                tag: "hexu-packages-v1.1.0".to_owned(),
                asset: "custom-pkg.bin".to_owned(),
            })
        );

        let mut probed = Vec::new();
        let fallback = resolve_ui_latest_fallback_with(
            svc,
            "custom-pkg.bin",
            "hexu-ui-v1.1.0",
            |repo, tag, _| {
                probed.push((repo.to_owned(), tag.to_owned()));
                Ok((repo == UI_REPO).then(|| "a".repeat(64)))
            },
        )
        .unwrap();
        assert_eq!(
            probed,
            vec![
                (PACKAGES_REPO.to_owned(), "hexu-packages-v1.1.0".to_owned()),
                (UI_REPO.to_owned(), "hexu-ui-v1.1.0".to_owned()),
            ]
        );
        assert_eq!(
            fallback,
            Some(ReleaseTarget {
                repo: UI_REPO.to_owned(),
                tag: "hexu-ui-v1.1.0".to_owned(),
                asset: "custom-pkg.bin".to_owned(),
            })
        );

        assert_eq!(component_calls.load(Ordering::Relaxed), 9);
    }

    #[test]
    fn custom_home_provider_substitution_drives_installer_home_resolution() {
        use crate::fs_ops::paseo_home::{Layout, hexu_home_with, named_with};
        use hexu_home_api::{HexuHomeEnv, HexuHomeLayout, HomeSelection, PreflightStatus};
        use std::{
            ffi::OsStr,
            fs,
            path::PathBuf,
            sync::atomic::{AtomicUsize, Ordering},
        };

        struct CustomHomeService {
            source_calls: Arc<AtomicUsize>,
            layout_calls: Arc<AtomicUsize>,
            resolve_calls: Arc<AtomicUsize>,
            preflight_calls: Arc<AtomicUsize>,
            force_hexu_explicit: bool,
            block_preflight: bool,
        }

        impl HexuHomeService for CustomHomeService {
            fn resolve_source(
                &self,
                cli_home: Option<&str>,
                hexu_home: Option<&str>,
            ) -> HexuHomeSource {
                self.source_calls.fetch_add(1, Ordering::Relaxed);
                if self.force_hexu_explicit {
                    HexuHomeSource::HexuHomeEnv
                } else {
                    PaseoHomePlugin.resolve_source(cli_home, hexu_home)
                }
            }

            fn resolve_layout(&self, inputs: &HexuHomeEnv<'_>) -> HexuHomeLayout {
                self.layout_calls.fetch_add(1, Ordering::Relaxed);
                let mut layout = PaseoHomePlugin.resolve_layout(inputs);
                layout.hexu_home = format!("{}-custom", layout.hexu_home);
                layout.server_paseo_dir = format!("{}/server/paseo", layout.hexu_home);
                layout.legacy_paseo_dir = format!("{}/paseo", layout.hexu_home);
                layout
            }

            fn resolve_paseo_home(&self, probe: HomeProbe) -> HomeSelection {
                self.resolve(probe)
            }

            fn preflight_paseo_home(&self, probe: ConflictProbe) -> PreflightStatus {
                self.preflight(probe)
            }
        }

        impl PaseoHomeService for CustomHomeService {
            fn resolve(&self, probe: HomeProbe) -> HomeSelection {
                self.resolve_calls.fetch_add(1, Ordering::Relaxed);
                if probe.has_override {
                    HomeSelection::ExplicitOverride
                } else if probe.upstream_present {
                    // Invert default server-over-upstream precedence to prove dispatch
                    // goes through the bound provider rather than built-in logic.
                    HomeSelection::UpstreamFallback
                } else {
                    PaseoHomePlugin.resolve(probe)
                }
            }

            fn preflight(&self, probe: ConflictProbe) -> PreflightStatus {
                self.preflight_calls.fetch_add(1, Ordering::Relaxed);
                if self.block_preflight {
                    PreflightStatus::RefuseConflictingWriter
                } else {
                    PaseoHomePlugin.preflight(probe)
                }
            }
        }

        struct CustomHomePlugin {
            source_calls: Arc<AtomicUsize>,
            layout_calls: Arc<AtomicUsize>,
            resolve_calls: Arc<AtomicUsize>,
            preflight_calls: Arc<AtomicUsize>,
            force_hexu_explicit: bool,
            block_preflight: bool,
        }

        impl Plugin for CustomHomePlugin {
            fn id(&self) -> &'static str {
                "custom-paseo-home"
            }

            fn mount(&self, _: Context<'_>) -> io::Result<Exports> {
                let svc = Arc::new(CustomHomeService {
                    source_calls: Arc::clone(&self.source_calls),
                    layout_calls: Arc::clone(&self.layout_calls),
                    resolve_calls: Arc::clone(&self.resolve_calls),
                    preflight_calls: Arc::clone(&self.preflight_calls),
                    force_hexu_explicit: self.force_hexu_explicit,
                    block_preflight: self.block_preflight,
                });
                let mut exports = Exports::default();
                exports.provide(HEXU_HOME, Arc::clone(&svc) as Arc<dyn HexuHomeService>)?;
                exports.provide(PASEO_HOME, svc as Arc<dyn PaseoHomeService>)?;
                Ok(exports)
            }
        }

        let start_custom = |force_hexu_explicit: bool, block_preflight: bool| {
            let source_calls = Arc::new(AtomicUsize::new(0));
            let layout_calls = Arc::new(AtomicUsize::new(0));
            let resolve_calls = Arc::new(AtomicUsize::new(0));
            let preflight_calls = Arc::new(AtomicUsize::new(0));

            let mut catalog = Catalog::default();
            catalog
                .register(CustomHomePlugin {
                    source_calls: Arc::clone(&source_calls),
                    layout_calls: Arc::clone(&layout_calls),
                    resolve_calls: Arc::clone(&resolve_calls),
                    preflight_calls: Arc::clone(&preflight_calls),
                    force_hexu_explicit,
                    block_preflight,
                })
                .expect("register custom paseo-home");
            catalog
                .register(UpdatesSelectionPlugin)
                .expect("register updates-selection");
            catalog
                .register(UpdatesReplacementPlugin)
                .expect("register updates-replacement");

            let mut deployment = default_deployment();
            deployment
                .instances
                .iter_mut()
                .find(|inst| inst.id == PASEO_HOME_INSTANCE_ID)
                .unwrap()
                .plugin = "custom-paseo-home".into();

            let core = start_with_catalog(catalog, deployment).unwrap();
            (
                core,
                source_calls,
                layout_calls,
                resolve_calls,
                preflight_calls,
            )
        };

        let root = std::env::temp_dir().join(format!(
            "hexu-installer-core-home-sub-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();

        let (core, source_calls, layout_calls, resolve_calls, preflight_calls) =
            start_custom(false, true);

        let hexu = hexu_home_with(core.hexu_home(), &root, &root, None);
        assert_eq!(
            hexu,
            PathBuf::from(format!("{}/.hexu-custom", root.display()))
        );

        let layout = Layout::new_with(core.hexu_home(), &root, &root, None, None);
        assert_eq!(layout.home, hexu.join("server/paseo"));

        // When both server and upstream exist, the substituted PaseoHomeService picks upstream.
        fs::create_dir_all(&layout.home).unwrap();
        fs::create_dir_all(&layout.upstream).unwrap();
        assert_eq!(
            layout.resolve_home_with(core.paseo_home(), None),
            layout.upstream
        );
        assert_eq!(
            layout.preflight_with(core.paseo_home(), false, false),
            PreflightStatus::RefuseConflictingWriter
        );

        // `named_with` dispatches override and default matching through both bound home services.
        let custom_dir = root.join("explicit-paseo");
        assert_eq!(
            named_with(
                core.hexu_home(),
                core.paseo_home(),
                &root,
                &root,
                None,
                Some(custom_dir.as_os_str()),
            ),
            Some(custom_dir.clone())
        );

        // `link_with` honors substituted preflight blocking on the upstream branch.
        fs::remove_dir_all(&layout.home).unwrap();
        assert_eq!(
            layout.link_with(core.paseo_home()).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );

        assert!(source_calls.load(Ordering::Relaxed) >= 2);
        assert!(layout_calls.load(Ordering::Relaxed) >= 3);
        assert!(resolve_calls.load(Ordering::Relaxed) >= 4);
        assert!(preflight_calls.load(Ordering::Relaxed) >= 2);

        // When the substituted HexuHomeService classifies HEXU_HOME as explicit even if unset,
        // `named_with` suppresses `PASEO_HOME` and `Layout::new_with` passes `PASEO_HOME` as upstream.
        let (forced, forced_sources, forced_layouts, _, _) = start_custom(true, false);
        assert_eq!(
            named_with(
                forced.hexu_home(),
                forced.paseo_home(),
                &root,
                &root,
                None,
                Some(OsStr::new("/srv/custom-paseo")),
            ),
            None
        );
        let forced_layout = Layout::new_with(
            forced.hexu_home(),
            &root,
            &root,
            None,
            Some(OsStr::new("/srv/custom-paseo")),
        );
        assert_eq!(forced_layout.upstream, PathBuf::from("/srv/custom-paseo"));
        assert!(forced_sources.load(Ordering::Relaxed) >= 2);
        assert!(forced_layouts.load(Ordering::Relaxed) >= 1);

        fs::remove_dir_all(root).unwrap();
    }
}
