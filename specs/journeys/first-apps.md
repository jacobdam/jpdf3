# Journeys: first apps

Area `FA`. PLAN §8 M1 (first apps, #1051): a thin viewer end to end in both apps, on the
interfaces later milestones extend, with partial implementations. Format: ops/judge/CONTRACT.md §4.

Shared rules for every journey in this file:
- "Fixture" means a PDF we generate in the test harness (never a corpus file).
- Content the first apps don't implement yet (images, shadings, functions, fonts other than
  TrueType) is drawn as a visible placeholder and reported by the engine as unsupported, never
  silently left out or misdrawn. One exception: a non-embedded standard 14 font is drawn in the
  bundled fallback font, each glyph advanced by the font dictionary's `/Widths` entry, or by the
  fallback font's own advance when the dictionary has no `/Widths` (ADR 0051 point 4), not as a
  placeholder.
- Web: files are opened from the local disk and never leave the device (PLAN R11).

## J-FA-01: Open, read, annotate, undo and save a simple PDF in the first apps
- milestone: M1
- platform: web, macos
- test: e2e.web.fa_first_apps, e2e.macos.fa_first_apps

Steps: open a 3-page fixture (Flate-compressed content streams; page 1: a rectangle filled in
DeviceRGB 1 0 0 and a rectangle stroked in DeviceRGB 0 0 1, a line of text in an embedded TrueType
font, a line in the non-embedded standard 14 font Helvetica whose font dictionary carries `/Widths`,
which differ from the bundled fallback font's own advance on at least one glyph before the line's
last, by enough to move each later glyph at least 2 pixels at 72 dpi; page 2: a rectangle filled in
DeviceCMYK 0 0 1 0 and an image; page 3: an axial shading from DeviceRGB 0 1 0 to 0 0 1) through the
file dialog → the page list shows 3 pages → page 1's render at 72 dpi matches page 1's reference
render (below) within the render-ratchet tolerance: the red fill, the blue stroke, the TrueType line
in its own glyphs and the Helvetica line in the bundled fallback font with each glyph advanced by
its `/Widths` entry → scroll to page 2 → the CMYK rectangle renders yellow and the image's area is a
placeholder box with an "unsupported" marker → page 3 → the shading's area is a placeholder box with
the marker → back on page 1, Actual Size (100%), then Zoom In → the zoom indicator shows a
percentage z above 100 and page 1's rendered width is its 100% width × z / 100 (±1 px) → Zoom Out →
the indicator shows 100% and page 1 has its 100% width again → add a square annotation on page 1 →
it renders → undo → it is gone → redo → it is back → save → the original file's bytes are an exact
prefix of the saved file, the annotation has an `/AP /N` appearance stream, `qpdf --check` (an
external program) reports no errors → close and reopen the saved file → the annotation is there, and
in the MuPDF and Poppler renders of page 1 at 72 dpi the annotation's `/Rect` area matches our
render within the render-ratchet tolerance.
Reference render: page 1's reference render is MuPDF's (`mutool draw`, an external program)
render at 72 dpi, made in the test run, of a twin of page 1 generated with the fixture, in which
the Helvetica line's font is the bundled fallback font embedded with the same `/Widths` (ADR 0051
point 20), so our renderer is never its own reference.
Error branch: open a fixture that is not a PDF → a typed error is shown and the app stays
usable; open a 1-page fixture of exactly 134,217,728 bytes (128 MiB), twice the 64 MiB default
of the engine's resident cap `Limits::max_resident_file_bytes` (ADR 0045 point 8; M1's apps send
no `Limits` overrides, ADR 0051 point 12), whose page 1 has `/MediaBox [0 0 612 792]` and the
content `1 0 0 rg 100 100 200 100 re f`, and in which one stream object no page references pads
the file to that size → the page list shows 1 page and page 1's render at 72 dpi (612 × 792
pixels, (column, row) from the top left) has pixel (200, 642) red and (50, 50) white, each channel
within the render-ratchet tolerance's per-channel delta → a `MemoryStats` request through the
binding (ADR 0051 point 12) after that render reports peak allocator bytes below 134,217,728, so
the engine never held the whole file. Opening and rendering page 1 reads only a few chunks, far
below the cap, so this branch checks that the file is read lazily, not the cap's eviction (ADR
0045's Verification tests that at the engine).
