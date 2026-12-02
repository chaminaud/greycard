# Where greycard fits

A raw editor that works on the light the camera caught, keeps your
folders in charge, and runs on Linux, macOS and Windows. This page
says what the other editors chose and what greycard does differently,
and ends with what is built and what is planned. Updated for 0.13.0,
November 2026.

## The short version

Two choices shape every raw editor: whether the numbers in the
pipeline mean light in the scene or brightness on a screen, and
whether the truth about your photographs lives in your folders or in
the program's database.

greycard chooses light and folders. The pipeline is scene-referred
and color managed from the decoder to the display, so a stop of
exposure is a stop and highlights keep their color. It can learn your
camera's own rendering from the JPEG inside your raws and lay it on
as a look. The library indexes your folders without owning them and
keeps working when a drive is unplugged or a shoot lives on a NAS. It
is GPL-3.0-or-later, so the best published algorithms are ported with
attribution, and its learned tools run on your machine.

It is not a Lightroom clone. It is the editor we wanted and could not
find: Lightroom's library and culling pace, Capture One's color,
DxO's denoising, darktable's pipeline, RawTherapee's demosaic and
detail work, in one, for free. We edit our own shoots in it, so what
gets fixed first is what gets in the way of a real edit. It is not
the most complete editor yet.

## Two ideas behind the field

**Scene-referred or display-referred.** Scene-referred numbers stand
for light: mid grey is 0.18, a highlight can be forty, and doubling
is one stop everywhere. Exposure is a multiply, white balance and
highlight recovery work on real light, and the curve comes last.
Display-referred numbers have the curve already applied, so every
control after it works on bent values: exposure misbehaves above the
midtones and saturation shifts hue with brightness. Display-referred
was the right call in 2003, when the reference was a print, and the
editors from that era stay on it because every saved edit must keep
rendering the same. The editors that started after 2015 are
scene-referred, and their problem is making a correct curve feel as
immediate as the sliders people learned on. That is the gap greycard
works in.

**The catalog as truth, or as cache.** Lightroom's catalog is a
database beside a folder tree, and so is darktable's. In Lightroom
the database wins when they disagree: a file moved outside the
program gets an exclamation mark, and ratings, keywords and edits
live only in the catalog unless you opt in to writing them out. The
other way keeps the folders as the truth and the database as an
index that can be rebuilt, with edits and metadata in a sidecar
beside the file. It is harder to build, because files move while you
look at them, but it removes the failure people hate most.

## The editors

**Lightroom Classic.** The reference, and the library nobody has
matched. Display-referred and tuned for two decades, so its sliders
feel right even where they are physically wrong. Adobe's color, which
is where "it doesn't look like my camera" comes from. The catalog is
the truth. greycard takes its library's shape, the filmstrip, the
culling keys and the develop panel's order, so a Lightroom hand finds
its way in an hour.

**Capture One.** The choice for tethering and for color, with
in-house profiles widely held to render skin best. Display-referred
and the highest price. greycard takes the standard it holds color to;
the camera-match look is how greycard reaches the camera's own
rendering.

**DxO PhotoLab.** The denoiser the others are measured against, and
lens corrections measured per camera and lens. Slow, few local tools,
a weak library. greycard takes the idea: denoise the raw sensor data
with a learned model, before demosaic, on your machine.

**darktable.** Scene-referred since 2019, with proper chromatic
adaptation, a database plus sidecars, and more modules than anyone
uses. Its controls never felt like anything a photographer
recognized, and culling is slow. greycard takes the pipeline, and its
profiled denoiser is a port of darktable's.

**RawTherapee.** The best demosaicing and detail tools anywhere, and
no library beyond a file browser. greycard takes the most: the
demosaic, the capture sharpen, and the defringe are ports, with
attribution in each file.

**RapidRAW.** A Rust and React editor with AI masks and a good-looking
interface, built for a quick, pleasing picture. greycard differs in
three ways. It aims for accuracy, true to the scene, rather than a
look. (Both edit in wide-gamut Rec.2020, RapidRAW since its 1.7.1.)
Like RapidRAW it is tested by hand, but also by about 5,000 automated
tests on every push. And its interface is native, built on Linux
first; RapidRAW's is a web page in Tauri, which on Linux runs in
WebKitGTK, its weakest platform.

**Others.** digiKam is a library without a developer. Photo Mechanic
and FastRawViewer are cullers. ON1 and Luminar sell looks. ART is a
RawTherapee fork with a cleaner interface.

## Side by side

Where a cell says planned, the design is in `notes.md` and the item
is in `roadmap.md`; nothing planned is counted as done.

