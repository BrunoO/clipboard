//! Card transform, custom script, security, and footer context-menu rendering.

use super::history_view::ItemAction;
use super::ClipboardApp;
use crate::db::{ClipboardItem, ItemKind};
use crate::icons;
use eframe::egui;

impl ClipboardApp {
    pub(super) fn render_card_transform_menu(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        is_revealed: bool,
        scripts: Option<&crate::script::ScriptRegistry>,
    ) -> ItemAction {
        let mut action = ItemAction::None;

        let card = &crate::i18n::current().card;
        if item.kind == ItemKind::Url {
            if ui
                .button(icons::button_label_job(
                    ui,
                    icons::ARROW_SQUARE_OUT,
                    &card.open,
                ))
                .on_hover_text(&card.open_link_tooltip)
                .clicked()
            {
                ui.close();
                action = ItemAction::OpenBrowser(item.content.trim().to_string());
            }
            ui.separator();
        }
        if item.kind != ItemKind::Files {
            let workbench_label =
                crate::i18n::fmt1(&card.open_workbench, crate::platform::PRIMARY_MODIFIER_NAME);
            if ui
                .button(icons::button_label_job(
                    ui,
                    icons::SLIDERS,
                    &workbench_label,
                ))
                .on_hover_text(&card.open_workbench_tooltip)
                .clicked()
            {
                ui.close();
                action = ItemAction::OpenInWorkbench(item.id);
            }
            ui.separator();
        }

        let image_action = Self::render_transform_menu_image_section(ui, item, scripts);
        if !matches!(image_action, ItemAction::None) {
            action = image_action;
        }

        let transform_action =
            Self::render_transform_menu_text_sections(ui, item, is_revealed, scripts);
        if !matches!(transform_action, ItemAction::None) {
            action = transform_action;
        }

        let security_action = Self::render_transform_menu_security_section(ui, item, is_revealed);
        if !matches!(security_action, ItemAction::None) {
            action = security_action;
        }

        let footer_action = Self::render_transform_menu_footer_actions(ui, item);
        if !matches!(footer_action, ItemAction::None) {
            action = footer_action;
        }

        action
    }

    fn render_transform_menu_image_section(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        scripts: Option<&crate::script::ScriptRegistry>,
    ) -> ItemAction {
        if item.kind != ItemKind::Image {
            return ItemAction::None;
        }

        let card = &crate::i18n::current().card;
        let ocr_clicked = crate::platform::supports_image_ocr()
            && ui
                .button(icons::button_label_job(
                    ui,
                    icons::FILE_TEXT,
                    &card.extract_text,
                ))
                .on_hover_text(&card.extract_text_tooltip)
                .clicked();
        let qr_clicked = ui
            .button(icons::button_label_job(
                ui,
                icons::MAGNIFYING_GLASS,
                &card.scan_qr,
            ))
            .on_hover_text(&card.scan_qr_tooltip)
            .clicked();
        let reindex_clicked = ui
            .button(icons::button_label_job(
                ui,
                icons::ARROWS_CLOCKWISE,
                &card.reindex_image,
            ))
            .on_hover_text(&card.reindex_image_tooltip)
            .clicked();
        let has_derived_text = item.ocr_text.is_some() || !item.qr_payloads.is_empty();
        let forget_clicked = has_derived_text
            && ui
                .button(icons::button_label_job(
                    ui,
                    icons::TRASH,
                    &card.forget_image_text,
                ))
                .on_hover_text(&card.forget_image_text_tooltip)
                .clicked();

        if ocr_clicked || qr_clicked || reindex_clicked || forget_clicked {
            ui.close();
        }

        let mut action = if ocr_clicked {
            ItemAction::ExtractTextFromImage(item.id)
        } else if qr_clicked {
            ItemAction::ScanQr(item.id)
        } else if reindex_clicked {
            ItemAction::ReindexImage(item.id)
        } else if forget_clicked {
            ItemAction::ForgetImageText(item.id)
        } else {
            ItemAction::None
        };

        let transform_action = Self::render_image_transforms_menu(ui, item);
        if !matches!(transform_action, ItemAction::None) {
            action = transform_action;
        }

        let script_action = Self::render_image_scripts_menu(ui, item, scripts);
        if !matches!(script_action, ItemAction::None) {
            action = script_action;
        }

        ui.separator();
        action
    }

