//! Elektron `.elmulti` multi-sample mapping format (TOML).
//!
//! ```toml
//! # ELEKTRON MULTI-SAMPLE MAPPING FORMAT
//! version = 0
//! name = 'Nom'
//!
//! [[key-zones]]
//! pitch = 60
//! key-center = 60.0
//!
//! [[key-zones.velocity-layers]]
//! velocity = 0.0944882
//! strategy = 'Forward'
//!
//! [[key-zones.velocity-layers.sample-slots]]
//! sample = 'fichier.wav'
//! loop-mode = 'Off'
//! ```
//!
//! `velocity` is the lower bound of the layer (0..1). Key zones ascend by pitch,
//! layers ascend by velocity. Sample paths are relative to the `.elmulti` directory.
//! Strings are written as TOML literal strings ('...') to match Elektron's files.

use std::path::Path;

use serde::{Deserialize, Serialize};
use toml_edit::{ArrayOfTables, DocumentMut, Item, Table, Value};

pub const HEADER_COMMENT: &str = "# ELEKTRON MULTI-SAMPLE MAPPING FORMAT";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct ElMulti {
    pub version: u32,
    pub name: String,
    #[serde(default)]
    pub key_zones: Vec<KeyZone>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct KeyZone {
    pub pitch: u8,
    pub key_center: f64,
    #[serde(default)]
    pub velocity_layers: Vec<VelocityLayer>,
}

impl KeyZone {
    /// The layers softest first. Files written by Tontools list them that way, others (seen on the card)
    /// loudest first; the sampler picks a layer by its threshold, so the order in the file does not matter
    /// to it, and whatever groups or counts layers reads them in this order.
    pub fn layers_by_velocity(&self) -> Vec<&VelocityLayer> {
        let mut v: Vec<&VelocityLayer> = self.velocity_layers.iter().collect();
        v.sort_by(|a, b| a.velocity.total_cmp(&b.velocity));
        v
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct VelocityLayer {
    /// Lower bound of the layer, 0.0 ..= 1.0.
    pub velocity: f64,
    pub strategy: String,
    #[serde(default)]
    pub sample_slots: Vec<SampleSlot>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LoopMode {
    Forward,
    Off,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct SampleSlot {
    pub sample: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loop_mode: Option<LoopMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loop_start: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loop_end: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loop_crossfade: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keep_looping_on_release: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trim_start: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trim_end: Option<u64>,
}

impl SampleSlot {
    pub fn new(sample: impl Into<String>) -> Self {
        Self {
            sample: sample.into(),
            loop_mode: Some(LoopMode::Off),
            loop_start: None,
            loop_end: None,
            loop_crossfade: None,
            keep_looping_on_release: None,
            trim_start: None,
            trim_end: None,
        }
    }
}

impl ElMulti {
    pub fn new(name: impl Into<String>) -> Self {
        Self { version: 0, name: name.into(), key_zones: Vec::new() }
    }
}

/// Velocity threshold (lower bound, 0..1) of each layer given the captured
/// velocities in ascending order: 0.0 for the first layer, then the midpoint
/// between the previous and the current velocity divided by 127, rounded to
/// 7 decimals (the precision used in Elektron's own files).
pub fn velocity_thresholds(velocities: &[u8]) -> Vec<f64> {
    velocities
        .iter()
        .enumerate()
        .map(|(i, &v)| {
            if i == 0 {
                0.0
            } else {
                let mid = (velocities[i - 1] as f64 + v as f64) / 2.0;
                (mid / 127.0 * 1e7).round() / 1e7
            }
        })
        .collect()
}

pub fn parse(text: &str) -> Result<ElMulti, String> {
    toml::from_str(text).map_err(|e| format!("invalid .elmulti: {e}"))
}

pub fn to_string(multi: &ElMulti) -> Result<String, String> {
    let mut doc: DocumentMut =
        toml_edit::ser::to_document(multi).map_err(|e| format!(".elmulti serialization: {e}"))?;
    expand_arrays(doc.as_table_mut());
    literalize_table(doc.as_table_mut());
    if let Some(mut key) = doc.as_table_mut().key_mut("version") {
        key.leaf_decor_mut().set_prefix(format!("{HEADER_COMMENT}\n"));
    }
    Ok(doc.to_string())
}

/// Turns every array of inline tables into an array of tables (`[[a.b]]` headers).
fn expand_arrays(table: &mut Table) {
    for (_, item) in table.iter_mut() {
        let expanded = match item {
            Item::Value(Value::Array(arr))
                if !arr.is_empty() && arr.iter().all(|v| v.is_inline_table()) =>
            {
                let mut aot = ArrayOfTables::new();
                for v in std::mem::take(arr).into_iter() {
                    if let Value::InlineTable(t) = v {
                        aot.push(t.into_table());
                    }
                }
                Some(Item::ArrayOfTables(aot))
            }
            _ => None,
        };
        if let Some(e) = expanded {
            *item = e;
        }
        match item {
            Item::Table(t) => expand_arrays(t),
            Item::ArrayOfTables(a) => a.iter_mut().for_each(expand_arrays),
            _ => {}
        }
    }
}

/// Rewrites every string value as a TOML literal string ('...') when possible.
fn literalize_table(table: &mut Table) {
    for (_, item) in table.iter_mut() {
        literalize_item(item);
    }
}

fn literalize_item(item: &mut Item) {
    match item {
        Item::Value(v) => literalize_value(v),
        Item::Table(t) => literalize_table(t),
        Item::ArrayOfTables(a) => a.iter_mut().for_each(literalize_table),
        Item::None => {}
    }
}

fn literalize_value(value: &mut Value) {
    match value {
        Value::String(s) => {
            let raw = s.value().clone();
            if !raw.contains('\'') && !raw.contains('\n') {
                if let Ok(mut lit) = format!("'{raw}'").parse::<Value>() {
                    *lit.decor_mut() = value.decor().clone();
                    *value = lit;
                }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(literalize_value),
        Value::InlineTable(t) => t.iter_mut().for_each(|(_, v)| literalize_value(v)),
        _ => {}
    }
}

pub fn read(path: &Path) -> Result<ElMulti, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    parse(&text)
}

pub fn write(multi: &ElMulti, path: &Path) -> Result<(), String> {
    let text = to_string(multi)?;
    std::fs::write(path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// [`write`] without ever leaving a half-written file: written to `<path>.tontools-part`, then renamed over
/// `path` (the old file or the new one, nothing in between).
pub fn write_safely(multi: &ElMulti, path: &Path) -> Result<(), String> {
    let mut part = path.as_os_str().to_owned();
    part.push(".tontools-part");
    let part = std::path::PathBuf::from(part);
    write(multi, &part)?;
    std::fs::rename(&part, path).map_err(|e| {
        let _ = std::fs::remove_file(&part);
        format!("cannot replace {}: {e}", path.display())
    })
}

/// Saves `multi` as a new `.elmulti` called `file_stem` next to `original` (same folder, so its samples are
/// shared), its `name` set to `file_stem`. Refused when the name is empty, holds a path, or a file of that name
/// is already there (case ignored: exFAT). Returns the new file's path.
pub fn save_as(multi: &ElMulti, original: &Path, file_stem: &str) -> Result<std::path::PathBuf, String> {
    let stem = file_stem.trim();
    if stem.is_empty() {
        return Err("Give the new multi-sample a name.".into());
    }
    if stem.contains(['/', '\\', ':']) || stem.starts_with('.') {
        return Err(format!("\"{stem}\" cannot be a file name: no slash, colon or leading dot."));
    }
    let dir = original.parent().ok_or("the multi-sample has no folder")?;
    let file = format!("{stem}.elmulti");
    let taken = std::fs::read_dir(dir)
        .map_err(|e| format!("cannot read {}: {e}", dir.display()))?
        .filter_map(Result::ok)
        .any(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(&file));
    if taken {
        return Err(format!("{file} already exists in this folder: choose another name."));
    }
    let mut copy = multi.clone();
    copy.name = stem.to_string();
    let path = dir.join(&file);
    write_safely(&copy, &path)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_safely_in_place_or_as_a_new_file_next_to_it() {
        let dir = std::env::temp_dir().join(format!("tontools-elmulti-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let original = dir.join("Pad.elmulti");
        let mut m = ElMulti::new("Pad");
        write_safely(&m, &original).unwrap();
        m.name = "Pad edited".into();
        write_safely(&m, &original).unwrap();
        assert_eq!(read(&original).unwrap().name, "Pad edited");
        assert!(!dir.join("Pad.elmulti.tontools-part").exists());

        let new = save_as(&m, &original, "Pad LOOP").unwrap();
        assert_eq!(new, dir.join("Pad LOOP.elmulti"));
        assert_eq!(read(&new).unwrap().name, "Pad LOOP", "named after its file");
        assert_eq!(read(&original).unwrap().name, "Pad edited", "the original untouched");
        assert!(save_as(&m, &original, "pad loop").is_err(), "taken, case ignored");
        assert!(save_as(&m, &original, "  ").is_err());
        assert!(save_as(&m, &original, "../Pad").is_err());
    }

    const EXAMPLE: &str = "# ELEKTRON MULTI-SAMPLE MAPPING FORMAT
version = 0
name = 'Nom'

[[key-zones]]
pitch = 60
key-center = 60.0

[[key-zones.velocity-layers]]
velocity = 0.0944882
strategy = 'Forward'

[[key-zones.velocity-layers.sample-slots]]
sample = 'fichier.wav'
loop-mode = 'Off'
";

    fn example_struct() -> ElMulti {
        ElMulti {
            version: 0,
            name: "Nom".into(),
            key_zones: vec![KeyZone {
                pitch: 60,
                key_center: 60.0,
                velocity_layers: vec![VelocityLayer {
                    velocity: 0.0944882,
                    strategy: "Forward".into(),
                    sample_slots: vec![SampleSlot::new("fichier.wav")],
                }],
            }],
        }
    }

    #[test]
    fn parses_the_reference_example() {
        assert_eq!(parse(EXAMPLE).unwrap(), example_struct());
    }

    #[test]
    fn writes_the_reference_example_byte_for_byte() {
        assert_eq!(to_string(&example_struct()).unwrap(), EXAMPLE);
    }

    #[test]
    fn round_trips_read_write_read() {
        let parsed = parse(EXAMPLE).unwrap();
        let written = to_string(&parsed).unwrap();
        assert_eq!(parse(&written).unwrap(), parsed);
        assert!(written.starts_with(HEADER_COMMENT));
    }

    #[test]
    fn optional_loop_fields_round_trip() {
        let mut m = example_struct();
        let slot = &mut m.key_zones[0].velocity_layers[0].sample_slots[0];
        slot.loop_mode = Some(LoopMode::Forward);
        slot.loop_start = Some(1000);
        slot.loop_end = Some(48000);
        slot.loop_crossfade = Some(500);
        slot.keep_looping_on_release = Some(true);
        slot.trim_start = Some(0);
        slot.trim_end = Some(96000);
        let text = to_string(&m).unwrap();
        assert!(text.contains("loop-mode = 'Forward'"));
        assert!(text.contains("keep-looping-on-release = true"));
        assert_eq!(parse(&text).unwrap(), m);
    }

    #[test]
    fn velocity_thresholds_match_reference_values() {
        let v = crate::plan::PlanParams::default().velocities();
        let t = velocity_thresholds(&v);
        assert_eq!(t[0], 0.0);
        assert_eq!(t[1], 0.0944882);
        assert_eq!(t[2], 0.1574803);
        assert_eq!(t.len(), 16);
        for w in t.windows(2) {
            assert!(w[0] < w[1]);
        }
        assert!(*t.last().unwrap() < 1.0);
    }
}
