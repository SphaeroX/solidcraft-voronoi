"""Makes the small pictures of the dialogs. usage: python make_pictures.py FOLDER_WITH_STYLE_PPM"""
import glob, os, sys
from PIL import Image, ImageChops, ImageDraw
pkg = os.path.join(os.path.dirname(os.path.abspath(__file__)), "package", "voronoi")
for f in glob.glob(os.path.join(sys.argv[1], "*.ppm")):
    im = Image.open(f).convert("RGB")
    box = ImageChops.difference(im, Image.new("RGB", im.size, im.getpixel((0, 0)))).getbbox()
    c = ((box[0] + box[2]) // 2, (box[1] + box[3]) // 2); r = max(box[2] - box[0], box[3] - box[1]) // 2 + 10
    im = im.crop((c[0] - r, c[1] - r, c[0] + r, c[1] + r)).resize((192, 192), Image.LANCZOS)
    im.quantize(64).save(os.path.join(pkg, "style-" + os.path.basename(f).split(".")[0] + ".png"), optimize=True)
for k, c in {"white": "#ece8df", "black": "#26282b", "gold": "#d8a847", "bronze": "#9a6a3c", "silver": "#c9ccd1", "terracotta": "#b9603f", "sage": "#8fa58c"}.items():
    im = Image.new("RGBA", (128, 128), (0, 0, 0, 0)); ImageDraw.Draw(im).rounded_rectangle((2, 2, 125, 125), 24, fill=c)
    im.resize((64, 64), Image.LANCZOS).save(os.path.join(pkg, "color-" + k + ".png"), optimize=True)
# pictures of the face styles: PNG tiles in the folder given second
for f in glob.glob(os.path.join(sys.argv[2], "*.png")) if len(sys.argv) > 2 else []:
    im = Image.open(f).convert("RGB"); w, h = im.size
    im = im.crop((w * 12 // 100, h * 12 // 100, w * 88 // 100, h * 88 // 100)).resize((192, 192), Image.LANCZOS)
    im.quantize(64).save(os.path.join(pkg, "face-" + os.path.basename(f)), optimize=True)
