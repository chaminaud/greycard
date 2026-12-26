# §1069. Per-channel clipping preview and histogram tone dragging (2026-12-26)

Part of [discussion 303](https://github.com/jessolmstead/greycard/discussions/303).
Adds two Develop interactions for setting tone levels by eye: holding
Alt while dragging a tone slider (or Dehaze) to isolate clipped
channels, and dragging directly on the RGB histogram to adjust the tone
zone under the pointer.

## Clipping preview

`View::clipping` selects either `ClipEnd::Highlights` or
`ClipEnd::Shadows`. When set, the viewport shader replaces the rendered
picture (and all other overlays: clipping warnings, focus peaking, masks,
and soft-proof gamut grey) with a per-channel clipping view:

- **Highlights (`ClipEnd::Highlights`):** solid black background; each
  channel that rounds to 255 is set to 1.0 (white if all three clip,
  primary/secondary colors for one or two channels).
- **Shadows (`ClipEnd::Shadows`):** solid white background; each channel
  that rounds to 0 is set to 0.0 (black if all three clip,
  subtractive colors for one or two channels).

Channel levels are rounded with the same 8-bit rounding used by the
scopes, before the monitor display LUT, so the preview agrees with the
histogram's end bins. `Clipping::view` is the CPU reference tested
against the GPU shader. Out-of-bounds pixels past a rotated or
perspective-shifted frame's edge are treated as unclipped.

The persistent clipping warnings (§41) are unchanged. Because those stay
on over the picture, they only mark shadows when the pixel is near
black. This view is temporary during a drag and shows per-channel
clipping even in bright, saturated colors.

## Control mapping

- **Exposure, Highlights, Whites:** `highlights`
- **Shadows, Blacks, Dehaze:** `shadows` (Dehaze uses shadows for both
  positive and negative values so the preview stays consistent when
  crossing zero, and because adding dehaze primarily threatens the black
  point)
- **Threshold in SHARPEN and OUTPUT SHARPEN:** shows that section's
  sharpening mask
- **Contrast, Midtones:** none (both affect highlights and shadows
  simultaneously)

Each control passes its `AltView` to `SliderHold.hold` on pointer press.
`SliderHold.showing` combines `SliderHold.held` and
`HeldKeys.modifiers.alt`, so the preview clears automatically if the
hold ends externally (such as on a tab switch or window focus loss).
Pressing or releasing Alt mid-drag toggles the preview immediately. On
Linux desktops that bind Alt+drag to window movement, holding Ctrl+Alt
or starting the drag before pressing Alt both work.

## Histogram dragging

The RGB histogram is split into five horizontal zones at 10%, 35%, 65%,
and 90% of its width: Blacks, Shadows, Exposure, Highlights, and Whites.
Dragging left or right adjusts the zone where the drag started, mapping
the full histogram width to 4 EV (or 60% for Blacks). It starts past the
4 px dead zone the sliders' handles have, so a click that slips changes
nothing. The drag uses
`SliderHold`, so it records one history step and supports Alt+drag
clipping. It is active only on Develop's Edit tab for global Light
adjustments (`target == 0` and `light-enabled`), because the histogram
always reflects the whole picture when a mask is selected.
