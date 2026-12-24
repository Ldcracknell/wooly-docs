//! Left sidebar panel: Document Outline, Live Statistics & Writing Goal, and Notes/Comments.

use super::theme::ThemeColors;
use super::widgets;
use crate::assets_embed::{IconAtlas, UiIcon};
use crate::document::{DocComment, OutlineItem};
use crate::state::AppState;
use egui::{Align, Color32, CornerRadius, FontId, Layout, RichText, Sense, Stroke, Ui, Vec2};

/// Persistent UI state for the left Outline / Stats / Notes sidebar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OutlinePanelState {
    /// `0 = Outline`, `1 = Stats`, `2 = Notes`.
    pub active_tab: usize,
}

/// Actions emitted by the left sidebar panel for the main app loop to handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutlineAction {
    None,
    JumpToBlock(usize),
    AddComment,
    ResolveComment(u64),
    DeleteComment(u64),
    SetWordGoal(u32),
}

/// Render the left sidebar (`Outline` | `Stats` | `Notes`) in Darkline style.
pub fn show_outline_panel(
    ui: &mut Ui,
    panel: &mut OutlinePanelState,
    state: &mut AppState,
    atlas: &mut IconAtlas,
    theme: &ThemeColors,
) -> OutlineAction {
    panel.active_tab = panel.active_tab.min(2);

    ui.add_space(2.0);
    widgets::segmented_control_full_width(
        ui,
        theme,
        &["Outline", "Stats", "Notes"],
        &mut panel.active_tab,
    );
    ui.add_space(8.0);

    match panel.active_tab {
        0 => show_outline_tab(ui, state, theme),
        1 => show_stats_tab(ui, state, theme),
        _ => show_notes_tab(ui, state, atlas, theme),
    }
}

fn show_outline_tab(ui: &mut Ui, state: &mut AppState, theme: &ThemeColors) -> OutlineAction {
    let tab = state.active_tab_mut();
    let caret_block = tab
        .table_focus
        .map(|tf| tf.block_idx)
        .unwrap_or(tab.selection.focus.block);
    let outline: Vec<OutlineItem> = tab.outline().to_vec();

    // Header row: HEADINGS + count badge
    ui.horizontal(|ui| {
        widgets::section_label(ui, theme, "HEADINGS");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            count_badge(ui, theme, &outline.len().to_string());
        });
    });
    ui.add_space(6.0);

    if outline.is_empty() {
        widgets::hairline_frame(theme)
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(
                        "Add a Title or Heading (type # + Space) to build an outline.",
                    )
                    .size(12.0)
                    .color(theme.text_muted),
                );
            });
        return OutlineAction::None;
    }

    // Active heading = last heading at or preceding the current caret block.
    let active_heading_block = outline
        .iter()
        .rfind(|item| item.block_idx <= caret_block)
        .map(|item| item.block_idx);

    let mut action = OutlineAction::None;
    egui::ScrollArea::vertical()
        .id_salt("outline_headings_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let row_w = ui.available_width();
            for item in &outline {
                let is_active = active_heading_block == Some(item.block_idx);
                if heading_row(ui, theme, item, is_active, row_w) {
                    action = OutlineAction::JumpToBlock(item.block_idx);
                }
            }
        });

    action
}

