"""Chartizer app icon: a stylized exploding bank under a mushroom cloud, with a dangling BANK sign.
Usage: python make_icon.py OUT.png [STYLE]   one 1024px icon with the macOS rounded shape
       python make_icon.py --install [STYLE]  write every platform's icon files in this repo
STYLE is one of: ink (the default), poster, silhouette, candles.   Needs pillow + numpy."""
import math, os, random, sys
import numpy as np
from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageFont

S = 1024          # logical canvas
SS = 2            # supersampling
W = S * SS
FIRE = (512.0, 300.0)

BASE = dict(
    sky=[(0, "#140f2e"), (0.40, "#3a1440"), (0.62, "#a3243b"), (0.765, "#f07a2a")],
    glow="#ff8a30", ground="#1c1116", ground_glow="#5a2a1c",
    cloud=["#4a3038", "#7a4a44", "#f08a2c", "#ffc64a", "#fff1c0"],
    lite="#e8dcc8", mid="#b9a98f", dark="#6e5f52", rim="#ff9a3c",
    sign="#d9b45a", sign_dark="#5a3d1c", text="#3a2612",
    line="#1a0d12", outline=0, candles=False,
)
STYLES = {
    "poster": {},
    "ink": dict(
        sky=[(0, "#0f1638"), (0.45, "#4a1a5c"), (0.66, "#d2364a"), (0.765, "#ffa02e")],
        cloud=["#5a3344", "#93504a", "#ff8f26", "#ffd04a", "#fff4c8"],
        lite="#f3e8d2", mid="#c4b08e", outline=5),
    "silhouette": dict(
        sky=[(0, "#0b0b1e"), (0.50, "#5a1436"), (0.70, "#e8502a"), (0.765, "#ffb03a")],
        ground="#2a141c", ground_glow="#5a2218",
        cloud=["#2a1620", "#5c2030", "#f0702a", "#ffc040", "#fff0b8"],
        lite="#170c12", mid="#120a0f", dark="#0d070b", rim="#ff8a2a",
        sign="#170c12", sign_dark="#ff8a2a", text="#ffc65a"),
    "candles": dict(
        sky=[(0, "#0c1230"), (0.45, "#2a1848"), (0.66, "#b02c40"), (0.765, "#f58a30")],
        candles=True),
}


def rgb(h):
    h = h.lstrip("#")
    return tuple(int(h[i:i + 2], 16) for i in (0, 2, 4))


def font(size):
    for p in ["/System/Library/Fonts/Supplemental/Times New Roman Bold.ttf",
              "/System/Library/Fonts/Supplemental/Georgia Bold.ttf",
              "/Library/Fonts/Times New Roman Bold.ttf",
              "/usr/share/fonts/truetype/liberation/LiberationSerif-Bold.ttf",
              "/usr/share/fonts/truetype/dejavu/DejaVuSerif-Bold.ttf"]:
        if os.path.exists(p):
            return ImageFont.truetype(p, size)
    return ImageFont.load_default()


