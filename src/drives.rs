//! Which drives count as "local". Network drives are never queried (a disconnected one can block for
//! minutes), and cloud drives such as Google Drive, which present themselves as fixed disks, are left out.
//! A fixed drive is local only when it maps to a disk volume (`\Device\HarddiskVolume3`); Google Drive maps
//! to `\Device\Volume{...}`, and its label is cut to 32 characters, so the label alone cannot be trusted.

use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW, QueryDosDeviceW};

const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;
const DRIVE_REMOTE: u32 = 4;
const DRIVE_CDROM: u32 = 5;

/// Volume labels of virtual drives that stream files from the cloud, used when the device is not known.
const CLOUD_LABELS: [&str; 4] = ["google", "dropbox", "onedrive", "box"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Local,
    Removable,
    Network,
    Cloud,
    Other,
}

#[derive(Clone, Debug)]
pub struct Drive {
    /// `C:\`
    pub root: String,
    pub kind: Kind,
    pub label: String,
}

impl Drive {
    pub fn describe(&self) -> String {
        let kind = match self.kind {
            Kind::Local => "",
            Kind::Removable => " (removable)",
            Kind::Network => " (network)",
            Kind::Cloud => " (cloud)",
            Kind::Other => "",
        };
        if self.label.is_empty() { format!("{}{kind}", self.root) } else { format!("{}  {}{kind}", self.root, self.label) }
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn label_of(root: &[u16]) -> Option<String> {
    let mut name = [0u16; 261];
    let ok = unsafe { GetVolumeInformationW(root.as_ptr(), name.as_mut_ptr(), name.len() as u32, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), 0) };
    let end = name.iter().position(|&c| c == 0).unwrap_or(0);
    (ok != 0).then(|| String::from_utf16_lossy(&name[..end]))
}

/// The device behind `C:`, e.g. `\Device\HarddiskVolume3`, or `\??\D:\src` for a `subst` drive.
fn device_of(root: &str) -> String {
    let name = wide(&root[..2]);
    let mut buf = [0u16; 1024];
    let n = unsafe { QueryDosDeviceW(name.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) } as usize;
    let end = buf[..n].iter().position(|&c| c == 0).unwrap_or(n);
    String::from_utf16_lossy(&buf[..end])
}

/// What a fixed drive is, from its device and volume label.
fn fixed_kind(device: &str, label: &str) -> Kind {
    if device.starts_with(r"\??\") {
        // `subst`: another name for a folder that is already on a drive.
        Kind::Other
    } else if device.starts_with(r"\Device\Harddisk") {
        Kind::Local
    } else if !device.is_empty() {
        Kind::Cloud
    } else {
        let lower = label.to_lowercase();
        if CLOUD_LABELS.iter().any(|c| lower.contains(c)) { Kind::Cloud } else { Kind::Local }
    }
}

pub fn list() -> Vec<Drive> {
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| {
            let root = format!("{}:\\", (b'A' + i) as char);
            let w = wide(&root);
            let (kind, label) = match unsafe { GetDriveTypeW(w.as_ptr()) } {
                DRIVE_FIXED => {
                    let label = label_of(&w).unwrap_or_default();
                    (fixed_kind(&device_of(&root), &label), label)
                }
                DRIVE_REMOVABLE => (Kind::Removable, label_of(&w).unwrap_or_default()),
                DRIVE_REMOTE => (Kind::Network, String::new()),
                DRIVE_CDROM => (Kind::Other, String::new()),
                _ => (Kind::Other, String::new()),
            };
            Drive { root, kind, label }
        })
        .collect()
}

/// The local drives as a `Look in` value: `C:\;D:\`.
pub fn local_roots(drives: &[Drive]) -> String {
    drives.iter().filter(|d| d.kind == Kind::Local).map(|d| d.root.as_str()).collect::<Vec<_>>().join(";")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_kinds() {
        assert_eq!(fixed_kind(r"\Device\HarddiskVolume3", "Windows-SSD"), Kind::Local);
        // Google Drive for desktop, label cut short by FAT32.
        assert_eq!(fixed_kind(r"\Device\Volume{042dcf0d-1a8b-3c45-87b7-1a3469d2a54b}", "someone@example.org - Google ..."), Kind::Cloud);
        assert_eq!(fixed_kind(r"\??\D:\src", "Data"), Kind::Other);
        assert_eq!(fixed_kind("", "Google Drive"), Kind::Cloud);
        assert_eq!(fixed_kind("", "Data"), Kind::Local);
    }

    #[test]
    #[ignore = "depends on this machine's drives"]
    fn this_machine() {
        // Prints how each drive is classified: `cargo test --lib this_machine -- --ignored --nocapture`.
        for d in list() {
            println!("{} {:?} [{}] {}", d.root, d.kind, d.label, device_of(&d.root));
        }
    }
}
