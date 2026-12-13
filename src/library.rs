use image::{Rgba, RgbaImage, imageops::FilterType};
use lofty::{
    file::{AudioFile, TaggedFileExt},
    tag::Accessor,
};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    Radio,
    Dj,
    #[default]
    Player,
}
impl Mode {
    pub fn parse(s: &str) -> Self {
        match s
            .trim()
            .trim_start_matches('\u{feff}')
            .to_ascii_lowercase()
            .as_str()
        {
            "radio" => Self::Radio,
            "dj" => Self::Dj,
            _ => Self::Player,
        }
    }
    pub fn next(self) -> Self {
        match self {
            Self::Radio => Self::Dj,
            Self::Dj => Self::Player,
            Self::Player => Self::Radio,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Radio => "Radio",
            Self::Dj => "DJ",
            Self::Player => "Player",
        }
    }
    pub fn skip(self, index: usize, len: usize, back: bool) -> Option<usize> {
        if self != Self::Player || len == 0 {
            return None;
        }
        Some((index + if back { len - 1 } else { 1 }) % len)
    }
    pub fn announce(self, pos: Duration, duration: Duration, cue: Duration) -> bool {
        self == Self::Dj
            && pos >= duration * 2 / 3
            && pos < duration
            && !cue.is_zero()
            && duration - pos >= cue
            && duration - pos <= cue + Duration::from_secs(1)
    }
}

pub struct Station {
    pub name: String,
    pub path: PathBuf,
    pub icon: Vec<u8>,
}
#[derive(Debug, Clone)]
pub struct Track {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub duration: Duration,
}
#[derive(Default)]
pub struct List {
    pub tracks: Vec<Track>,
    pub voices: Vec<Track>,
}

fn files(dir: &Path, folders: bool) -> Vec<PathBuf> {
    let mut paths: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            e.file_type()
                .is_ok_and(|t| if folders { t.is_dir() } else { t.is_file() })
        })
        .map(|e| e.path())
        .collect();
    paths.sort_by_cached_key(|p| p.to_string_lossy().to_lowercase());
    paths
}

fn icon(dir: &Path, index: usize, custom: Option<PathBuf>) -> Vec<u8> {
    for path in custom
        .into_iter()
        .chain(["icon.png", "icon.jpg", "icon.jpeg"].map(|file| dir.join(file)))
    {
        if !path.is_file() {
            continue;
        }
        if let Ok(img) = image::open(&path) {
            return img
                .resize_to_fill(128, 128, FilterType::Lanczos3)
                .into_rgba8()
                .into_raw();
        }
        tracing::warn!("Invalid icon {:?}", path);
    }
    let accent = [
        [64, 238, 201],
        [252, 111, 126],
        [255, 197, 72],
        [160, 142, 255],
    ][index % 4];
    RgbaImage::from_fn(128, 128, |x, y| {
        let dx = x as i32 - 64;
        let dy = y as i32 - 64;
        let r = dx * dx + dy * dy;
        let bar = (dx.abs() + 4) / 11;
        let peak = [29, 18, 35, 23, 11][bar.min(4) as usize];
        if r > 3900 {
            Rgba([0; 4])
        } else if r > 3300 || (dx.abs() < 47 && (dx.abs() + 3) % 11 <= 6 && dy.abs() < peak) {
            Rgba([accent[0], accent[1], accent[2], 255])
        } else {
            Rgba([21, 19, 41, 255])
        }
    })
    .into_raw()
}

fn label(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .map(|c| if c == '~' { '-' } else { c })
        .take(100)
        .collect::<String>()
        .trim()
        .to_owned()
}

pub fn discover(dir: &Path) -> Vec<Station> {
    let mut entries = crate::config::load(dir.parent().unwrap_or(dir));
    for path in files(dir, true) {
        let key = path.file_name().unwrap().to_string_lossy().to_string();
        entries
            .entry(key.to_lowercase())
            .or_insert_with(|| crate::config::Settings {
                key,
                ..Default::default()
            });
    }
    entries
        .into_values()
        .take(32)
        .enumerate()
        .map(|(i, entry)| {
            let path = dir.join(&entry.key);
            let mut name = label(&entry.name);
            if name.is_empty() {
                name = label(&entry.key);
            }
            let icon = icon(&path, i, entry.icon);
            Station { name, path, icon }
        })
        .collect()
}

fn audio_files(dir: &Path, paths: &mut Vec<PathBuf>, depth: u8) {
    paths.extend(files(dir, false).into_iter().filter(|p| {
        p.extension().and_then(|e| e.to_str()).is_some_and(|s| {
            matches!(
                s.to_ascii_lowercase().as_str(),
                "mp3" | "flac" | "wav" | "ogg" | "m4a" | "aac"
            )
        })
    }));
    if depth < 12 {
        for sub in files(dir, true) {
            audio_files(&sub, paths, depth + 1);
        }
    }
}

fn describe(path: PathBuf) -> Track {
    let stem = path.file_stem().unwrap().to_string_lossy();
    let (a, t) = stem.split_once(" - ").unwrap_or(("", &stem));
    let mut title = label(t);
    let mut artist = label(a);
    let mut duration = Duration::ZERO;
    if let Ok(media) = lofty::read_from_path(&path) {
        duration = media.properties().duration();
        if let Some(tag) = media.primary_tag().or_else(|| media.first_tag()) {
            if let Some(value) = tag.title().filter(|s| !s.trim().is_empty()) {
                title = label(&value);
            }
            if let Some(value) = tag.artist().filter(|s| !s.trim().is_empty()) {
                artist = label(&value);
            }
        }
    }
    Track {
        path,
        title,
        artist,
        duration,
    }
}

