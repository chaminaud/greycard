# The Export module

Exporting was a sheet over the window: the picture hidden behind it,
and the sheet gone after each export. A third module on the left strip
(Ctrl+3) keeps the sheet's choices beside the picture.

**One form.** The right panel is `ExportSheet` with `docked` on, not a
second form. It binds the same `App` properties, so the presets, the
remembered settings, Ctrl+E, and the queue see no difference. Docked, it
fills the panel, drops Cancel and its shade, wraps the long rows of
choices to the panel's width, and holds the label column to 96 px. The
sheet stays, for an export without leaving Library or Develop.

**The state.** `export-on` is one flag read through `workspace`: Library
wins while the grid or Cull is up, and showing Library takes the flag
down, so any way out of Library other than the strip's Export (D, a
paste, a history step) is Develop as before. To the engine, Export is
Develop: the frame is developed and drawn the same way.

**No tools.** `edit-put-down` leaves the crop and goes back to the Edit
tab on the way in, since the crop's shade and the masks' handles are
drawn over the picture by the tab. `shown-tab` is empty in Export, as
over a queued frame, and the edit's keys ask for `workspace ==
"develop"`.

**The keys.** The sheet takes the keys as it opens; the docked panel
leaves them with the window, so the arrows step the frames. Return is
not Export's there. A refused export asks for the sheet from Rust
(`deliver::refuse`); in Export that shows the panel instead.

What the sheet read once as it opened (whether a selected frame has an
Output sharpen) the panel reads again when the selection changes or a
develop lands.

**The preview.** `panel::export_preview` lays the border and the
watermark over the picture from the sheet's own `Border` and `Mark`, so
their size and place are the export's arithmetic. The window draws both
over the viewport's texture; the picture on the GPU is untouched. The
fit leaves room for the border. Picture average is the navigator's mean.
The mark is composited in sRGB, whatever the file's space.

**The left panel** holds Library's lists (`browsing`), and opening a
folder there stays in Export.
