//! Built-in original geometric SVG cursor templates for all 17 Windows [`CursorRole`]s (`M2.3`).

use crate::cursors::CursorRole;

/// Generates an original, permissively licensed (`MIT OR Apache-2.0`) Fluent-adjacent vector SVG for `role`.
#[must_use]
pub fn builtin_vector_svg_for_role(role: CursorRole, accent_rgb: u32) -> String {
    let acc = format!("#{:06X}", accent_rgb & 0x00FF_FFFF);
    let (hx, hy) = role.default_hotspot_norm();
    let body = match role {
        CursorRole::Arrow => {
            r##"<polygon points="4,3 4,25 10,19 14,28 18,26 14,17 22,17" fill="#FFFFFF" stroke="#181A1F" stroke-width="2.0"/>"##.to_owned()
        }
        CursorRole::Help => format!(
            r##"<polygon points="4,3 4,23 9,18 13,26 16,24 12,16 19,16" fill="#FFFFFF" stroke="#181A1F" stroke-width="2.0"/><circle cx="23" cy="22" r="6" fill="{acc}" stroke="#FFFFFF" stroke-width="1.5"/>"##
        ),
        CursorRole::AppStarting => format!(
            r##"<polygon points="4,3 4,23 9,18 13,26 16,24 12,16 19,16" fill="#FFFFFF" stroke="#181A1F" stroke-width="2.0"/><circle cx="23" cy="10" r="6" fill="none" stroke="{acc}" stroke-width="2.5"/>"##
        ),
        CursorRole::Wait => format!(
            r##"<circle cx="16" cy="16" r="11" fill="#181A1F" opacity="0.82"/><circle cx="16" cy="16" r="8" fill="none" stroke="{acc}" stroke-width="3.0"/>"##
        ),
        CursorRole::Crosshair => {
            r##"<rect x="15" y="4" width="2" height="24" fill="#FFFFFF" stroke="#181A1F" stroke-width="1.0"/><rect x="4" y="15" width="24" height="2" fill="#FFFFFF" stroke="#181A1F" stroke-width="1.0"/>"##.to_owned()
        }
        CursorRole::IBeam => {
            r##"<rect x="11" y="4" width="10" height="2.5" fill="#FFFFFF" stroke="#181A1F" stroke-width="1.0"/><rect x="15" y="6" width="2" height="20" fill="#FFFFFF" stroke="#181A1F" stroke-width="1.0"/><rect x="11" y="25.5" width="10" height="2.5" fill="#FFFFFF" stroke="#181A1F" stroke-width="1.0"/>"##.to_owned()
        }
        CursorRole::NWPen => format!(
            r##"<polygon points="4,28 9,27 26,10 22,6 5,23" fill="#FFFFFF" stroke="#181A1F" stroke-width="1.8"/><circle cx="24" cy="8" r="2.5" fill="{acc}"/>"##
        ),
        CursorRole::No => {
            r##"<circle cx="16" cy="16" r="11" fill="none" stroke="#D83B01" stroke-width="3.2"/><polygon points="8,10 10,8 24,22 22,24" fill="#D83B01"/>"##.to_owned()
        }
        other => resize_or_special_svg(other, &acc),
    };
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32" data-hotspot-x="{:.2}" data-hotspot-y="{:.2}">{body}</svg>"#,
        hx * 32.0,
        hy * 32.0
    )
}

fn resize_or_special_svg(role: CursorRole, acc: &str) -> String {
    match role {
        CursorRole::SizeNs => {
            r##"<polygon points="16,3 22,10 18,10 18,22 22,22 16,29 10,22 14,22 14,10 10,10" fill="#FFFFFF" stroke="#181A1F" stroke-width="1.6"/>"##.to_owned()
        }
        CursorRole::SizeWe => {
            r##"<polygon points="3,16 10,10 10,14 22,14 22,10 29,16 22,22 22,18 10,18 10,22" fill="#FFFFFF" stroke="#181A1F" stroke-width="1.6"/>"##.to_owned()
        }
        CursorRole::SizeNwse => {
            r##"<polygon points="5,5 15,5 12,8 24,20 27,17 27,27 17,27 20,24 8,12 5,15" fill="#FFFFFF" stroke="#181A1F" stroke-width="1.6"/>"##.to_owned()
        }
        CursorRole::SizeNesw => {
            r##"<polygon points="27,5 27,15 24,12 12,24 15,27 5,27 5,17 8,20 20,8 17,5" fill="#FFFFFF" stroke="#181A1F" stroke-width="1.6"/>"##.to_owned()
        }
        CursorRole::SizeAll => {
            r##"<polygon points="16,3 21,8 18,8 18,14 24,14 24,11 29,16 24,21 24,18 18,18 18,24 21,24 16,29 11,24 14,24 14,18 8,18 8,21 3,16 8,11 8,14 14,14 14,8 11,8" fill="#FFFFFF" stroke="#181A1F" stroke-width="1.4"/>"##.to_owned()
        }
        CursorRole::UpArrow => {
            r##"<polygon points="16,4 24,14 19,14 19,28 13,28 13,14 8,14" fill="#FFFFFF" stroke="#181A1F" stroke-width="1.8"/>"##.to_owned()
        }
        CursorRole::Hand => format!(
            r##"<polygon points="11,4 15,4 15,13 24,13 24,26 9,26 6,19 11,17" fill="#FFFFFF" stroke="#181A1F" stroke-width="1.8"/><circle cx="13" cy="6" r="1.8" fill="{acc}"/>"##
        ),
        CursorRole::Pin => format!(
            r##"<circle cx="16" cy="12" r="7" fill="{acc}" stroke="#FFFFFF" stroke-width="2.0"/><polygon points="13,18 19,18 16,28" fill="{acc}" stroke="#181A1F" stroke-width="1.5"/>"##
        ),
        _ => format!(
            r##"<circle cx="16" cy="10" r="5" fill="#FFFFFF" stroke="#181A1F" stroke-width="1.8"/><polygon points="7,27 10,18 22,18 25,27" fill="{acc}" stroke="#181A1F" stroke-width="1.8"/>"##
        ),
    }
}
