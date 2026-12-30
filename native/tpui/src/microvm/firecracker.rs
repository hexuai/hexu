use super::{
    Runtime,
    run::{JOB, command, output},
};
use serde_json::json;
use std::{fs, path::Path, time::Duration};

pub(super) fn config(cfg: &super::Settings) -> Result<serde_json::Value, String> {
    let drive = |id: &str, file: &str, root: bool| {
        json!({
            "drive_id": id, "path_on_host": file, "is_root_device": root, "is_read_only": !root
        })
    };
    let mut spec = json!({
        "boot-source": {
            "kernel_image_path": "../vmlinux",
            "boot_args": "console=ttyS0 reboot=k panic=1 pci=off root=/dev/vda rw"
        },
        "machine-config": {"vcpu_count": 2, "mem_size_mib": 2048},
        "drives": [
            drive("root", "rootfs.ext4", true),
            drive("workspace", "workspace.tar", false),
            drive("request", "request.bin", false)
        ]
    });
    if !cfg.offline && !cfg.tap.is_empty() {
        if cfg.tap.len() > 15
            || !cfg
                .tap
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err("Choose an existing TAP device by name.".into());
        }
        spec["network-interfaces"] = json!([{"iface_id": "net0", "host_dev_name": cfg.tap}]);
    }
    Ok(spec)
}

pub(super) fn request(argv: &[String], name: &str) -> Vec<u8> {
    let mut bytes = json!({"argv":argv, "id":name}).to_string().into_bytes();
    bytes.push(b'\n');
    bytes.resize(bytes.len().next_multiple_of(512), 0);
    bytes
}

pub(super) fn reply(console: String, name: &str) -> Result<String, String> {
    let Some((text, status)) = console.rsplit_once(&format!("TPUI-EXIT {name} ")) else {
        return Err(format!("Missing guest exit status. Check the boot image.\n{console}"));
    };
    let status = status.lines().next().unwrap_or_default().trim();
    if status == "0" {
        Ok(text.to_owned())
    } else {
        Err(format!("Guest exited with {status}\n{text}"))
    }
}

pub(super) async fn run(
    rt: &Runtime,
    cfg: &super::Settings,
    folder: &Path,
    name: &str,
    argv: &[String],
) -> Result<String, String> {
    let spec = config(cfg)?;
    let input = request(argv, name);
    if input.len() > 1024 * 1024 {
        return Err("Guest request exceeds 1 MiB.".into());
    }
    let bundle = rt.resource.as_ref().ok_or("Missing Firecracker bundle.")?;
    let bundle = bundle.canonicalize().map_err(|e| e.to_string())?;
    if bundle.starts_with(folder) {
        return Err("The image bundle must be outside the workspace.".into());
    }
    let dir = bundle.join(name);
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&dir).map_err(|e| e.to_string())?;
    let result = async {
        crate::session::write_private(&dir, "request.bin", &input).map_err(|e| e.to_string())?;
        crate::session::write_private(&dir, "vm.json", spec.to_string().as_bytes()).map_err(|e| e.to_string())?;
        fs::copy(bundle.join("rootfs.ext4"), dir.join("rootfs.ext4")).map_err(|e| e.to_string())?;
        let mut tar = command(Path::new("/usr/bin/tar"));
        tar.current_dir(&dir)
            .args(["--one-file-system", "-cf", "workspace.tar", "-C"])
            .arg(folder)
            .arg(".");
        output(tar, Duration::from_secs(120)).await?;
        let mut boot = command(&rt.program);
        boot.current_dir(&dir).args(["--no-api", "--config-file", "vm.json"]);
        reply(output(boot, JOB).await?, name)
    }
    .await;
    if let Err(error) = fs::remove_dir_all(&dir) {
        return Err(format!(
            "{}\nClean up {}. {error}",
            result.unwrap_or_else(|e| e),
            dir.display()
        ));
    }
    result
}