fn heading_row(
    ui: &mut Ui,
    theme: &ThemeColors,
    item: &OutlineItem,
    active: bool,
    width: f32,
) -> bool {
    let row_h = if item.level == 0 { 28.0 } else { 25.0 };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width.max(40.0), row_h), Sense::click());

    let fill = if active {
        theme.bg_active
    } else if response.hovered() {
        theme.bg_hover
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(5), fill);
    }

    if active {
        let bar = egui::Rect::from_min_max(
            egui::pos2(rect.left() + 1.0, rect.top() + 4.0),
            egui::pos2(rect.left() + 3.0, rect.bottom() - 4.0),
        );
        ui.painter()
            .rect_filled(bar, CornerRadius::same(1), theme.accent);
    }

    let indent = (item.level as f32) * 12.0;
    let text_left = rect.left() + 10.0 + indent;
    let text_right = (rect.right() - 8.0).max(text_left + 12.0);
    let max_text_w = (text_right - text_left).max(12.0);

    let (font_size, text_color, bold) = match item.level {
        0 => (12.5, theme.text_primary, true),
        1 => (12.0, theme.text_primary, true),
        2 => (12.0, theme.text_primary, false),
        _ => (
            11.5,
            if active || response.hovered() {
                theme.text_primary
            } else {
                theme.text_secondary
            },
            false,
        ),
    };

    let font_id = if bold {
        let bold_family = crate::assets_embed::doc_font_family("Adwaita Sans", true, false);
        let has_bold = ui
            .ctx()
            .fonts(|f| f.definitions().families.contains_key(&bold_family));
        if has_bold {
            FontId::new(font_size, bold_family)
        } else {
            FontId::proportional(font_size)
        }
    } else {
        FontId::proportional(font_size)
    };

    let display_text = truncate_to_width(ui, &item.text, &font_id, max_text_w);
    let galley = ui
        .painter()
        .layout_no_wrap(display_text, font_id, text_color);
    ui.painter().galley(
        egui::pos2(text_left, rect.center().y - galley.size().y * 0.5),
        galley,
        text_color,
    );

    let resp = widgets::hover_tooltip(response, &item.text);
    resp.clicked()
}

fn show_stats_tab(ui: &mut Ui, state: &mut AppState, theme: &ThemeColors) -> OutlineAction {
    let tab = state.active_tab_mut();
    let stats = tab.stats();
    let current_goal = tab.doc.word_goal;
    let mut action = OutlineAction::None;

    egui::ScrollArea::vertical()
        .id_salt("outline_stats_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;

            // Counts card
            widgets::hairline_frame(theme)
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    widgets::section_label(ui, theme, "DOCUMENT");
                    ui.add_space(4.0);
                    stat_row(ui, theme, "Words", &format_count(stats.words));
                    stat_row(
                        ui,
                        theme,
                        "Characters",
                        &format_count(stats.chars_with_spaces),
                    );
                    stat_row(
                        ui,
                        theme,
                        "Chars (no spaces)",
                        &format_count(stats.chars_without_spaces),
                    );
                    stat_row(ui, theme, "Paragraphs", &format_count(stats.paragraphs));
                    stat_row(ui, theme, "Sentences", &format_count(stats.sentences));
                });

            // Structure & Time card
            widgets::hairline_frame(theme)
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    widgets::section_label(ui, theme, "STRUCTURE & TIME");
                    ui.add_space(4.0);
                    stat_row(ui, theme, "Headings", &format_count(stats.headings));
                    stat_row(ui, theme, "Tables", &format_count(stats.tables));
                    stat_row(ui, theme, "Images", &format_count(stats.images));
                    stat_row(
                        ui,
                        theme,
                        "Reading time",
                        &format_minutes(stats.reading_minutes),
                    );
                    stat_row(
                        ui,
                        theme,
                        "Speaking time",
                        &format_minutes(stats.speaking_minutes),
                    );
                });

            // Writing Goal card
            widgets::hairline_frame(theme)
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    widgets::section_label(ui, theme, "WRITING GOAL");
                    ui.add_space(6.0);

                    let mut goal = current_goal;
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Target")
                                .size(12.0)
                                .color(theme.text_secondary),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let drag = egui::DragValue::new(&mut goal)
                                .range(0..=500_000)
                                .speed(25.0)
                                .suffix(" words");
                            if ui.add(drag).changed() {
                                action = OutlineAction::SetWordGoal(goal);
                            }
                        });
                    });

                    if current_goal > 0 {
                        ui.add_space(8.0);
                        let frac = (stats.words as f32 / current_goal as f32).clamp(0.0, 1.0);
                        let pct = ((stats.words as f32 / current_goal as f32) * 100.0).round()
                            as u32;
                        draw_progress_bar(ui, theme, frac);
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{} / {}",
                                    format_count(stats.words),
                                    format_count(current_goal as usize)
                                ))
                                .size(11.0)
                                .monospace()
                                .color(theme.text_secondary),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let pct_color = if stats.words >= current_goal as usize {
                                    theme.text_primary
                                } else {
                                    theme.text_secondary
                                };
                                ui.label(
                                    RichText::new(format!("{pct}%"))
                                        .size(11.0)
                                        .monospace()
                                        .strong()
                                        .color(pct_color),
                                );
                            });
                        });
                    } else {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Set a word target above 0 to track progress.")
                                .size(11.0)
                                .color(theme.text_muted),
                        );
                    }
                });
        });

    action
}

