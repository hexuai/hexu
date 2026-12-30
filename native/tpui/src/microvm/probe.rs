use super::*;
use std::path::Path;
use std::time::Duration;

struct Host<'a> {
    os: &'a str,
    dirs: Vec<PathBuf>,
    bundle: PathBuf,
    kvm: bool,
    apple_silicon: bool,
}

fn executable(file: &Path, windows: bool) -> bool {
    if windows && !file.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("exe")) {
        return false;
    }
    let Ok(metadata) = file.metadata() else { return false };
    #[cfg(unix)]
    if !windows && std::os::unix::fs::PermissionsExt::mode(&metadata.permissions()) & 0o111 == 0 {
        return false;
    }
    metadata.is_file()
}

impl Host<'_> {
    fn find(&self, name: &str) -> Option<PathBuf> {
        let windows = self.os == "windows";
        let file = if windows {
            format!("{name}.exe")
        } else {
            name.to_owned()
        };
        self.dirs
            .iter()
            .filter(|p| p.is_absolute())
            .map(|p| p.join(&file))
            .find(|path| executable(path, windows))
    }

    fn probe(
        &self,
        backend: MicroVmBackend,
        custom: &str,
        works: &impl Fn(&Path, &[&str]) -> bool,
    ) -> Result<Runtime, &'static str> {
        let linux = self.os == "linux";
        let mac = self.os == "macos" && self.apple_silicon;
        let check =
            |program: &str, args: &[&str], hint| self.find(program).filter(|path| works(path, args)).ok_or(hint);
        let kvm = || {
            self.kvm
                .then_some(())
                .ok_or("Enable KVM and grant read/write access to /dev/kvm.")
        };
        let mut resource = None;
        let mut smol = smol::Support::default();
        let program = match backend {
            Firecracker if linux => {
                let binary = check("firecracker", &["--version"], "Install firecracker on PATH.")?;
                kvm()?;
                if !self.bundle.is_absolute()
                    || !self.bundle.join("vmlinux").is_file()
                    || !self.bundle.join("rootfs.ext4").is_file()
                {
                    return Err("Prepare ~/.config/tpui/firecracker/{vmlinux,rootfs.ext4}. See the research brief.");
                }
                resource = Some(self.bundle.clone());
                binary
            }
            Firecracker => return Err("Run TPUI on Linux with KVM. Native Windows cannot use a WSL socket directly."),
            Tart if mac => check(
                "tart",
                &["get", "tp-agent"],
                "Install Tart and prepare the local tp-agent VM with Tart Guest Agent.",
            )?,
            AppleContainer if mac => check(
                "container",
                &["system", "status"],
                "Install Apple container and run container system start.",
            )?,
            Tart | AppleContainer => return Err("Requires an Apple silicon Mac."),
            DockerSandbox => {
                if linux {
                    kvm()?;
                }
                let Some(binary) = self.find("sbx") else {
                    if let Some(docker) = self.find("docker")
                        && works(&docker, &["sbx", "--no-input", "diagnose"])
                    {
                        return Ok(Runtime {
                            backend,
                            program: docker,
                            smol,
                            resource: None,
                        });
                    }
                    if self
                        .find("docker")
                        .is_some_and(|bin| works(&bin, &["sandbox", "--help"]))
                    {
                        return Err("Legacy docker sandbox detected. Install standalone sbx and run sbx login.");
                    }
                    return Err("Install Docker Sandboxes (sbx) and run sbx login.");
                };
                if !works(&binary, &["--no-input", "diagnose"]) {
                    return Err("Run sbx diagnose and sbx login. On Windows 11 enable Windows Hypervisor Platform.");
                }
                binary
            }
            SmolVm => {
                if linux {
                    kvm()?;
                }
                let binary = check(
                    "smolvm",
                    &["machine", "ls"],
                    "Install smolvm and check smolvm machine ls. Enable hardware virtualization.",
                )?;
                if !works(&binary, &["machine", "run", "--cpus", "2", "--mem", "2048", "--storage", "10", "--help"]) {
                    return Err("Update smolvm for CPU, memory and storage limits.");
                }
                smol.allow = works(&binary, &["machine", "run", "--net", "--block-private", "--help"]);
                smol.sessions = works(&binary, &["machine", "ls", "--json"])
                    && works(&binary, &["machine", "create", "--label", "tpui=probe", "--help"]);
                smol.ram = smol.sessions
                    && works(&binary, &["machine", "start", "--branchable", "--help"])
                    && works(&binary, &["machine", "pause", "--help"])
                    && works(&binary, &["machine", "resume", "--help"]);
                binary
            }
            Libkrun if linux => {
                kvm()?;
                resource = Some(check(
                    "krun",
                    &["--version"],
                    "Install the krun OCI runtime with libkrun.",
                )?);
                check("podman", &["info"], "Install Podman and check podman info.")?
            }
            Libkrun => return Err("The krun OCI adapter requires Linux. Use Custom for a different libkrun host."),
            Edera if linux => {
                if self.find("protect").is_some_and(|path| works(&path, &["zone", "list"])) {
                    return Err("Protect is reachable. Use Custom with a zone launcher that enforces both policies.");
                }
                return Err("Install Edera Protect and check protect zone list on a provisioned Linux host.");
            }
            Edera => return Err("Edera requires a provisioned Linux host."),
            Lima => {
                check("limactl", &["list"], "Install Lima and check limactl list.")?;
                return Err("Lima detected. Use Custom with a dedicated VM and explicit mounts.");
            }
            Custom => {
                let file = PathBuf::from(custom);
                if !file.is_absolute() || !executable(&file, self.os == "windows") {
                    return Err("Enter the absolute path of a trusted executable (.exe on Windows) and check again.");
                }
                file
            }
            _ => return Err("Choose a supported runtime."),
        };
        Ok(Runtime {
            backend,
            program,
            smol,
            resource,
        })
    }

    fn report(&self, custom: &str, works: impl Fn(&Path, &[&str]) -> bool) -> Report {
        Report(
            MicroVmBackend::ALL
                .into_iter()
                .skip(1)
                .map(|backend| (backend, self.probe(backend, custom, &works)))
                .collect(),
        )
    }
}

pub(super) fn local(rt: &tokio::runtime::Runtime, custom: &str) -> Report {
    let mut dirs = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).collect::<Vec<_>>();
    if cfg!(target_os = "macos") {
        dirs.extend([PathBuf::from("/opt/homebrew/bin"), PathBuf::from("/usr/local/bin")]);
    }
    let host = Host {
        os: std::env::consts::OS,
        dirs,
        bundle: std::env::home_dir()
            .unwrap_or_default()
            .join(".config/tpui/firecracker"),
        kvm: cfg!(target_os = "linux")
            && std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open("/dev/kvm")
                .is_ok(),
        apple_silicon: cfg!(target_arch = "aarch64"),
    };
    host.report(custom, |bin, args| {
        let mut cmd = run::command(bin);
        cmd.args(args);
        rt.block_on(run::output(cmd, Duration::from_secs(5))).is_ok()
    })
}

#[cfg(test)]
mod tests;
