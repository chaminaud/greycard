# §1053. JPEG XL, opened and exported (2026-12-25)

*2026-12-25*

A `.jxl` opens as a picture, and the export writes one, lossy and
lossless. Two crates do it, one a side, both pure Rust.

## Why these two

**`jxl` 0.8.0 (jxl-rs) opens them.** It is the JPEG XL project's own
decoder. jxl-oxide was already in the tree under rawler, for the tiles
of a DNG, but it drew one file in our trial wrong, a file jxl-rs and
libjxl agree on, and it is slower. It stays for rawler alone. The cost
is a second decoder in the program.

**`jixel` 0.5.17 writes them.** It is the one encoder in Rust with a
lossy mode worth having: over twelve developed frames its files were 0.42
of our JPEG's size at the same SSIMULACRA2. libjxl is C++ and jpegxl-rs
wraps it. Our own port of libjxl-tiny worked, and wrote files 18 to 33%
larger, with no lossless.

The risks are plain. jixel is seven months old, has one author, and
releases about twice a week; its favorite metric is the one we scored by. So both
crates are pinned to the patch, a new version comes in only with the
round trips passing, and a panic in either is a file that did not open or
an export that failed, said so. The two decode and encode against each
other in the tests, one project's reader on the other's files.

We take jixel without its `extraslow` and `splines` features, which add
two crates and nothing we use.

## Opening

`picture::jxl::Decoder` stands beside the image crate's decoders behind
`picture_decoder`, so thumbnails, bursts, and the develop read a JPEG XL
as they read a PNG.

- **Color.** A file may name its space instead of carrying a profile; we
  make a profile of the name. A lossy file is coded in XYB, from which
  the decoder can go to any space it can name. Under a profile it cannot
  name it offers sRGB, so there we ask for linear floats, where a color
  past sRGB is a value under zero and nothing is lost.
- **Grey** under a curve other than sRGB's comes in as floats, out of its
  curve, where a grey PNG's profile is still not read.
- **Floats** come out of their curve in the decoder, since everything
  here takes a float for linear.
- **Orientation** is the codestream's. The format says to ignore the
  EXIF's, and `cjxl` copies it over, so using both turned a picture
  twice.
- **PQ and HLG** are refused, as a HEIF's are, and such a file is no frame
  of its folder. CMYK is refused. An animation is its first frame, and an
  alpha is dropped.
- **EXIF and XMP** are boxes. `cjxl` puts them under Brotli, so we unpack
  that with the `brotli-decompressor` already in the tree. jxl-rs can do it,
  but by its next major version, which would be a second copy.

What a file is held to:

- **Size.** 500 megapixels, as every picture is, before a pixel is
  allocated, and every frame in it to the picture's own size.
