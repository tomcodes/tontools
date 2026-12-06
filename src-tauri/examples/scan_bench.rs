use std::path::Path;
use std::time::Instant;
use tontools_lib::*;

fn t<T>(label: &str, f: impl FnOnce() -> T) -> T {
    let s = Instant::now();
    let r = f();
    println!("{:<40} {:>8.1} ms", label, s.elapsed().as_secs_f64() * 1000.0);
    r
}

fn main() {
    let card = std::env::args().nth(1).expect("card");
    let card = Path::new(&card);
    if std::env::var("PROJ").is_ok() { projects(card); return; }
    if let Ok(f) = std::env::var("SAVED") {
        let index = file_index::build(card, |_| {}).unwrap();
        let _ = std::fs::remove_file(&f);
        let c1 = read_cache::ReadCache::default();
        c1.use_file(f.clone().into());
        t("check, first launch", || health::check_in(&index, &c1, |_| {}).map(|_| ()).ok());
        t("save", || c1.save());
        println!("  file {} KB", std::fs::metadata(&f).unwrap().len() / 1024);
        let c2 = read_cache::ReadCache::default();
        t("load at next launch", || c2.use_file(f.clone().into()));
        t("check, next launch", || health::check_in(&index, &c2, |_| {}).map(|_| ()).ok());
        return;
    }
    let index = t("file_index::build (one walk)", || file_index::build(card, |_| {}).unwrap());
    println!("  {} entries", index.entries.len());
    t("Samples list_in", || library::list_in(&index).len());
    t("Storage report", || storage::report(&index).file_count);
    t("Kit pool_in", || kit::pool_in(&index, true, true).len());
    t("Clean Up find_junk_in", || health::find_junk_in(&index).len());
    let cache = read_cache::ReadCache::default();
    t("Health check_in (cache empty)", || health::check_in(&index, &cache, |_| {}).map(|_| ()).ok());
    t("Health check_in (cache full)", || health::check_in(&index, &cache, |_| {}).map(|_| ()).ok());
    t("Samples usage_in", || library::usage_in(&index, &cache).map(|_| ()).ok());
    t("Convert plan_in", || convert::plan_in(&index, &cache).map(|_| ()).ok());
    t("Relink plan_in", || relink::plan_in(&index, &cache).map(|_| ()).ok());
    t("Relink same-name map", || index.by_name(&["User", "Elektron"], &["wav","aif","aiff","flac"]).len());
}

#[allow(dead_code)]
fn projects(card: &Path) {
    for p in project::list_projects(card).unwrap() {
        let s = Instant::now();
        let db = sst::open(&p).unwrap();
        let a = s.elapsed().as_secs_f64() * 1000.0;
        let s = Instant::now();
        let _ = project::inspect(&p);
        let b = s.elapsed().as_secs_f64() * 1000.0;
        let files = std::fs::read_dir(&p).unwrap().count();
        println!("{:<30} sst::open {:>6.1} ms  inspect {:>6.1} ms  entries {} files {}", p.file_name().unwrap().to_string_lossy(), a, b, db.entries.len(), files);
    }
    let s = Instant::now();
    let _ = project::active_project_name(card);
    println!("active_project_name {:>6.1} ms", s.elapsed().as_secs_f64() * 1000.0);
}