fn show_notes_tab(
    ui: &mut Ui,
    state: &mut AppState,
    atlas: &mut IconAtlas,
    theme: &ThemeColors,
) -> OutlineAction {
    let comments: Vec<DocComment> = state.active_tab().doc.comments.clone();
    let mut action = OutlineAction::None;

    ui.horizontal(|ui| {
        widgets::section_label(ui, theme, "NOTES");
        ui.add_space(2.0);
        count_badge(ui, theme, &comments.len().to_string());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if widgets::icon_button_compact(ui, atlas, theme, UiIcon::Plus, false, "Add note")
                .clicked()
            {
                action = OutlineAction::AddComment;
            }
        });
    });
    ui.add_space(6.0);

    if comments.is_empty() {
        widgets::hairline_frame(theme)
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(
                        "No notes yet. Click + to attach a note to the current block or selection.",
                    )
                    .size(12.0)
                    .color(theme.text_muted),
                );
            });
        return action;
    }

    egui::ScrollArea::vertical()
        .id_salt("outline_notes_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            for comment in &comments {
                let card_action = comment_card(ui, atlas, theme, comment);
                if card_action != OutlineAction::None {
                    action = card_action;
                }
            }
        });

    action
}

fn comment_card(
    ui: &mut Ui,
    atlas: &mut IconAtlas,
    theme: &ThemeColors,
    comment: &DocComment,
) -> OutlineAction {
    let mut action = OutlineAction::None;

    widgets::hairline_frame(theme)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());

            // Top header bar: status / anchor + Jump / Resolve / Delete icon buttons
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if comment.resolved {
                    ui.label(
                        RichText::new("Resolved")
                            .size(10.5)
                            .color(theme.text_muted)
                            .strong(),
                    );
                } else {
                    ui.label(
                        RichText::new(format!("Block {}", comment.block_idx + 1))
                            .size(10.5)
                            .monospace()
                            .color(theme.text_muted),
                    );
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if widgets::icon_button_compact(
                        ui,
                        atlas,
                        theme,
                        UiIcon::Trash,
                        false,
                        "Delete note",
                    )
                    .clicked()
                    {
                        action = OutlineAction::DeleteComment(comment.id);
                    }

                    let resolve_tip = if comment.resolved {
                        "Reopen note"
                    } else {
                        "Resolve note"
                    };
                    if widgets::icon_button_compact(
                        ui,
                        atlas,
                        theme,
                        UiIcon::Check,
                        comment.resolved,
                        resolve_tip,
                    )
                    .clicked()
                    {
                        action = OutlineAction::ResolveComment(comment.id);
                    }

                    if widgets::icon_button_compact(
                        ui,
                        atlas,
                        theme,
                        UiIcon::Fit,
                        false,
                        "Jump to block",
                    )
                    .clicked()
                    {
                        action = OutlineAction::JumpToBlock(comment.block_idx);
                    }
                });
            });

            // Clickable quote + comment body area: clicking anywhere jumps to the anchored block
            let body_bg_idx = ui.painter().add(egui::Shape::Noop);
            let body_inner = ui.vertical(|ui| {
                ui.set_width(ui.available_width());

                // Quoted excerpt (if any)
                let quote = comment.quote.trim();
                if !quote.is_empty() {
                    ui.add_space(4.0);
                    let snippet = if quote.chars().count() > 110 {
                        let truncated: String = quote.chars().take(109).collect();
                        format!("“{truncated}…”")
                    } else {
                        format!("“{quote}”")
                    };
                    let inner = egui::Frame::new()
                        .fill(theme.bg_elevated)
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(egui::Margin {
                            left: 9,
                            right: 6,
                            top: 4,
                            bottom: 4,
                        })
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.add(
                                egui::Label::new(
                                    RichText::new(snippet)
                                        .size(11.0)
                                        .italics()
                                        .color(theme.text_secondary),
                                )
                                .selectable(false),
                            );
                        });
                    let qrect = inner.response.rect;
                    let bar = egui::Rect::from_min_max(
                        egui::pos2(qrect.left() + 2.0, qrect.top() + 3.0),
                        egui::pos2(qrect.left() + 4.0, qrect.bottom() - 3.0),
                    );
                    ui.painter()
                        .rect_filled(bar, CornerRadius::same(1), theme.border_strong);
                }

                // Comment body
                ui.add_space(4.0);
                let mut body = RichText::new(&comment.text).size(12.0).color(if comment.resolved {
                    theme.text_muted
                } else {
                    theme.text_primary
                });
                if comment.resolved {
                    body = body.strikethrough();
                }
                ui.add(egui::Label::new(body).selectable(false));
            });

            let body_rect = body_inner.response.rect.expand2(Vec2::new(3.0, 2.0));
            let body_resp = ui
                .interact(
                    body_rect,
                    ui.scope_id().with(("comment_card_body", comment.id)),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if body_resp.hovered() {
                ui.painter().set(
                    body_bg_idx,
                    egui::Shape::rect_filled(body_rect, CornerRadius::same(4), theme.bg_hover),
                );
            }
            if body_resp.clicked() && action == OutlineAction::None {
                action = OutlineAction::JumpToBlock(comment.block_idx);
            }
        });

    action
}

