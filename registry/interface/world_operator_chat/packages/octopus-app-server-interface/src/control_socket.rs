use std::path::PathBuf;

use octopus_descriptors::InterfaceId;
use sha2::{Digest, Sha256};

pub fn interface_control_socket_path_from_root(
    control_root: &std::path::Path,
    interface: &InterfaceId,
) -> PathBuf {
    let digest = format!("{:x}", Sha256::digest(interface.as_str().as_bytes()));
    control_root.join(format!("{}.sock", &digest[..24]))
}

#[cfg(windows)]
pub fn interface_control_pipe_name(socket_path: &std::path::Path) -> PathBuf {
    let value = socket_path.to_string_lossy();
    let identity = value.strip_prefix(r"\\?\").unwrap_or(&value).replace('/', "\\").to_lowercase();
    let digest = format!("{:x}", Sha256::digest(identity.as_bytes()));
    PathBuf::from(format!(r"\\.\pipe\octopus-interface-{}", &digest[..24]))
}
