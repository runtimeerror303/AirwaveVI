# Airwave VI · 2026-12-13
Vodka 0.7.0 / Series X 1.0.2.1 (b99f876b), single-player.
Universal Modder save snapshot: %USERPROFILE%\.universal-modder\backups\AirwaveVI-before\20261213-211559.zip
Test with a separate LARP_DATA_DIR and LARP_MODS_DIR.
Use the built-in DLL loader and adapt the GPL BBC Mods station, icon and label integration so each music folder gets a real radio slot.
Search: GTA VI custom radio multiple stations icons Vodka; Universal Modder KB GTA VI.
References: https://github.com/fxceless/bbc-mods/tree/07ea7c657eeed43c298de3a8211c6cc694cbc842/mods/custom-radio
https://github.com/c4k3ss/GTA-VI-Spotify-Radio/tree/59c79203791330a388bffd995239c33d7457f0af/asi
https://github.com/skuza-oss/vodka/releases/tag/v0.7.0


## Verification on Vodka 0.7.0

- Built with rustc 1.100.1, x64 Windows. Ran with a separate copy of the Vodka data directory. Two test entries raised the wheel count from 22 to 24.
- The cached text handle supplies names. Song and artist also require the direct text-store lookup. Verified the Cyrillic MP3 tags in the car menu, custom PNG and fallback icons, FLAC tags and WAV filename fallback.
- Radio and DJ ignore manual skips. Home cycles modes. End rescanned both stations. Page Down and Page Up moved from Seryoga to Basta and back in Player.
- The previous track position briefly survives natural completion in Rodio. Wait a tick before scheduling a new voice cue.
- DJ uses Radio On-U from the local audio.rpf via HolyRoses/gta6-explorer a2b3682. Seven matching dj_talk cues. Tested a 25 s excerpt with the first cue at 20.7 s. Cross-correlation against process loopback confirmed the actual cue (0.898). Lab evidence is excluded from Git.
- The final local station reads 21 MP3 files via source.txt. The installation uses the same DLL tested in the lab. Only the user's requested music folder is linked.
- cargo test --release --lib, cargo clippy --release --all-targets -- -D warnings, cargo fmt --check.


## Airwave VI 0.2.0

- Config sections override directory labels and can specify an image and a music folder outside the mod. Tested a Cyrillic name, a relative PNG and an absolute source, then used End to change between 21 songs and a one-song test folder.
- Vodka's native mixer runs the car radio. Each added station has its own sound ID. A worker decodes 48 kHz stereo blocks and mixes the DJ. The game consumes the queue in its wave player and applies the vehicle mix. The former Windows output has been removed.
- Universal Modder process audio capture matched the source MP3 at successive offsets. The 25 s test triggered a Radio On-U cue at 20.7 s in the game stream. Tested with the stock station count of 141 and two additional entries.
- Five unit tests passed, including config reload, channel mapping and queue flush on retune. The packaged config template contains only relative paths.

- Exit test in a running pickup, 0.2.0. The game stopped consuming the station queue after 5,178 blocks (zero underruns), even with its emitter still present. Process loopback matched the song in the cabin and faded out on exit. This version does not force the radio to stay on in a parked car.