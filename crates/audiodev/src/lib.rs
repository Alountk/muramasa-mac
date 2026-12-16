//! The sound outputs of the Mac, told apart by name: the launcher lists them and the player plays through the one
//! chosen.
use cpal::traits::{DeviceTrait, HostTrait};

fn name_of(device: &cpal::Device) -> Option<String> {
    device.description().ok().map(|d| d.name().to_string())
}

/// The outputs there are, each with the name it is chosen by: what the system calls it, with a count after the second
/// of two called the same. An output whose name cannot be read is left out.
fn outputs() -> Vec<(String, cpal::Device)> {
    let host = cpal::default_host();
    let all: Vec<(String, cpal::Device)> = host
        .output_devices()
        .map(|all| all.filter_map(|d| Some((name_of(&d)?, d))).collect())
        .unwrap_or_default();
    let (names, devices): (Vec<_>, Vec<_>) = all.into_iter().unzip();
    settings::label_unique(names)
        .into_iter()
        .zip(devices)
        .collect()
}

/// The names of the outputs there are, told apart.
pub fn names() -> Vec<String> {
    outputs().into_iter().map(|(name, _)| name).collect()
}

/// The output called `wanted`, or the system's default when nothing is wanted. The flag is false when something was
/// wanted and there is no such output, so that the default is what came instead.
pub fn open(wanted: Option<&str>) -> Option<(cpal::Device, bool)> {
    match settings::pick_named(outputs(), wanted) {
        Some(device) => Some((device, true)),
        None => cpal::default_host()
            .default_output_device()
            .map(|d| (d, wanted.is_none())),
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
    fn no_two_outputs_listed_share_a_name() {
        let names = names();
        let mut sorted = names.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), names.len(), "{names:?}");
    }

    #[test]
    fn every_name_listed_is_found_by_that_name() {
        for name in names() {
            let (_, found) = open(Some(&name)).expect("a listed output opens");
            assert!(found, "{name}");
        }
    }
}
