"""Puts the film of the README together: film.py FILM.mkv TRACK.txt OUT.webp

`pictures film` has drawn the window, and the track says for every picture where the camera looks, where the pointer is
and what colour the light behind the window has. SHEET=FILE makes a page of small pictures instead, to look at."""
import io, os, struct, subprocess, sys
from concurrent.futures import ProcessPoolExecutor
from functools import lru_cache

import numpy as np
from PIL import Image, ImageChops, ImageDraw, ImageFilter

WINDOW, K = (1280, 800), 2
OUT = (1200, 750)
EDGE = (120, 75)  # what is seen around the window, in its own dots
CORNER = 16
S = 16  # the squares a picture is written in
GROUND = (20, 19, 26)  # what lies under the squares that are not new
NEAR = 3  # a difference nobody sees
BLEND = 8  # pictures at the end that turn into those of the begin


def rounded(size, r, scale=4):
    big = Image.new("L", (size[0] * scale, size[1] * scale))
    ImageDraw.Draw(big).rounded_rectangle((0, 0, big.width - 1, big.height - 1), r * scale, fill=255)
    return big.resize(size, Image.LANCZOS)


@lru_cache(1)
def stage():
    """The shadow of the window, its corners and how the light falls: all but the colour."""
    w, h = ((WINDOW[i] + 2 * EDGE[i]) * K // 4 for i in (0, 1))
    y, x = np.mgrid[0:h, 0:w]
    x, y = (x / w - 0.5) * 2, (y / h - 0.5) * 2
    light = np.exp(-((x + 0.75) ** 2 / 0.5 + (y + 0.9) ** 2 / 0.6)) * 0.62
    light += np.exp(-((x - 0.85) ** 2 / 0.45 + (y - 0.95) ** 2 / 0.5)) * 0.5
    shade = Image.new("L", (w, h))
    box = [EDGE[0] * K // 4, EDGE[1] * K // 4 + 6]
    ImageDraw.Draw(shade).rounded_rectangle((*box, box[0] + WINDOW[0] * K // 4, box[1] + WINDOW[1] * K // 4), 10, fill=255)
    shade = np.asarray(shade.filter(ImageFilter.GaussianBlur(16)), float) / 255
    return light, 1 - 0.75 * shade, rounded((WINDOW[0] * K, WINDOW[1] * K), CORNER * K)


@lru_cache(4)
def ground(accent):
    light, shade, _ = stage()
    c = np.array([int(accent[i : i + 2], 16) for i in (1, 3, 5)], float)
    base = np.array([9, 9, 13], float)
    rgb = (base + light[..., None] * (c * 0.55)) * shade[..., None]
    # a little noise, or soft light becomes stripes
    rgb += np.random.default_rng(1).uniform(-0.7, 0.7, rgb.shape)
    img = Image.fromarray(rgb.clip(0, 255).astype("uint8"))
    return img.resize(((WINDOW[0] + 2 * EDGE[0]) * K, (WINDOW[1] + 2 * EDGE[1]) * K), Image.BICUBIC)


@lru_cache(1)
def arrow():
    """A pointer, large enough to be made smaller."""
    s = 8
    p = [(0, 0), (0, 17), (4, 13.2), (6.8, 19.4), (9.4, 18.2), (6.7, 12.2), (12, 12)]
    img = Image.new("RGBA", (22 * s, 30 * s))
    d = ImageDraw.Draw(img)
    at = [((x + 2) * s, (y + 2) * s) for x, y in p]
    d.polygon(at, fill=(20, 20, 26, 255))
    d.line([*at, at[0]], fill=(255, 255, 255, 255), width=int(1.7 * s), joint="curve")
    return img


def frame(job):
    raw, line, before = job
    x, y, wide, hx, hy, seen, press, accent = line.split()
    x, y, wide, hx, hy, seen = map(float, (x, y, wide, hx, hy, seen))
    all = ground(accent).copy()
    window = Image.frombytes("RGB", (WINDOW[0] * K, WINDOW[1] * K), raw)
    all.paste(window, (EDGE[0] * K, EDGE[1] * K), stage()[2])
    rim = Image.new("RGBA", window.size)
    ImageDraw.Draw(rim).rounded_rectangle((0, 0, rim.width - 1, rim.height - 1), CORNER * K, outline=(255, 255, 255, 30), width=2)
    all.paste(rim, (EDGE[0] * K, EDGE[1] * K), rim)
    if seen > 0.01:
        size = 1.5 * (0.86 if press == "1" else 1)
        hand = arrow().resize((int(22 * K * size), int(30 * K * size)), Image.LANCZOS)
        hand.putalpha(hand.getchannel("A").point(lambda a: int(a * seen)))
        all.paste(hand, (int((EDGE[0] + hx - 2 * size) * K), int((EDGE[1] + hy - 2 * size) * K)), hand)
    # while the camera flies the shutter stays open for half of the time: softer to look at, and far fewer bytes
    was = [float(v) for v in before.split()[:3]]
    steps = 6 if was != [x, y, wide] else 1
    seen = [all.resize(OUT, Image.LANCZOS, box=view(all.size, *(a + (b - a) * (1 - n / steps / 2) for a, b in zip(was, (x, y, wide)))))
            for n in range(steps)]
    return seen[0].tobytes() if steps == 1 else (sum(np.asarray(s, "uint16") for s in seen) // steps).astype("uint8").tobytes()


def view(size, x, y, wide):
    """What the camera sees, never beyond the edge of the stage."""
    high = wide * OUT[1] / OUT[0]
    box = [(EDGE[0] + x - wide / 2) * K, (EDGE[1] + y - high / 2) * K, (EDGE[0] + x + wide / 2) * K, (EDGE[1] + y + high / 2) * K]
    for i in (0, 1):
        off = max(0, -box[i]) - max(0, box[i + 2] - size[i])
        box[i] += off
        box[i + 2] += off
    return max(0, box[0]), max(0, box[1]), min(size[0], box[2]), min(size[1], box[3])


def jobs(film, track):
    n = WINDOW[0] * WINDOW[1] * K * K * 3
    p = subprocess.Popen(["ffmpeg", "-v", "error", "-i", film, "-f", "rawvideo", "-pix_fmt", "rgb24", "-"], stdout=subprocess.PIPE)
    before = None
    for i, line in enumerate(open(track)):
        raw = p.stdout.read(n)
        if len(raw) < n:
            break
        if "SHEET" not in os.environ or i % int(os.environ.get("EACH", 15)) == 0:
            yield raw, line, before or line
        before = line


def main():
    film, track, to = sys.argv[1:]
    out = []
    with ProcessPoolExecutor(os.cpu_count() * 3 // 4) as pool:
        waits = []
        for job in jobs(film, track):
            waits.append(pool.submit(frame, job))
            if len(waits) > 32:
                out.append(Image.frombytes("RGB", OUT, waits.pop(0).result()))
        out += [Image.frombytes("RGB", OUT, w.result()) for w in waits]
    if sheet := os.environ.get("SHEET"):
        w, h, wide = 480, 300, 4
        page = Image.new("RGB", (w * wide, h * ((len(out) + wide - 1) // wide)))
        for i, img in enumerate(out):
            page.paste(img.resize((w, h), Image.LANCZOS), (i % wide * w, i // wide * h))
        return page.save(sheet)
    # round and round: the last pictures become the first ones
    for i in range(BLEND):
        out[i - BLEND] = Image.blend(out[i - BLEND], out[0], (i + 1) / (BLEND + 1))
    views = [line.split()[:3] for line in open(track)]
    write(to, [np.asarray(x) for x in out], [i > 0 and views[i] != views[i - 1] for i in range(len(out))])


def squares(a):
    """The largest difference in every square of S x S dots, and the usual one."""
    h, w = a.shape
    a = np.pad(a, ((0, -h % S), (0, -w % S)))
    a = a.reshape(a.shape[0] // S, S, a.shape[1] // S, S)
    return a.max((1, 3)), a.mean((1, 3))


def packed(job):
    """One picture of the WebP: only the squares that are `new`, the rest is seen through it."""
    img, new, quality = job
    ys, xs = np.nonzero(new)
    top, left, low, right = ys.min() * S, xs.min() * S, (ys.max() + 1) * S, (xs.max() + 1) * S
    alpha = (np.kron(new, np.ones((S, S), "uint8")) * 255).astype("uint8")[: img.shape[0], : img.shape[1]]
    # WebP smooths over the edges of its squares, also of those nobody sees: next to a new one there has to be the picture
    wide = np.pad(new, 1)
    near = sum(np.roll(wide, (y, x), (0, 1)) for y in (-1, 0, 1) for x in (-1, 0, 1))[1:-1, 1:-1] > 0
    far = np.kron(~near, np.ones((S, S), bool))[: img.shape[0], : img.shape[1]]
    img = np.where(far[..., None], GROUND, img).astype("uint8")
    part = np.dstack([img, alpha])[top:low, left:right]
    full = part[..., 3].min() == 255
    pic = Image.fromarray(part[..., :3] if full else part)
    best = None
    for how in ({"quality": quality}, {"lossless": True, "quality": 60}):
        if "lossless" in how and new.sum() > 400:
            break
        to = io.BytesIO()
        pic.save(to, "WEBP", method=5, use_sharp_yuv=True, exact="lossless" not in how, **how)
        data, at, kept = to.getvalue(), 12, b""
        while at < len(data):
            size = struct.unpack_from("<I", data, at + 4)[0]
            size += size & 1
            if data[at : at + 4] in (b"ALPH", b"VP8 ", b"VP8L"):
                kept += data[at : at + 8 + size]
            at += 8 + size
        if best is None or len(kept) < len(best):
            best = kept
    return left, top, pic.width, pic.height, best


def write(to, out, moves):
    """Pillow's way leaves spots: it compares a picture with the one before, so what changes slowly never changes at all.
    Here every square is compared with what was written there last, and what has moved by is written again, and better."""
    h, w = out[0].shape[:2]
    still, fast = (int(x) for x in os.environ.get("QUALITY", "86,55").split(","))
    shown = np.full_like(out[0], 0)
    grade = np.zeros(((h + S - 1) // S, (w + S - 1) // S), int)
    work, times = [], []
    for i, img in enumerate(out):
        most, usual = squares(np.abs(img.astype(int) - shown).max(2))
        new = most > NEAR
        # a colour that flows has to flow everywhere at once, or the squares are seen
        flows = (usual > 0.6).mean() > 0.3
        calm = not flows and not any(moves[i : i + 2])
        quality = still if calm else fast
        if calm:
            new |= grade < still  # what was written in a hurry
        if i == 0 or flows:
            new[:] = True
        time = 33 + (i % 3 == 2)
        if not new.any():
            times[-1] += time
            continue
        mask = np.kron(new, np.ones((S, S), bool))[:h, :w]
        shown = np.where(mask[..., None], img, shown)
        grade[new] = quality
        work.append((img, new, quality))
        times.append(time)
    three = lambda n: struct.pack("<I", int(n))[:3]
    body = b"VP8X" + struct.pack("<I", 10) + b"\x12\0\0\0" + three(w - 1) + three(h - 1)
    body += b"ANIM" + struct.pack("<IIH", 6, 0xFF000000, 0)
    with ProcessPoolExecutor(os.cpu_count() * 3 // 4) as pool:
        for time, (x, y, wide, high, data) in zip(times, pool.map(packed, work, chunksize=4)):
            data = b"".join(map(three, (x // 2, y // 2, wide - 1, high - 1, time))) + b"\0" + data
            body += b"ANMF" + struct.pack("<I", len(data)) + data
    with open(to, "wb") as f:
        f.write(b"RIFF" + struct.pack("<I", len(body) + 4) + b"WEBP" + body)


if __name__ == "__main__":
    main()