- **Memory.** Half the machine's, the picture counted, or it is refused
  before its decode, opened by hand or in the background. What it will hold
  is counted from its frames' headers: 24 bytes a pixel beside the picture
  for a file of one frame (8 a sample, an alpha's too), 12 more (4 a sample)
  for each frame kept for a later one to build on, 72 for the four there may
  be, 512 bytes a patch, a piece of a kept frame drawn again, and 2 MB a
  thread. These are what we count, not a ceiling the decoder keeps to: we
  measured 1 to 12 bytes a pixel for photographs of one frame, 64 with four
  kept. The background's memory gate uses the same count. An ordinary file of 155
  megapixels counts 4.6 GB, within the half of a 16 GB machine.
- **Frames.** 256 before the first one shown, and in each a patch for every
  eight pixels. The densest page of text we made has one for every forty.
- **Time.** Half a minute and a quarter of a second a megapixel, and five
  seconds for one of many frames, then it is given up on. A 20 MP photograph
  takes a fifth of a second at most here.
- **Metadata.** Unpacked into at most 16 MB, by the format's own Brotli,
  whose window is at most 16 MB too: 64 MB held at the peak. Any other is
  no metadata.

## Exporting

**One entry, 16 bits, and Quality 100 is lossless.** Lossy JPEG XL has no
real bit depth, and a lossless file at 16 bits is what would replace a
TIFF; at 0.60 of its size. Lossless at the top of the slider needs no new
word, and there is nothing else for 100 to mean.

**Up to 95, a Quality scores as our JPEG at the same Quality does.**
jixel's own scale is libjxl's, on which 75 scored well under a JPEG's 75
and 95 over its 95. The trial scored jixel at distances 0.5, 1, 2, and 3.
Read between those, the distances that match the JPEG at 75, 85, 92, and
95 are 1.4, 1.0, 0.63, and 0.43, the last past the closest scored, and
`0.145 (100 - q)^0.7` passes within 0.04 of all four.

**Over 95 it goes closer than the score asks**, to 0.1 at 98 and 0.05, the
closest jixel goes, at 99. SSIMULACRA2 hardly sees color noise, and jixel's
Fast drops it at any distance but that last: on fine 2% color noise 35 dB
from 0.45 down to 0.1, and 43 at 0.05, where our JPEG at 99 is 46. The
middle 2000 by 1400 of the trial's twelve frames, PSNR and color detail
kept, on average:

| Quality | JPEG | JPEG XL | Color detail kept | Size of the JPEG's |
|---|---|---|---|---|
| 90 | 40.7 dB | 39.8 dB | 0.38 | 0.51 |
| 95 | 43.0 dB | 41.4 dB | 0.47 | 0.47 |
| 98 | 46.0 dB | 47.1 dB | 0.54 | 0.76 |
| 99 | 47.6 dB | 51.3 dB | 0.72 | 0.90 |

So up to 95 a preset changed from JPEG to JPEG XL halves its size, keeps
black and white grain, and smooths fine color noise. The three frames with
the most of it are 1 to 3 dB under the JPEG at 90, 3 to 5 at 95, 2 to 6 at
98, and at most 1.3 at 99.

**Color.** sRGB, Display P3, and Rec.2020 are named in the header, and
their lossy files are XYB. The other spaces and a profile from a file have
no name jixel can write (it names no plain gamma, though the format can),
so they carry the ICC profile, and their lossy files are coded in YCbCr in
their own values. An XYB file under a profile would need a color engine in
every reader, and jixel would read the values as sRGB's. The header always
says the color, so the Embed profile switch stands on, as it does outside
sRGB.

**Metadata** goes in as the EXIF and XMP boxes, unpacked.

**Speed and memory**, a synthetic frame, release build, eight threads, the
render's own samples included in the peak:

| | JPEG 92 | TIFF 16-bit | JPEG XL 92 | JPEG XL 100 |
|---|---|---|---|---|
| 24 MP | 0.30 s, 211 MiB | 0.31 s, 430 MiB | 0.59 s, 505 MiB | 0.59 s, 1.7 GiB |
| 45 MP | 0.55 s, 391 MiB | 0.61 s, 785 MiB | 1.0 s, 897 MiB | 1.0 s, 3.1 GiB |
| 102 MP | 1.2 s, 881 MiB | 1.3 s, 1.7 GiB | 2.2 s, 1.9 GiB | 2.2 s, 7.1 GiB |

Lossless holds about 12 times the pixels, whatever the threads, and lossy 3 to
4. The writer's reckoning counts 13 and 5, so a set waits for room; one frame too big for the
machine is still begun.

## Not done

- An HDR export, and opening PQ or HLG.
- Lossless at 8 bits, which would need a control.
- Named gammas for Adobe RGB, ProPhoto RGB, and grey, in place of their
  profiles.
- A thumbnail from a file's own preview or its first pass: it is decoded
  whole.
- Color noise under 99. jixel's Medium keeps little more for four times the
  wait; libjxl keeps it at the same distance. High ISO in a lossy file wants
  looking at by eye.
- Refusing a lossless frame the machine has no memory for.
