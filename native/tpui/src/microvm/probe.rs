use super::*;
use std::path::Path;
use std::time::Duration;

struct Host<'a> {
    os: &'a str,
    dirs: Vec<PathBuf>,
    kvm: bool,
}

fn executable(file: &Path, windows: bool) -> bool {
    if windows && !file.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("exe")) {
        return false;
    }
    let Ok(metadata) = file.metadata() else {
        return false;
    };
    #[cfg(unix)]
    if !windows && std::os::unix::fs::PermissionsExt::mode(&metadata.permissions()) & 0o111 == 0 {
        return false;
    }
    metadata.is_file()
}

impl Host<'_> {
    fn find(&self, name: &str) -> Option<PathBuf> {
        let windows = self.os == "windows";
        let file = if windows { format!("{name}.exe") } else { name.to_owned() };
        self.dirs.iter().filter(|p| p.is_absolute()).map(|p| p.join(&file)).find(|path| executable(path, windows))
    }

    fn probe(&self, works: impl Fn(&Path, &[&str]) -> bool) -> Result<Runtime, &'static str> {
        if self.os == "linux" && !self.kvm {
            return Err("Enable KVM and grant read/write access to /dev/kvm.");
        }
        let check = |program, args: &[&str], hint| self.find(program).filter(|path| works(path, args)).ok_or(hint);
        let mut smol = smol::Support::default();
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
        Ok(Runtime { program: binary, smol })
    }
}

pub(super) fn local(rt: &tokio::runtime::Runtime) -> Result<Runtime, &'static str> {
    let mut dirs = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).collect::<Vec<_>>();
    if cfg!(target_os = "macos") {
        dirs.extend([PathBuf::from("/opt/homebrew/bin"), PathBuf::from("/usr/local/bin")]);
    }
    let host = Host {
        os: std::env::consts::OS,
        dirs,
        kvm: cfg!(target_os = "linux") && std::fs::OpenOptions::new().read(true).write(true).open("/dev/kvm").is_ok(),
    };
    host.probe(|bin, args| {
        let mut cmd = run::command(bin);
        cmd.args(args);
        rt.block_on(run::output(cmd, Duration::from_secs(5))).is_ok()
    })
}

#[cfg(test)]
mod tests;