    pub(super) fn render_image_scripts_menu(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        scripts: Option<&crate::script::ScriptRegistry>,
    ) -> ItemAction {
        if item.kind != ItemKind::Image {
            return ItemAction::None;
        }
        let card = &crate::i18n::current().card;
        let image_scripts: Vec<&crate::script::CustomScript> = scripts
            .map(|reg| {
                reg.scripts()
                    .iter()
                    .filter(|s| {
                        s.target == crate::script::ScriptTarget::Image
                            && reg.applies_to(s, item, true)
                    })
                    .collect()
            })
            .unwrap_or_default();
        if image_scripts.is_empty() {
            return ItemAction::None;
        }

        let categories = [
            crate::transform::TransformCategory::AiPrompt,
            crate::transform::TransformCategory::Excel,
            crate::transform::TransformCategory::PowerBi,
            crate::transform::TransformCategory::Cleanup,
            crate::transform::TransformCategory::Case,
            crate::transform::TransformCategory::Lines,
            crate::transform::TransformCategory::Developer,
            crate::transform::TransformCategory::Url,
            crate::transform::TransformCategory::Custom,
        ];
        let populated: Vec<_> = categories
            .iter()
            .copied()
            .filter(|cat| image_scripts.iter().any(|s| s.category == *cat))
            .collect();
        let show_headings = populated.len() > 1;

        let mut action = ItemAction::None;
        ui.menu_button(&card.image_scripts, |ui| {
            ui.set_max_width(360.0);
            let mut first_group = true;
            for cat in populated {
                if show_headings {
                    if !first_group {
                        ui.separator();
                    }
                    first_group = false;
                    ui.label(egui::RichText::new(cat.label()).small().strong().weak());
                }
                for script in &image_scripts {
                    if script.category != cat {
                        continue;
                    }
                    let label = icons::button_label_job(ui, icons::CODE, &script.name);
                    let resp = ui.button(label);
                    let clicked = resp.clicked();
                    resp.on_hover_ui(|ui| {
                        ui.set_max_width(320.0);
                        ui.label(&script.tooltip);
                        ui.label(
                            egui::RichText::new(crate::i18n::fmt1(
                                &card.image_script_origin,
                                &script.filename,
                            ))
                            .small()
                            .weak(),
                        );
                    });
                    if clicked {
                        ui.close();
                        action = ItemAction::RunImageScript {
                            item_id: item.id,
                            script_filename: script.filename.clone(),
                        };
                    }
                }
            }
        });
        action
    }

    pub(super) fn render_text_transforms_menu(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        is_revealed: bool,
        scripts: Option<&crate::script::ScriptRegistry>,
    ) -> ItemAction {
        let card = &crate::i18n::current().card;
        let mut action = ItemAction::None;
        ui.menu_button(&card.menu_transforms, |ui| {
            ui.set_max_width(360.0);
            let section_action =
                Self::render_transform_menu_text_sections(ui, item, is_revealed, scripts);
            if !matches!(section_action, ItemAction::None) {
                action = section_action;
            }
        });
        action
    }

    pub(super) fn render_image_transforms_menu(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
    ) -> ItemAction {
        use crate::image_transform::{ImageTransform, ImageTransformCategory};

        let card = &crate::i18n::current().card;
        let mut action = ItemAction::None;
        ui.menu_button(&card.image_transforms, |ui| {
            ui.set_max_width(360.0);
            let mut first_group = true;
            for category in ImageTransformCategory::ALL {
                let transforms: Vec<ImageTransform> = ImageTransform::ALL
                    .iter()
                    .copied()
                    .filter(|t| t.category() == category && t.applies_to(item))
                    .collect();
                if transforms.is_empty() {
                    continue;
                }
                if !first_group {
                    ui.separator();
                }
                first_group = false;
                ui.label(
                    egui::RichText::new(category.label())
                        .small()
                        .strong()
                        .weak(),
                );
                for transform in transforms {
                    let resp = ui
                        .button(icons::button_label_job(ui, icons::IMAGE, transform.label()))
                        .on_hover_text(transform.tooltip());
                    if resp.clicked() {
                        ui.close();
                        action = ItemAction::RunImageTransform {
                            item_id: item.id,
                            transform,
                        };
                    }
                }
            }
        });
        action
    }

