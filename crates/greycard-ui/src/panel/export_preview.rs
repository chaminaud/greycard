//! The border and the watermark over the picture in the Export module,
//! as the export would write them: the sheet's own `Border` and `Mark`,
//! placed by their own arithmetic on the picture as the view shows it.
//! The picture's pixels are not touched: both are drawn by the window
//! over the viewport's texture.

use greycard_render::border::{Border, Color};
use greycard_render::export::Space;
use greycard_render::watermark::{Mark, Raster};
use slint::{ComponentHandle, Rgba8Pixel, SharedPixelBuffer};

use crate::panel::deliver::read_sheet;
use crate::panel::viewport::drawn_center;
use crate::sheet::Sheet;
use crate::{App, State};

/// What the sheet asks for, read again only when the sheet changes: a
/// frame is drawn far more often, and the settings look at files.
#[derive(Clone)]
struct Asked {
    sheet: Sheet,
    border: Option<Border>,
    mark: Option<Mark>,
}

/// A mark drawn: what it was drawn for, and where it sits, as shares of
/// the picture with its border.
struct Drawn {
    mark: Mark,
    grey: bool,
    on: (u32, u32),
    place: [f32; 4],
}

thread_local! {
    static ASKED: std::cell::RefCell<Option<Asked>> = const { std::cell::RefCell::new(None) };
    static DRAWN: std::cell::RefCell<Option<Drawn>> = const { std::cell::RefCell::new(None) };
}

fn asked(app: &App) -> Asked {
    let sheet = read_sheet(app);
    ASKED.with_borrow_mut(|kept| match kept {
        Some(a) if a.sheet == sheet => a.clone(),
        _ => {
            let settings = sheet.settings();
            let a = Asked {
                sheet,
                border: settings.border,
                mark: settings.watermark.filter(|m| m.check().is_ok()),
            };
            kept.insert(a).clone()
        }
    })
}

fn on(app: &App) -> bool {
    app.get_workspace() == "export"
}

/// The border's share of the long edge, for the fit to leave it room
/// (`viewport::chosen_zoom`): set before the frame's zoom is read.
pub(crate) fn make_room(st: &mut State, app: &App) {
    st.develop.export_band = if on(app) {
        asked(app).border.map(|b| b.width)
    } else {
        None
    };
}

/// The mark is drawn for a picture this long, or half or twice it and
/// so on, and scaled to the view, so a zoom does not draw it again at
/// every step.
fn drawn_long(shown: f32) -> f32 {
    (shown.max(1.0) as u32).next_power_of_two().clamp(512, 4096) as f32
}

fn picture_of(raster: &Raster) -> slint::Image {
    let bytes: Vec<u8> = raster
        .rgba
        .iter()
        .map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8)
        .collect();
    slint::Image::from_rgba8_premultiplied(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        &bytes,
        raster.width,
        raster.height,
    ))
}

/// Put the border and the mark round a picture of `size` pixels drawn
/// at `zoom` in a view of `view` physical pixels.
pub(crate) fn show(st: &State, app: &App, size: (f32, f32), zoom: f32, view: (u32, u32)) {
    let shows = on(app);
    if app.get_export_preview_on() != shows {
        app.set_export_preview_on(shows);
    }
    if !shows {
        return;
    }
    let Asked {
        sheet,
        border,
        mark,
    } = asked(app);
    let scale = app.window().scale_factor();
    let center = drawn_center(st, view.0, view.1);
    let (w, h) = (size.0 * zoom, size.1 * zoom);
    let band = border.map_or(0.0, |b| (b.width * w.max(h)).max(1.0));
    let left = view.0 as f32 / 2.0 - center.0 * zoom - band;
    let top = view.1 as f32 / 2.0 - center.1 * zoom - band;
    let (w, h) = (w + 2.0 * band, h + 2.0 * band);
    app.set_export_preview_x(left / scale);
    app.set_export_preview_y(top / scale);
    app.set_export_preview_w(w / scale);
    app.set_export_preview_h(h / scale);
    app.set_export_preview_band(band / scale);
    if let Some(b) = border {
        let grey = |v: u8| slint::Color::from_rgb_u8(v, v, v);
        app.set_export_preview_color(match b.color {
            Color::White => grey(255),
            Color::LightGrey => grey(204),
            Color::DarkGrey => grey(51),
            Color::Black => grey(0),
            Color::Match => app.get_export_picture_mean(),
        });
    }
    let Some(mark) = mark.filter(|_| w >= 1.0 && h >= 1.0) else {
        app.set_export_preview_mark_w(0.0);
        DRAWN.set(None);
        return;
    };
    let by = drawn_long(w.max(h)) / w.max(h);
    let on = (
        ((w * by).round() as u32).max(1),
        ((h * by).round() as u32).max(1),
    );
    let grey = sheet.space == Space::GreyGamma22.name();
    DRAWN.with_borrow_mut(|drawn| {
        let same = drawn
            .as_ref()
            .is_some_and(|d| d.mark == mark && d.on == on && d.grey == grey);
        if !same {
            // The window composites in sRGB, whatever the file's space.
            match mark.fitted(on.0, on.1, &Space::Srgb.into(), grey) {
                Ok((raster, at)) => {
                    app.set_export_preview_mark(picture_of(&raster));
                    let (ow, oh) = (on.0 as f32, on.1 as f32);
                    *drawn = Some(Drawn {
                        place: [
                            at.0 as f32 / ow,
                            at.1 as f32 / oh,
                            raster.width as f32 / ow,
                            raster.height as f32 / oh,
                        ],
                        mark: mark.clone(),
                        grey,
                        on,
                    });
                }
                Err(e) => {
                    tracing::warn!("the watermark's preview: {e:#}");
                    *drawn = Some(Drawn {
                        place: [0.0; 4],
                        mark: mark.clone(),
                        grey,
                        on,
                    });
                }
            }
        }
        let [x, y, mw, mh] = drawn.as_ref().map_or([0.0; 4], |d| d.place);
        app.set_export_preview_mark_x(x * w / scale);
        app.set_export_preview_mark_y(y * h / scale);
        app.set_export_preview_mark_w(mw * w / scale);
        app.set_export_preview_mark_h(mh * h / scale);
        app.set_export_preview_mark_opacity(mark.opacity);
    });
}

/// The picture's mean, the border's Picture average, from the
/// navigator's small copy of it.
pub(crate) fn mean_from(app: &App, rgba: &[u8]) {
    let px = rgba.as_chunks::<4>().0;
    let n = px.len().max(1) as u64;
    let mean = |c: usize| (px.iter().map(|p| u64::from(p[c])).sum::<u64>() / n) as u8;
    app.set_export_picture_mean(slint::Color::from_rgb_u8(mean(0), mean(1), mean(2)));
}
