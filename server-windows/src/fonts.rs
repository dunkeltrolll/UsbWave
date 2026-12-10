use std::fs;
use std::path::PathBuf;

use eframe::egui;

use crate::i18n::Lang;

fn try_push_font(
    fonts: &mut egui::FontDefinitions,
    fonts_dir: &PathBuf,
    candidates: &[(&str, &str)],
) -> bool {
    for (file, _display) in candidates {
        let full = fonts_dir.join(file);
        if full.exists() {
            if let Ok(bytes) = fs::read(&full) {
                let key = format!("sys_cjk_{file}");
                if !fonts.font_data.contains_key(&key) {
                    let mut data = egui::FontData::from_owned(bytes);
                    data.index = 0;
                    fonts.font_data.insert(key.clone(), data);
                    if let Some(prop) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                        prop.push(key.clone());
                    }
                    if let Some(mono) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
                        mono.push(key);
                    }
                }
                return true;
            }
        }
    }
    false
}

/// Loads the appropriate Windows system font at runtime for CJK languages and adds it
/// as a fallback to egui's default fonts (never embeds CJK fonts inside the .exe).
/// Returns `Ok(())` for Latin/Cyrillic or when the CJK font loads cleanly, or `Err`
/// with the expected font name if missing (caller falls back to English and warns).
pub fn apply_fonts_for_lang(ctx: &egui::Context, lang: Lang) -> Result<(), String> {
    let mut fonts = egui::FontDefinitions::default();

    let zh: &[(&str, &str)] = &[
        ("msyh.ttc", "Microsoft YaHei"),
        ("msyh.ttf", "Microsoft YaHei"),
        ("simhei.ttf", "SimHei"),
    ];
    let ja: &[(&str, &str)] = &[
        ("YuGothM.ttc", "Yu Gothic UI"),
        ("YuGothR.ttc", "Yu Gothic UI"),
        ("meiryo.ttc", "Meiryo"),
        ("msgothic.ttc", "MS Gothic"),
    ];
    let ko: &[(&str, &str)] = &[
        ("malgun.ttf", "Malgun Gothic"),
        ("malgunsl.ttf", "Malgun Gothic"),
    ];

    let win_dir = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let fonts_dir = win_dir.join("Fonts");

    // Prioritize the active CJK language's font first after egui's default font
    let required: Option<(&[(&str, &str)], &str)> = match lang {
        Lang::ZhCn => Some((zh, "Microsoft YaHei")),
        Lang::Ja => Some((ja, "Yu Gothic UI")),
        Lang::Ko => Some((ko, "Malgun Gothic")),
        _ => None,
    };

    if let Some((cands, name)) = required {
        if !try_push_font(&mut fonts, &fonts_dir, cands) {
            ctx.set_fonts(fonts);
            return Err(name.to_string());
        }
    }

    // Also append remaining available Windows CJK fonts as trailing fallbacks so
    // native language names in the Globe selector render without tofu (□).
    let _ = try_push_font(&mut fonts, &fonts_dir, zh);
    let _ = try_push_font(&mut fonts, &fonts_dir, ja);
    let _ = try_push_font(&mut fonts, &fonts_dir, ko);

    ctx.set_fonts(fonts);
    Ok(())
}