    fn render_transform_menu_text_sections(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        is_revealed: bool,
        scripts: Option<&crate::script::ScriptRegistry>,
    ) -> ItemAction {
        if matches!(item.kind, ItemKind::Image | ItemKind::Files) {
            return ItemAction::None;
        }

        let mut action = ItemAction::None;
        let applicable: Vec<crate::transform::TextTransform> = crate::transform::TextTransform::ALL
            .iter()
            .copied()
            .filter(|t| t.applies_to(item))
            .collect();

        let categories = [
            crate::transform::TransformCategory::AiPrompt,
            crate::transform::TransformCategory::Excel,
            crate::transform::TransformCategory::PowerBi,
            crate::transform::TransformCategory::Cleanup,
            crate::transform::TransformCategory::Case,
            crate::transform::TransformCategory::Lines,
            crate::transform::TransformCategory::Developer,
            crate::transform::TransformCategory::Url,
            crate::transform::TransformCategory::Custom,
        ];

        for cat in categories {
            let cat_action = Self::render_transform_menu_category(
                ui,
                item,
                &applicable,
                scripts,
                cat,
                is_revealed,
            );
            if !matches!(cat_action, ItemAction::None) {
                action = cat_action;
            }
        }

        ui.separator();
        action
    }

    fn render_transform_menu_category(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        applicable: &[crate::transform::TextTransform],
        scripts: Option<&crate::script::ScriptRegistry>,
        cat: crate::transform::TransformCategory,
        is_revealed: bool,
    ) -> ItemAction {
        let cat_transforms: Vec<crate::transform::TextTransform> = applicable
            .iter()
            .copied()
            .filter(|t| t.category() == cat)
            .collect();

        let cat_scripts: Vec<&crate::script::CustomScript> = scripts
            .map(|reg| {
                reg.scripts()
                    .iter()
                    .filter(|s| s.category == cat && reg.applies_to(s, item, is_revealed))
                    .collect()
            })
            .unwrap_or_default();

        if cat_transforms.is_empty() && cat_scripts.is_empty() {
            return ItemAction::None;
        }

        let mut action = ItemAction::None;
        let menu_resp = ui.menu_button(cat.label(), |ui| {
            for t in &cat_transforms {
                let transform_action = Self::render_transform_menu_item(ui, item, *t, is_revealed);
                if !matches!(transform_action, ItemAction::None) {
                    action = transform_action;
                }
            }
            if !cat_transforms.is_empty() && !cat_scripts.is_empty() {
                ui.separator();
            }
            if let Some(reg) = scripts {
                for script in cat_scripts {
                    let script_action =
                        Self::render_custom_script_menu_item(ui, item, reg, script, is_revealed);
                    if !matches!(script_action, ItemAction::None) {
                        action = script_action;
                    }
                }
            }
        });
        menu_resp.response.on_hover_text(cat.tooltip());
        action
    }

    fn render_custom_script_menu_item(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        registry: &crate::script::ScriptRegistry,
        script: &crate::script::CustomScript,
        is_revealed: bool,
    ) -> ItemAction {
        const MAX_HOVER_PREVIEW_BYTES: usize = 32_768;
        let card = &crate::i18n::current().card;

        let label = icons::button_label_job(ui, icons::CODE, &script.name);
        let resp = ui.button(label);
        let clicked = resp.clicked();

        resp.on_hover_ui(|ui| {
            ui.set_max_width(360.0);
            ui.label(&script.tooltip);
            ui.label(
                egui::RichText::new(crate::i18n::fmt1(&card.script_origin, &script.filename))
                    .small()
                    .weak(),
            );

            if !Self::can_render_hover_preview(ui, item, is_revealed, MAX_HOVER_PREVIEW_BYTES) {
                return;
            }

            match registry.execute(script, &item.content) {
                Ok(output) => {
                    ui.add_space(4.0);
                    ui.separator();
                    let preview = crate::transform::format_preview_snippet(&output, 6, 72);
                    ui.label(egui::RichText::new(preview).monospace().small());
                }
                Err(err) => {
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(crate::i18n::fmt1(&card.script_error, err))
                            .small()
                            .italics(),
                    );
                }
            }
        });

        if !clicked {
            return ItemAction::None;
        }

