"""Mac installer window: dmgbuild settings, which also draw the pixel art background. build.sh runs it from the repository root."""
import random, tempfile
from PIL import Image, ImageDraw
W, H = 330, 210                      # in art pixels, one is 2x2 points
APP, DIR, Y = 85, 245, 103           # icon centres
C = lambda h: tuple(bytes.fromhex(h))
FONT = open("assets/font.bin", "rb").read()
BAYER = (0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5)
im = Image.new("RGB", (W, H)); px = im.load(); d = ImageDraw.Draw(im); rnd = random.Random(35)
box = lambda x, y, w, h, c: d.rectangle((x, y, x + w - 1, y + h - 1), fill=C(c) if isinstance(c, str) else c)
def text(x, y, s, k, c):             # x is the middle
    g = [ord(a) - 32 for a in s]; x -= sum(FONT[1 + a] for a in g) * k // 2
    for a in g:
        o = 96 + sum(FONT[1:1 + a]) * 4
        for i in range(FONT[1 + a]):
            bits = int.from_bytes(FONT[o + i * 4:o + i * 4 + 4], "little")
            for r in range(FONT[0]):
                if bits >> r & 1: box(x + i * k, y + r * k, k, k, c)
        x += FONT[1 + a] * k
def panel(x, y, w, h, c):            # a rectangle with the corners nibbled off
    box(x + 2, y, w - 4, h, c); box(x, y + 2, w, h - 4, c); box(x + 1, y + 1, w - 2, h - 2, c)

sky = [C(c) for c in ("140e32", "1e1446", "2d1b4e", "46286a", "643282", "8c4696")]
for y in range(H):
    for x in range(W):
        t = y / 176 * (len(sky) - 1); i = min(int(t), len(sky) - 2)
        px[x, y] = sky[i + (t - i > (BAYER[y % 4 * 4 + x % 4] + .5) / 16)]
for _ in range(70):
    x, y, c = rnd.randrange(W), rnd.randrange(120), rnd.choice(("ffffff", "9a8cc8", "fbeec0"))
    if y > 54 or not 24 < x < 302: px[x, y] = C(c)  # none behind the words
for x, y in ((14, 30), (270, 58), (146, 60), (28, 66)):
    box(x - 2, y, 5, 1, "fbeec0"); box(x, y - 2, 1, 5, "fbeec0")
d.ellipse((290, 46, 314, 70), fill=C("fbeec0")); [box(x, y, w, w, "e6cf9c") for x, y, w in ((296, 52, 4), (305, 58, 3), (299, 63, 2))]
for base, amp, step, c in ((166, 14, 23, "3a2068"), (180, 9, 17, "26154c"), (192, 5, 11, "170f36")):
    a = [base - rnd.randrange(amp) for _ in range(W // step + 3)]
    for x in range(W):
        f = x % step / step; box(x, round(a[x // step] * (1 - f) + a[x // step + 1] * f) // 2 * 2, 1, H, c)

text(W // 2 + 1, 8, "RG35XX CAST", 2, "6a48c0"); text(W // 2, 7, "RG35XX CAST", 2, "ffffff")
for x in (APP, DIR):
    panel(x - 40, Y - 38, 80, 88, "6a48c0"); panel(x - 38, Y - 36, 76, 84, "1e1648"); panel(x - 36, Y + 30, 72, 13, "dedbec")  # Finder writes the names in black here
for i, c in enumerate(("46286a", "8c4696", "c8648c", "f7cf5f")): box(139 + i * 9, Y - 4, 6, 8, c)
for i in range(12): box(175 + i, Y - 12 + i, 2, 24 - 2 * i, "f7cf5f")
im = im.resize((W * 2, H * 2), Image.NEAREST); d = ImageDraw.Draw(im)
text(W, 84, "Drag the app onto Applications", 1, "f7cf5f")
out = tempfile.mkdtemp()
for k, n in ((1, "bg.png"), (2, "bg@2x.png")): im.resize((W * 2 * k, H * 2 * k), Image.NEAREST).save(f"{out}/{n}", dpi=(72 * k, 72 * k))

background = out + "/bg.png"
files = ["RG35XX Cast.app"]; symlinks = {"Applications": "/Applications"}; hide_extension = files
icon = "RG35XX Cast.app/Contents/Resources/icon.icns"
icon_locations = {files[0]: (APP * 2, Y * 2 - 4), "Applications": (DIR * 2, Y * 2 - 4)}
icon_size = 112; text_size = 13; format = "UDZO"; filesystem = "HFS+"
window_rect = ((200, 160), (W * 2, H * 2)); default_view = "icon-view"
show_status_bar = show_tab_view = show_toolbar = show_pathbar = show_sidebar = False
