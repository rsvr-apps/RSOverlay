"""Render RSOverlay's showcase: store pictures, clips and the captioned tour.

    python tools/make-showcase.py EXE OUT_DIR [SCENE...]

EXE is a built rsoverlay.exe. Everything is drawn offscreen by RSOverlay
itself (`--vr-preview --film`) with made-up content. Needs ffmpeg.

OUT_DIR gets vr-<scene>.png (1920x1080), tour.mp4 (1280x720, for the
website), tour.webp (for the README) and tour-poster.png. Copy the pictures
and tour.webp to docs/store/, the rest belongs to the website. With SCENEs
(work, clip-wrist, ...) only those are made, and no tour.
"""
import os
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor

SCENES = ["work", "gaming", "social", "dashboard", "wrist-compact", "wrist-expanded"]
CLIPS = [  # clip, caption, seconds (showcase.rs)
    ("windows", "Your monitors in VR, any size", 7.5),
    ("wrist", "Music, lyrics, batteries and your PC on your wrist", 9.0),
    ("chat", "Type to VRChat with a real keyboard layout", 7.5),
    ("game", "Invites pop up, windows turn see-through", 7.5),
]
FADE = 0.5
FONT = "crates/rsoverlay-ui/src/fonts/Inter-Medium.ttf"


def film(exe, scene, out):
    made = os.path.join(out, scene + ".mp4" if scene.startswith("clip-") else f"vr-{scene}.png")
    r = subprocess.run([exe, "--vr-preview", "--scene", scene, "--film", made], capture_output=True, text=True, errors="replace")
    assert r.returncode == 0 and os.path.exists(made), f"{scene}: {r.stdout[-1200:]}{r.stderr[-1200:]}"


def ffmpeg(*args):
    subprocess.run(["ffmpeg", "-v", "error", "-y", *args], check=True)


def tour(out):
    """The clips one after the other, each with its caption."""
    parts, chain = [], []
    for i, (name, text, secs) in enumerate(CLIPS):
        alpha = f"min(1\\,max(0\\,min((t-0.5)/0.4\\,({secs - 0.6}-t)/0.4)))"
        parts.append(
            f"[{i}:v]settb=AVTB,fps=30,drawtext=fontfile={FONT}:text='{text}':fontsize=50:fontcolor=white:alpha='{alpha}'"
            f":box=1:boxcolor=black@0.62:boxborderw=22:x=(w-tw)/2:y=46[c{i}]"
        )
    last, at = "c0", CLIPS[0][2]
    for i in range(1, len(CLIPS)):
        chain.append(f"[{last}][c{i}]xfade=transition=fade:duration={FADE}:offset={at - FADE:.2f}[x{i}]")
        last, at = f"x{i}", at + CLIPS[i][2] - FADE
    inputs = [a for c in CLIPS for a in ("-i", os.path.join(out, f"clip-{c[0]}.mp4"))]
    master = os.path.join(out, "tour-master.mp4")
    ffmpeg(*inputs, "-filter_complex", ";".join(parts + chain), "-map", f"[{last}]", "-c:v", "libx264", "-crf", "12", "-preset", "fast", "-pix_fmt", "yuv420p", master)
    colour = ["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"]
    ffmpeg("-i", master, "-vf", "scale=1280:-2:flags=lanczos", "-c:v", "libx264", "-crf", "23", "-preset", "slow", "-pix_fmt", "yuv420p", *colour, "-movflags", "+faststart", "-an", os.path.join(out, "tour.mp4"))
    ffmpeg("-i", master, "-vf", "fps=12,scale=880:-2:flags=lanczos", "-c:v", "libwebp_anim", "-q:v", "62", "-compression_level", "5", "-loop", "0", "-an", os.path.join(out, "tour.webp"))
    ffmpeg("-ss", "5.6", "-i", master, "-frames:v", "1", "-vf", "scale=1280:-2:flags=lanczos", os.path.join(out, "tour-poster.png"))


def main():
    exe, out = (os.path.abspath(a) for a in sys.argv[1:3])
    os.makedirs(out, exist_ok=True)
    jobs = sys.argv[3:] or [f"clip-{c[0]}" for c in CLIPS] + SCENES
    with ThreadPoolExecutor(2) as pool:
        list(pool.map(lambda s: film(exe, s, out), jobs))
    if not sys.argv[3:]:
        tour(out)
    for f in sorted(os.listdir(out)):
        print(f"{os.path.getsize(os.path.join(out, f)) // 1024:6} KB  {f}")


main()