        ui.close();
        match registry.execute(script, &item.content) {
            Ok(content) => ItemAction::CopyTransformed {
                toast: script.toast_success(),
                content,
                is_secret: item.kind == ItemKind::Secret,
            },
            Err(err) => ItemAction::ShowWarning(crate::i18n::fmt2(
                &crate::i18n::current().workbench.status_script_failed,
                &script.name,
                err,
            )),
        }
    }

    fn can_render_hover_preview(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        is_revealed: bool,
        max_bytes: usize,
    ) -> bool {
        let card = &crate::i18n::current().card;
        if item.kind == ItemKind::Secret && !is_revealed {
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(&card.preview_secret_hidden)
                    .small()
                    .weak()
                    .italics(),
            );
            return false;
        }
        if item.content.len() > max_bytes {
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(&card.preview_large_omitted)
                    .small()
                    .weak()
                    .italics(),
            );
            return false;
        }
        true
    }

    fn render_transform_menu_item(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        t: crate::transform::TextTransform,
        is_revealed: bool,
    ) -> ItemAction {
        const MAX_HOVER_PREVIEW_BYTES: usize = 32_768;
        let card = &crate::i18n::current().card;

        let resp = ui.button(t.label());
        let clicked = resp.clicked();

        resp.on_hover_ui(|ui| {
            ui.set_max_width(360.0);
            ui.label(t.tooltip());

            if !Self::can_render_hover_preview(ui, item, is_revealed, MAX_HOVER_PREVIEW_BYTES) {
                return;
            }

            if let Ok(output) = t.apply_with_summary(&item.content) {
                if let Some(summary) = output.summary {
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(summary).small().strong());
                }
                ui.add_space(4.0);
                ui.separator();
                let preview = crate::transform::format_preview_snippet(&output.text, 6, 72);
                ui.label(egui::RichText::new(preview).monospace().small());
            }
        });

        if !clicked {
            return ItemAction::None;
        }

        ui.close();
        match t.apply_with_summary(&item.content) {
            Ok(output) => ItemAction::CopyTransformed {
                toast: t.toast_for_output(output.summary.as_deref()),
                content: output.text,
                is_secret: item.kind == ItemKind::Secret,
            },
            Err(e) => ItemAction::ShowWarning(crate::i18n::fmt1(&card.transform_failed, e)),
        }
    }

    fn render_transform_menu_security_section(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        is_revealed: bool,
    ) -> ItemAction {
        let card = &crate::i18n::current().card;
        let mut action = ItemAction::None;

        if !matches!(item.kind, ItemKind::Image | ItemKind::Files) {
            let is_secret = item.kind == ItemKind::Secret;
            let secret_label = if is_secret {
                format!(
                    "{} {}",
                    icons::LOCK_OPEN,
                    crate::i18n::fmt1(
                        &card.menu_unmark_secret,
                        crate::platform::PRIMARY_MODIFIER_NAME
                    )
                )
            } else {
                format!(
                    "{} {}",
                    icons::LOCK,
                    crate::i18n::fmt1(
                        &card.menu_mark_secret,
                        crate::platform::PRIMARY_MODIFIER_NAME
                    )
                )
            };
            if ui.button(secret_label).clicked() {
                ui.close();
                action = ItemAction::ToggleSecret(item.id, !is_secret);
            }

            if is_secret {
                let reveal_icon = if is_revealed {
                    icons::EYE_SLASH
                } else {
                    icons::EYE
                };
                let reveal_text = if is_revealed {
                    &card.menu_mask_content
                } else {
                    &card.menu_reveal_content
                };
                let reveal_label = icons::button_label_job(ui, reveal_icon, reveal_text);
                if ui.button(reveal_label).clicked() {
                    ui.close();
                    action = ItemAction::ToggleRevealSecret(item.id);
                }
            }
        }

        let pin_text = if item.is_pinned {
            &card.menu_unpin
        } else {
            &card.menu_pin
        };
        let pin_label = icons::button_label_job(ui, icons::PUSH_PIN, pin_text);
        if ui.button(pin_label).clicked() {
            ui.close();
            action = ItemAction::TogglePin(item.id);
        }

        if ui
            .button(icons::button_label_job(
                ui,
                icons::PENCIL,
                &card.menu_edit_annotation,
            ))
            .clicked()
        {
            ui.close();
            action = ItemAction::EditAnnotation(item.id);
        }

        ui.separator();
        action
    }

    fn render_transform_menu_footer_actions(ui: &mut egui::Ui, item: &ClipboardItem) -> ItemAction {
        let card = &crate::i18n::current().card;
        let copy_action = if ui
            .button(icons::button_label_job(ui, icons::COPY, &card.menu_copy))
            .clicked()
        {
            ui.close();
            Self::item_copy_action(item)
        } else {
            ItemAction::None
        };

        if ui
            .button(icons::button_label_job(ui, icons::TRASH, &card.menu_delete))
            .clicked()
        {
            ui.close();
            ItemAction::Delete(item.id)
        } else {
            copy_action
        }
    }
}
