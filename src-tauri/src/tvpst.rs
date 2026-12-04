//! Tonverk presets (`.tvpst`): which files a preset references.
//!
//! A preset is a TOML file the device keeps flat in `User/Presets/` (subfolders are ignored). It
//! holds a `[parameters]` table and, for the Multi Player and Subtracks machines, an embedded
//! multi-sample in `[parameters.gen_multi_mapping_slot]` / `[parameters.gen_drum_mapping_slot]` laid out like an
//! `.elmulti`. Unlike an `.elmulti`, files are referenced by their absolute device path:
//!
//! ```text
//! [parameters]
//! gen_machine = '0'                                         the machine, see [`machine_name`]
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
//!
//! [`sound`] turns a preset into the multi-sample it plays, for the Preview: the embedded mapping of
//! a Multi Player or Subtracks preset, or one key zone holding the sample of a Single Player preset.
//! The synth parameters (tune, filter, envelopes, LFOs, effects, arpeggiator) are left out.

use std::path::{Path, PathBuf};

use toml::Value;

use crate::elmulti::{ElMulti, KeyZone, SampleSlot, VelocityLayer};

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

/// A `sample` value relative to the card root: a device path loses its `/mnt/sdcard/` prefix, a
/// relative one is read from the preset's folder. `None` for an empty or other absolute path.
fn card_relative(sample: &str, preset_dir: &Path) -> Option<String> {
    if let Some(rest) = sample.strip_prefix(DEVICE_PREFIX) {
        Some(rest.to_owned())
    } else if !sample.is_empty() && !sample.starts_with('/') {
        Some(preset_dir.join(sample).to_string_lossy().replace('\\', "/"))
    } else {
        None
    }
}

fn collect(key: &str, value: &Value, preset_dir: &Path, refs: &mut Vec<String>) {
    let found = match value {
        Value::String(s) if s.starts_with(DEVICE_PREFIX) => card_relative(s, preset_dir),
        Value::String(s) if key == "sample" => card_relative(s, preset_dir),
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

/// What a preset plays, ready for the sampler (Samples tool).
#[derive(Debug)]
pub struct PresetSound {
    /// [`SINGLE_PLAYER`], [`MULTI_PLAYER`] or [`SUBTRACKS`].
    pub machine: &'static str,
    /// The preset's `category` (`KEYS`, `BASS`, `PAD`…), empty when absent.
    pub category: String,
    /// Sample paths relative to `card_root`.
    pub multi: ElMulti,
    pub card_root: PathBuf,
}

/// SRC machine names, as the Tonverk manual (OS 1.5.0, appendix A.2) spells them.
pub const SINGLE_PLAYER: &str = "Single Player";
pub const MULTI_PLAYER: &str = "Multi Player";
pub const SUBTRACKS: &str = "Subtracks";
pub const MIDI: &str = "MIDI";
pub const GRAINER: &str = "Grainer";
pub const WAVEFINDER: &str = "Wavefinder";
pub const WAVESWARMER: &str = "Waveswarmer";
pub const STRETCHER: &str = "Stretcher";

/// The machine name of a machine number: a preset's `gen_machine`, or parameter 0 of a project
/// track's machine node (same numbering, see [`crate::project`]). 3, 6 and 7 were read off projects
/// only: no preset with them has been seen.
pub fn machine_name(id: &str) -> &'static str {
    match id {
        "0" => SINGLE_PLAYER,
        "1" => MULTI_PLAYER,
        "2" => SUBTRACKS,
        "3" => MIDI,
        "4" => GRAINER,
        "5" => WAVEFINDER,
        "6" => WAVESWARMER,
        "7" => STRETCHER,
        _ => "Unknown",
    }
}

/// The machine of the preset at `path` ([`machine_name`] of its `gen_machine`), `None` when the
/// file is not a readable preset. Works for presets [`sound`] refuses (Grainer, Wavefinder…).
pub fn machine(path: &Path) -> Option<&'static str> {
    let text = std::fs::read_to_string(path).ok()?;
    let table: toml::Table = toml::from_str(&text).ok()?;
    let id = table.get("parameters")?.as_table()?.get("gen_machine").and_then(Value::as_str).unwrap_or("");
    Some(machine_name(id))
}

