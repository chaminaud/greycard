//! Filmstrip header bar logic: shared selection marks and filter pill summary.
//!
//! Mark clicks route through `menu::menu_change` and `browser::meta_on_selection`
//! over `browser::chosen_frames` so undo, history, and sidecar writes match
//! keyboard shortcuts and the frame menu.

use std::rc::Rc;

use greycard_edit::meta::{Flag, Label};
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use crate::filter::Filter;
use crate::panel::browser::{chosen_frames, meta_on_selection, row_of};
use crate::panel::menu::{menu_change, shared};
use crate::worker::Worker;
use crate::{App, FilterMark, FilterState, Shared, State, StripMarks};

/// Maximum number of active filter groups shown on the pill before truncating.
const SHOWN_GROUPS: usize = 3;

fn mark(kind: &str, value: i32) -> FilterMark {
    FilterMark {
        kind: kind.into(),
        value,
    }
}

/// Builds the filter pill's icon summary and active criteria group count
/// (flags, rating, labels, text, metadata), separated by dots and truncated
/// after [`SHOWN_GROUPS`].
///
/// Flags and labels are resolved to the allowed set (included values, or all
/// values minus excluded ones), so excluding Reject summarizes as Pick and
/// Unflagged.
pub(crate) fn summary(filter: &Filter) -> (Vec<FilterMark>, i32) {
    let mut groups: Vec<Vec<FilterMark>> = Vec::new();
    let flags: Vec<Flag> = [Flag::Pick, Flag::None, Flag::Reject]
        .into_iter()
        .filter(|f| filter.flags.is_empty() || filter.flags.contains(f))
        .filter(|f| !filter.not_flags.contains(f))
        .collect();
    if !flags.is_empty() && flags.len() < Flag::ALL.len() {
        groups.push(
            flags
                .iter()
                .map(|f| match f {
                    Flag::Pick => mark("pick", 0),
                    Flag::None => mark("unflagged", 0),
                    Flag::Reject => mark("reject", 0),
                })
                .collect(),
        );
    }
    let stars = filter.stars.count();
    if stars > 0 || filter.stars.is_exact() {
        // Five or more is five.
        let exact = filter.stars.is_exact() || stars == greycard_edit::meta::STARS;
        groups.push(vec![mark(
            if exact { "stars-exact" } else { "stars" },
            i32::from(stars),
        )]);
    }
    let labels: Vec<Label> = Label::ALL
        .into_iter()
        .filter(|l| filter.labels.is_empty() || filter.labels.contains(l))
        .filter(|l| !filter.not_labels.contains(l))
        .collect();
    if !labels.is_empty() && labels.len() < Label::ALL.len() {
        groups.push(
            labels
                .iter()
                .map(|l| match l {
                    Label::None => mark("no-label", 0),
                    l => mark("label", l.code()),
                })
                .collect(),
        );
    }
    if !filter.text.trim().is_empty() {
        groups.push(vec![mark("text", 0)]);
    }
    if filter
        .facets
        .iter()
        .chain(filter.not_facets.iter())
        .any(|f| !f.is_empty())
    {
        groups.push(vec![mark("facets", 0)]);
    }
    if filter.placed.is_some() {
        groups.push(vec![mark("facets", 0)]);
    }
    let criteria = groups.len() as i32;
    let mut marks = Vec::new();
    for (i, group) in groups.iter().take(SHOWN_GROUPS).enumerate() {
        if i > 0 {
            marks.push(mark("dot", 0));
        }
        marks.extend(group.iter().cloned());
    }
    if groups.len() > SHOWN_GROUPS {
        marks.push(mark("more", 0));
    }
    (marks, criteria)
}

/// Pushes the active filter's summary and group count to `FilterState`.
pub(crate) fn show_summary(st: &State, app: &App) {
    let (marks, criteria) = summary(&st.views.filter);
    let store = app.global::<FilterState>();
    let now = store.get_summary();
    if now.iter().ne(marks.iter().cloned()) {
        store.set_summary(ModelRc::new(VecModel::from(marks)));
    }
    store.set_criteria(criteria);
}

/// Updates `StripMarks` with the marks shared by the current selection
/// (`-1` when mixed or empty). Reads from thumbnail rows so frames whose
/// sidecars have not finished loading are still included.
pub(crate) fn show_marks(st: &State, app: &App) {
    let model = app.get_thumbs();
    let rows: Vec<crate::Thumb> = chosen_frames(st)
        .into_iter()
        .filter_map(|f| row_of(st, f))
        .filter_map(|r| model.row_data(r))
        .collect();
    let marks = app.global::<StripMarks>();
    marks.set_count(rows.len() as i32);
    marks.set_rating(shared(rows.iter().map(|t| t.rating)));
    marks.set_flag(shared(rows.iter().map(|t| t.flag)));
    marks.set_label(shared(rows.iter().map(|t| t.label)));
}

pub(crate) fn install(app: &App, state: &Rc<Shared>, worker: &Rc<Worker>) {
    let (state, worker, app_weak) = (state.clone(), worker.clone(), app.as_weak());
    app.global::<StripMarks>().on_set(move |kind, value| {
        let Some(app) = app_weak.upgrade() else {
            return;
        };
        if let Some(change) = menu_change(&kind, value) {
            meta_on_selection(&state, &app, &worker, change);
        }
    });
}

#[cfg(test)]
mod tests;
