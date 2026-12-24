//! Choosing which graphics drivers GTK loads.

use std::{env, fs, path::Path};

use tracing::debug;

const NVIDIA: &str = "0x10de";
const INTEL: &str = "0x8086";
const AMD: &str = "0x1002";

/// Where drivers for Vulkan announce themselves.
const DRIVERS: [&str; 2] = ["/usr/share/vulkan/icd.d", "/etc/vulkan/icd.d"];

/// With one of these, the user has chosen a driver, card or renderer.
const CHOICES: [&str; 11] = [
    "VK_DRIVER_FILES",
    "VK_ICD_FILENAMES",
    "VK_ADD_DRIVER_FILES",
    "VK_LOADER_DRIVERS_SELECT",
    "VK_LOADER_DRIVERS_DISABLE",
    "VK_LOADER_DEVICE_SELECT",
    "VK_LOADER_VENDOR_ID_FILTER",
    "MESA_VK_DEVICE_SELECT",
    "DRI_PRIME",
    "__NV_PRIME_RENDER_OFFLOAD",
    "GSK_RENDERER",
];

/// Vulkan loads the drivers of all cards, also of those that draw nothing. The
/// one from NVIDIA takes about 10 MB and delays the first opening. This leaves
/// it out when another card is the primary one.
///
/// # Safety
///
/// No other thread may be running, because this changes the environment.
pub unsafe fn skip_unused_driver() {
    if CHOICES.iter().any(|name| env::var_os(name).is_some())
        || !nvidia_is_secondary(Path::new("/sys/class/drm"), &DRIVERS.map(Path::new))
    {
        return;
    }
    // SAFETY: The caller guarantees that this is the only thread.
    unsafe { env::set_var("VK_LOADER_DRIVERS_DISABLE", "*nvidia*") };
    debug!("not loading the NVIDIA driver");
}

/// Whether there is an NVIDIA card, but the primary one is from Intel or AMD
/// and has a driver. Anything unclear counts as no.
fn nvidia_is_secondary(cards: &Path, drivers: &[&Path]) -> bool {
    let Ok(cards) = fs::read_dir(cards) else {
        return false;
    };
    let (mut nvidia, mut other_is_primary) = (false, false);
    for card in cards.flatten() {
        let read = |name: &str| fs::read_to_string(card.path().join("device").join(name));
        // Entries for monitors have no vendor.
        let Ok(vendor) = read("vendor") else {
            continue;
        };
        // The firmware showed its first picture on this card.
        let primary = read("boot_vga").is_ok_and(|value| value.trim() == "1");
        match vendor.trim() {
            NVIDIA => nvidia = true,
            INTEL if primary => other_is_primary = has_driver(drivers, &["intel"]),
            AMD if primary => other_is_primary = has_driver(drivers, &["radeon", "amd"]),
            _ => {}
        }
    }
    nvidia && other_is_primary
}

fn has_driver(folders: &[&Path], names: &[&str]) -> bool {
    let files = folders
        .iter()
        .filter_map(|folder| fs::read_dir(folder).ok());
    files.flatten().flatten().any(|file| {
        let file = file.file_name();
        let file = file.to_string_lossy();
        names.iter().any(|name| file.starts_with(name))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cards are given as their vendor and whether they are the primary one.
    fn skips(cards: &[(&str, bool)], drivers: &[&str]) -> std::io::Result<bool> {
        let dir = tempfile::tempdir()?;
        let (drm, icd) = (dir.path().join("drm"), dir.path().join("icd.d"));
        fs::create_dir_all(drm.join("card0-DP-1/device"))?;
        fs::create_dir(&icd)?;
        for (number, (vendor, primary)) in cards.iter().enumerate() {
            let device = drm.join(format!("card{number}/device"));
            fs::create_dir_all(&device)?;
            fs::write(device.join("vendor"), format!("{vendor}\n"))?;
            fs::write(
                device.join("boot_vga"),
                if *primary { "1\n" } else { "0\n" },
            )?;
        }
        for driver in drivers {
            fs::write(icd.join(driver), "{}")?;
        }
        Ok(nvidia_is_secondary(&drm, &[&dir.path().join("none"), &icd]))
    }

    #[test]
    fn nvidia_is_skipped_only_next_to_a_primary_card_that_works() -> std::io::Result<()> {
        let all = [
            "intel_icd.json",
            "nvidia_icd.json",
            "radeon_icd.x86_64.json",
        ];
        assert!(skips(&[(NVIDIA, false), (INTEL, true)], &all)?);
        assert!(skips(&[(AMD, true), (NVIDIA, false)], &all)?);

        assert!(!skips(&[(NVIDIA, true)], &all)?, "the only card");
        assert!(!skips(&[(NVIDIA, true), (INTEL, false)], &all)?, "primary");
        assert!(!skips(&[(INTEL, true)], &all)?, "no NVIDIA card");
        assert!(!skips(&[(NVIDIA, false), (INTEL, false)], &all)?, "unclear");
        assert!(
            !skips(&[(NVIDIA, false), ("0x1af4", true)], &all)?,
            "unknown"
        );
        assert!(!skips(&[], &all)?, "no cards");
        let without_intel = ["nvidia_icd.json", "lvp_icd.json"];
        assert!(!skips(&[(NVIDIA, false), (INTEL, true)], &without_intel)?);
        assert!(!nvidia_is_secondary(Path::new("/nonexistent"), &[]));
        Ok(())
    }
}
