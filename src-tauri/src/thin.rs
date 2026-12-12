//! Thin Out: derives a lighter multi-sample from an existing `.elmulti` without re-rendering.
//!
//! A reduction is described by a key step (semitones) and a velocity layer count, the same two
//! numbers that define the Generate detail levels, so the built-in ladder (XLite → XHigh) can be
//! applied straight to a heavy source.
//!
//! Key zones: for each ideal pitch `lowest + k × step` the nearest source key zone is kept
//! (tie → lower), so the result follows the requested step as closely as the source allows.
//! The kept zones keep their `pitch` and `key-center` untouched.
//!
//! Velocity layers: the source layers of a key zone are split into `layers` groups of (nearly)
//! equal size. Each group becomes one layer whose threshold is the threshold of the group's
//! first source layer, so the ranges still partition 0..1 exactly as before, and whose sample
//! slots are those of the group's middle source layer (even sizes → the upper one). Loop, trim
//! and round-robin slots travel with the layer verbatim.
//!
//! Output: `<parent>/<Name>/<Name>.elmulti` plus a copy of every sample the kept slots reference.
//! Samples named after the source multi-sample are renamed to the new prefix.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::elmulti::{self, ElMulti, KeyZone, VelocityLayer};
use crate::notes::note_name;
use crate::presets;
use crate::slice::sanitize_name;

/// One rung of the reduction ladder, taken from the built-in Generate presets.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ThinLevel {
    pub name: String,
    pub step: u8,
    pub layers: u8,
}

