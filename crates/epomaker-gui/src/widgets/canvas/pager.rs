//! Pagination with a page input and elided numbers.
//!
//! The macro list used to be one long grid. The vendor's list pages the slots and
//! lets the operator type a page number, with `…` where the numbers are elided.
//! The arithmetic lives in [`Pager`] so the elision shape, the clamping and the
//! typed input can be asserted without a frame.

use eframe::egui;
use egui::{Align2, FontId, Sense, Ui, Vec2};

use crate::theme::Theme;

use rust_i18n::t;

/// One cell of the page strip: a number (1-based) or an elision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageSlot {
    /// A page the operator can click.
    Number(usize),
    /// Elided range; clicking it jumps a few pages towards that side.
    Gap,
}

/// Page state of one list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pager {
    /// Zero-based current page.
    page: usize,
    /// Rows per page; never zero.
    per_page: usize,
    /// Total rows; zero is one empty page.
    total: usize,
    /// What the operator typed in the page box, not yet applied.
    pub input: String,
}

impl Default for Pager {
    fn default() -> Self {
        Self::new(12)
    }
}

impl Pager {
    /// A pager over `per_page` rows.
    pub fn new(per_page: usize) -> Self {
        Self {
            page: 0,
            per_page: per_page.max(1),
            total: 0,
            input: String::new(),
        }
    }

    /// Set the row count, keeping the current page inside the new range.
    pub fn set_total(&mut self, total: usize) -> bool {
        let before = self.page;
        self.total = total;
        self.page = self.page.min(self.pages() - 1);
        self.page != before
    }

    /// Rows per page.
    pub fn per_page(&self) -> usize {
        self.per_page
    }

    /// Total rows.
    pub fn total(&self) -> usize {
        self.total
    }

    /// Number of pages; an empty list still has the one page the strip shows.
    pub fn pages(&self) -> usize {
        self.total.div_ceil(self.per_page).max(1)
    }

    /// Zero-based current page.
    pub fn page(&self) -> usize {
        self.page
    }

    /// One-based current page, as the operator sees it.
    pub fn human_page(&self) -> usize {
        self.page + 1
    }

    /// Jump to a one-based page; clamped, `true` when it moved.
    pub fn set_human(&mut self, page: usize) -> bool {
        let next = page.clamp(1, self.pages()) - 1;
        if next == self.page {
            return false;
        }
        self.page = next;
        true
    }

    /// Apply what was typed in the page box. Junk is refused (the box keeps the
    /// text so the operator sees their typo), a number is clamped to the range.
    pub fn typed(&mut self, text: &str) -> bool {
        match text.trim().parse::<usize>() {
            Ok(page) => self.set_human(page),
            Err(_) => false,
        }
    }

    /// One page forward; `false` on the last page.
    pub fn next(&mut self) -> bool {
        self.set_human(self.human_page() + 1)
    }

    /// One page back; `false` on the first page.
    pub fn prev(&mut self) -> bool {
        self.set_human(self.human_page().saturating_sub(1))
    }

    /// The rows of the current page.
    pub fn slice(&self) -> std::ops::Range<usize> {
        let start = self.page * self.per_page;
        let end = (start + self.per_page).min(self.total);
        start..end
    }

    /// The strip: every page when there are few, otherwise first, a window
    /// around the current page, and last, with `…` where numbers are omitted.
    pub fn visible(&self) -> Vec<PageSlot> {
        let pages = self.pages();
        if pages <= 7 {
            return (1..=pages).map(PageSlot::Number).collect();
        }
        let current = self.human_page();
        let mut out = vec![PageSlot::Number(1)];
        let start = current.saturating_sub(1).max(2);
        let end = (current + 1).min(pages - 1);
        if start > 2 {
            out.push(PageSlot::Gap);
        }
        for page in start..=end {
            out.push(PageSlot::Number(page));
        }
        if end < pages - 1 {
            out.push(PageSlot::Gap);
        }
        out.push(PageSlot::Number(pages));
        out
    }
}

