# Raised cents and sideways text

One drawn receipt (invented shop) whose cents are small and raised, as PDF from three programs and as a picture. The PDFs also have
"Original 77.10" on its side at the edge. `generate.py` writes them; the text of `fpdf2.pdf`, `chrome.pdf` and the
picture is set in DejaVu Sans.

`raised-cents-with-header.png` is the same picture with a folio and a date above the prices.

`quantities.pdf` and `quantities.png` are rows with a quantity and a smaller price one blank behind it.

`without-dollars.png` has raised cents of 0.7 of the size, once without a currency and once with "€" behind.

`old-style-figures.png` is set in Georgia, whose digits have several heights. The engine reads "12" with raised "46" as "1246" there, and
only the other rows show that cents are missing.
