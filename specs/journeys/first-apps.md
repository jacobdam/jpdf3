# Journeys: first apps

Area `FA`. PLAN §8 M1 (first apps, #1051): a thin viewer end to end in both apps, on the
interfaces later milestones extend, with partial implementations. Format: ops/judge/CONTRACT.md §4.

Shared rules for every journey in this file:
- "Fixture" means a PDF we generate in the test harness (never a corpus file).
- Content the first apps don't implement yet (images, shadings, functions, fonts other than
  TrueType) is drawn as a visible placeholder and reported by the engine as unsupported, never
  silently left out or misdrawn.
- Web: files are opened from the local disk and never leave the device (PLAN R11).

## J-FA-01: Open, read, annotate, undo and save a simple PDF in the first apps
- milestone: M1
- platform: web, macos
- test: e2e.web.fa_first_apps, e2e.macos.fa_first_apps

Steps: open a 3-page fixture (Flate-compressed content streams; page 1: a filled and a stroked
path in DeviceRGB, a line of text in an embedded TrueType font, a line in a non-embedded
standard 14 font; page 2: a DeviceCMYK fill and an image; page 3: an axial shading) through
the file dialog → the page list shows 3 pages → page 1 renders: the paths in their colors, the
TrueType line in its own glyphs, the standard 14 line in the bundled fallback font at the
PDF's glyph widths → scroll to page 2 → the CMYK fill renders, the image is a placeholder box
with an "unsupported" marker → page 3 → the shading is drawn flat with the marker → zoom in
and out by the fixed steps → each step re-renders from the engine → add a square annotation on
page 1 → it renders → undo → it is gone → redo → it is back → save → the original file's bytes
are an exact prefix of the saved file, `qpdf --check` (an external program) passes → close
and reopen the saved file → the annotation is there and renders in MuPDF and Poppler.
Error branch: open a fixture that is not a PDF → a typed error is shown and the app stays
usable; open a fixture larger than the engine's resident cap (ADR 0042) → page 1 renders with
engine memory under its `Limits` bound.
