//! Validate the shipped theme and its Rust consumers without running an app or touching user data.
use anyhow::{Context, Result, ensure};
use regex::Regex;
use serde_json::{Map, Value};
use std::{collections::BTreeSet, fs, path::Path};

pub(crate) fn check() -> Result<()> {
    let root = Path::new("crates/hongguo-nsh");
    let document: Value = serde_json::from_str(&fs::read_to_string(root.join("theme.json"))?)?;
    let light = document["cssVars"]["light"]
        .as_object()
        .context("Missing light theme")?;
    let dark = document["cssVars"]["dark"]
        .as_object()
        .context("Missing dark theme")?;
    let keys = |theme: &Map<String, Value>| {
        theme
            .keys()
            .filter(|key| key.as_str() != "radius")
            .cloned()
            .collect::<BTreeSet<_>>()
    };
    ensure!(keys(light) == keys(dark), "Light/dark color roles differ");
    for (name, theme) in [("light", light), ("dark", dark)] {
        for role in theme.keys() {
            ensure!(
                !["video-picker", "sidebar", "brand-action", "native-range"]
                    .iter()
                    .any(|prefix| role.starts_with(prefix))
                    && !["field", "video-sheet", "video-series-bar", "video-heat"]
                        .contains(&role.as_str()),
                "{name}: redundant feature palette {role}; use canonical theme roles"
            );
        }
        for (foreground, background, minimum) in [
            ("foreground", "background", 4.5),
            ("card-foreground", "card", 4.5),
            ("popover-foreground", "popover", 4.5),
            ("secondary-foreground", "secondary", 4.5),
            ("accent-foreground", "accent", 4.5),
            ("primary-foreground", "primary", 4.5),
            ("selection-foreground", "selection", 4.5),
            ("muted-foreground", "background", 4.5),
            ("muted-foreground", "popover", 4.5),
            ("muted-foreground", "muted", 4.5),
            ("destructive-foreground", "destructive", 4.5),
            ("destructive-foreground", "destructive-hover", 4.5),
            ("destructive-foreground", "destructive-active", 4.5),
            ("ring", "background", 3.0),
            ("ring", "card", 3.0),
            ("ring", "popover", 3.0),
        ] {
            let a = luminance(theme, foreground)?;
            let b = luminance(theme, background)?;
            let contrast = (a.max(b) + 0.05) / (a.min(b) + 0.05);
            ensure!(
                contrast >= minimum,
                "{name}: {foreground}/{background} contrast {contrast:.2}:1 is below {minimum}:1"
            );
        }
    }
    let references = Regex::new(r#"\.color\(\s*"([a-z-]+)""#)?;
    check_consumers(&root.join("src"), light, &references)?;
    println!("Theme roles, paired contrast and Rust color references verified (light + dark)");
    Ok(())
}

fn check_consumers(path: &Path, roles: &Map<String, Value>, references: &Regex) -> Result<()> {
    for entry in fs::read_dir(path)? {
        let path = entry?.path();
        if path.is_dir() {
            check_consumers(&path, roles, references)?;
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            let source = fs::read_to_string(&path)?;
            for capture in references.captures_iter(&source) {
                let role = &capture[1];
                ensure!(
                    roles.contains_key(role),
                    "{}: unknown theme role {role}",
                    path.display()
                );
                ensure!(
                    !role.starts_with("selection") || path.ends_with("ui/palette.rs"),
                    "{}: selection must consume ui::palette's paired state",
                    path.display()
                );
            }
        }
    }
    Ok(())
}

fn luminance(theme: &Map<String, Value>, role: &str) -> Result<f64> {
    let hex = theme
        .get(role)
        .and_then(Value::as_str)
        .context(format!("Missing role {role}"))?;
    ensure!(
        hex.starts_with('#') && hex.len() == 7,
        "{role}: contrast roles require opaque #RRGGBB"
    );
    let rgb = u32::from_str_radix(&hex[1..], 16)?;
    let linear = |shift: u32| {
        let channel = f64::from((rgb >> shift) & 255_u32) / 255.0;
        if channel <= 0.04045 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    };
    Ok(0.2126 * linear(16) + 0.7152 * linear(8) + 0.0722 * linear(0))
}
