pub(crate) mod filter;

use crate::app::TemplateApp;
use crate::buildings::types::Building;
use crate::selection::Selection;
use ff_planner_dump::Category;
use filter::{PaletteFilter, PaletteGroups, PaletteSort};

impl TemplateApp {
    pub(crate) fn palette_panel(&mut self, ui: &mut egui::Ui) {
        ui.heading("Palette");

        ui.horizontal(|ui| {
            ui.label("Search:");
            ui.text_edit_singleline(&mut self.palette.palette_search);
        });
        ui.horizontal(|ui| {
            ui.label("Category:");
            egui::ComboBox::from_id_salt("palette_category_filter")
                .selected_text(
                    self.palette
                        .palette_category_filter
                        .map_or_else(|| "All".to_owned(), |c| format!("{c:?}")),
                )
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(self.palette.palette_category_filter.is_none(), "All")
                        .clicked()
                    {
                        self.palette.palette_category_filter = None;
                    }
                    for cat in Category::ALL {
                        if ui
                            .selectable_label(
                                self.palette.palette_category_filter == Some(cat),
                                format!("{cat:?}"),
                            )
                            .clicked()
                        {
                            self.palette.palette_category_filter = Some(cat);
                        }
                    }
                });
            ui.label("Sort:");
            egui::ComboBox::from_id_salt("palette_sort")
                .selected_text(format!("{:?}", self.palette.palette_sort))
                .show_ui(ui, |ui| {
                    for sort in [PaletteSort::Id, PaletteSort::Size] {
                        if ui
                            .selectable_label(
                                self.palette.palette_sort == sort,
                                format!("{sort:?}"),
                            )
                            .clicked()
                        {
                            self.palette.palette_sort = sort;
                        }
                    }
                });
        });
        ui.separator();

        let palette = &mut self.palette;
        let selected = &mut self.selected;

        let groups = cached_groups(
            &mut palette.palette_cache,
            &palette.palette_search,
            palette.palette_category_filter,
            palette.palette_sort,
        );

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                for (cat, entries) in groups {
                    let open = palette.palette_expanded.contains(cat);
                    let header_resp = ui
                        .horizontal(|ui| {
                            let resp = ui.button(if open { "▾" } else { "▸" });
                            ui.label(format!("{cat:?} ({})", entries.len()));
                            resp
                        })
                        .inner;
                    if header_resp.clicked() {
                        if open {
                            palette.palette_expanded.remove(cat);
                        } else {
                            palette.palette_expanded.insert(*cat);
                        }
                    }
                    if open {
                        for (id, building) in entries {
                            palette_row(ui, &mut palette.palette_selection, selected, id, building);
                        }
                    }
                }
            });
    }
}

/// Cache keyed by (query, category, sort). Stale entries are kept around
/// (memory only) but are never returned: a hit requires an exact key match,
/// so stale entries are rebuilt on the next call.
fn cached_groups<'a>(
    cache: &'a mut Option<(PaletteFilter, PaletteGroups)>,
    query: &str,
    category: Option<Category>,
    sort: PaletteSort,
) -> &'a PaletteGroups {
    let cache_hit = cache
        .as_ref()
        .is_some_and(|(k, _)| k.query == query && k.category == category && k.sort == sort);
    if !cache_hit {
        let key = PaletteFilter {
            query: query.to_owned(),
            category,
            sort,
        };
        let groups = key.group_entries();
        *cache = Some((key, groups));
    }
    cache.as_ref().map(|(_, g)| g).unwrap_or_else(|| {
        static EMPTY: PaletteGroups = PaletteGroups::new();

        &EMPTY
    })
}

fn palette_row(
    ui: &mut egui::Ui,
    palette_selection: &mut Option<String>,
    selected: &mut Selection,
    id: &str,
    building: &Building,
) {
    let is_selected = palette_selection.as_deref() == Some(id);
    let size = format!(
        "{}×{}",
        building.grid.width.get(),
        building.grid.height.get()
    );
    let btn = egui::Button::new(format!("{id}  {size}"))
        .selected(is_selected)
        .sense(egui::Sense::click_and_drag());
    let tooltip = crate::buildings::parse::format_building_tooltip(id, &size, Some(building));
    let resp = ui.add(btn).on_hover_text(tooltip);
    resp.dnd_set_drag_payload(id.to_owned());
    if resp.clicked() {
        *palette_selection = if is_selected {
            None
        } else {
            Some(id.to_owned())
        };
        selected.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::cached_groups;
    use crate::buildings::parse::BUILDING_DEFS;
    use crate::panels::palette::filter::{PaletteGroups, PaletteSort};
    use ff_planner_dump::Category;

    #[test]
    fn palette_entries_are_non_empty() {
        assert!(!BUILDING_DEFS.is_empty());
    }

    #[test]
    fn cache_hit_returns_same_slice() {
        let mut cache = None;
        let ptr1 = std::ptr::from_ref(cached_groups(&mut cache, "house", None, PaletteSort::Id));
        let ptr2 = std::ptr::from_ref(cached_groups(&mut cache, "house", None, PaletteSort::Id));
        assert_eq!(ptr1, ptr2);
    }

    fn snapshot(groups: &PaletteGroups) -> Vec<(Category, Vec<String>)> {
        groups
            .iter()
            .map(|(c, entries)| (*c, entries.iter().map(|(id, _)| id.to_string()).collect()))
            .collect()
    }

    #[test]
    fn cache_invalidated_on_query_change() {
        let mut cache = None;
        let before = snapshot(cached_groups(&mut cache, "house", None, PaletteSort::Id));
        let after = snapshot(cached_groups(&mut cache, "wall", None, PaletteSort::Id));
        assert_ne!(before, after);
    }

    #[test]
    fn cache_invalidated_on_category_change() {
        let mut cache = None;
        let before = snapshot(cached_groups(&mut cache, "", None, PaletteSort::Id));
        let after = snapshot(cached_groups(
            &mut cache,
            "",
            Some(Category::Defenses),
            PaletteSort::Id,
        ));
        assert_ne!(before, after);
    }

    #[test]
    fn cache_invalidated_on_sort_change() {
        let mut cache = None;
        let before = snapshot(cached_groups(&mut cache, "", None, PaletteSort::Id));
        let after = snapshot(cached_groups(&mut cache, "", None, PaletteSort::Size));
        assert_ne!(before, after);
    }

    #[test]
    fn cache_stores_key_without_per_frame_clone() {
        let mut cache = None;
        cached_groups(&mut cache, "house", None, PaletteSort::Id);
        let (key, _) = cache.as_ref().expect("cache set");
        assert_eq!(key.query, "house");
    }
}
