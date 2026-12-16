//! The sound outputs of the Mac, told apart by name: the launcher lists them and the player plays through the one
//! chosen.
use cpal::traits::{DeviceTrait, HostTrait};

fn name_of(device: &cpal::Device) -> Option<String> {
    device.description().ok().map(|d| d.name().to_string())
}

/// The names of the outputs there are, the system's default first. An output whose name cannot be read is left out.
pub fn names() -> Vec<String> {
    let host = cpal::default_host();
    let mut names: Vec<String> = host
        .output_devices()
        .map(|all| all.filter_map(|d| name_of(&d)).collect())
        .unwrap_or_default();
    if let Some(default) = host.default_output_device().and_then(|d| name_of(&d)) {
        if let Some(at) = names.iter().position(|n| *n == default) {
            names.swap(0, at);
        }
    }
    names
}

/// The output called `wanted`, or the system's default when nothing is wanted. The flag is false when something was
/// wanted and there is no such output, so that the default is what came instead.
pub fn open(wanted: Option<&str>) -> Option<(cpal::Device, bool)> {
    let host = cpal::default_host();
    let chosen = host
        .output_devices()
        .ok()
        .and_then(|all| settings::pick_named(all.filter_map(|d| Some((name_of(&d)?, d))), wanted));
    match chosen {
        Some(device) => Some((device, true)),
        None => host.default_output_device().map(|d| (d, wanted.is_none())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_output_that_is_not_there_gives_the_default_and_says_so() {
        // Where there is no sound output at all (a build machine) there is nothing to fall back to.
        match open(Some("no such output, surely")) {
            Some((_, found)) => assert!(!found),
            None => assert!(names().is_empty()),
        }
        if let Some((_, found)) = open(None) {
            assert!(found, "no output wanted: the default is what is wanted");
        }
    }

    #[test]
    fn every_name_listed_is_found_by_that_name() {
        for name in names() {
            let (_, found) = open(Some(&name)).expect("a listed output opens");
            assert!(found, "{name}");
        }
    }
}
