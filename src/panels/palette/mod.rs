pub(crate) mod filter;

use crate::app::TemplateApp;
use crate::buildings::{Building, Category};
use crate::selection::Selection;
use filter::{PaletteFilter, PaletteSort};
use std::fmt::Write as _;

impl TemplateApp {
    pub(crate) fn palette_panel(&mut self, ui: &mut egui::Ui) {
        ui.heading("Palette");
        ui.separator();

        ui.horizontal(|ui| {
            ui.label("Search:");
            ui.text_edit_singleline(&mut self.palette_search);
        });
        ui.horizontal(|ui| {
            ui.label("Category:");
            egui::ComboBox::from_id_salt("palette_category_filter")
                .selected_text(
                    self.palette_category_filter
                        .map_or_else(|| "All".to_owned(), |c| format!("{c:?}")),
                )
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(self.palette_category_filter.is_none(), "All")
                        .clicked()
                    {
                        self.palette_category_filter = None;
                    }
                    for cat in Category::ALL {
                        if ui
                            .selectable_label(
                                self.palette_category_filter == Some(cat),
                                format!("{cat:?}"),
                            )
                            .clicked()
                        {
                            self.palette_category_filter = Some(cat);
                        }
                    }
                });
            ui.label("Sort:");
            egui::ComboBox::from_id_salt("palette_sort")
                .selected_text(format!("{:?}", self.palette_sort))
                .show_ui(ui, |ui| {
                    for sort in [PaletteSort::Id, PaletteSort::Category, PaletteSort::Size] {
                        if ui
                            .selectable_label(self.palette_sort == sort, format!("{sort:?}"))
                            .clicked()
                        {
                            self.palette_sort = sort;
                        }
                    }
                });
        });

        let Self {
            palette_search,
            palette_category_filter,
            palette_sort,
            palette_expanded,
            palette_selection,
            selected,
            palette_cache,
            ..
        } = self;

        let key = PaletteFilter {
            query: palette_search.clone(),
            category: *palette_category_filter,
            sort: *palette_sort,
        };
        let cache_hit = palette_cache.as_ref().is_some_and(|(k, _)| *k == key);
        if !cache_hit {
            let groups = key.group_entries();
            *palette_cache = Some((key, groups));
        }
        let groups = &palette_cache.as_ref().expect("cache just set").1;

        egui::ScrollArea::vertical().show(ui, |ui| {
            for (cat, entries) in groups {
                let open = palette_expanded.contains(cat);
                let header_resp = ui
                    .horizontal(|ui| {
                        let resp = ui.button(if open { "▾" } else { "▸" });
                        ui.label(format!("{cat:?} ({})", entries.len()));
                        resp
                    })
                    .inner;
                if header_resp.clicked() {
                    if open {
                        palette_expanded.remove(cat);
                    } else {
                        palette_expanded.insert(*cat);
                    }
                }
                if open {
                    for (id, building) in entries {
                        palette_row(ui, palette_selection, selected, id, building);
                    }
                }
            }
        });
    }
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
        "{}x{}",
        building.grid.width.get(),
        building.grid.height.get()
    );
    let btn = egui::Button::new(format!("{id}  {size}")).selected(is_selected);
    let mut tooltip = format!(
        "{} — {}\nWork: {}",
        id, size, building.work_required_to_construct
    );
    if !building.materials.is_empty() {
        let mut mats: Vec<(&String, &u32)> = building.materials.iter().collect();
        mats.sort_by(|a, b| a.0.cmp(b.0));
        let list: Vec<String> = mats
            .iter()
            .take(5)
            .map(|(k, v)| format!("{k}×{v}"))
            .collect();
        write!(tooltip, "\nMaterials: {}", list.join(", ")).expect("write to String is infallible");
    }
    let resp = ui.add(btn).on_hover_text(tooltip);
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
    use crate::buildings::BUILDING_DEFS;

    #[test]
    fn palette_entries_are_non_empty() {
        assert!(!BUILDING_DEFS.is_empty());
    }
}
