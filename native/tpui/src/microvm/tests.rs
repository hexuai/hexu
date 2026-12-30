use super::*;
use crate::config::AppConfig;

#[test]
fn config_defaults_round_trips_and_unknown_backend_fails_closed() {
    let old: AppConfig = serde_json::from_str("{}").unwrap();
    assert_eq!(old.microvm, Settings::default());
    assert!(!old.microvm.enabled && !old.microvm.writable);
    let mut config = old;
    for backend in MicroVmBackend::ALL {
        config.microvm = Settings {
            enabled: true,
            backend,
            writable: true,
            offline: true,
            custom: "/bin/launcher".into(),
            extra_args: r#"["one","two"]"#.into(),
            ..Settings::default()
        };
        let restored: AppConfig = serde_json::from_value(serde_json::to_value(&config).unwrap()).unwrap();
        assert_eq!(restored.microvm, config.microvm);
    }
    let future: AppConfig =
        serde_json::from_str(r#"{"microvm":{"enabled":true,"backend":"future","more":42}}"#).unwrap();
    assert_eq!(future.microvm.backend, Unknown);
    assert!(Report::default().resolve(Unknown, &future.microvm).is_err());
}

fn runtime(backend: MicroVmBackend) -> Runtime {
    Runtime {
        backend,
        program: "/runtime".into(),
        smol: smol::Support { allow: true, sessions: true, ram: true },
        resource: Some("/krun".into()),
    }
}

fn args(cmd: &tokio::process::Command) -> Vec<String> {
    cmd.as_std()
        .get_args()
        .map(|s| s.to_str().unwrap().to_owned())
        .collect()
}

#[test]
fn workspace_and_prompt_are_data_and_no_shell_or_secrets_are_forwarded() {
    let path = "/tmp/a $(touch x) ' & ;";
    let prompt = "line one\n$(touch x) & ' --mount /";
    let mut cfg = Settings {
        custom: "/runtime".into(),
        image: "local:one".into(),
        extra_args: r#"["space here","$(x)"]"#.into(),
        ..Settings::default()
    };
    let argv = run::harness(&cfg, prompt.into()).unwrap();
    for backend in [DockerSandbox, AppleContainer, Libkrun, SmolVm, Custom] {
        let cmd = run::direct(&runtime(backend), &cfg, path, &argv, "unique").unwrap();
        let params = args(&cmd);
        assert_eq!(params.last().unwrap(), prompt);
        assert_eq!(params.iter().filter(|a| a.contains(path)).count(), 1);
        assert!(!params.iter().any(|a| a == "-c" || a == "--env"));
        assert!(
            cmd.as_std()
                .get_envs()
                .all(|(key, _)| !matches!(key.to_str(), Some("SSH_AUTH_SOCK" | "GITHUB_TOKEN" | "PASEO_HOME")))
        );
        match backend {
            DockerSandbox => assert!(
                params.contains(&"--clone".into()) && params.contains(&path.into()) && params.contains(&"--rm".into())
            ),
            Custom => assert_eq!(
                &params[..8],
                &[
                    "space here",
                    "$(x)",
                    "--workspace",
                    path,
                    "--mount",
                    "read-only",
                    "--network",
                    "allow"
                ]
            ),
            _ => assert!(params.contains(&format!("{path}:/workspace:ro"))),
        }
    }
    let tart = run::tart_run(std::path::Path::new("/tart"), "vm", path, false).unwrap();
    assert!(args(&tart).contains(&format!("--dir=workspace:{path}:ro")));
    cfg.offline = true;
    cfg.writable = true;
    for backend in [AppleContainer, Libkrun] {
        let cmd = run::direct(&runtime(backend), &cfg, path, &argv, "vm").unwrap();
        let params = args(&cmd);
        assert!(params.windows(2).any(|pair| pair == ["--network", "none"]));
        assert!(params.contains(&format!("{path}:/workspace")));
    }
    assert!(run::direct(&runtime(DockerSandbox), &cfg, path, &argv, "vm").is_err());
    assert!(run::direct(&runtime(AppleContainer), &cfg, "/tmp/evil:/root", &argv, "vm").is_err());
}

#[test]
fn malformed_commands_and_flag_prompts_never_become_runtime_options() {
    for harness in ["not JSON", "[]", r#"["--help"]"#, r#"["X=y"]"#, r#"["guest","\u0000"]"#] {
        assert!(
            run::harness(
                &Settings {
                    harness: harness.into(),
                    ..Settings::default()
                },
                "test".into()
            )
            .is_err()
        );
    }
    for prompt in ["", "--help", "a\0b"] {
        assert!(run::harness(&Settings::default(), prompt.into()).is_err());
    }
    for name in ["shell", "../kit", "kit:latest"] {
        assert!(
            run::direct(
                &runtime(DockerSandbox),
                &Settings::default(),
                "/repo",
                &[name.into()],
                "vm"
            )
            .is_err()
        );
    }
}

#[test]
fn firecracker_uses_read_only_inputs_no_nic_and_a_per_run_exit_record() {
    let mut settings = Settings {
        tap: "tap0".into(),
        ..Settings::default()
    };
    assert_eq!(
        firecracker::config(&settings).unwrap()["network-interfaces"][0]["host_dev_name"],
        "tap0"
    );
    settings.tap = "tap,other".into();
    assert!(firecracker::config(&settings).is_err());
    settings.offline = true;
    let cfg = firecracker::config(&settings).unwrap();
    assert!(cfg.get("network-interfaces").is_none());
    let drives = cfg["drives"].as_array().unwrap();
    assert_eq!(drives.len(), 3);
    assert!(drives[1..].iter().all(|d| d["is_read_only"] == true));
    let argv = ["tool".into(), "hello\n$()".into()];
    let data = firecracker::request(&argv, "id");
    assert_eq!(data.len() % 512, 0);
    let request: serde_json::Value = serde_json::from_slice(data.split(|b| *b == 10).next().unwrap()).unwrap();
    assert_eq!(request["argv"], serde_json::json!(argv));
    assert!(firecracker::reply("TPUI-EXIT other 0".into(), "id").is_err());
    assert!(firecracker::reply("TPUI-EXIT id 1".into(), "id").is_err());
    assert_eq!(
        firecracker::reply("answer\nTPUI-EXIT id 0\r\n".into(), "id").unwrap(),
        "answer\n"
    );
}

#[test]
fn test_build_never_probes_or_launches() {
    let ctx = egui::Context::default();
    let job = check(ctx.clone(), "/do/not/run".into());
    assert!(job.get().unwrap().as_ref().unwrap().0.is_empty());
    let cfg = Settings {
        enabled: true,
        ..Settings::default()
    };
    let job = smol::submit(ctx.clone(), runtime(SmolVm), cfg.clone(), "/tmp".into(), None, smol::Action::Create);
    assert!(job.get().unwrap().as_ref().unwrap_err().contains("disabled"));
    let result = launch(ctx, runtime(Firecracker), cfg, "/tmp".into(), "test".into());
    assert!(result.get().unwrap().as_ref().unwrap_err().contains("disabled"));
}

#[test]
fn docker_plugin_and_smolvm_keep_their_own_policy_flags() {
    let mut settings = Settings {
        image: "image".into(),
        ..Settings::default()
    };
    let argv = run::harness(&settings, "check".into()).unwrap();
    let mut plugin = runtime(DockerSandbox);
    plugin.program = "/bin/docker.exe".into();
    let cmd = run::direct(&plugin, &settings, "/repo", &argv, "unique").unwrap();
    let params = args(&cmd);
    assert_eq!(params[0], "sbx");
    assert!(params.contains(&"--clone".into()));
    settings.writable = true;
    let cmd = run::direct(&plugin, &settings, "/repo", &argv, "unique").unwrap();
    assert!(!args(&cmd).contains(&"--clone".into()));
    for offline in [true, false] {
        settings.offline = offline;
        let cmd = run::direct(&runtime(SmolVm), &settings, "/repo", &argv, "unique").unwrap();
        let params = args(&cmd);
        assert_eq!(params.contains(&"--net".into()), !offline);
        assert_eq!(params.contains(&"--block-private".into()), !offline);
        assert!(params.ends_with(&argv));
    }
}

#[test]
fn smolvm_limits_round_trip_and_only_reach_smolvm() {
    let mut config: AppConfig = serde_json::from_str(r#"{"microvm":{"image":"guest"}}"#).unwrap();
    let custom = smol::Limits { cpus: 5, memory_mib: 3072, disk_gib: 24 };
    for (limits, numbers) in [(smol::Limits::default(), ["2","2048","10"]), (custom, ["5","3072","24"])] {
        config.microvm.limits = limits;
        config.microvm.persistent = true;
        let json = serde_json::to_value(&config).unwrap();
        assert_eq!(json["microvm"]["limits"]["memoryMiB"], limits.memory_mib);
        let cfg = serde_json::from_value::<AppConfig>(json).unwrap().microvm;
        assert_eq!(cfg, config.microvm);
        for backend in [SmolVm, AppleContainer, Libkrun] {
            let cmd = run::direct(&runtime(backend), &cfg, "/repo", &["tool".into()], "vm").unwrap();
            let params = args(&cmd);
            for (flag, n) in ["--cpus", "--mem", "--storage"].into_iter().zip(numbers) {
                assert_eq!(params.windows(2).any(|pair| pair == [flag, n]), backend == SmolVm);
            }
            assert!(!params.iter().any(|arg| arg == "--disk"));
        }
    }
    config.microvm.limits = smol::Limits { cpus: 0, memory_mib: 10, disk_gib: 999 };
    assert!(runtime(SmolVm).policy(&config.microvm).is_err());
    config.clamp();
    assert_eq!(config.microvm.limits, smol::Limits { cpus: 1, memory_mib: 512, disk_gib: 128 });
}
