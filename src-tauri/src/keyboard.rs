//! The computer keyboard's layout as the desktop configures it, so the Samples keyboard can print
//! the right letters before the user pressed any key.
//!
//! A web view cannot ask for it (only Chromium has `navigator.keyboard.getLayoutMap()`, which covers
//! Windows), and under Wayland no application can query the active layout: only the desktop knows
//! it. So this reads the desktop's own settings, first layout of the list: KDE's `kxkbrc`
//! (`[Layout] LayoutList=fr,us`, `VariantList=,`, ignored when `Use=false`), then GNOME's
//! `org.gnome.desktop.input-sources sources` (`[('xkb', 'fr+oss')]`). Elsewhere, `None`.
//!
//! The result is an XKB layout name with its variant, `fr` or `fr(oss)`; the front maps it to key
//! labels and treats layouts it does not know as unknown.

/// The first layout of KDE's `kxkbrc`, `None` when KDE does not manage the layouts.
pub fn parse_kxkbrc(text: &str) -> Option<String> {
    let mut in_layout = false;
    let (mut layouts, mut variants, mut used) = (None, None, true);
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_layout = line == "[Layout]";
            continue;
        }
        if !in_layout {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            match key.trim() {
                "LayoutList" => layouts = Some(value.trim().to_owned()),
                "VariantList" => variants = Some(value.trim().to_owned()),
                "Use" => used = value.trim() != "false",
                _ => {}
            }
        }
    }
    if !used {
        return None;
    }
    let layout = layouts?.split(',').next()?.trim().to_owned();
    if layout.is_empty() {
        return None;
    }
    let variant = variants.as_deref().and_then(|v| v.split(',').next()).map(str::trim).unwrap_or("");
    Some(with_variant(&layout, variant))
}

/// The first XKB source of GNOME's `sources` setting, as `gsettings get` prints it.
pub fn parse_gsettings(text: &str) -> Option<String> {
    // [('xkb', 'fr+oss'), ('xkb', 'us')]
    let rest = &text[text.find("('xkb', '")? + "('xkb', '".len()..];
    let source = &rest[..rest.find('\'')?];
    let (layout, variant) = source.split_once('+').unwrap_or((source, ""));
    (!layout.is_empty()).then(|| with_variant(layout, variant))
}

fn with_variant(layout: &str, variant: &str) -> String {
    if variant.is_empty() { layout.to_owned() } else { format!("{layout}({variant})") }
}

#[cfg(target_os = "linux")]
pub fn system_layout() -> Option<String> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")))?;
    if let Some(layout) = std::fs::read_to_string(config.join("kxkbrc")).ok().as_deref().and_then(parse_kxkbrc) {
        return Some(layout);
    }
    let out = std::process::Command::new("gsettings").args(["get", "org.gnome.desktop.input-sources", "sources"]).output().ok()?;
    out.status.success().then(|| parse_gsettings(&String::from_utf8_lossy(&out.stdout))).flatten()
}

#[cfg(not(target_os = "linux"))]
pub fn system_layout() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_first_kde_layout() {
        assert_eq!(parse_kxkbrc("[Layout]\nLayoutList=fr\n").as_deref(), Some("fr"));
        assert_eq!(parse_kxkbrc("[Other]\nLayoutList=us\n\n[Layout]\nDisplayNames=,\nLayoutList=de,us\nVariantList=nodeadkeys,\nUse=true\n").as_deref(), Some("de(nodeadkeys)"));
        assert_eq!(parse_kxkbrc("[Layout]\nLayoutList=fr\nUse=false\n"), None, "KDE does not manage the layouts");
        assert_eq!(parse_kxkbrc("[Layout]\nLayoutList=\n"), None);
        assert_eq!(parse_kxkbrc("[Other]\nLayoutList=fr\n"), None, "only the Layout section");
    }

    #[test]
    fn reads_the_first_gnome_source() {
        assert_eq!(parse_gsettings("[('xkb', 'fr+oss'), ('xkb', 'us')]\n").as_deref(), Some("fr(oss)"));
        assert_eq!(parse_gsettings("[('ibus', 'anthy'), ('xkb', 'de')]").as_deref(), Some("de"));
        assert_eq!(parse_gsettings("@a(ss) []\n"), None);
    }
}
