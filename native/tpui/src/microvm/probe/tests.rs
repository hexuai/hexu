use super::*;

#[test]
fn linux_probe_requires_kvm() {
    let host = Host { os: "linux", dirs: vec![], kvm: false };
    assert_eq!(
        host.probe(|_, _| panic!("ran without KVM")).unwrap_err(),
        "Enable KVM and grant read/write access to /dev/kvm."
    );
}

#[test]
fn only_absolute_smolvm_on_path_is_detected() {
    let tmp = TempDir(std::env::temp_dir().join(crate::browser::new_uuid_v4()));
    std::fs::create_dir(&tmp.0).unwrap();
    let binary = tmp.0.join(if cfg!(windows) { "smolvm.exe" } else { "smolvm" });
    std::fs::write(&binary, "").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    let mut host = Host { os: std::env::consts::OS, dirs: vec![".".into()], kvm: true };
    assert!(host.probe(|_, _| panic!("ran a relative executable")).is_err());
    host.dirs.push(tmp.0.clone());
    let runtime = host
        .probe(|path, args| {
            assert_eq!(path, binary);
            args.get(1) != Some(&"resume") && !args.contains(&"--block-private")
        })
        .unwrap();
    assert!(runtime.smol.sessions);
    assert!(!runtime.smol.ram);
    assert!(runtime.policy(&Settings::default()).is_err());
    assert!(runtime.policy(&Settings { offline: true, ..Settings::default() }).is_ok());
}

struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}