pub fn scan(station: &Station) -> List {
    let mut paths = Vec::new();
    let root = station.path.parent().and_then(Path::parent);
    let source = root.and_then(|dir| {
        crate::config::load(dir)
            .remove(&station.path.file_name()?.to_string_lossy().to_lowercase())?
            .source
    });
    if let Some(dir) = source {
        if !dir.is_dir() {
            tracing::warn!("{}: invalid source {:?}", station.name, dir);
        }
        audio_files(&dir, &mut paths, 0);
    } else {
        audio_files(&station.path, &mut paths, 0);
        if let Ok(source) = fs::read_to_string(station.path.join("source.txt")) {
            let external = Path::new(
                source
                    .trim()
                    .trim_start_matches('\u{feff}')
                    .trim_matches('"'),
            );
            if external.is_absolute() && external.is_dir() {
                audio_files(external, &mut paths, 0);
                let mut seen = std::collections::HashSet::new();
                paths.retain(|p| seen.insert(p.clone()));
            } else {
                tracing::warn!("{}: invalid source.txt", station.name);
            }
        }
    }
    let mut voice_paths = Vec::new();
    if let Some(root) = root {
        audio_files(&root.join("GameDJ"), &mut voice_paths, 0);
    }
    let mut voices: Vec<_> = voice_paths
        .into_iter()
        .map(describe)
        .filter(|v| !v.duration.is_zero())
        .collect();
    voices.sort_by_key(|v| v.duration);
    let tracks = paths.into_iter().map(describe).collect::<Vec<_>>();
    tracing::info!(
        "{}: {} tracks, {} game DJ clips",
        station.name,
        tracks.len(),
        voices.len()
    );
    List { tracks, voices }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn modes_cycle_and_only_player_wraps() {
        assert_eq!(Mode::Player.next().next().next(), Mode::Player);
        for mode in [Mode::Player, Mode::Radio, Mode::Dj] {
            assert_eq!(Mode::parse(mode.label()), mode);
            assert_eq!(mode.skip(0, 0, false), None);
            assert_eq!(mode.skip(0, 4, true), (mode == Mode::Player).then_some(3));
            assert_eq!(mode.skip(3, 4, false), (mode == Mode::Player).then_some(0));
        }
    }
    #[test]
    fn cue_in_final_seconds() {
        let s = Duration::from_secs;
        for (now, total, expected) in [
            (0, 0, false),
            (10, 15, false),
            (5, 15, false),
            (171, 180, false),
            (172, 180, true),
            (180, 180, false),
        ] {
            assert_eq!(Mode::Dj.announce(s(now), s(total), s(7)), expected);
            assert!(!Mode::Radio.announce(s(now), s(total), s(7)));
            assert!(!Mode::Player.announce(s(now), s(total), s(7)));
        }
    }
    #[test]
    fn station_scan() {
        let dir = std::env::temp_dir().join(format!("AirwaveVI-{}", std::process::id()));
        let path = dir.join("Stations/Волна");
        fs::create_dir_all(dir.join("GameDJ")).unwrap();
        fs::create_dir_all(path.join("Album")).unwrap();
        let mut wav = b"RIFF".to_vec();
        wav.extend(32036u32.to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16u32.to_le_bytes());
        wav.extend([1, 0, 1, 0]);
        wav.extend(8000u32.to_le_bytes());
        wav.extend(16000u32.to_le_bytes());
        wav.extend([2, 0, 16, 0]);
        wav.extend(b"data");
        wav.extend(32000u32.to_le_bytes());
        wav.resize(32044, 0);
        let wav = wav.as_slice();
        fs::write(dir.join("GameDJ/test.WAV"), wav).unwrap();
        fs::write(path.join("Album/Автор - Песня.wav"), wav).unwrap();
        fs::write(path.join("notes.txt"), "Test").unwrap();
        let stations = discover(&dir.join("Stations"));
        assert_eq!(stations.len(), 1);
        assert_eq!(stations[0].name, "Волна");
        let list = scan(&stations[0]);
        assert_eq!(list.tracks.len(), 1);
        assert_eq!(list.voices.len(), 1);
        assert_eq!(list.tracks[0].artist, "Автор");
        let external = dir.join("External");
        fs::create_dir(&external).unwrap();
        fs::write(external.join("track.wav"), wav).unwrap();
        fs::write(path.join("source.txt"), external.to_str().unwrap()).unwrap();
        assert_eq!(scan(&stations[0]).tracks.len(), 2);
        assert_eq!(list.tracks[0].title, "Песня");
        assert!(list.tracks[0].duration.as_secs() > 1);
        let img = RgbaImage::from_pixel(8, 8, Rgba([80, 100, 150, 255]));
        img.save(dir.join("мой логотип.png")).unwrap();
        let config = dir.join("config.ini");
        fs::write(&config,"\u{feff};test\r\n[Волна]\r\nName = Моя волна\nicon = \"мой логотип.png\"\nsource = External\n[Другой канал]\nsource=Нет\n[../Invalid]\nname=bad").unwrap();
        let stations = discover(&dir.join("Stations"));
        assert_eq!(stations.len(), 2);
        assert_eq!(stations[0].name, "Моя волна");
        assert_eq!(&stations[0].icon[..4], &[80, 100, 150, 255]);
        let redirected = scan(&stations[0]);
        assert_eq!(redirected.tracks.len(), 1);
        assert_eq!(redirected.tracks[0].path, external.join("track.wav"));
        assert!(scan(&stations[1]).tracks.is_empty());
        fs::write(config, format!("[волна]\nSOURCE=\"{}\"", path.display())).unwrap();
        assert_eq!(scan(&stations[0]).tracks[0].artist, "Автор");
        fs::remove_dir_all(dir).unwrap();
    }
}
