"""Writes the files of this directory: `python generate.py path/to/DejaVuSans.ttf path/to/chrome`.

Needs reportlab, fpdf2 and Pillow. The PDFs named after a program hold one receipt with raised cents and sideways text
beside it. The files named quantities have a quantity and a smaller price one blank apart, each word placed by itself.
without-dollars.png has raised cents of 0.7 of the size, once without a currency and once with "€" behind.
"""

import base64
import datetime
import pathlib
import subprocess
import sys
import tempfile

from fpdf import FPDF
from PIL import Image, ImageDraw, ImageFont
from reportlab.pdfgen import canvas

FONT, CHROME = sys.argv[1:3]
HERE = pathlib.Path(__file__).parent
TITLE = "TIENDA LA ESQUINA"
ROWS = [("Coffee", "3", "50"), ("Bread", "12", "25"), ("Butter", "4", "99"), ("Total", "20", "74")]
SIDE = "Original 77.10"
QUANTITIES = [("Milk", "2", "12.50"), ("Table", "4", "12.50"), ("No.", "3", "1,250.00")]
WITHOUT_DOLLARS = [("Te", "2,", "10", ""), ("Pan", "5,", "20", ""), ("Agua", "7", "10", ""), ("Leche", "7", "10", " €")]
# Size and rise of the cents, in parts of the size of the amount.
SMALL, RISE = 0.55, 0.32


def reportlab():
    page = canvas.Canvas(str(HERE / "reportlab.pdf"), pagesize=(300, 260), invariant=1)
    page.setFont("Helvetica", 14)
    page.drawString(40, 220, TITLE)
    for i, (name, whole, cents) in enumerate(ROWS):
        y = 180 - 26 * i
        page.setFont("Helvetica", 14)
        page.drawString(40, y, name)
        page.drawRightString(220, y, "$" + whole)
        page.setFont("Helvetica", 14 * SMALL)
        page.drawString(220, y + 14 * RISE, cents)
    page.translate(270, 90)
    page.rotate(90)
    page.setFont("Helvetica", 12)
    page.drawString(0, 0, SIDE)
    page.save()


def fpdf():
    page = FPDF(unit="pt", format=(300, 260))
    page.set_creation_date(datetime.datetime(2026, 1, 1, tzinfo=datetime.UTC))
    page.add_page()
    page.add_font("D", fname=FONT)
    page.set_font("D", size=14)
    page.text(40, 40, TITLE)
    for i, (name, whole, cents) in enumerate(ROWS):
        y = 80 + 26 * i
        page.set_font("D", size=14)
        page.text(40, y, name)
        page.text(220 - page.get_string_width("$" + whole), y, "$" + whole)
        page.set_font("D", size=14 * SMALL)
        page.text(220, y - 14 * RISE, cents)
    page.set_font("D", size=12)
    with page.rotation(270, 262, 70):
        page.text(262, 70, SIDE)
    page.output(str(HERE / "fpdf2.pdf"))


def chrome():
    font = base64.b64encode(pathlib.Path(FONT).read_bytes()).decode()
    rows = "".join(f"<tr><td>{n}<td class=p>${w}<sup>{c}</sup></tr>" for n, w, c in ROWS)
    html = f"""<meta charset=utf-8><style>
        @font-face {{ font-family: D; src: url(data:font/ttf;base64,{font}) }}
        @page {{ size: 300pt 260pt; margin: 20pt }}
        body {{ font: 14pt D; margin: 0 }} td {{ padding: 3pt 0; width: 90pt }} .p {{ text-align: right }}
        .s {{ position: absolute; left: 220pt; top: 40pt; font-size: 12pt; writing-mode: vertical-rl }}
        </style>{TITLE}<table>{rows}</table><div class=s>{SIDE}</div>"""
    with tempfile.TemporaryDirectory() as directory:
        source = pathlib.Path(directory) / "receipt.html"
        source.write_text(html)
        options = ["--headless", "--disable-gpu", "--no-pdf-header-footer", f"--user-data-dir={directory}/profile"]
        target = f"--print-to-pdf={HERE / 'chrome.pdf'}"
        subprocess.run([CHROME, *options, target, str(source)], check=True, capture_output=True, timeout=300)


def picture():
    image = Image.new("L", (700, 420), 255)
    draw = ImageDraw.Draw(image)
    large, small = (ImageFont.truetype(FONT, size) for size in (34, 19))
    draw.text((60, 60), TITLE, font=large, anchor="ls")
    for i, (name, whole, cents) in enumerate(ROWS):
        y = 130 + 70 * i
        draw.text((60, y), name, font=large, anchor="ls")
        draw.text((590, y), "$" + whole, font=large, anchor="rs")
        # The tops of the digits are level.
        draw.text((591, y - 11), cents, font=small, anchor="ls")
    image.save(HERE / "raised-cents.png", optimize=True)


def quantities():
    page = canvas.Canvas(str(HERE / "quantities.pdf"), pagesize=(300, 260), invariant=1)
    page.setFont("Helvetica", 14)
    page.drawString(40, 220, TITLE)
    image = Image.new("L", (700, 350), 255)
    draw = ImageDraw.Draw(image)
    large, small = (ImageFont.truetype(FONT, size) for size in (34, 27))
    draw.text((60, 60), TITLE, font=large, anchor="ls")
    for i, (name, quantity, price) in enumerate(QUANTITIES):
        y = 180 - 26 * i
        page.setFont("Helvetica", 14)
        page.drawString(40, y, name)
        page.drawString(160, y, quantity)
        page.setFont("Helvetica", 11)
        page.drawString(160 + page.stringWidth(quantity + " ", "Helvetica", 14), y, price)
        y = 130 + 70 * i
        draw.text((60, y), name, font=large, anchor="ls")
        draw.text((400, y), quantity, font=large, anchor="ls")
        draw.text((400 + draw.textlength(quantity + " ", font=large), y), price, font=small, anchor="ls")
    page.save()
    image.save(HERE / "quantities.png", optimize=True)


def without_dollars():
    image = Image.new("L", (700, 370), 255)
    draw = ImageDraw.Draw(image)
    large, small = (ImageFont.truetype(FONT, size) for size in (34, 24))
    draw.text((60, 60), TITLE, font=large, anchor="ls")
    for i, (name, whole, cents, currency) in enumerate(WITHOUT_DOLLARS):
        y = 130 + 60 * i
        draw.text((60, y), name, font=large, anchor="ls")
        left = 560 - draw.textlength(cents, font=large if whole.endswith(",") else small)
        draw.text((left, y), whole, font=large, anchor="rs")
        if whole.endswith(","):
            draw.text((left, y), cents, font=large, anchor="ls")
        else:
            draw.text((left + 1, y - 7), cents, font=small, anchor="ls")
        draw.text((560, y), currency, font=large, anchor="ls")
    image.save(HERE / "without-dollars.png", optimize=True)


for write in (reportlab, fpdf, chrome, picture, quantities, without_dollars):
    write()