def build(style, bleed=False):
    """The icon at 1024px: the macOS rounded shape on transparency, or with bleed the full square art."""
    P = dict(BASE, **STYLES[style])
    rnd = random.Random(7)
    C = lambda k: rgb(P[k])
    ow = P["outline"] * SS

    # ---------------- sky, glow, ground ----------------
    t = np.linspace(0, 1, W)
    stops = [s for s, _ in P["sky"]]
    col = np.stack([np.interp(t, stops, [rgb(c)[i] for _, c in P["sky"]]) for i in range(3)], -1)
    img = Image.fromarray(np.repeat(col[:, None, :], W, 1).astype(np.uint8), "RGB")

    def new():
        return Image.new("L", (W, W), 0)

    def poly(m, pts, v=255):
        ImageDraw.Draw(m).polygon([(x * SS, y * SS) for x, y in pts], fill=v)

    def disc(m, x, y, r, v=255):
        ImageDraw.Draw(m).ellipse([(x - r) * SS, (y - r) * SS, (x + r) * SS, (y + r) * SS], fill=v)

    def put(mask, color, outline=True):
        if ow and outline:
            fat = mask.filter(ImageFilter.GaussianBlur(ow * 0.6)).point(lambda v: 255 if v > 24 else 0)
            img.paste(C("line"), mask=fat)
        img.paste(color, mask=mask)

    for r, a in [(470, 12), (360, 18), (255, 26)]:      # halo rings around the fireball
        m = new(); disc(m, FIRE[0], FIRE[1], r, a); img.paste(C("glow"), mask=m)

    # ---------------- mushroom cloud: scalloped shape, stepped tones toward the fireball ----------------
    base, stem, cap = [], [], []
    for x in range(70, 960, 46):
        k = 1 - abs(x - 512) / 470
        base.append((x + rnd.uniform(-8, 8), 786 - 10 * k, 26 + 30 * k + rnd.uniform(-4, 4)))
    for i, y in enumerate(range(395, 790, 44)):
        w = 30 + (y - 395) * 0.09
        stem.append((512 + (w if i % 2 else -w), y, 40 + (y - 395) * 0.035))
        stem.append((512, y, 42 + (y - 395) * 0.05))
    for i in range(16):
        a = 2 * math.pi * i / 16 + 0.2
        cap.append((512 + math.cos(a) * 218, 258 + math.sin(a) * 80, rnd.uniform(58, 80)))
    cap += [(512, 258, 150), (415, 252, 112), (609, 252, 112), (512, 172, 92), (446, 190, 72), (578, 190, 72)]
    for i in range(-4, 5):
        cap.append((512 + i * 70, 348 - abs(i) * 4, 46 - abs(i) * 3))

    def tones(bumps, reach, outline=True):
        for k, tone in enumerate(P["cloud"]):
            m = new()
            for (x, y, r) in bumps:
                d = math.hypot(x - FIRE[0], y - FIRE[1])
                if d > reach[k]:
                    continue
                f = 0.11 * k
                disc(m, x + (FIRE[0] - x) * f, y + (FIRE[1] - y) * f, r * (1 - 0.2 * k))
            put(m, rgb(tone), outline and k == 0)

    INF = 1e9
    tones(base, [INF, INF, 0, 0, 0])
    gm = new(); poly(gm, [(0, 786), (S, 786), (S, S), (0, S)]); img.paste(C("ground"), mask=gm)
    gg = new(); ImageDraw.Draw(gg).ellipse([150 * SS, 770 * SS, 874 * SS, 850 * SS], fill=255)
    img.paste(C("ground_glow"), mask=ImageChops.multiply(gg, gm))
    tones(stem, [INF, INF, 250, 150, 0])
    tones(cap, [INF, INF, 300, 215, 0])
    core = new(); disc(core, 512, 262, 62); disc(core, 468, 272, 40); disc(core, 556, 272, 40)
    img.paste(rgb(P["cloud"][4]), mask=core)

    # ---------------- building pieces ----------------
    def piece(shapes, cx, cy, deg, outline=True):
        """shapes: [(points around the piece's own centre, palette key)]; the first is the silhouette."""
        a = math.radians(deg); ca, sa = math.cos(a), math.sin(a)
        tr = lambda pts: [(cx + x * ca + y * sa, cy - x * sa + y * ca) for x, y in pts]
        sil = new(); poly(sil, tr(shapes[0][0])); put(sil, C(shapes[0][1]), outline)
        for pts, key in shapes[1:]:
            m = new(); poly(m, tr(pts)); img.paste(C(key), mask=ImageChops.multiply(m, sil))

    def rect(x0, y0, x1, y1):
        return [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]

    def jagged(n, lo, hi):
        return [rnd.uniform(lo, hi) for _ in range(n)]

    def block(w, h, cx, cy, deg, jag=None):
        sil = rect(-w / 2, -h / 2, w / 2, h / 2)
        if jag:  # broken end
            xs = jagged(6, 0, w * 0.09)
            ys = [-h / 2 + h * i / 5 for i in range(6)]
            if jag == "r":
                sil = [(-w / 2, -h / 2)] + [(w / 2 - x, y) for x, y in zip(xs, ys)] + [(-w / 2, h / 2)]
            else:
                sil = [(w / 2, -h / 2)] + [(-w / 2 + x, y) for x, y in zip(xs, ys)][::1] + [(w / 2, h / 2)]
        side = 1 if FIRE[0] > cx else -1
        piece([(sil, "lite"),
               (rect(-w / 2, h * 0.12, w / 2, h / 2), "mid"),
               (rect(-w / 2, -h * 0.26, w / 2, -h * 0.18), "mid"),
               (rect(-w / 2, -h / 2, w / 2, -h / 2 + max(3, h * 0.1)), "rim")], cx, cy, deg)

    def column(w, h, cx, cy, deg, broken):
        side = 1 if FIRE[0] > cx else -1
        sil = rect(-w / 2, -h / 2, w / 2, h / 2)
        if broken:
            ys = jagged(7, 0, h * 0.14)
            sil = [(-w / 2, h / 2)] + [(-w / 2 + w * i / 6, -h / 2 + y) for i, y in enumerate(ys)] + [(w / 2, h / 2)]
        shade = rect(-w / 2, -h / 2, -w * 0.12, h / 2) if side > 0 else rect(w * 0.12, -h / 2, w / 2, h / 2)
        rim = rect(w / 2 - 7, -h / 2, w / 2, h / 2) if side > 0 else rect(-w / 2, -h / 2, -w / 2 + 7, h / 2)
        flutes = [(rect(x - 2, -h / 2, x + 2, h / 2), "dark") for x in (-w * 0.2, w * 0.14)]
        piece([(sil, "lite"), (shade, "mid")] + flutes + [(rim, "rim")], cx, cy, deg)

    def candle(w, h, cx, cy, deg, broken, up):
        if not broken:  # wick up to the entablature
            piece([(rect(-4, -h / 2 - 52, 4, -h / 2 + 4), "lite")], cx, cy, deg)
        sil = rect(-w / 2, -h / 2, w / 2, h / 2)
        if broken:
            ys = jagged(7, 0, h * 0.14)
            sil = [(-w / 2, h / 2)] + [(-w / 2 + w * i / 6, -h / 2 + y) for i, y in enumerate(ys)] + [(w / 2, h / 2)]
        side = 1 if FIRE[0] > cx else -1
        rim = rect(w / 2 - 7, -h, w / 2, h) if side > 0 else rect(-w / 2, -h, -w / 2 + 7, h)
        if up:
            shade = rect(-w / 2, -h, -w * 0.12, h) if side > 0 else rect(w * 0.12, -h, w / 2, h)
            piece([(sil, "lite"), (shade, "mid"), (rim, "rim")], cx, cy, deg)
        else:   # a down candle: black body with a light edge so it reads against the dark sky
            inner = [(x * (1 - 12 / w), y * (1 - 12 / h) + 0) for x, y in sil]
            piece([(sil, "lite"), (inner, "line"), (rim, "rim")], cx, cy, deg)

    sh = Image.new("L", (W // 4, W // 4), 0)                     # ground shadow under the building
    ImageDraw.Draw(sh).ellipse([170 * SS // 4, 860 * SS // 4, 854 * SS // 4, 960 * SS // 4], fill=120)
    img.paste((0, 0, 0), mask=sh.filter(ImageFilter.GaussianBlur(8)).resize((W, W), Image.BILINEAR))

    for k, w in enumerate([680, 630, 580]):                       # steps
        block(w, 28, 512, 906 - k * 26, 0)

    cols = [(-235, 280, 3, False), (-85, 200, 7, True), (90, 185, -9, True), (238, 280, -4, False)]
    for k, (dx, h, deg, br) in enumerate(cols):
        cx, cy = 512 + dx - deg * 1.6, 866 - h / 2
        if P["candles"]:
            hh = h - (60 if not br else 0)
            candle(62, hh, 512 + dx - deg * 1.2, 866 - hh / 2, deg, br, up=k in (0, 2))
        else:
            column(56, h, cx, cy, deg, br)
            if not br:
                block(82, 24, 512 + dx - deg * 4.5, 866 - h - 8, deg)

    block(290, 60, 372, 560, 5, "r")                              # entablature, split in two
    block(290, 60, 662, 536, -14, "l")

    def pediment(w, h, cx, cy, deg, left):
        sx = 1 if left else -1
        sil = [(-sx * w / 2, h / 2), (sx * w / 2, h / 2), (sx * w / 2, -h / 2)]
        inner = [(-sx * w * 0.22, h / 2 - 14), (sx * w / 2 - sx * 14, h / 2 - 14), (sx * w / 2 - sx * 14, -h * 0.16)]
        top = [(-sx * w / 2, h / 2), (sx * w / 2, -h / 2), (sx * w / 2, -h / 2 + 9), (-sx * w / 2 + sx * 20, h / 2)]
        piece([(sil, "lite"), (inner, "mid"), (top, "rim")], cx, cy, deg)
    pediment(270, 105, 362, 474, 9, True)
    pediment(270, 105, 690, 436, -22, False)

    # ---------------- BANK sign, hanging by one chain with the K snapped off ----------------
    SW, SH = 300, 92
    sp = Image.new("RGBA", (SW * SS, SH * SS), C("sign") + (255,))
    sd = ImageDraw.Draw(sp)
    sd.rectangle([5 * SS, 5 * SS, (SW - 5) * SS - 1, (SH - 5) * SS - 1], outline=C("sign_dark") + (255,), width=4 * SS)
    f = font(70 * SS)
    box = sd.textbbox((0, 0), "BANK", font=f)
    tx, ty = (SW * SS - (box[2] - box[0])) / 2 - box[0], (SH * SS - (box[3] - box[1])) / 2 - box[1]
    sd.text((tx, ty), "BANK", font=f, fill=C("text") + (255,))
    kx = (tx + sd.textlength("BAN", font=f)) / SS + 1
    brk = [(kx + 6, 0), (kx - 5, SH * 0.3), (kx + 8, SH * 0.55), (kx - 1, SH)]
    cut = Image.new("L", sp.size, 0)
    ImageDraw.Draw(cut).polygon([(x * SS, y * SS) for x, y in [(0, 0)] + brk + [(0, SH)]], fill=255)
    main = sp.copy(); main.putalpha(cut)
    chunk = sp.copy(); chunk.putalpha(ImageChops.invert(cut))
    chunk = chunk.crop((int((kx - 8) * SS), 0, SW * SS, SH * SS))

    def paste_rot(p, cx, cy, deg):
        p = p.rotate(deg, expand=True, resample=Image.BICUBIC)
        m = new(); m.paste(p.split()[3], (int(cx * SS - p.width / 2), int(cy * SS - p.height / 2)))
        if ow:
            img.paste(C("line"), mask=m.filter(ImageFilter.GaussianBlur(ow * 0.6)).point(lambda v: 255 if v > 24 else 0))
        img.paste(p.convert("RGB"), (int(cx * SS - p.width / 2), int(cy * SS - p.height / 2)), p.split()[3])

    scx, scy, sdeg = 412, 668, -28
    a = math.radians(sdeg)
    lx = scx + (-SW / 2) * math.cos(a) + (-SH / 2) * math.sin(a)
    ly = scy - (-SW / 2) * math.sin(a) + (-SH / 2) * math.cos(a)
    d = ImageDraw.Draw(img)
    link = C("rim") if style == "silhouette" else C("line")
    for i in range(8):                                             # chain
        tt = i / 7; px = 300 + (lx + 16 - 300) * tt; py = 590 + (ly + 8 - 590) * tt
        d.ellipse([(px - 7) * SS, (py - 5) * SS, (px + 7) * SS, (py + 5) * SS], outline=link, width=3 * SS)
    for i in range(4):                                             # snapped chain on the other side
        px, py = 470 + i * 2, 582 + i * 10
        d.ellipse([(px - 6) * SS, (py - 5) * SS, (px + 6) * SS, (py + 5) * SS], outline=link, width=3 * SS)
    paste_rot(main, scx, scy, sdeg)
    paste_rot(chunk, 588, 748, -38)

    # ---------------- debris and embers ----------------
    for _ in range(16):
        ang = rnd.uniform(math.pi * 1.08, math.pi * 1.92); r = rnd.uniform(230, 450)
        px, py = 512 + math.cos(ang) * r, 730 + math.sin(ang) * r * 0.85
        s = rnd.uniform(9, 20); n = rnd.choice([3, 4])
        pts = [(math.cos(k * 2 * math.pi / n) * s * rnd.uniform(0.6, 1.1),
                math.sin(k * 2 * math.pi / n) * s * rnd.uniform(0.6, 1.1)) for k in range(n)]
        piece([(pts, "mid" if style != "silhouette" else "lite"), ([pts[0], pts[1], (0, 0)], "rim")],
              px, py, rnd.uniform(0, 360))
    em = new()
    for _ in range(26):
        disc(em, rnd.gauss(512, 240), rnd.uniform(120, 760), rnd.uniform(2, 4.5))
    img.paste(rgb(P["cloud"][3]), mask=em)

    # ---------------- squircle and drop shadow ----------------
    if bleed:
        return img.resize((S, S), Image.LANCZOS)
    m = 100
    art = img.resize((S - 2 * m, S - 2 * m), Image.LANCZOS).convert("RGBA")
    mask = Image.new("L", (W, W), 0)
    ImageDraw.Draw(mask).rounded_rectangle([m * SS, m * SS, (S - m) * SS, (S - m) * SS], radius=185 * SS, fill=255)
    mask = mask.resize((S, S), Image.LANCZOS)
    out = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    out.paste(art, (m, m)); out.putalpha(ImageChops.multiply(out.split()[3], mask))
    shd = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    ImageDraw.Draw(shd).rounded_rectangle([m, m + 14, S - m, S - m + 14], radius=185, fill=(0, 0, 0, 110))
    return Image.alpha_composite(shd.filter(ImageFilter.GaussianBlur(18)), out)


def install(style):
    apps = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
    full, mac = build(style, bleed=True), build(style)
    at = lambda *p: os.path.join(apps, *p)
    mac.save(at("apple", "Resources", "AppIcon.icns"))
    for n in (256, 512, 1024):                                     # (the iPhone's asset catalog links to the 1024)
        full.resize((n, n), Image.LANCZOS).save(at("shared", f"icon-{n}.png"))
    full.save(at("windows", "Chartizer", "chartizer.ico"), sizes=[(n, n) for n in (16, 24, 32, 48, 64, 128, 256)])
    for name, n in [("mdpi", 48), ("hdpi", 72), ("xhdpi", 96), ("xxhdpi", 144), ("xxxhdpi", 192)]:
        full.resize((n, n), Image.LANCZOS).save(at("android", "app", "src", "main", "res", f"mipmap-{name}", "ic_launcher.png"))


if __name__ == "__main__":
    args = sys.argv[1:]
    if args and args[0] == "--install":
        install(args[1] if len(args) > 1 else "ink")
    else:
        build(args[1] if len(args) > 1 else "ink").save(args[0] if args else "/tmp/chartizer_icon_1024.png")
