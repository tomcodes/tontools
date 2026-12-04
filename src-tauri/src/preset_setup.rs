//! The setup of a Tonverk preset (`.tvpst`) in readable form, for the Samples tool: machine, FX,
//! envelopes, filter, LFOs, modulations, arpeggiator, plus every parameter as written in the file.
//!
//! The file stores most settings as a position between 0 and 1 on the setting's range; the scale the
//! device shows (ms, Hz, dB, steps) is not documented, so values are given as a percentage of the
//! range, signed from the centre for two-sided settings (depths, pan, tune, fade, spread). Settings
//! chosen from a list (filter type, poly mode, destinations…) are written as numbers whose meaning is
//! not documented either: they are shown as `#n`. A modulation is taken as active when its
//! destination is set (not empty, not `0`) and its depth is off the centre (or above 0 for the
//! track LFOs); this matches the presets checked (Unplugged pack), it is not documented.
//! FX names come from the parameters that go with the slot (`fx1_compressor_mix` → Compressor).

use std::path::Path;

use serde::{Deserialize, Serialize};
use toml::Value;

use crate::tvpst;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PresetSetup {
    pub machine: String,
    pub category: String,
    pub tags: Vec<String>,
    /// The readable summary, in display order.
    pub sections: Vec<Section>,
    /// Every parameter of the file (the embedded multi-sample left out), grouped, values as written.
    pub groups: Vec<RawGroup>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Section {
    /// The part it belongs to: empty for the preset as a whole, `Pad 1 (kick.wav)` for a drum pad.
    pub group: String,
    pub title: String,
    /// False for a part that does nothing (empty FX slot, LFO without destination, arpeggiator off).
    pub active: bool,
    pub params: Vec<Param>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Param {
    pub label: String,
    /// Display value: `57 %`, `+12 %`, `on`, `#23`, `Sine`…
    pub value: String,
    /// The parameter's key in the file (the display may combine several: then the main one).
    pub key: String,
    /// The value as written, when it is a number (0..1 for most settings): to draw an envelope.
    pub num: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawGroup {
    pub title: String,
    pub params: Vec<RawParam>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawParam {
    pub key: String,
    pub value: String,
}

/// How a value is shown.
#[derive(Clone, Copy)]
enum Kind {
    /// 0..1 → 0..100 %.
    Pct,
    /// 0..1 with the neutral point at 0.5 → −100..+100 %.
    Bi,
    /// Written as is (octave, LFO multiplier, steps).
    Int,
    /// `0` off, anything else on.
    Flag,
    /// A choice from a list whose meaning is not documented → `#n`.
    Code,
    /// Text written by the device (`Sine`, `Free`).
    Text,
    /// A modulation destination: none, `#n`, or a parameter name.
    Dest,
}

struct Params<'a>(&'a toml::Table);

impl Params<'_> {
    fn raw(&self, key: &str) -> Option<String> {
        self.0.get(key).map(raw_string)
    }

    fn num(&self, key: &str) -> Option<f64> {
        self.raw(key)?.parse().ok()
    }

    fn param(&self, key: &str, label: &str, kind: Kind) -> Option<Param> {
        let raw = self.raw(key)?;
        Some(Param { label: label.into(), value: show(&raw, kind), key: key.into(), num: raw.parse().ok() })
    }

    /// The parameters of `list` (key suffix, label, kind) that exist under `prefix`.
    fn list(&self, prefix: &str, list: &[(&str, &str, Kind)]) -> Vec<Param> {
        list.iter().filter_map(|(k, label, kind)| self.param(&format!("{prefix}{k}"), label, *kind)).collect()
    }

    /// Destination set (not empty, not `0`).
    fn routed(&self, key: &str) -> bool {
        self.raw(key).is_some_and(|d| !d.is_empty() && d != "0")
    }

    /// Two-sided depth off its centre.
    fn off_centre(&self, key: &str) -> bool {
        self.num(key).is_some_and(|v| !centred(v))
    }
}

/// At the centre of a two-sided range: 0.5, or 64/127 as the device writes a centred pan.
fn centred(v: f64) -> bool {
    (v - 0.5).abs() <= 0.5 / 127.0 + 1e-6
}

fn raw_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn show(raw: &str, kind: Kind) -> String {
    let num = raw.parse::<f64>().ok();
    match (kind, num) {
        (Kind::Pct, Some(v)) => format!("{:.0} %", v * 100.0),
        (Kind::Bi, Some(v)) => {
            let p = ((v - 0.5) * 200.0).round();
            if centred(v) || p == 0.0 { "0".into() } else { format!("{p:+.0} %") }
        }
        (Kind::Flag, _) => if raw == "0" || raw.is_empty() { "off".into() } else { "on".into() },
        (Kind::Code, Some(_)) => format!("#{raw}"),
        (Kind::Dest, _) if raw.is_empty() || raw == "0" => "none".into(),
        (Kind::Dest, Some(_)) => format!("#{raw}"),
        (Kind::Dest, None) => humanize(raw),
        _ => raw.to_owned(),
    }
}

/// `gen_multi_filter_frequency` → `filter frequency`.
fn humanize(key: &str) -> String {
    let k = key.strip_prefix("gen_multi_").or_else(|| key.strip_prefix("gen_drum_")).or_else(|| key.strip_prefix("gen_")).unwrap_or(key);
    k.replace('_', " ")
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

const AMP_ENV: &[(&str, &str, Kind)] = &[
    ("amp_mode", "mode", Kind::Code),
    ("amp_env_attack", "attack", Kind::Pct),
    ("amp_env_hold", "hold", Kind::Pct),
    ("amp_env_decay", "decay", Kind::Pct),
    ("amp_env_sustain", "sustain", Kind::Pct),
    ("amp_env_release", "release", Kind::Pct),
    ("amp_env_reset", "reset", Kind::Flag),
];

const FILTER: &[(&str, &str, Kind)] = &[
    ("filter_type", "type", Kind::Code),
    ("filter_frequency", "frequency", Kind::Pct),
    ("filter_resonance", "resonance", Kind::Pct),
    ("filter_key_tracking", "key tracking", Kind::Pct),
    ("filter_stereo_spread", "stereo spread", Kind::Bi),
    ("filter_env_depth", "envelope depth", Kind::Bi),
    ("filter_env_delay", "env. delay", Kind::Pct),
    ("filter_env_attack", "env. attack", Kind::Pct),
    ("filter_env_decay", "env. decay", Kind::Pct),
    ("filter_env_sustain", "env. sustain", Kind::Pct),
    ("filter_env_release", "env. release", Kind::Pct),
    ("filter_env_reset", "env. reset", Kind::Flag),
];

const MOD_ENV: &[(&str, &str, Kind)] = &[
    ("mod_env_destination", "destination", Kind::Dest),
    ("mod_env_depth", "depth", Kind::Bi),
    ("mod_env_delay", "delay", Kind::Pct),
    ("mod_env_attack", "attack", Kind::Pct),
    ("mod_env_decay", "decay", Kind::Pct),
    ("mod_env_sustain", "sustain", Kind::Pct),
    ("mod_env_release", "release", Kind::Pct),
    ("mod_env_reset", "reset", Kind::Flag),
];

/// A machine LFO (`gen_multi_lfo1_…`, `gen_drum_voice0_lfo1_…`), after `lfoN_`.
const LFO: &[(&str, &str, Kind)] = &[
    ("destination", "destination", Kind::Dest),
    ("depth", "depth", Kind::Bi),
    ("wave", "wave", Kind::Text),
    ("speed", "speed", Kind::Pct),
    ("multiplier", "multiplier", Kind::Int),
    ("trig_mode", "trig mode", Kind::Text),
    ("start_phase", "start phase", Kind::Pct),
    ("fade", "fade", Kind::Bi),
    ("smoothing", "smoothing", Kind::Pct),
];

/// A machine's envelopes, filter, LFOs and velocity / key tracking routes, under `prefix`, in `group`.
/// One oscillator of the Wavefinder machine: its wavetable (file name; the path is in `key`'s
/// value), position, tune, level and the modulation the machine applies to it (time, shape, depth
/// on position and level). Off when it has no wavetable or its level is 0.
fn oscillator_section(p: &Params, n: u8) -> Section {
    let suffix = format!("_osc{n}");
    let slot_key = format!("gen_wavetable_slot{suffix}");
    let slot = p.raw(&slot_key).unwrap_or_default();
    let mut params = Vec::new();
    params.push(Param {
        label: "wavetable".into(),
        value: if slot.is_empty() { "none".into() } else { slot.rsplit('/').next().unwrap_or(&slot).to_owned() },
        key: slot_key,
        num: None,
    });
    for (name, label, kind) in [
        ("pos", "position", Kind::Pct),
        ("tune", "tune", Kind::Bi),
        ("level", "level", Kind::Pct),
        ("mod_time", "modulation time", Kind::Pct),
        ("mod_shape", "modulation shape", Kind::Code),
        ("mod_depth_position", "modulation → position", Kind::Bi),
        ("mod_depth_level", "modulation → level", Kind::Bi),
    ] {
        params.extend(p.param(&format!("gen_wavetable_{name}{suffix}"), label, kind));
    }
    Section {
        group: String::new(),
        title: format!("Oscillator {n}"),
        active: !slot.is_empty() && p.num(&format!("gen_wavetable_level{suffix}")).is_none_or(|l| l > 0.0),
        params,
    }
}

fn voice_sections(p: &Params, prefix: &str, group: &str, out: &mut Vec<Section>) {
    let g = group.to_owned();
    out.push(Section { group: g.clone(), title: "Amp envelope".into(), active: true, params: p.list(prefix, AMP_ENV) });
    out.push(Section { group: g.clone(), title: "Filter".into(), active: true, params: p.list(prefix, FILTER) });
    let me = format!("{prefix}mod_env_");
    out.push(Section {
        group: g.clone(),
        title: "Modulation envelope".into(),
        active: p.routed(&format!("{me}destination")) && p.off_centre(&format!("{me}depth")),
        params: p.list(prefix, MOD_ENV),
    });
    for n in 1..=2 {
        let lfo = format!("{prefix}lfo{n}_");
        out.push(Section {
            group: g.clone(),
            title: format!("LFO {n}"),
            active: p.routed(&format!("{lfo}destination")) && p.off_centre(&format!("{lfo}depth")),
            params: p.list(&lfo, LFO),
        });
    }
    let mut routes = Vec::new();
    for (source, key) in [("Velocity", "velocity"), ("Key tracking", "keytrack")] {
        for slot in 0..4 {
            let dest = format!("{prefix}{key}_destination_{slot}");
            let depth = format!("{prefix}{key}_depth_{slot}");
            if p.routed(&dest) && p.off_centre(&depth) {
                let to = show(&p.raw(&dest).unwrap_or_default(), Kind::Dest);
                routes.push(Param { label: format!("{source} → {to}"), value: show(&p.raw(&depth).unwrap_or_default(), Kind::Bi), key: dest, num: p.num(&depth) });
            }
        }
    }
    out.push(Section { group: g, title: "Velocity and key tracking".into(), active: !routes.is_empty(), params: routes });
}

/// FX slot `n`: its machine named after the parameters that go with it.
fn fx_section(p: &Params, n: u8) -> Section {
    let prefix = format!("fx{n}_");
    let machine = p.raw(&format!("{prefix}machine")).unwrap_or_default();
    let mut name: Option<String> = None;
    let mut params = Vec::new();
    for (key, value) in p.0 {
        let Some(rest) = key.strip_prefix(&prefix) else { continue };
        if rest == "machine" {
            continue;
        }
        // `compressor_sidechain_filter` → effect `compressor`, setting `sidechain filter`.
        let (effect, setting) = rest.split_once('_').unwrap_or((rest, ""));
        name.get_or_insert_with(|| capitalize(effect));
        let raw = raw_string(value);
        params.push(Param { label: setting.replace('_', " "), value: show(&raw, Kind::Pct), key: key.clone(), num: raw.parse().ok() });
    }
    let active = !(machine.is_empty() || machine == "0");
    let title = match (&name, active) {
        (Some(n_), true) => format!("FX {n} · {n_}"),
        (None, true) => format!("FX {n} · machine #{machine}"),
        (_, false) => format!("FX {n} · empty"),
    };
    Section { group: String::new(), title, active, params }
}

/// The track LFOs (`lfo1_…`), the controllers (aftertouch, mod wheel, breath, pitch bend) and the arpeggiator.
fn track_sections(p: &Params, out: &mut Vec<Section>) {
    for n in 1..=2 {
        let prefix = format!("lfo{n}_");
        out.push(Section {
            group: String::new(),
            title: format!("Track LFO {n}"),
            active: p.routed(&format!("{prefix}destination")) && p.num(&format!("{prefix}depth")).is_some_and(|d| d != 0.0),
            params: p.list(
                &prefix,
                &[
                    ("destination", "destination", Kind::Dest),
                    ("depth", "depth", Kind::Int),
                    ("waveform", "wave", Kind::Text),
                    ("speed", "speed", Kind::Int),
                    ("multiplier", "multiplier", Kind::Int),
                    ("trig_mode", "trig mode", Kind::Text),
                    ("start_phase", "start phase", Kind::Int),
                    ("fade", "fade", Kind::Int),
                    ("smoothing", "smoothing", Kind::Int),
                ],
            ),
        });
    }
    let mut routes = Vec::new();
    for (source, key) in [("Aftertouch", "aftertouch"), ("Mod wheel", "modwheel"), ("Breath", "breath_control"), ("Pitch bend", "pitchbend")] {
        for slot in 1..=5 {
            let dest = format!("{key}_mod{slot}_destination");
            let depth = format!("{key}_mod{slot}_depth");
            if p.routed(&dest) && p.num(&depth).is_some_and(|d| d != 0.0) {
                let to = show(&p.raw(&dest).unwrap_or_default(), Kind::Dest);
                routes.push(Param { label: format!("{source} → {to}"), value: show(&p.raw(&depth).unwrap_or_default(), Kind::Pct), key: dest, num: p.num(&depth) });
            }
        }
    }
    out.push(Section { group: String::new(), title: "Controllers".into(), active: !routes.is_empty(), params: routes });
    let mut arp = p.list(
        "arp_",
        &[
            ("enabled", "enabled", Kind::Flag),
            ("mode", "mode", Kind::Code),
            ("speed", "speed", Kind::Int),
            ("note_length", "note length", Kind::Int),
            ("range", "range", Kind::Int),
            ("seq_length", "length", Kind::Int),
        ],
    );
    let len = p.num("arp_seq_length").unwrap_or(16.0) as usize;
    let steps: Vec<String> = (1..=len.min(16))
        .map(|i| {
            let on = p.raw(&format!("arp_step_{i}_enabled")).is_none_or(|v| v != "0");
            let offset = p.raw(&format!("arp_step_{i}_offset")).unwrap_or_default();
            match (on, offset.as_str()) {
                (false, _) => "·".into(),
                (true, "0" | "") => "x".into(),
                (true, o) => o.to_owned(),
            }
        })
        .collect();
    if !steps.is_empty() {
        arp.push(Param { label: "steps".into(), value: steps.join(" "), key: "arp_step_1_enabled".into(), num: None });
    }
    out.push(Section { group: String::new(), title: "Arpeggiator".into(), active: p.raw("arp_enabled").is_some_and(|v| v != "0"), params: arp });
}

/// Title of the raw group a key belongs to.
fn group_of(key: &str) -> String {
    if let Some(rest) = key.strip_prefix("gen_drum_voice") {
        let n: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if let Ok(i) = n.parse::<u32>() {
            return format!("Pad {}", i + 1);
        }
    }
    let group = if key.starts_with("gen_") || key == "midi_machine" {
        "Machine"
    } else if key.starts_with("fx1_") {
        "FX 1"
    } else if key.starts_with("fx2_") {
        "FX 2"
    } else if key.starts_with("lfo") {
        "Track LFOs"
    } else if key.starts_with("arp_") {
        "Arpeggiator"
    } else if ["aftertouch_", "modwheel_", "breath_control_", "pitchbend_"].iter().any(|p| key.starts_with(p)) {
        "Controllers"
    } else {
        "Other"
    };
    group.into()
}

/// Reads the setup of the preset at `path`.
pub fn read(path: &Path) -> Result<PresetSetup, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let table: toml::Table = toml::from_str(&text).map_err(|e| format!("not a valid preset: {e}"))?;
    let params = table.get("parameters").and_then(Value::as_table).ok_or("not a valid preset: no [parameters] table")?;
    let p = Params(params);
    let id = p.raw("gen_machine").unwrap_or_default();
    let machine = tvpst::machine_name(&id).to_owned();
    let mut sections = Vec::new();
    match machine.as_str() {
        tvpst::MULTI_PLAYER | tvpst::SINGLE_PLAYER | tvpst::GRAINER | tvpst::WAVEFINDER => {
            let prefix = match machine.as_str() {
                tvpst::MULTI_PLAYER => "gen_multi_",
                tvpst::SINGLE_PLAYER => "gen_oneshot_",
                tvpst::WAVEFINDER => "gen_wavetable_",
                _ => "gen_granular_",
            };
            let mut sound = vec![];
            sound.extend(p.list(
                prefix,
                &[
                    ("octave", "octave", Kind::Int),
                    ("tune", "tune", Kind::Bi),
                    ("volume", "volume", Kind::Pct),
                    ("pan", "pan", Kind::Bi),
                    ("overdrive", "overdrive", Kind::Pct),
                    ("base", "base", Kind::Pct),
                    ("width", "width", Kind::Pct),
                    ("velocity_curve", "velocity curve", Kind::Code),
                    ("poly_mode", "poly mode", Kind::Code),
                    ("note_priority", "note priority", Kind::Code),
                    ("filter_routing", "filter routing", Kind::Code),
                ],
            ));
            sound.extend(p.list("gen_", &[("portamento_enabled", "portamento", Kind::Flag), ("portamento_time", "portamento time", Kind::Pct)]));
            sections.push(Section { group: String::new(), title: "Sound".into(), active: true, params: sound });
            if machine == tvpst::WAVEFINDER {
                for n in 1..=2 {
                    sections.push(oscillator_section(&p, n));
                }
            }
            let vib = format!("{prefix}vibrato_");
            let vibrato = p.list(&vib, &[("depth", "depth", Kind::Pct), ("speed", "speed", Kind::Pct), ("fade", "fade", Kind::Bi)]);
            // The Wavefinder machine has no vibrato settings.
            if !vibrato.is_empty() {
                sections.push(Section {
                    group: String::new(),
                    title: "Vibrato".into(),
                    active: p.num(&format!("{vib}depth")).is_some_and(|d| d > 0.0),
                    params: vibrato,
                });
            }
            voice_sections(&p, prefix, "", &mut sections);
        }
        tvpst::SUBTRACKS => {
            let mut sound = p.list(
                "gen_drum_",
                &[
                    ("tune", "tune", Kind::Bi),
                    ("gain", "gain", Kind::Pct),
                    ("velocity_curve", "velocity curve", Kind::Code),
                    ("note_priority", "note priority", Kind::Code),
                    ("note_reuse_voices", "reuse voices", Kind::Flag),
                    ("filter_routing", "filter routing", Kind::Code),
                ],
            );
            sound.extend(p.list("gen_", &[("portamento_enabled", "portamento", Kind::Flag), ("portamento_time", "portamento time", Kind::Pct)]));
            sections.push(Section { group: String::new(), title: "Sound".into(), active: true, params: sound });
            // The pads' sample names, from the embedded mapping (one key zone per pad, in order).
            let pads: Vec<String> = params
                .get("gen_drum_mapping_slot")
                .and_then(|m| m.get("key-zones"))
                .and_then(Value::as_array)
                .map(|zones| {
                    zones
                        .iter()
                        .map(|z| {
                            let s = z.get("velocity-layers").and_then(|l| l.get(0)).and_then(|l| l.get("sample-slots")).and_then(|s| s.get(0)).and_then(|s| s.get("sample")).and_then(Value::as_str).unwrap_or("");
                            s.rsplit('/').next().unwrap_or(s).to_owned()
                        })
                        .collect()
                })
                .unwrap_or_default();
            for v in 0..8 {
                let prefix = format!("gen_drum_voice{v}_");
                if p.raw(&format!("{prefix}volume")).is_none() {
                    continue;
                }
                let name = match pads.get(v).filter(|s| !s.is_empty()) {
                    Some(s) => format!("Pad {} ({s})", v + 1),
                    None => format!("Pad {}", v + 1),
                };
                sections.push(Section {
                    group: name.clone(),
                    title: "Sound".into(),
                    active: true,
                    params: p.list(
                        &prefix,
                        &[
                            ("volume", "volume", Kind::Pct),
                            ("pan", "pan", Kind::Bi),
                            ("tune", "tune", Kind::Bi),
                            ("overdrive", "overdrive", Kind::Pct),
                            ("base", "base", Kind::Pct),
                            ("width", "width", Kind::Pct),
                            ("play_mode", "play mode", Kind::Code),
                            ("choke_group", "choke group", Kind::Int),
                            ("sample_start", "sample start", Kind::Pct),
                            ("play_length", "play length", Kind::Pct),
                            ("stereo_spread", "stereo spread", Kind::Bi),
                        ],
                    ),
                });
                voice_sections(&p, &prefix, &name, &mut sections);
            }
        }
        _ => {}
    }
    sections.push(fx_section(&p, 1));
    sections.push(fx_section(&p, 2));
    track_sections(&p, &mut sections);

    let mut groups: Vec<RawGroup> = Vec::new();
    for (key, value) in params {
        if value.is_table() || value.is_array() {
            continue; // the embedded multi-sample
        }
        let title = group_of(key);
        let raw = RawParam { key: key.clone(), value: raw_string(value) };
        match groups.iter_mut().find(|g| g.title == title) {
            Some(g) => g.params.push(raw),
            None => groups.push(RawGroup { title, params: vec![raw] }),
        }
    }
    let category = table.get("category").and_then(Value::as_str).unwrap_or("").to_owned();
    let tags = table.get("tags").and_then(Value::as_array).map(|t| t.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect()).unwrap_or_default();
    Ok(PresetSetup { machine, category, tags, sections, groups })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(name: &str, text: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("tontools-setup-{name}-{}.tvpst", std::process::id()));
        std::fs::write(&p, text).unwrap();
        p
    }

    /// `title`, or `group / title` for a pad's section.
    fn section<'a>(s: &'a PresetSetup, title: &str) -> &'a Section {
        let (group, title) = title.split_once(" / ").unwrap_or(("", title));
        s.sections.iter().find(|x| x.group == group && x.title == title).unwrap_or_else(|| panic!("no section {group} / {title}"))
    }

    fn value<'a>(s: &'a Section, label: &str) -> &'a str {
        &s.params.iter().find(|p| p.label == label).unwrap_or_else(|| panic!("no {label} in {}", s.title)).value
    }

    #[test]
    fn reads_a_multi_preset_setup() {
        let p = write(
            "multi",
            "version = 4\ncategory = 'KEYS'\ntags = ['DARK', 'PIANO']\n\n[parameters]\n\
             arp_enabled = '0'\narp_seq_length = '4'\narp_step_2_enabled = '0'\narp_step_3_offset = '7'\n\
             lfo1_destination = ''\nlfo1_depth = '0'\n\
             pitchbend_mod5_destination = 'gen_multi_tune'\npitchbend_mod5_depth = '0.0167'\nmodwheel_mod1_destination = ''\nmodwheel_mod1_depth = '0'\n\
             fx1_machine = '0'\nfx2_machine = '2'\nfx2_compressor_ratio = '0.71428573'\nfx2_compressor_mix = '0.5'\n\
             gen_machine = '1'\ngen_portamento_enabled = '0'\ngen_multi_octave = '-1'\ngen_multi_tune = '0.5'\ngen_multi_pan = '0.6'\ngen_multi_volume = '0.503937'\ngen_multi_poly_mode = '2'\n\
             gen_multi_amp_env_attack = '0.25'\ngen_multi_amp_env_reset = '1'\n\
             gen_multi_lfo1_destination = '23'\ngen_multi_lfo1_depth = '0.54'\ngen_multi_lfo1_wave = 'Sine'\n\
             gen_multi_lfo2_destination = '0'\ngen_multi_lfo2_depth = '0.5'\n\
             gen_multi_mod_env_destination = '6'\ngen_multi_mod_env_depth = '0.5'\n\
             gen_multi_velocity_destination_0 = '4'\ngen_multi_velocity_depth_0 = '0.75'\ngen_multi_velocity_destination_1 = '0'\ngen_multi_velocity_depth_1 = '0.5'\n\n\
             [parameters.gen_multi_mapping_slot]\nversion = 0\nname = 'P'\n",
        );
        let s = read(&p).unwrap();
        assert_eq!((s.machine.as_str(), s.category.as_str(), s.tags.clone()), (tvpst::MULTI_PLAYER, "KEYS", vec!["DARK".to_string(), "PIANO".into()]));
        let sound = section(&s, "Sound");
        assert_eq!((value(sound, "octave"), value(sound, "tune"), value(sound, "pan"), value(sound, "poly mode"), value(sound, "portamento")), ("-1", "0", "+20 %", "#2", "off"));
        assert_eq!(value(sound, "volume"), "50 %", "one-sided: a plain percentage");
        let amp = section(&s, "Amp envelope");
        assert_eq!((value(amp, "attack"), value(amp, "reset")), ("25 %", "on"));
        assert_eq!(amp.params.iter().find(|p| p.label == "attack").unwrap().num, Some(0.25), "the number, to draw the envelope");
        let lfo1 = section(&s, "LFO 1");
        assert!(lfo1.active, "routed and off centre");
        assert_eq!((value(lfo1, "destination"), value(lfo1, "depth"), value(lfo1, "wave")), ("#23", "+8 %", "Sine"));
        assert!(!section(&s, "LFO 2").active, "destination 0");
        assert!(!section(&s, "Modulation envelope").active, "depth at the centre");
        let vel = section(&s, "Velocity and key tracking");
        assert_eq!(vel.params.len(), 1);
        assert_eq!((vel.params[0].label.as_str(), vel.params[0].value.as_str()), ("Velocity → #4", "+50 %"));
        assert!(!section(&s, "FX 1 · empty").active);
        let fx2 = section(&s, "FX 2 · Compressor");
        assert!(fx2.active);
        assert_eq!((value(fx2, "ratio"), value(fx2, "mix")), ("71 %", "50 %"));
        assert!(!section(&s, "Track LFO 1").active);
        let ctl = section(&s, "Controllers");
        assert_eq!(ctl.params.len(), 1);
        assert_eq!(ctl.params[0].label, "Pitch bend → tune");
        let arp = section(&s, "Arpeggiator");
        assert!(!arp.active);
        assert_eq!(value(arp, "steps"), "x · 7 x");
        let groups: Vec<&str> = s.groups.iter().map(|g| g.title.as_str()).collect();
        assert_eq!(groups, ["Arpeggiator", "Track LFOs", "Controllers", "FX 1", "FX 2", "Machine"], "mapping left out, file order");
        assert!(s.groups.iter().flat_map(|g| &g.params).any(|r| r.key == "fx2_compressor_ratio" && r.value == "0.71428573"), "raw values as written");
        std::fs::remove_file(p).unwrap();
    }

    #[test]
    fn reads_a_wavetable_preset_setup() {
        let p = write(
            "wavetable",
            "[parameters]\ngen_machine = '5'\ngen_wavetable_octave = '-1'\ngen_wavetable_volume = '0.5'\n\
             gen_wavetable_slot_osc1 = '/mnt/sdcard/User/Wavetables/Set/born.wav'\ngen_wavetable_pos_osc1 = '0.25'\ngen_wavetable_level_osc1 = '1'\n\
             gen_wavetable_mod_shape_osc1 = '3'\ngen_wavetable_mod_depth_position_osc1 = '0.75'\n\
             gen_wavetable_slot_osc2 = ''\ngen_wavetable_level_osc2 = '1'\n\
             gen_wavetable_amp_env_decay = '0.5'\ngen_wavetable_filter_frequency = '0.25'\n",
        );
        let s = read(&p).unwrap();
        assert_eq!(s.machine, tvpst::WAVEFINDER);
        assert_eq!((value(section(&s, "Sound"), "octave"), value(section(&s, "Sound"), "volume")), ("-1", "50 %"));
        let osc1 = section(&s, "Oscillator 1");
        assert!(osc1.active);
        assert_eq!(value(osc1, "wavetable"), "born.wav");
        assert_eq!(osc1.params[0].key, "gen_wavetable_slot_osc1");
        assert_eq!((value(osc1, "position"), value(osc1, "modulation shape"), value(osc1, "modulation → position")), ("25 %", "#3", "+50 %"));
        assert!(!section(&s, "Oscillator 2").active, "no wavetable");
        assert!(s.sections.iter().all(|x| x.title != "Vibrato"), "the machine has no vibrato");
        assert_eq!(value(section(&s, "Amp envelope"), "decay"), "50 %");
        std::fs::remove_file(p).unwrap();
    }

    #[test]
    fn reads_a_grainer_preset_setup() {
        let p = write("grainer", "[parameters]\ngen_machine = '4'\ngen_granular_octave = '1'\ngen_granular_amp_env_decay = '0.5'\n");
        let s = read(&p).unwrap();
        assert_eq!(s.machine, "Grainer");
        assert_eq!(value(section(&s, "Sound"), "octave"), "1");
        assert_eq!(value(section(&s, "Amp envelope"), "decay"), "50 %");
        std::fs::remove_file(p).unwrap();
    }

    #[test]
    fn reads_drum_pads_with_their_samples() {
        let p = write(
            "drum",
            "[parameters]\ngen_machine = '2'\ngen_drum_gain = '1'\n\
             gen_drum_voice0_volume = '0.5'\ngen_drum_voice0_choke_group = '3'\ngen_drum_voice0_amp_env_decay = '0.5'\n\
             gen_drum_voice1_volume = '1'\n\n\
             [parameters.gen_drum_mapping_slot]\nversion = 0\nname = 'K'\n\n\
             [[parameters.gen_drum_mapping_slot.key-zones]]\npitch = 60\nkey-center = 60.0\n\n\
             [[parameters.gen_drum_mapping_slot.key-zones.velocity-layers]]\nvelocity = 0.0\nstrategy = 'Forward'\n\n\
             [[parameters.gen_drum_mapping_slot.key-zones.velocity-layers.sample-slots]]\nsample = '/mnt/sdcard/User/Drums/kick.wav'\n",
        );
        let s = read(&p).unwrap();
        assert_eq!(s.machine, tvpst::SUBTRACKS);
        assert_eq!(value(section(&s, "Sound"), "gain"), "100 %");
        let pad1 = section(&s, "Pad 1 (kick.wav) / Sound");
        assert_eq!((value(pad1, "volume"), value(pad1, "choke group")), ("50 %", "3"));
        assert_eq!(value(section(&s, "Pad 1 (kick.wav) / Amp envelope"), "decay"), "50 %");
        assert!(s.sections.iter().any(|x| x.group == "Pad 2"), "a pad without sample keeps its number");
        assert!(s.groups.iter().any(|g| g.title == "Pad 1"));
        std::fs::remove_file(p).unwrap();
    }
}
