mod dialogs;
mod inspector;
pub(crate) mod palette;

use crate::buildings::types::Category;
use egui::Color32;

pub(crate) fn category_color(category: Category) -> Color32 {
    match category {
        Category::AmenitiesAndServices => Color32::from_rgb(0x4f, 0xa6, 0xe0),
        Category::ResourceProduction => Color32::from_rgb(0xb0, 0x80, 0x50),
        Category::FoodProduction => Color32::from_rgb(0x6f, 0xb8, 0x4f),
        Category::Defenses => Color32::from_rgb(0xc0, 0x55, 0x55),
        Category::Decorations => Color32::from_rgb(0xa0, 0x70, 0xc0),
        Category::WallsAndRoads => Color32::from_rgb(0x90, 0x90, 0x90),
        Category::None => Color32::from_rgb(0x70, 0x70, 0x70),
        Category::Storage => Color32::from_rgb(0xcf, 0xa4, 0x4f),
        Category::Shelter => Color32::from_rgb(0x70, 0xc0, 0xb0),
    }
}

pub(crate) fn issue_count_label(n: usize, noun: &str) -> String {
    format!("{} {}{}", n, noun, if n == 1 { "" } else { "s" })
}

pub(crate) fn render_section_header(
    ui: &mut egui::Ui,
    title: &str,
    body: impl FnOnce(&mut egui::Ui),
) {
    egui::CollapsingHeader::new(egui::RichText::new(title).size(18.0))
        .default_open(true)
        .show(ui, body);
}

#[cfg(test)]
mod tests {
    use super::issue_count_label;

    #[test]
    fn issue_count_label_singular() {
        assert_eq!(issue_count_label(1, "issue"), "1 issue");
        assert_eq!(
            issue_count_label(1, "validation issue"),
            "1 validation issue"
        );
    }

    #[test]
    fn issue_count_label_plural() {
        assert_eq!(issue_count_label(0, "issue"), "0 issues");
        assert_eq!(issue_count_label(2, "issue"), "2 issues");
        assert_eq!(
            issue_count_label(2, "validation issue"),
            "2 validation issues"
        );
    }
}