| | Lightroom | Capture One | DxO | darktable | RawTherapee | greycard |
|---|---|---|---|---|---|---|
| Pipeline | display | display | wide gamut, display | scene | mixed | scene |
| Working space | ProPhoto | proprietary | DxO wide | Rec.2020 | ProPhoto | linear Rec.2020 |
| Color managed to the monitor | yes | yes | yes | yes | yes | yes, with soft proofing |
| Camera color | Adobe's | in-house, the best | DxO's | matrix | matrix, DCP | matrix, DCP, and a look fitted from the camera's own JPEG |
| Demosaic | Adobe's | proprietary | proprietary | RCD, AMaZE | AMaZE, RCD, dual | AMaZE, RCD, dual; Markesteijn for X-Trans |
| Denoise | AI, local | conventional | DeepPRIME | profiled | profiled | profiled, and a raw-domain network that runs locally |
| Masks | AI people, sky, objects | layers | limited | parametric, drawn | local adjustments | gradient, radial, brush, by lightness and color; subject, object, sky, landscape and people's parts by model |
| Retouch | remove, generative | heal, clone | limited | retouch | spot removal | heal, clone, learned fill |
| Library | the catalog is the truth | sessions and catalogs | weak | database plus sidecars | file browser | folders as truth, index as cache; browsable offline, archive backup; edits on two computers joined through the archive; collections by content, surviving a move |
| Culling speed | fast, embedded previews | fast | slow | slow | slow | fast, from the embedded JPEG, or a local preview for an offline or network drive |
| Tethering | basic | the reference | none | gphoto2 | none | planned |
| Stacking | HDR, panorama | none | none | none | none | HDR, panorama, and focus, each to a linear DNG from the frame menu |
| License | subscription | subscription or perpetual | perpetual | GPL | GPL | GPL-3.0-or-later |
| Linux | no | no | no | yes | yes | yes, first |
| Windows and macOS | yes | yes | yes | yes | yes | yes |

## Who it is for, and not yet

Photographers who want correct color without learning darktable, and
would rather their editor read their folders than own them. Anyone
who wants the camera's own rendering as a starting point rather than
Adobe's. People who print, since the display path is color managed
with soft proofing. Developers who want a raw engine as a library
with no interface toolkit, tone-mapping choice or edit schema in it.
Tested with Canon, Fujifilm GFX and X-Trans, Sony, Panasonic, Nikon,
and Olympus and OM System bodies.

Not yet for anyone whose camera rawler does not decode; support
goes upstream to rawler, not into a fork. A phone app, cloud sync and a preset marketplace are not
planned; two computers share edits through a drive or NAS of your own.

## Where it stands

Built, as of 0.13.0:

- **Pipeline.** rawler decoding. Linear Rec.2020 from the camera
  matrix to the monitor profile, soft proofing, AgX as a second
  display curve. RCD, AMaZE and dual demosaic, on the GPU where
  there is one, Markesteijn for X-Trans with the profiled denoise, hot pixel repair and chromatic
  aberration correction on it too. Highlight reconstruction, chromatic aberration and
  defringe, DCP profiles, a profiled denoiser and a learned one, for Bayer and X-Trans, on
  Core ML on Apple silicon, deconvolution sharpening, lensfun
  corrections with a lens picker that takes Adobe LCP profiles, and a
  DNG's own corrections read. Every operation has a CPU reference and
  a test.
- **Editing.** Exposure, tone, curves, a color mixer, grading, black
  and white, a live white balance on a JPEG or TIFF too, texture, clarity, structure, dehaze, grain, vignette, and
  an Auto for the tones. Crop, rotation, an auto level, guided perspective.
  Heal, clone, learned fill, and a generative remove that puts the
  frame's grain back. Scopes.
  Presets with favorites and groups, including Lightroom's, 3D LUT
  looks, and a look fitted from the camera's own JPEG. A named history, snapshots, and
  versions of a frame in one sidecar.
- **Masks.** Gradient, radial, brush, by lightness and by color, each
  with its own light, color, white balance, detail, and grain, and an edge
  refined to the picture's. Subject,
  background, sky, landscape (water, foliage, mountain, building),
  object and people's parts by model, on your machine.
- **Library.** Folders watched as roots, a tree, an index that fills
  the filter with chips and takes a filter language. Ratings, flags
  and labels in the sidecar and in XMP, so they travel to Lightroom
  and darktable. A share that stops answering never holds the window.
  Archives backed up by hash, each save written to the archive's
  copy, and a shoot edited on two computers joined with both
  histories kept, collections and stacks too. Collections that follow
  a picture through a move. Import from a card with
  renaming and a verified backup, or a folder added where it is. A
  Lightroom Classic catalog brought across whole, and a Lightroom
  XMP's edit opened beside its raw. A focus score for every frame.
  Edit in another app and back. RawTherapee's
  profiles offered when a folder opens. Keywords and a title typed in
  the window, a capture time shifted for a second body, a sort order
  for the grid, and a camera's JPEG beside its raw kept as one frame.
- **Culling.** Two views, Library and Loupe, the Loupe in Cull or
  Develop; strip, grid and lightbox, each frame shown as edited.
  From the camera's JPEG, embedded or beside the raw, or a local
  preview when the drive is offline. Compare, versions side by side, stacks, a rejects folder
  with a way back, delete to the trash.
- **Export.** Embedded profiles and EXIF, Adobe RGB beside sRGB,
  Display P3, Rec.2020, and a grey space, presets, watermark, border,
  a queue that survives a restart, a headless `--export`, and a set
  sent on to an Immich album or to a command run on each file.
- **Merge.** A bracket to HDR, on a tripod or by hand, frames shot
  turning to a panorama, and a focus stack, each to a linear DNG that edits as a
  raw, with the frames denoised first if asked.
- **Around it.** Packages for Linux, macOS on Apple silicon and
  Intel, and Windows, with a Windows on ARM build that is new and
  tentative. A Report a
  problem button that fills in the version, OS and GPU. A release
  check that can be turned off. Every word of the window in a
  translator's catalog: English and French, and drafts in ten more
  languages.

Planned: tethering.

The reasoning behind every choice is in `docs/notes/`, one numbered
section a file with `docs/notes.md` as the index, and the plan is
`docs/roadmap.md`.
