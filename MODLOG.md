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