/// The detail ladder as reduction targets, lightest first.
pub fn levels() -> Vec<ThinLevel> {
    presets::builtin_presets()
        .into_iter()
        .map(|p| {
            let name = p.name.split(" (").next().unwrap_or(&p.name).to_string();
            ThinLevel { name, step: p.params.step, layers: p.params.layers }
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThinOptions {
    /// Target distance between key zones, in semitones (≥ 1).
    pub step: u8,
    /// Target number of velocity layers per key zone (≥ 1).
    pub layers: u8,
}

/// What the source multi-sample contains, measured on disk.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ThinSource {
    pub path: PathBuf,
    pub dir: PathBuf,
    pub name: String,
    pub key_zones: u32,
    /// Lowest and highest key zone pitch.
    pub low: u8,
    pub high: u8,
    /// Smallest distance between two consecutive key zones, in semitones (0 for one zone).
    pub step: u8,
    /// Largest layer count found in a key zone.
    pub layers: u8,
    /// Distinct sample files referenced.
    pub sample_count: u32,
    pub bytes: u64,
    /// Referenced files not found next to the `.elmulti`.
    pub missing: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ThinZone {
    pub pitch: u8,
    pub note_name: String,
    pub kept: bool,
    /// Per source layer, in ascending velocity: lower bound and whether it is kept.
    pub layers: Vec<ThinLayer>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ThinLayer {
    pub velocity: f64,
    pub kept: bool,
}

/// The result of applying `ThinOptions` to a source, before anything is written.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ThinPlan {
    pub options: ThinOptions,
    pub zones: Vec<ThinZone>,
    pub key_zones: u32,
    pub layers: u8,
    pub sample_count: u32,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ThinProgress {
    pub done: u64,
    pub total: u64,
    pub file: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ThinSummary {
    pub elmulti_path: PathBuf,
    pub dir: PathBuf,
    pub key_zones: u32,
    pub sample_count: u32,
    pub bytes: u64,
}

fn sample_size(dir: &Path, sample: &str) -> Option<u64> {
    std::fs::metadata(dir.join(sample)).ok().filter(|m| m.is_file()).map(|m| m.len())
}

/// Reads the `.elmulti` and measures its samples.
pub fn inspect(path: &Path) -> Result<(ElMulti, ThinSource), String> {
    let multi = elmulti::read(path)?;
    let dir = path.parent().ok_or("the .elmulti has no parent folder")?.to_path_buf();
    if multi.key_zones.is_empty() {
        return Err("the multi-sample has no key zone".into());
    }
    let pitches: Vec<u8> = multi.key_zones.iter().map(|z| z.pitch).collect();
    let step = pitches.windows(2).map(|w| w[1].saturating_sub(w[0])).filter(|&d| d > 0).min().unwrap_or(0);
    let layers = multi.key_zones.iter().map(|z| z.velocity_layers.len()).max().unwrap_or(0).min(255) as u8;
    let mut files: BTreeSet<&str> = BTreeSet::new();
    for z in &multi.key_zones {
        for l in &z.velocity_layers {
            for s in &l.sample_slots {
                files.insert(&s.sample);
            }
        }
    }
    let mut bytes = 0;
    let mut missing = Vec::new();
    for f in &files {
        match sample_size(&dir, f) {
            Some(n) => bytes += n,
            None => missing.push(f.to_string()),
        }
    }
    let source = ThinSource {
        path: path.to_path_buf(),
        dir,
        name: multi.name.clone(),
        key_zones: multi.key_zones.len() as u32,
        low: *pitches.iter().min().unwrap(),
        high: *pitches.iter().max().unwrap(),
        step,
        layers,
        sample_count: files.len() as u32,
        bytes,
        missing,
    };
    Ok((multi, source))
}

/// Indexes of the key zones kept for a target step: the zone nearest to each ideal pitch
/// `lowest + k × step` (tie → lower). `pitches` must be ascending.
pub fn pick_zones(pitches: &[u8], step: u8) -> Vec<usize> {
    let step = step.max(1) as i32;
    let mut kept = BTreeSet::new();
    if let (Some(&low), Some(&high)) = (pitches.first(), pitches.last()) {
        let mut ideal = low as i32;
        while ideal <= high as i32 {
            let nearest = pitches
                .iter()
                .enumerate()
                .min_by_key(|(_, &p)| ((p as i32 - ideal).abs(), p))
                .map(|(i, _)| i)
                .unwrap();
            kept.insert(nearest);
            ideal += step;
        }
    }
    kept.into_iter().collect()
}

/// For `l` source layers reduced to `m`: one `(threshold_index, sample_index)` per kept layer,
/// ascending. Groups of consecutive source layers of nearly equal size; the threshold comes from
/// the first layer of the group, the samples from its middle layer (even sizes → upper).
pub fn pick_layers(l: usize, m: usize) -> Vec<(usize, usize)> {
    if l == 0 {
        return Vec::new();
    }
    let m = m.clamp(1, l);
    (0..m)
        .map(|j| {
            let start = j * l / m;
            let end = (j + 1) * l / m;
            (start, start + (end - start) / 2)
        })
        .collect()
}

/// The groups are made in velocity order (a file may list its layers loudest first); the result is written
/// softest first.
fn reduce_zone(zone: &KeyZone, layers: u8) -> KeyZone {
    let sorted = zone.layers_by_velocity();
    let picks = pick_layers(sorted.len(), layers as usize);
    KeyZone {
        pitch: zone.pitch,
        key_center: zone.key_center,
        velocity_layers: picks
            .into_iter()
            .map(|(t, s)| VelocityLayer {
                velocity: sorted[t].velocity,
                strategy: sorted[s].strategy.clone(),
                sample_slots: sorted[s].sample_slots.clone(),
            })
            .collect(),
    }
}

/// The reduced mapping (same name, sample names untouched).
pub fn reduce(multi: &ElMulti, options: ThinOptions) -> ElMulti {
    let pitches: Vec<u8> = multi.key_zones.iter().map(|z| z.pitch).collect();
    let kept = pick_zones(&pitches, options.step);
    ElMulti {
        version: multi.version,
        name: multi.name.clone(),
        key_zones: kept.into_iter().map(|i| reduce_zone(&multi.key_zones[i], options.layers)).collect(),
    }
}

fn distinct_samples(multi: &ElMulti) -> BTreeSet<String> {
    multi
        .key_zones
        .iter()
        .flat_map(|z| z.velocity_layers.iter())
        .flat_map(|l| l.sample_slots.iter())
        .map(|s| s.sample.clone())
        .collect()
}

/// Applies the options and reports what would be kept, with sizes measured on disk.
pub fn plan(multi: &ElMulti, dir: &Path, options: ThinOptions) -> ThinPlan {
    let pitches: Vec<u8> = multi.key_zones.iter().map(|z| z.pitch).collect();
    let kept_zones: BTreeSet<usize> = pick_zones(&pitches, options.step).into_iter().collect();
    let zones = multi
        .key_zones
        .iter()
        .enumerate()
        .map(|(i, z)| {
            let kept = kept_zones.contains(&i);
            let picks: BTreeSet<usize> = pick_layers(z.velocity_layers.len(), options.layers as usize).into_iter().map(|(_, s)| s).collect();
            ThinZone {
                pitch: z.pitch,
                note_name: note_name(z.pitch),
                kept,
                layers: z
                    .layers_by_velocity()
                    .into_iter()
                    .enumerate()
                    .map(|(li, l)| ThinLayer { velocity: l.velocity, kept: kept && picks.contains(&li) })
                    .collect(),
            }
        })
        .collect();
    let reduced = reduce(multi, options);
    let files = distinct_samples(&reduced);
    let bytes = files.iter().filter_map(|f| sample_size(dir, f)).sum();
    ThinPlan {
        options,
        zones,
        key_zones: reduced.key_zones.len() as u32,
        layers: reduced.key_zones.iter().map(|z| z.velocity_layers.len()).max().unwrap_or(0) as u8,
        sample_count: files.len() as u32,
        bytes,
    }
}

/// Sample file name in the output: the source prefix `<old>_` becomes `<new>_` when present.
fn renamed(sample: &str, old_prefix: &str, new_prefix: &str) -> String {
    if old_prefix != new_prefix && !old_prefix.is_empty() {
        if let Some(rest) = sample.strip_prefix(&format!("{old_prefix}_")) {
            return format!("{new_prefix}_{rest}");
        }
    }
    sample.to_string()
}

/// Writes the reduced multi-sample as `<parent>/<name>/<name>.elmulti` with its samples copied.
/// Refuses an existing destination folder or a destination inside the source folder.
pub fn run(
    source_path: &Path,
    options: ThinOptions,
    parent: &Path,
    name: &str,
    mut on_progress: impl FnMut(&ThinProgress),
) -> Result<ThinSummary, String> {
    let (multi, source) = inspect(source_path)?;
    let name = sanitize_name(name);
    let dest = parent.join(&name);
    if dest.exists() {
        return Err(format!("{} already exists", dest.display()));
    }
    if dest.starts_with(&source.dir) {
        return Err("the destination cannot be inside the source multi-sample folder".into());
    }
    let mut reduced = reduce(&multi, options);
    reduced.name = name.clone();
    let old_prefix = sanitize_name(&multi.name);
    let mut renames: BTreeMap<String, String> = BTreeMap::new();
    for z in &mut reduced.key_zones {
        for l in &mut z.velocity_layers {
            for s in &mut l.sample_slots {
                let new = renamed(&s.sample, &old_prefix, &name);
                renames.insert(s.sample.clone(), new.clone());
                s.sample = new;
            }
        }
    }
    if let Some(missing) = renames.keys().find(|f| sample_size(&source.dir, f).is_none()) {
        return Err(format!("sample missing from the source: {missing}"));
    }
    let total = renames.len() as u64;
    std::fs::create_dir_all(&dest).map_err(|e| format!("cannot create {}: {e}", dest.display()))?;
    let mut bytes = 0;
    for (done, (from, to)) in renames.iter().enumerate() {
        on_progress(&ThinProgress { done: done as u64, total, file: from.clone() });
        let src = source.dir.join(from);
        let dst = dest.join(to);
        let part = dest.join(format!("{to}.tontools-part"));
        bytes += std::fs::copy(&src, &part).map_err(|e| format!("cannot copy {}: {e}", src.display()))?;
        std::fs::rename(&part, &dst).map_err(|e| format!("cannot rename {}: {e}", part.display()))?;
    }
    on_progress(&ThinProgress { done: total, total, file: String::new() });
    let elmulti_path = dest.join(format!("{name}.elmulti"));
    elmulti::write(&reduced, &elmulti_path)?;
    Ok(ThinSummary {
        elmulti_path,
        dir: dest,
        key_zones: reduced.key_zones.len() as u32,
        sample_count: total as u32,
        bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::elmulti::SampleSlot;

    #[test]
    fn levels_follow_the_builtin_ladder() {
        let l = levels();
        assert_eq!(l[0], ThinLevel { name: "XLite".into(), step: 12, layers: 2 });
        assert_eq!(l.last().unwrap().name, "XHigh");
        assert!(l.windows(2).all(|w| w[0].step >= w[1].step && w[0].layers <= w[1].layers));
    }

    #[test]
    fn zones_follow_the_nearest_ideal_pitch() {
        let pitches: Vec<u8> = (21..=107).step_by(2).collect();
        let every = pick_zones(&pitches, 2);
        assert_eq!(every.len(), pitches.len());
        let kept: Vec<u8> = pick_zones(&pitches, 12).into_iter().map(|i| pitches[i]).collect();
        assert_eq!(kept, vec![21, 33, 45, 57, 69, 81, 93, 105]);
        // Step 3 on a step-2 source: ties go to the lower zone, the average spacing stays 3.
        let kept: Vec<u8> = pick_zones(&pitches, 3).into_iter().map(|i| pitches[i]).collect();
        assert_eq!(&kept[..5], &[21, 23, 27, 29, 33]);
        assert_eq!(pick_zones(&[60], 7), vec![0]);
        assert!(pick_zones(&[], 3).is_empty());
    }

    #[test]
    fn layers_are_grouped_evenly_with_the_middle_sample() {
        assert_eq!(pick_layers(20, 4), vec![(0, 2), (5, 7), (10, 12), (15, 17)]);
        assert_eq!(pick_layers(3, 2), vec![(0, 0), (1, 2)]);
        assert_eq!(pick_layers(4, 2), vec![(0, 1), (2, 3)]);
        assert_eq!(pick_layers(5, 5), (0..5).map(|i| (i, i)).collect::<Vec<_>>());
        assert_eq!(pick_layers(5, 9), (0..5).map(|i| (i, i)).collect::<Vec<_>>());
        assert_eq!(pick_layers(6, 1), vec![(0, 3)]);
        assert!(pick_layers(0, 3).is_empty());
    }

    fn synthetic(name: &str, pitches: &[u8], velocities: &[u8]) -> ElMulti {
        let thresholds = elmulti::velocity_thresholds(velocities);
        let mut m = ElMulti::new(name);
        for &p in pitches {
            m.key_zones.push(KeyZone {
                pitch: p,
                key_center: p as f64,
                velocity_layers: velocities
                    .iter()
                    .zip(&thresholds)
                    .map(|(&v, &t)| VelocityLayer {
                        velocity: t,
                        strategy: "Forward".into(),
                        sample_slots: vec![SampleSlot::new(format!("{name}_{}_v{v:03}.wav", note_name(p)))],
                    })
                    .collect(),
            });
        }
        m
    }

    #[test]
    fn reduce_keeps_thresholds_partitioning_and_middle_samples() {
        let m = synthetic("Big", &[60, 62, 64, 66], &[20, 40, 60, 80, 100, 127]);
        let r = reduce(&m, ThinOptions { step: 4, layers: 3 });
        assert_eq!(r.key_zones.iter().map(|z| z.pitch).collect::<Vec<_>>(), vec![60, 64]);
        let layers = &r.key_zones[0].velocity_layers;
        assert_eq!(layers.len(), 3);
        assert_eq!(layers[0].velocity, 0.0);
        assert_eq!(layers[1].velocity, m.key_zones[0].velocity_layers[2].velocity);
        assert_eq!(layers[2].velocity, m.key_zones[0].velocity_layers[4].velocity);
        let samples: Vec<&str> = layers.iter().map(|l| l.sample_slots[0].sample.as_str()).collect();
        assert_eq!(samples, vec!["Big_C4_v040.wav", "Big_C4_v080.wav", "Big_C4_v127.wav"]);

        // The same zones listed loudest first, as some files on the card are: the same result.
        let mut desc = m.clone();
        for z in &mut desc.key_zones {
            z.velocity_layers.reverse();
        }
        assert_eq!(reduce(&desc, ThinOptions { step: 4, layers: 3 }), r);
        let p = plan(&desc, Path::new("/nonexistent"), ThinOptions { step: 4, layers: 3 });
        assert_eq!(p.zones[0].layers.iter().map(|l| l.kept).collect::<Vec<_>>(), vec![false, true, false, true, false, true]);
        assert!(p.zones[0].layers.windows(2).all(|w| w[0].velocity < w[1].velocity), "softest first");
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tontools-thin-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn end_to_end_copies_only_kept_samples_and_renames_them() {
        let root = tmp("e2e");
        let src_dir = root.join("Big");
        std::fs::create_dir_all(&src_dir).unwrap();
        let m = synthetic("Big", &[48, 50, 52, 54, 56, 58, 60], &[30, 60, 90, 127]);
        for f in distinct_samples(&m) {
            std::fs::write(src_dir.join(&f), vec![0u8; 1000]).unwrap();
        }
        let src = src_dir.join("Big.elmulti");
        elmulti::write(&m, &src).unwrap();

        let (_, source) = inspect(&src).unwrap();
        assert_eq!((source.key_zones, source.low, source.high, source.step, source.layers), (7, 48, 60, 2, 4));
        assert_eq!((source.sample_count, source.bytes), (28, 28_000));
        assert!(source.missing.is_empty());

        let options = ThinOptions { step: 6, layers: 2 };
        let p = plan(&m, &src_dir, options);
        assert_eq!((p.key_zones, p.layers, p.sample_count, p.bytes), (3, 2, 6, 6_000));
        assert_eq!(p.zones.iter().filter(|z| z.kept).map(|z| z.pitch).collect::<Vec<_>>(), vec![48, 54, 60]);
        assert_eq!(p.zones[0].layers.iter().map(|l| l.kept).collect::<Vec<_>>(), vec![false, true, false, true]);
        assert!(p.zones[1].layers.iter().all(|l| !l.kept));

        let mut seen = 0;
        let s = run(&src, options, &root, "Big Lite", |_| seen += 1).unwrap();
        assert_eq!(seen, 7);
        assert_eq!(s.dir, root.join("Big Lite"));
        assert_eq!((s.key_zones, s.sample_count, s.bytes), (3, 6, 6_000));
        let out = elmulti::read(&s.elmulti_path).unwrap();
        assert_eq!(out.name, "Big Lite");
        assert_eq!(out.key_zones[0].velocity_layers[0].sample_slots[0].sample, "Big Lite_C3_v060.wav");
        let mut files: Vec<String> = std::fs::read_dir(&s.dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        files.sort();
        assert_eq!(files.len(), 7);
        assert!(files.iter().all(|f| f.starts_with("Big Lite")));
        assert!(!files.iter().any(|f| f.ends_with(".tontools-part")));

        assert!(run(&src, options, &root, "Big Lite", |_| {}).unwrap_err().contains("already exists"));
        assert!(run(&src, options, &src_dir, "Inner", |_| {}).unwrap_err().contains("inside"));
        std::fs::remove_file(src_dir.join("Big_C3_v060.wav")).unwrap();
        assert!(run(&src, options, &root, "Other", |_| {}).unwrap_err().contains("missing"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
