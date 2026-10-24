//! Tonverk presets (`.tvpst`): which files a preset references.
//!
//! A preset is a TOML file the device keeps flat in `User/Presets/` (subfolders are ignored). It
//! holds a `[parameters]` table and, for the Multi and Drum machines, an embedded multi-sample in
//! `[parameters.gen_multi_mapping_slot]` / `[parameters.gen_drum_mapping_slot]` laid out like an
//! `.elmulti`. Unlike an `.elmulti`, files are referenced by their absolute device path:
//!
//! ```text
//! [parameters]
//! gen_machine = '0'                                         0 One-Shot, 1 Multi, 2 Drum, 4 Grainer
//! gen_oneshot_sample_slot = '/mnt/sdcard/User/Single Samples/kick.wav'
//!
//! [[parameters.gen_multi_mapping_slot.key-zones.velocity-layers.sample-slots]]
//! sample = '/mnt/sdcard/User/Multi-sampled Instruments/Pad/Pad_C4_v127.wav'
//! ```
//!
//! Rather than naming every parameter that can hold a file, every string under `/mnt/sdcard/` is
//! taken as a reference. A `sample` that is not absolute is read relative to the preset's folder,
//! as in an `.elmulti`. The layout comes from presets written by the device and by ConvertWithMoss;
//! Elektron does not document it.

use std::path::Path;

use toml::Value;

const DEVICE_PREFIX: &str = "/mnt/sdcard/";

/// The files `path` references, relative to the card root, in file order, without duplicates.
/// `preset_dir` is the preset's folder relative to the card root (for relative `sample` values).
pub fn references(path: &Path, preset_dir: &Path) -> Result<Vec<String>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let table: toml::Table = toml::from_str(&text).map_err(|e| format!("not a valid preset: {e}"))?;
    let mut refs = Vec::new();
    for (key, value) in &table {
        collect(key, value, preset_dir, &mut refs);
    }
    Ok(refs)
}

fn collect(key: &str, value: &Value, preset_dir: &Path, refs: &mut Vec<String>) {
    let found = match value {
        Value::String(s) if s.starts_with(DEVICE_PREFIX) => Some(s[DEVICE_PREFIX.len()..].to_owned()),
        Value::String(s) if key == "sample" && !s.is_empty() && !s.starts_with('/') => {
            Some(preset_dir.join(s).to_string_lossy().replace('\\', "/"))
        }
        Value::Array(items) => {
            items.iter().for_each(|v| collect(key, v, preset_dir, refs));
            None
        }
        Value::Table(t) => {
            t.iter().for_each(|(k, v)| collect(k, v, preset_dir, refs));
            None
        }
        _ => None,
    };
    if let Some(r) = found {
        if !refs.contains(&r) {
            refs.push(r);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collects_device_paths_and_relative_samples() {
        let d = std::env::temp_dir().join(format!("tontools-tvpst-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("Pad.tvpst");
        std::fs::write(
            &p,
            "version = 2\ncategory = 'PAD'\n\n[parameters]\ngen_machine = '1'\ngen_oneshot_sample_slot = ''\nfx_name = '/not/a/device/path'\n\n\
             [parameters.gen_multi_mapping_slot]\nversion = 0\nname = 'Pad'\n\n\
             [[parameters.gen_multi_mapping_slot.key-zones]]\npitch = 60\nkey-center = 60.0\n\n\
             [[parameters.gen_multi_mapping_slot.key-zones.velocity-layers]]\nvelocity = 0.0\nstrategy = 'Forward'\n\n\
             [[parameters.gen_multi_mapping_slot.key-zones.velocity-layers.sample-slots]]\nsample = '/mnt/sdcard/User/Multi-sampled Instruments/Pad/Pad_C4.wav'\n\n\
             [[parameters.gen_multi_mapping_slot.key-zones.velocity-layers.sample-slots]]\nsample = 'local.wav'\n\n\
             [[parameters.gen_multi_mapping_slot.key-zones]]\npitch = 62\nkey-center = 62.0\n\n\
             [[parameters.gen_multi_mapping_slot.key-zones.velocity-layers]]\nvelocity = 0.0\n\n\
             [[parameters.gen_multi_mapping_slot.key-zones.velocity-layers.sample-slots]]\nsample = '/mnt/sdcard/User/Multi-sampled Instruments/Pad/Pad_C4.wav'\n",
        )
        .unwrap();
        let refs = references(&p, Path::new("User/Presets")).unwrap();
        assert_eq!(refs, ["User/Multi-sampled Instruments/Pad/Pad_C4.wav", "User/Presets/local.wav"]);

        std::fs::write(&p, "version = [").unwrap();
        assert!(references(&p, Path::new("User/Presets")).is_err());
    }
}
