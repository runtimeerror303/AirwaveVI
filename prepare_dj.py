"""Build a private voice cache from the local 1.0.2.1 radio archive."""
import argparse
import json
from pathlib import Path
import subprocess
import sys
import tempfile


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("explorer", type=Path, help="Local gta6-explorer checkout at a2b3682")
    parser.add_argument("archive", type=Path, help="GTA VI audio.rpf")
    parser.add_argument("output", type=Path, help="AirwaveVI/GameDJ")
    args = parser.parse_args()
    sys.path.insert(0, str(args.explorer.resolve()))
    from gta6x.radio_library import _extract

    catalog_path = args.explorer / "gta6x/data/radio_catalog.json"
    catalog = json.loads(catalog_path.read_text(encoding="utf-8"))
    station = next(s for s in catalog["stations"] if s["name"] == "Radio On-U")
    recording = next(r for r in catalog["recordings"]
                     if r["offset"] in station["members"]
                     and any(c.get("segment_type") == "dj_talk" for c in r.get("chapter_credits", [])))
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.output) as work:
        sources = _extract(args.archive, recording, Path(work), 312, "zero", 1_000_000)
        clips = []
        for cue in recording["chapter_credits"]:
            duration = (cue["end_frames"] - cue["start_frames"]) / 48000
            if cue.get("segment_type") != "dj_talk" or not 1 < duration <= 18:
                continue
            source = next(s for s in sources if s.get("source_sha256") == cue["source_sha256"]
                          and s["stream_index"] == cue["stream_index"]
                          and s["channel_index"] == cue["channel_index"])
            clip = Path(work) / f"on-u-{cue['index']:02}.wav"
            fade = f"afade=t=in:d=0.07,afade=t=out:st={duration-0.18}:d=0.18"
            subprocess.run(["ffmpeg", "-v", "error", "-ss", str(cue["start_frames"] / 48000),
                            "-i", str(source["path"]), "-t", str(duration), "-af", fade,
                            "-ar", "48000", "-ac", "2", "-c:a", "pcm_s16le", str(clip)], check=True)
            clips.append((duration, clip))
        if not clips:
            sys.exit("No matching DJ cues")
        for duration, clip in sorted(clips):
            clip.replace(args.output / clip.name)
            print(f"{clip.name}  {duration:.2f} s")


if __name__ == "__main__":
    main()
