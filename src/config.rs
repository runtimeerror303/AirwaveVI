use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Default)]
pub struct Settings {
    pub key: String,
    pub name: String,
    pub icon: Option<PathBuf>,
    pub source: Option<PathBuf>,
}

pub fn load(root: &Path) -> BTreeMap<String, Settings> {
    let file = root.join("config.ini");
    let mut entries = BTreeMap::new();
    let Ok(data) = fs::read_to_string(&file) else {
        if file.exists() {
            tracing::warn!("Cannot read {:?} as UTF-8", file)
        }
        return entries;
    };
    let mut section: Option<&mut Settings> = None;
    for (i, line) in data.trim_start_matches('\u{feff}').lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with([';', '#']) {
            continue;
        }
        if line.starts_with('[') {
            section = None;
            if let Some(key) = line
                .strip_prefix('[')
                .and_then(|s| s.strip_suffix(']'))
                .map(str::trim)
                && !key.is_empty()
                && !key.contains(['/', '\\', ':'])
                && !key.ends_with('.')
            {
                section = Some(
                    entries
                        .entry(key.to_lowercase())
                        .or_insert_with(|| Settings {
                            key: key.into(),
                            ..Default::default()
                        }),
                );
                continue;
            }
        } else if let Some(ref mut station) = section
            && let Some((key, value)) = line.split_once('=')
        {
            let value = value.trim().trim_matches('"');
            let path = || (!value.is_empty()).then(|| root.join(value));
            match key.trim().to_ascii_lowercase().as_str() {
                "name" => {
                    station.name = value.into();
                    continue;
                }
                "icon" => {
                    station.icon = path();
                    continue;
                }
                "source" => {
                    station.source = path();
                    continue;
                }
                _ => {}
            }
        }
        tracing::warn!("config.ini line {} ignored", i + 1);
    }
    entries
}
