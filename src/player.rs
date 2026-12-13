use crate::{
    library::{self, List, Mode, Track},
    receiver, stations, text_names,
};
use rodio::{Decoder, OutputStreamBuilder, Sink, Source};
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

struct Deck {
    music: Sink,
    voice: Sink,
    duration: Duration,
    announced: bool,
    new_track: bool,
    voice_index: usize,
    current: Option<PathBuf>,
    gain: f32,
}
impl Deck {
    fn clear(&mut self) {
        self.music.stop();
        self.voice.stop();
        self.current = None;
        self.announced = false;
        self.duration = Duration::ZERO;
    }

    fn start(&mut self, list: &List, index: &mut usize, mode: Mode, volume: f32) {
        self.clear();
        for _ in 0..list.tracks.len() {
            let track = &list.tracks[*index];
            if let Some(src) = decode(&track.path) {
                self.current = Some(track.path.clone());
                self.duration = src
                    .total_duration()
                    .filter(|d| !d.is_zero())
                    .unwrap_or(track.duration);
                self.music.set_volume(volume);
                self.music.append(src);
                self.new_track = true;
                self.music.play();
                show(track, mode);
                return;
            }
            tracing::warn!("Cannot decode {:?}", track.path);
            *index = (*index + 1) % list.tracks.len();
        }
        text_names::publish("Нет доступных песен", "End · Обновить");
    }
    fn tick(&mut self, list: &List, mode: Mode, volume: f32) {
        // A finished Rodio source retains its last position until the new source is polled.
        if self.new_track {
            self.new_track = false;
            return;
        }
        let pos = self.music.get_pos();
        if !self.announced
            && !list.voices.is_empty()
            && let Some(cue) = list.voices.get(self.voice_index % list.voices.len())
            && mode.announce(pos, self.duration, cue.duration)
        {
            if let Some(src) = decode(&cue.path) {
                self.voice.set_volume(volume * 1.1);
                self.voice.append(src);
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
        let target = if self.voice.empty() { 1.0 } else { 0.25 };
        self.gain += (target - self.gain) * 0.22;
        self.music.set_volume(volume * self.gain);
        self.voice.set_volume(volume * 1.1);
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
    let Ok(stream) = OutputStreamBuilder::open_default_stream() else {
        tracing::error!("No audio output");
        return;
    };
    let mut deck = Deck {
        music: Sink::connect_new(stream.mixer()),
        voice: Sink::connect_new(stream.mixer()),
        duration: Duration::ZERO,
        announced: false,
        new_track: false,
        voice_index: 0,
        current: None,
        gain: 1.0,
    };
    let mut selected = 0;
    let mut last_tuned = 0;
    loop {
        thread::sleep(Duration::from_millis(40));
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
            deck.voice.stop();
            tracing::info!("Mode {}", mode.label());
        }
        let tuned = receiver::tuned(base);
        let id = receiver::playing(base);
        if tuned != last_tuned {
            tracing::info!("Tuned {tuned}");
            last_tuned = tuned;
        }
        let changed = selected != id;
        if changed {
            selected = id;
            tracing::info!("Playing station {id}");
        }
        if id == 0 || lists.is_empty() {
            deck.music.pause();
            deck.voice.pause();
            if reloaded {
                deck.clear();
            }
            continue;
        }
        let list = &lists[id - 1];
        let index = &mut indices[id - 1];
        let len = list.tracks.len();
        let volume = receiver::volume(base);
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
        let skip = if prev || next {
            mode.skip(*index, len, prev)
        } else {
            None
        };
        if let Some(dest) = skip {
            *index = dest;
            deck.start(list, index, mode, volume);
        } else if (changed || reloaded) && !resume {
            deck.start(list, index, mode, volume);
        } else if deck.current.is_some() && deck.music.empty() {
            *index = (*index + 1) % len;
            deck.start(list, index, mode, volume);
        } else if (cycle || reloaded || changed) && resume {
            show(&list.tracks[*index], mode);
        }
        deck.music.play();
        deck.voice.play();
        deck.tick(list, mode, volume);
    }
}