/// Draw the strip: `‹ 1 2 … 7 … 12 ›` plus the page box.
///
/// Returns `true` when the page changed, so the caller can redraw the rows in the
/// same frame.
pub fn pager_row(ui: &mut Ui, theme: &Theme, id: &str, pager: &mut Pager) -> bool {
    let p = theme.palette;
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if ui
            .add_enabled(pager.human_page() > 1, egui::Button::new("‹"))
            .on_hover_text(t!("canvas.pager.prev_hover").into_owned())
            .clicked()
        {
            changed |= pager.prev();
        }
        let slots = pager.visible();
        let len = slots.len();
        for (index, slot) in slots.into_iter().enumerate() {
            match slot {
                PageSlot::Number(page) => {
                    let active = page == pager.human_page();
                    let text = egui::RichText::new(page.to_string())
                        .size(theme.type_scale.small)
                        .color(if active { p.text } else { p.text_muted });
                    if ui.selectable_label(active, text).clicked() {
                        changed |= pager.set_human(page);
                    }
                }
                PageSlot::Gap => {
                    let (rect, response) =
                        ui.allocate_exact_size(Vec2::new(18.0, 18.0), Sense::click());
                    ui.painter().text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        "…",
                        FontId::proportional(theme.type_scale.small),
                        p.text_muted,
                    );
                    if response.clicked() {
                        // A gap on the left half jumps three pages back, one on
                        // the right half three pages forward.
                        let towards_last = index * 2 >= len;
                        changed |= if towards_last {
                            pager.set_human(pager.human_page() + 3)
                        } else {
                            pager.set_human(pager.human_page().saturating_sub(3))
                        };
                    }
                    response.on_hover_text(t!("canvas.pager.gap_hover").into_owned());
                }
            }
        }
        if ui
            .add_enabled(pager.human_page() < pager.pages(), egui::Button::new("›"))
            .on_hover_text(t!("canvas.pager.next_hover").into_owned())
            .clicked()
        {
            changed |= pager.next();
        }
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(t!("canvas.pager.page_label").into_owned())
                .size(theme.type_scale.micro)
                .color(p.text_muted),
        );
        let hint = pager.human_page().to_string();
        let response = ui.add(
            egui::TextEdit::singleline(&mut pager.input)
                .hint_text(hint)
                .desired_width(34.0),
        );
        if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            changed |= pager.typed(&pager.input.clone());
            pager.input.clear();
        }
        ui.label(
            egui::RichText::new(
                t!(
                    "canvas.pager.of_total",
                    pages = pager.pages(),
                    total = pager.total()
                )
                .into_owned(),
            )
                .size(theme.type_scale.micro)
                .color(p.text_muted),
        );
    });
    let _ = id;
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_list_is_one_page_and_slices_to_nothing() {
        let mut pager = Pager::new(10);
        pager.set_total(0);
        assert_eq!(pager.pages(), 1);
        assert_eq!(pager.slice(), 0..0);
        assert_eq!(pager.visible(), vec![PageSlot::Number(1)]);
        assert!(!pager.next());
    }

    #[test]
    fn the_slice_is_the_rows_of_the_current_page() {
        let mut pager = Pager::new(12);
        pager.set_total(30);
        assert_eq!(pager.pages(), 3);
        assert_eq!(pager.slice(), 0..12);
        assert!(pager.next());
        assert_eq!(pager.slice(), 12..24);
        assert!(pager.next());
        assert_eq!(pager.slice(), 24..30, "a última página fica curta");
        assert!(!pager.next(), "não passa da última");
        assert!(pager.prev());
        assert_eq!(pager.human_page(), 2);
    }

    #[test]
    fn the_strip_elides_the_middle_and_keeps_the_ends() {
        let mut pager = Pager::new(5);
        pager.set_total(50); // 10 pages
        pager.set_human(5);
        assert_eq!(
            pager.visible(),
            vec![
                PageSlot::Number(1),
                PageSlot::Gap,
                PageSlot::Number(4),
                PageSlot::Number(5),
                PageSlot::Number(6),
                PageSlot::Gap,
                PageSlot::Number(10),
            ]
        );
        // Few pages: no elision at all.
        let mut small = Pager::new(10);
        small.set_total(60); // 6 pages
        assert_eq!(
            small.visible(),
            (1..=6).map(PageSlot::Number).collect::<Vec<_>>()
        );
    }

    #[test]
    fn the_typed_page_is_clamped_and_junk_keeps_the_page() {
        let mut pager = Pager::new(10);
        pager.set_total(95); // 10 pages
        assert!(pager.typed("7"));
        assert_eq!(pager.human_page(), 7);
        assert!(!pager.typed("7"), "a mesma página não é uma mudança");
        assert!(pager.typed("99"));
        assert_eq!(pager.human_page(), 10, "clampa na última");
        assert!(!pager.typed("abc"), "texto inválido não vira página 1");
        assert_eq!(pager.human_page(), 10);
        assert!(!pager.typed(""));
    }

    #[test]
    fn a_smaller_total_pulls_the_page_back_into_range() {
        let mut pager = Pager::new(10);
        pager.set_total(100);
        pager.set_human(9);
        assert!(pager.set_total(25), "a página 9 deixa de existir");
        assert_eq!(pager.human_page(), 3);
        assert_eq!(pager.pages(), 3);
    }

    #[test]
    fn the_page_is_always_at_least_one_and_at_most_the_last() {
        let mut pager = Pager::new(10);
        pager.set_total(25);
        assert!(!pager.set_human(0));
        assert_eq!(pager.human_page(), 1);
        assert!(pager.set_human(usize::MAX));
        assert_eq!(pager.human_page(), 3);
        assert_eq!(
            Pager::new(0).per_page(),
            1,
            "página de zero linhas não existe"
        );
    }
}
