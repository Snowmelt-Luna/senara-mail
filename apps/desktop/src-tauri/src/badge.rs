//! Unread badge refresh across the tray tooltip/title, window title and the
//! taskbar / dock badge. Emits `senara://unread-changed` so the sidebar stays
//! in step without polling.

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use mail_store::FolderUnread;

use crate::state::AppState;

/// Emitted after the unread counts changed (sync pass, flag change, account removal).
pub const EVENT_UNREAD_CHANGED: &str = "senara://unread-changed";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnreadSummary {
    pub total: u32,
    pub folders: Vec<FolderUnread>,
}

/// Recompute unread counts from the local store and update every surface.
pub fn refresh(app: &AppHandle) {
    let folders = {
        let state = app.state::<AppState>();
        let Ok(store) = state.store.lock() else {
            return;
        };
        match store.unread_counts() {
            Ok(counts) => counts,
            Err(_) => return,
        }
    };
    let total: u32 = folders.iter().map(|row| row.unread).sum();
    set_surface(app, total);
    let _ = app.emit(
        EVENT_UNREAD_CHANGED,
        UnreadSummary {
            total,
            folders: folders.clone(),
        },
    );
}

fn set_surface(app: &AppHandle, total: u32) {
    let base = "Senara Mail";

    if let Some(tray) = app.tray_by_id("main-tray") {
        let tooltip = if total == 0 {
            base.to_string()
        } else {
            format!("{base} · {total} unread")
        };
        let _ = tray.set_tooltip(Some(tooltip));
        #[cfg(target_os = "macos")]
        {
            let title = if total == 0 {
                None
            } else {
                Some(total.to_string())
            };
            let _ = tray.set_title(title);
        }
    }

    if let Some(window) = app.get_webview_window("main") {
        let title = if total == 0 {
            base.to_string()
        } else {
            format!("{base} ({total})")
        };
        let _ = window.set_title(&title);

        #[cfg(not(target_os = "windows"))]
        {
            let count = if total == 0 {
                None
            } else {
                Some(i64::from(total))
            };
            let _ = window.set_badge_count(count);
        }
        #[cfg(target_os = "windows")]
        {
            let icon = if total == 0 {
                None
            } else {
                Some(overlay_icon(total))
            };
            let _ = window.set_overlay_icon(icon);
        }
    }
}

#[cfg(target_os = "windows")]
fn overlay_icon(total: u32) -> tauri::image::Image<'static> {
    use tauri::image::Image;

    const SIZE: usize = 32;
    const BRASS: [u8; 3] = [0x8A, 0x6A, 0x3E];
    const PAPER: [u8; 3] = [0xFB, 0xF9, 0xF4];
    let mut pixels = vec![0u8; SIZE * SIZE * 4];

    // Filled brass disc.
    let radius = 15.0_f32;
    let center = 15.5_f32;
    for y in 0..SIZE {
        for x in 0..SIZE {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            if dx * dx + dy * dy <= radius * radius {
                let idx = (y * SIZE + x) * 4;
                pixels[idx..idx + 3].copy_from_slice(&BRASS);
                pixels[idx + 3] = 0xFF;
            }
        }
    }

    // Draw the count (clamped to 99) with a 3x5 bitmap font scaled 3x.
    let label = if total > 99 {
        "99".to_string()
    } else {
        total.to_string()
    };
    let scale = 3usize;
    let advance = 4 * scale;
    let text_w = label.len() * advance - scale;
    let start_x = (SIZE as isize - text_w as isize) / 2;
    let start_y = (SIZE as isize - (5 * scale) as isize) / 2;
    for (index, ch) in label.chars().enumerate() {
        if let Some(rows) = digit_glyph(ch) {
            for (row, bits) in rows.iter().enumerate() {
                for col in 0..3usize {
                    if bits & (1 << (2 - col)) == 0 {
                        continue;
                    }
                    for sy in 0..scale {
                        for sx in 0..scale {
                            let x = start_x + (index * advance + col * scale + sx) as isize;
                            let y = start_y + (row * scale + sy) as isize;
                            if x >= 0 && y >= 0 && (x as usize) < SIZE && (y as usize) < SIZE {
                                let idx = (y as usize * SIZE + x as usize) * 4;
                                pixels[idx..idx + 3].copy_from_slice(&PAPER);
                                pixels[idx + 3] = 0xFF;
                            }
                        }
                    }
                }
            }
        }
    }
    Image::new_owned(pixels, SIZE as u32, SIZE as u32)
}

#[cfg(target_os = "windows")]
fn digit_glyph(ch: char) -> Option<[u8; 5]> {
    match ch {
        '0' => Some([0b111, 0b101, 0b101, 0b101, 0b111]),
        '1' => Some([0b010, 0b110, 0b010, 0b010, 0b111]),
        '2' => Some([0b111, 0b001, 0b111, 0b100, 0b111]),
        '3' => Some([0b111, 0b001, 0b111, 0b001, 0b111]),
        '4' => Some([0b101, 0b101, 0b111, 0b001, 0b001]),
        '5' => Some([0b111, 0b100, 0b111, 0b001, 0b111]),
        '6' => Some([0b111, 0b100, 0b111, 0b101, 0b111]),
        '7' => Some([0b111, 0b001, 0b010, 0b010, 0b010]),
        '8' => Some([0b111, 0b101, 0b111, 0b101, 0b111]),
        '9' => Some([0b111, 0b101, 0b111, 0b001, 0b111]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    #[allow(unused_imports)]
    use super::*;

    #[cfg(target_os = "windows")]
    #[test]
    fn overlay_icon_paints_a_disc_and_digits() {
        let icon = overlay_icon(3);
        assert_eq!(icon.width(), 32);
        assert_eq!(icon.height(), 32);
        let rgba = icon.rgba();
        assert_eq!(rgba.len(), 32 * 32 * 4);
        // Center pixel belongs to the digit glyph (paper colour), some corner
        // stays transparent, and a ring pixel is brass.
        let alpha = |x: usize, y: usize| rgba[(y * 32 + x) * 4 + 3];
        assert_eq!(alpha(0, 0), 0, "corners stay transparent");
        assert_eq!(alpha(16, 16), 255, "centre is opaque");
        let opaque = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[3] == 255)
            .count();
        assert!(opaque > 300, "disc covers a good part of the icon");
    }
}