/// The card root a preset sits on: the parent of its nearest `User` or `Elektron` folder (a card, a
/// copy of one, or a sound pack laid out like one).
fn card_root_of(path: &Path) -> Option<PathBuf> {
    path.ancestors().skip(1).find_map(|a| {
        let name = a.file_name()?.to_str()?;
        (name.eq_ignore_ascii_case("User") || name.eq_ignore_ascii_case("Elektron")).then(|| a.parent().map(Path::to_path_buf)).flatten()
    })
}

/// The multi-sample `path` plays: the embedded mapping of a Multi Player or Subtracks preset, or one
/// key zone at C4 holding the sample of a Single Player preset. Grainer, Stretcher, Wavefinder,
/// Waveswarmer and MIDI presets are refused: their sound is made by the machine's engine or
/// oscillators, the sample alone would mislead.
pub fn sound(path: &Path) -> Result<PresetSound, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let table: toml::Table = toml::from_str(&text).map_err(|e| format!("not a valid preset: {e}"))?;
    let params = table.get("parameters").and_then(Value::as_table).ok_or("not a valid preset: no [parameters] table")?;
    let id = params.get("gen_machine").and_then(Value::as_str).unwrap_or("");
    let machine = machine_name(id);
    let card_root = card_root_of(path).ok_or("cannot tell where the card starts: the preset is not inside a User or Elektron folder")?;
    let preset_dir = path.parent().and_then(|d| d.strip_prefix(&card_root).ok()).unwrap_or(Path::new("")).to_path_buf();
    let name = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut multi = match machine {
        SINGLE_PLAYER => {
            let sample = params.get("gen_oneshot_sample_slot").and_then(Value::as_str).filter(|s| !s.is_empty()).ok_or("this Single Player preset has no sample")?;
            let mut multi = ElMulti::new(name.clone());
            multi.key_zones.push(KeyZone {
                pitch: 60,
                key_center: 60.0,
                velocity_layers: vec![VelocityLayer { velocity: 0.0, strategy: "Forward".into(), sample_slots: vec![SampleSlot::new(sample)] }],
            });
            multi
        }
        MULTI_PLAYER | SUBTRACKS => {
            let key = if machine == MULTI_PLAYER { "gen_multi_mapping_slot" } else { "gen_drum_mapping_slot" };
            let mut mapping = params.get(key).and_then(Value::as_table).cloned().ok_or(format!("this {machine} preset has no multi-sample"))?;
            mapping.entry("version").or_insert(Value::Integer(0));
            mapping.entry("name").or_insert(Value::String(name.clone()));
            Value::Table(mapping).try_into::<ElMulti>().map_err(|e| format!("cannot read the preset's multi-sample: {e}"))?
        }
        GRAINER => return Err("Grainer presets cannot be previewed: their sound comes from the granular engine, not from the sample alone".into()),
        STRETCHER => return Err("Stretcher presets cannot be previewed: their sound comes from the time-stretching engine, not from the sample alone".into()),
        WAVEFINDER | WAVESWARMER => {
            return Err(format!("{machine} presets cannot be played here: their sound comes from the wavetable oscillators, not from a sample"))
        }
        MIDI => return Err("MIDI presets play no sound of their own: they control external gear".into()),
        _ => return Err(format!("unknown machine in this preset (gen_machine = '{id}')")),
    };
    if multi.key_zones.is_empty() {
        return Err(format!("this {machine} preset has no key zone"));
    }
    for slot in multi.key_zones.iter_mut().flat_map(|z| &mut z.velocity_layers).flat_map(|l| &mut l.sample_slots) {
        if let Some(rel) = card_relative(&slot.sample, &preset_dir) {
            slot.sample = rel;
        }
    }
    let category = table.get("category").and_then(Value::as_str).unwrap_or("").to_owned();
    Ok(PresetSound { machine, category, multi, card_root })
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

    #[test]
    fn sound_of_a_multi_a_one_shot_and_a_drum_preset() {
        let card = std::env::temp_dir().join(format!("tontools-tvpst-sound-{}", std::process::id()));
        let presets = card.join("User/Presets");
        std::fs::create_dir_all(&presets).unwrap();
        let mapping = |key: &str| {
            format!(
                "[[parameters.{key}.key-zones]]\npitch = 48\nkey-center = 48.0\n\n\
                 [[parameters.{key}.key-zones.velocity-layers]]\nvelocity = 0.0\nstrategy = 'Forward'\n\n\
                 [[parameters.{key}.key-zones.velocity-layers.sample-slots]]\nsample = '/mnt/sdcard/User/Multi-sampled Instruments/P/P_C3.wav'\nloop-mode = 'Forward'\nloop-start = 10\nloop-end = 90\n\n\
                 [[parameters.{key}.key-zones]]\npitch = 60\nkey-center = 60.0\n\n\
                 [[parameters.{key}.key-zones.velocity-layers]]\nvelocity = 0.0\nstrategy = 'Forward'\n\n\
                 [[parameters.{key}.key-zones.velocity-layers.sample-slots]]\nsample = 'local.wav'\n"
            )
        };

        // Multi Player: the embedded mapping, without version or name, sample paths made card-relative.
        let p = presets.join("Pad.tvpst");
        std::fs::write(&p, format!("version = 4\ncategory = 'PAD'\n\n[parameters]\ngen_machine = '1'\n\n{}", mapping("gen_multi_mapping_slot"))).unwrap();
        let s = sound(&p).unwrap();
        assert_eq!((s.machine, s.category.as_str(), s.card_root.as_path()), (MULTI_PLAYER, "PAD", card.as_path()));
        assert_eq!(s.multi.name, "Pad");
        let slots: Vec<_> = s.multi.key_zones.iter().map(|z| &z.velocity_layers[0].sample_slots[0]).collect();
        assert_eq!(slots[0].sample, "User/Multi-sampled Instruments/P/P_C3.wav");
        assert_eq!((slots[0].loop_start, slots[0].loop_end), (Some(10), Some(90)));
        assert_eq!(slots[1].sample, "User/Presets/local.wav");

        // Subtracks: its own mapping key.
        std::fs::write(&p, format!("[parameters]\ngen_machine = '2'\n\n{}", mapping("gen_drum_mapping_slot"))).unwrap();
        assert_eq!(sound(&p).unwrap().multi.key_zones.len(), 2);

        // Single Player: one key zone at C4 holding its sample.
        std::fs::write(&p, "[parameters]\ngen_machine = '0'\ngen_oneshot_sample_slot = '/mnt/sdcard/User/Single Samples/kick.wav'\n").unwrap();
        let s = sound(&p).unwrap();
        assert_eq!(s.machine, SINGLE_PLAYER);
        assert_eq!((s.multi.key_zones.len(), s.multi.key_zones[0].pitch), (1, 60));
        assert_eq!(s.multi.key_zones[0].velocity_layers[0].sample_slots[0].sample, "User/Single Samples/kick.wav");

        // Refused: Grainer, Wavefinder, Waveswarmer, Stretcher, MIDI, a Single Player without sample, a
        // Multi Player without mapping, a preset off any card.
        for body in ["gen_machine = '4'", "gen_machine = '5'", "gen_machine = '6'", "gen_machine = '7'", "gen_machine = '3'", "gen_machine = '0'\ngen_oneshot_sample_slot = ''", "gen_machine = '1'"] {
            std::fs::write(&p, format!("[parameters]\n{body}\n")).unwrap();
            assert!(sound(&p).is_err(), "{body}");
        }
        assert!(sound(&p).unwrap_err().contains("no multi-sample"));
        let loose = card.join("Pad.tvpst");
        std::fs::write(&loose, "[parameters]\ngen_machine = '0'\ngen_oneshot_sample_slot = 'x.wav'\n").unwrap();
        assert!(sound(&loose).unwrap_err().contains("User or Elektron"));
        std::fs::remove_dir_all(&card).unwrap();
    }
}
