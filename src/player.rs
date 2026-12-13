use crate::{
    library::{self, List, Mode, Track},
    mixer, receiver, stations, text_names,
};
use rodio::{Decoder, Source, source::UniformSourceIterator};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
    time::Duration,
};
use windows_sys::Win32::{
    System::Threading::GetCurrentProcessId,
    UI::{
        Input::KeyboardAndMouse::GetAsyncKeyState,
        WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
    },
};

fn foreground() -> bool {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), &mut pid);
        pid == GetCurrentProcessId()
    }
}
#[derive(Default)]
struct Keys([bool; 4]);
impl Keys {
    fn pressed(&mut self) -> [bool; 4] {
        let focused = foreground();
        let now =
            [0x21, 0x22, 0x24, 0x23].map(|key| focused && unsafe { GetAsyncKeyState(key) } < 0);
        let fresh = std::array::from_fn(|i| now[i] && !self.0[i]);
        self.0 = now;
        fresh
    }
}

fn decode(path: &Path) -> Option<Decoder<std::io::BufReader<File>>> {
    let mut decoder = Decoder::try_from(File::open(path).ok()?).ok()?;
    // Reject empty streams before giving them a place in the rotation.
    for _ in 0..decoder.channels() {
        decoder.next()?;
    }
    Some(decoder)
}

fn show(track: &Track, mode: Mode) {
    let label = if track.artist.is_empty() {
        mode.label().to_string()
    } else {
        format!("{} · {}", track.artist, mode.label())
    };
    text_names::publish(&track.title, &label);
    tracing::info!("{} / {}", label, track.title);
}

type Audio = UniformSourceIterator<Decoder<std::io::BufReader<File>>>;
fn stereo(d: Decoder<std::io::BufReader<File>>) -> Audio {
    UniformSourceIterator::new(d, 2, 48000)
}
#[derive(Default)]
struct Deck {
    music: Option<Audio>,
    voice: Option<Audio>,
    duration: Duration,
    announced: bool,
    frames: u64,
    voice_index: usize,
    current: Option<PathBuf>,
    gain: f32,
}
impl Deck {
    fn clear(&mut self) {
        self.music = None;
        self.voice = None;
        self.current = None;
        self.announced = false;
        self.duration = Duration::ZERO;
    }

    fn start(&mut self, list: &List, index: &mut usize, mode: Mode) {
        self.clear();
        for _ in 0..list.tracks.len() {
            let track = &list.tracks[*index];
            if let Some(src) = decode(&track.path) {
                self.current = Some(track.path.clone());
                self.duration = src
                    .total_duration()
                    .filter(|d| !d.is_zero())
                    .unwrap_or(track.duration);
                self.music = Some(stereo(src));
                self.frames = 0;
                self.gain = 1.;
                show(track, mode);
                return;
            }
            tracing::warn!("Cannot decode {:?}", track.path);
            *index = (*index + 1) % list.tracks.len();
        }
        text_names::publish("Нет доступных песен", "End · Обновить");
    }
    fn render(&mut self, list: &List, mode: Mode) -> Option<mixer::Block> {
        let music = self.music.as_mut()?;
        let pos = Duration::from_secs_f64(self.frames as f64 / 48000.);
        if !self.announced
            && !list.voices.is_empty()
            && let Some(cue) = list.voices.get(self.voice_index % list.voices.len())
            && mode.announce(pos, self.duration, cue.duration)
        {
            if let Some(src) = decode(&cue.path) {
                self.voice = Some(stereo(src));
                tracing::info!(
                    "Game DJ {:?} at {:.1}/{:.1} s",
                    cue.path.file_name(),
                    pos.as_secs_f32(),
                    self.duration.as_secs_f32()
                );
            }
            self.voice_index += 1;
            self.announced = true;
        }
        let mut block = [[0.; 2]; mixer::FRAMES];
        for frame in &mut block {
            let Some(left) = music.next() else {
                self.music = None;
                break;
            };
            let right = music.next().unwrap_or(left);
            let mut voice = [0.; 2];
            if let Some(dj) = &mut self.voice {
                if let Some(l) = dj.next() {
                    voice = [l, dj.next().unwrap_or(l)];
                } else {
                    self.voice = None;
                }
            }
            let target = if self.voice.is_some() { 0.23 } else { 1.0 };
            self.gain += (target - self.gain) * if target < self.gain { 0.001 } else { 0.00012 };
            for (i, sample) in [left, right].iter().enumerate() {
                frame[i] = (sample * self.gain * 0.75 + voice[i] * 0.85).clamp(-1., 1.);
            }
            self.frames += 1;
        }
        Some(block)
    }
}

