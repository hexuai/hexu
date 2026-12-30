use super::*;

struct Fixture(PathBuf);

impl Fixture {
    fn new(names: &[&str]) -> Self {
        let path = std::env::temp_dir().join(crate::browser::new_uuid_v4());
        std::fs::create_dir(&path).unwrap();
        for name in names {
            let bin = path.join(name);
            std::fs::write(&bin, b"fixture, never executed").unwrap();
            #[cfg(unix)]
            std::fs::set_permissions(bin, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
        }
        Self(path)
    }

    fn host<'a>(&self, os: &'a str) -> Host<'a> {
        Host {
            os,
            dirs: vec![self.0.clone()],
            bundle: self.0.clone(),
            kvm: os == "linux",
            apple_silicon: os == "macos",
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn linux_needs_kvm_and_a_bundle_before_auto_selects_firecracker() {
    let files = Fixture::new(&["firecracker", "sbx", "protect", "krun", "podman", "limactl"]);
    let mut host = files.host("linux");
    let mut cfg = Settings::default();
    let works = |_: &Path, _: &[&str]| true;
    let report = host.report("", works);
    assert_eq!(report.resolve(Auto, &cfg).unwrap().backend, DockerSandbox);
    assert!(
        report
            .resolve(Edera, &cfg)
            .unwrap_err()
            .contains("Protect is reachable")
    );
    assert!(report.resolve(Lima, &cfg).unwrap_err().contains("Lima detected"));
    std::fs::write(files.0.join("vmlinux"), b"kernel").unwrap();
    std::fs::write(files.0.join("rootfs.ext4"), b"root").unwrap();
    let report = host.report("", works);
    assert_eq!(report.resolve(Auto, &cfg).unwrap().backend, Firecracker);
    cfg.writable = true;
    assert!(report.resolve(Firecracker, &cfg).is_err());
    assert_eq!(report.resolve(Auto, &cfg).unwrap().backend, DockerSandbox);
    cfg.offline = true;
    assert_eq!(report.resolve(Auto, &cfg).unwrap().backend, Libkrun);
    host.kvm = false;
    let denied = host.report("", works);
    assert!(denied.resolve(Firecracker, &cfg).unwrap_err().contains("/dev/kvm"));
    assert!(denied.resolve(Auto, &cfg).is_err());
}

#[test]
fn mac_prefers_tart_but_checks_the_base_and_the_policy() {
    let files = Fixture::new(&["tart", "container", "sbx", "firecracker"]);
    let host = files.host("macos");
    let mut cfg = Settings::default();
    let ready = host.report("", |_, _| true);
    assert_eq!(ready.resolve(Auto, &cfg).unwrap().backend, Tart);
    assert!(ready.resolve(Firecracker, &cfg).is_err());
    let missing = host.report("", |_, args| args != ["get", "tp-agent"]);
    assert_eq!(missing.resolve(Auto, &cfg).unwrap().backend, DockerSandbox);
    cfg.offline = true;
    assert_eq!(ready.resolve(Auto, &cfg).unwrap().backend, AppleContainer);
    assert!(ready.resolve(Tart, &cfg).is_err());
}

#[test]
fn windows_checks_exe_and_diagnosis_and_never_auto_selects_custom() {
    let files = Fixture::new(&["sbx", "docker.exe", "wrap.exe", "wrap.cmd"]);
    let host = files.host("windows");
    let mut cfg = Settings {
        custom: files.0.join("wrap.exe").to_str().unwrap().into(),
        ..Settings::default()
    };
    let report = host.report(&cfg.custom, |_, args| args == ["sandbox", "--help"]);
    assert!(report.resolve(DockerSandbox, &cfg).unwrap_err().contains("Legacy"));
    assert!(report.resolve(Auto, &cfg).is_err());
    assert!(report.resolve(Custom, &cfg).is_ok());
    cfg.custom = files.0.join("wrap.cmd").to_str().unwrap().into();
    assert!(report.resolve(Custom, &cfg).is_err());
    std::fs::write(files.0.join("sbx.exe"), b"fixture").unwrap();
    let down = host.report(&cfg.custom, |_, _| false);
    assert!(down.resolve(Custom, &cfg).is_err());
    assert!(
        down.resolve(DockerSandbox, &cfg)
            .unwrap_err()
            .contains("Windows Hypervisor Platform")
    );
    let up = host.report("", |path, args| {
        path.ends_with("sbx.exe") && args == ["--no-input", "diagnose"]
    });
    assert_eq!(up.resolve(Auto, &cfg).unwrap().backend, DockerSandbox);
}

#[test]
fn auto_prefers_smolvm_when_it_can_enforce_the_policy() {
    let files = Fixture::new(&["docker.exe", "smolvm.exe"]);
    let host = files.host("windows");
    let ready = host.report("", |_, _| true);
    let smol = ready.resolve(Auto, &Settings::default()).unwrap();
    assert_eq!(smol.backend, SmolVm);
    assert!(smol.smol.ram);
    let report = host.report("", |_, args| {
        args == ["sbx", "--no-input", "diagnose"] || args == ["machine", "ls"] || args.contains(&"--storage")
    });
    let mut cfg = Settings::default();
    assert_eq!(report.resolve(Auto, &cfg).unwrap().program, files.0.join("docker.exe"));
    assert!(report.resolve(SmolVm, &cfg).is_err());
    cfg.offline = true;
    let smol = report.resolve(Auto, &cfg).unwrap();
    assert_eq!(smol.backend, SmolVm);
    assert!(!smol.smol.ram);
}
