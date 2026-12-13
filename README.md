# Airwave VI

Airwave VI adds custom stations to the in-car radio in GTA VI. Tested in single-player on Windows x64 with Vodka 0.7.0 and game build 1.0.2.1 (`b99f876b`).

## Installation

1. Close the game and open the `mods` folder next to `vodka.exe`.
2. Copy the compiled DLL into that folder as `AirwaveVI.dll`. If you are building from source, follow the [build instructions](#building-from-source) below.
3. Create a folder named `AirwaveVI` inside `mods` and copy [config.ini](config.ini) into it. If you already have a configuration file, keep it.
4. Set `source` to your music folder. See [Station settings](#station-settings) for an example.
5. Enable **Native mods** in Vodka and launch the game.

Airwave VI scans your music at startup. Check `mods\AirwaveVI\AirwaveVI.log` for loading errors and the number of tracks found on each station.

## Controls

In a vehicle, hold **Left Arrow** to open the menu. On the **Radio** row, use **Tab** and **Q** to browse stations. Press **Enter** if the radio is off. These keys match the Vodka bindings used during testing.

Custom stations appear at the end of the list. The menu shows the station name, track title, artist and playback mode.

| Key | Action |
| --- | --- |
| **Home** | Cycle through playback modes for all stations. Airwave VI saves the selected mode in `mode.txt`. |
| **End** | Rescan music folders, track metadata and DJ clips for all registered stations in the background. |
| **Page Up** / **Page Down** | Play the previous or next track in Player mode. |

## Playback modes

| Mode | Playback | Manual track changes |
| --- | --- | --- |
| **Radio** | Plays tracks in order. | Disabled |
| **DJ** | Plays a voice clip near the end of each eligible track and fades the music down while the DJ speaks. | Disabled |
| **Player** | Plays tracks in order and lets you skip forward or back. | Enabled |

Each playlist loops. Airwave VI sorts tracks by filename and plays files in the top-level folder first, followed by tracks in subfolders.

## Station settings

Open `mods\AirwaveVI\config.ini` in a text editor and save it as UTF-8. This example uses a music folder on drive D and an icon stored next to `config.ini`.

```ini
[Vladivostok FM]
name = Vladivostok FM
icon = logo.png
source = D:\Music\Vladivostok
```

Each section defines one station. To add a station, copy the section and give it a unique identifier in square brackets. For an existing station, keep the identifier the same as its folder name under `Stations`. Airwave VI supports up to 32 stations.

| Setting | Description |
| --- | --- |
| `name` | Display name in the radio menu. Leave it blank to use the section identifier. |
| `icon` | Path to a PNG or JPEG file. A square image works best for the 128 × 128 icon. If the file is unavailable, Airwave VI looks for `icon.png`, `icon.jpg` or `icon.jpeg` in the station folder, then falls back to an equalizer icon. |
| `source` | Music folder. The scanner follows subfolders up to 12 levels deep. |

Both paths can be absolute or relative to `config.ini`. Spaces and Cyrillic characters are supported.

If `source` is blank or the section is missing, Airwave VI scans `Stations\<identifier>` and the folder specified by an absolute path in that station's `source.txt`. To remove a station, remove its section and move its folder out of `Stations`.

- Press **End** after changing `source`, adding or removing tracks, editing tags or updating DJ clips.
- Restart the game after adding or removing stations, renaming them or changing their icons.

MP3, FLAC and WAV have been tested. The scanner also accepts OGG Vorbis, M4A and AAC when the decoder supports the codec. Airwave VI reads the **Title** and **Artist** tags first. For files without tags, use the filename pattern `Artist - Title.mp3`.

## Vehicle audio

Airwave VI sends music and DJ clips to the game mixer through the selected station's audio stream in 48 kHz stereo. The game controls radio volume, cabin acoustics, direction and distance attenuation.

Outside the vehicle, you can hear the radio only while the game keeps the car's audio source active. If the game turns the radio off when you exit, playback pauses. When you switch between custom stations, Airwave VI remembers the track number for each station and starts the selected track from the beginning.

## DJ clips

All stations share the clips in `mods\AirwaveVI\GameDJ`. Add your own recordings here or [prepare clips from your local game files](#preparing-radio-on-u-clips). Press **End** to rescan. Without any clips, DJ mode works like Radio mode.

The DJ starts speaking about one second before the remaining song time matches the length of the clip. Airwave VI skips the announcement if the track duration is unknown or the clip cannot fit in the final third of the track.

The local setup used for testing contains seven spoken segments from Radio On-U. These may include background music and references to the original station. The repository contains no game audio.

## Building from source

On Windows x64, install the Rust MSVC toolchain and Visual Studio Build Tools. Run these commands from the repository root.

```powershell
cargo test --release --lib
cargo build --release --locked
```

The build produces `target\release\airwave_vi.dll`. Follow the [installation instructions](#installation) to install it as `mods\AirwaveVI.dll`.

## Preparing Radio On-U clips

This optional step requires Python 3.10 or later, FFmpeg and gta6-explorer. The commands assume the Airwave VI repository, `Game` and `VODKA-local` are sibling folders. Run them from the repository root.

```powershell
git clone https://github.com/HolyRoses/gta6-explorer.git lab/explorer
git -C lab/explorer checkout a2b368246f4ae32a4ced5b634c87356a5d89ce2b
py -3 prepare_dj.py lab/explorer ../Game/audio.rpf ../VODKA-local/mods/AirwaveVI/GameDJ
```

The script reads your local game archive, verifies the source recording's SHA-256 hash against the catalog and saves chapters tagged `dj_talk` that last between 1 and 18 seconds. Keep the extracted clips for local use only.

See [NOTICE.md](NOTICE.md) for source credits and licensing details.