fn rescan() -> mpsc::Receiver<Vec<List>> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(stations().iter().map(library::scan).collect());
    });
    rx
}

pub fn run(base: usize, root: PathBuf) {
    let mode_path = root.join("mode.txt");
    let mut mode = Mode::parse(&fs::read_to_string(&mode_path).unwrap_or_default());
    let mut keys = Keys::default();
    let mut lists = Vec::new();
    let mut pending = Some(rescan());
    let mut indices = vec![0; stations().len()];
    let mut deck = Deck::default();
    let mut report = std::time::Instant::now();
    let mut selected = 0;
    let mut last_tuned = 0;
    let mut last_vehicle = 0;
    loop {
        thread::sleep(Duration::from_millis(12));
        let [prev, next, cycle, scan] = keys.pressed();
        if scan && pending.is_none() {
            pending = Some(rescan());
        }
        let mut reloaded = false;
        if let Some(rx) = &pending
            && let Ok(fresh) = rx.try_recv()
        {
            lists = fresh;
            pending = None;
            reloaded = true;
            tracing::info!("Scan complete");
        }
        if cycle {
            mode = mode.next();
            if let Err(e) = fs::write(&mode_path, mode.label()) {
                tracing::warn!("Saving mode: {e}");
            }
            deck.voice = None;
            tracing::info!("Mode {}", mode.label());
        }
        let tuned = receiver::tuned(base);
        if tuned != 0 {
            last_vehicle = tuned;
        }
        let id = receiver::playing(base, tuned, last_vehicle);
        if tuned != last_tuned {
            tracing::info!("Tuned {tuned}");
            last_tuned = tuned;
        }
        let changed = selected != id;
        if changed {
            selected = id;
            mixer::select(0);
            tracing::info!("Playing station {id}");
        }
        if id == 0 || lists.is_empty() {
            if reloaded {
                deck.clear();
            }
            continue;
        }
        let list = &lists[id - 1];
        let index = &mut indices[id - 1];
        let len = list.tracks.len();

        if *index >= len {
            *index = 0
        }
        if reloaded
            && let Some(path) = &deck.current
            && let Some(pos) = list.tracks.iter().position(|t| t.path == *path)
        {
            *index = pos;
        }
        let resume = deck.current.is_some()
            && deck.current.as_ref() == list.tracks.get(*index).map(|t| &t.path);
        let skip = if tuned == id && (prev || next) {
            mode.skip(*index, len, prev)
        } else {
            None
        };

        if let Some(dest) = skip {
            *index = dest;
            deck.start(list, index, mode);
        } else if (changed || reloaded) && !resume {
            deck.start(list, index, mode);
        } else if deck.current.is_some() && deck.music.is_none() {
            *index = (*index + 1) % len;
            deck.start(list, index, mode);
        } else if (cycle || reloaded || changed) && resume {
            show(&list.tracks[*index], mode);
        }
        if changed || skip.is_some() || (reloaded && !resume) {
            mixer::select(id);
        }
        mixer::fill(|| deck.render(list, mode));
        if report.elapsed().as_secs() >= 5 {
            let (blocks, missed) = mixer::stats();
            tracing::info!("Vehicle mixer: station {id}, {blocks} blocks, {missed} empty");
            report = std::time::Instant::now();
        }
    }
}