fn stat_row(ui: &mut Ui, theme: &ThemeColors, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(12.0).color(theme.text_secondary));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(value)
                    .size(12.0)
                    .monospace()
                    .color(theme.text_primary),
            );
        });
    });
}

fn count_badge(ui: &mut Ui, theme: &ThemeColors, text: &str) {
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        FontId::monospace(10.5),
        theme.text_secondary,
    );
    let w = (galley.size().x + 10.0).max(20.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 17.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(4), theme.bg_elevated);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0, theme.border_subtle),
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(
        rect.center() - galley.size() * 0.5,
        galley,
        theme.text_secondary,
    );
}

fn draw_progress_bar(ui: &mut Ui, theme: &ThemeColors, fraction: f32) {
    let w = ui.available_width().max(24.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 6.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(3), theme.bg_elevated);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(3),
        Stroke::new(1.0, theme.border_subtle),
        egui::StrokeKind::Inside,
    );
    let fill_w = (rect.width() * fraction.clamp(0.0, 1.0)).round();
    if fill_w > 0.0 {
        let filled = egui::Rect::from_min_size(rect.min, Vec2::new(fill_w.max(4.0).min(rect.width()), rect.height()));
        ui.painter()
            .rect_filled(filled, CornerRadius::same(3), theme.accent);
    }
}

fn truncate_to_width(ui: &Ui, text: &str, font_id: &FontId, max_w: f32) -> String {
    let full = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font_id.clone(), Color32::WHITE);
    if full.size().x <= max_w {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let mut candidate: String = chars[..mid].iter().collect();
        candidate.push('…');
        let g = ui
            .painter()
            .layout_no_wrap(candidate, font_id.clone(), Color32::WHITE);
        if g.size().x <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let mut out: String = chars[..lo].iter().collect();
    out.push('…');
    out
}

fn format_count(n: usize) -> String {
    let s = n.to_string();
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(b as char);
    }
    out
}

fn format_minutes(mins: usize) -> String {
    if mins == 0 {
        "0 min".to_string()
    } else if mins == 1 {
        "1 min".to_string()
    } else {
        format!("{mins} min")
    }
}
