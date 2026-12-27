//! The songs behind the links in the box, by name, before they are in the queue.

use super::*;

/// Rows shown at first, and added by each press of Show More.
const STEP: usize = 50;

pub(super) fn list(s: &mut App, ui: &mut Ui<'_>) {
    let links = pasted_links(s);
    // One pasted link says enough in the box itself.
    if links.is_empty() || links.len() == 1 && s.named(&links[0]).is_none() {
        return;
    }
    let p = pal();
    let shown = links.len().min(STEP * (1 + s.pending_more));
    let (mut remove, mut more, mut pictures) = (None, false, Vec::new());
    let songs = if links.len() == 1 { "1 Song Ready".to_owned() } else { format!("{} Songs Ready", links.len()) };
    ui.key("pending", |ui| {
        ui.column().w_fill().gap(8).children(|ui| {
            kit::on_baseline(ui, |ui| {
                ui.text(songs).font_medium().text_color(p.text);
                ui.text("Press Download to add them to the queue.").text_sm().text_color(p.text_muted);
            });
            group(ui, |ui| {
                for (index, url) in links.iter().take(shown).enumerate() {
                    if index > 0 {
                        kit::separator(ui);
                    }
                    let item = s.named(url);
                    let artwork = item.as_ref().and_then(|item| item.artwork.clone()).filter(|_| index < STEP);
                    let host = crate::extensions::url_host(url).unwrap_or_default();
                    let service = s.detect_service(&host);
                    let title = item.as_ref().map_or(url.as_str(), |item| item.title.as_str());
                    let detail = item.as_ref().map(|item| item.detail.as_str()).filter(|detail| !detail.is_empty());
                    ui.key(("pending-row", index), |ui| {
                        ui.row().w_fill().px(12).py(6).gap(12).items_center().hover(|st| st.bg(p.hover)).children(|ui| {
                            kit::cover(ui, artwork.as_deref().and_then(|url| s.catalog.artwork(url)), theme::LEAD);
                            ui.column().w_fill().min_w(80).gap(2).layout_priority(0.5).children(|ui| {
                                ui.text(title).font_medium().text_color(p.text).truncate();
                                ui.text(detail.unwrap_or(service.map_or("Link", |service| service.name))).text_sm().text_color(p.text_muted).truncate();
                            });
                            if !kit::logo(ui, service.and_then(|service| s.provider_logos.get(service.key)), 16.0) {
                                kit::icon(ui, icons::LINK, 14.0, p.text_dim);
                            }
                            if kit::icon_button(ui, &format!("pending-remove-{index}"), icons::X, &format!("Remove {title}")).clicked() {
                                remove = Some(index);
                            }
                        });
                    });
                    pictures.extend(artwork);
                }
                if shown < links.len() {
                    kit::separator(ui);
                    ui.row().w_fill().py(6).justify_center().children(|ui| {
                        more = kit::button(ui, "pending-more", &format!("Show More ({} Below)", links.len() - shown), None, Variant::Ghost).clicked();
                    });
                }
            });
        });
    });
    for url in pictures {
        s.request_catalog_artwork(&url);
    }
    if more {
        s.pending_more += 1;
    }
    if let Some(index) = remove {
        s.remove_pending(&links[index]);
    }
}
