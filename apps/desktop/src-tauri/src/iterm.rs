//! Read iTerm's default profile colors. Tests pass sample plists; the command
//! reads only `~/Library/Preferences/com.googlecode.iterm2.plist`.

use plist::Value;
use serde::Serialize;

/// A named terminal palette. Each color is `#rrggbb`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Colors {
    pub name: String,
    pub foreground: String,
    pub background: String,
    pub cursor: String,
    pub ansi: [String; 16],
}

/// Colors of iTerm's default profile, or `None` when the file is missing a
/// color or is not a plist.
pub fn colors(plist: &[u8]) -> Option<Colors> {
    let value = Value::from_reader(std::io::Cursor::new(plist)).ok()?;
    let dict = value.as_dictionary()?;
    let guid = dict.get("Default Bookmark Guid")?.as_string()?;
    let bookmarks = dict.get("New Bookmarks")?.as_array()?;
    let profile = bookmarks.iter().find_map(|item| {
        let profile = item.as_dictionary()?;
        (profile.get("Guid")?.as_string()? == guid).then_some(profile)
    })?;
    let dark = profile
        .get("Use Separate Colors for Light and Dark Mode")
        .and_then(Value::as_boolean)
        .unwrap_or(false);
    let suffix = if dark { " (Dark)" } else { "" };
    let mut ansi = Vec::with_capacity(16);
    for i in 0..16 {
        ansi.push(read_color(profile, &format!("Ansi {i} Color{suffix}"))?);
    }
    Some(Colors {
        name: "Custom".into(),
        foreground: read_color(profile, &format!("Foreground Color{suffix}"))?,
        background: read_color(profile, &format!("Background Color{suffix}"))?,
        cursor: read_color(profile, &format!("Cursor Color{suffix}"))?,
        ansi: ansi.try_into().ok()?,
    })
}

fn read_color(profile: &plist::Dictionary, key: &str) -> Option<String> {
    let dict = profile.get(key)?.as_dictionary()?;
    let r = component(dict.get("Red Component")?)?;
    let g = component(dict.get("Green Component")?)?;
    let b = component(dict.get("Blue Component")?)?;
    Some(format!("#{r:02x}{g:02x}{b:02x}"))
}

fn component(value: &Value) -> Option<u8> {
    let n = value
        .as_real()
        .or_else(|| value.as_signed_integer().map(|i| i as f64))?;
    Some((n * 255.0).round().clamp(0.0, 255.0) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn color(r: f64, g: f64, b: f64) -> String {
        format!(
            "<dict>\
             <key>Red Component</key><real>{r}</real>\
             <key>Green Component</key><real>{g}</real>\
             <key>Blue Component</key><real>{b}</real>\
             </dict>"
        )
    }

    fn profile(
        guid: &str,
        fg: &str,
        bg: &str,
        cursor: &str,
        ansi: &[String],
        dark: Option<(&str, &str, &str, &[String])>,
    ) -> String {
        let mut body = format!(
            "<key>Guid</key><string>{guid}</string>\
             <key>Foreground Color</key>{fg}\
             <key>Background Color</key>{bg}\
             <key>Cursor Color</key>{cursor}"
        );
        for (i, value) in ansi.iter().enumerate() {
            body.push_str(&format!("<key>Ansi {i} Color</key>{value}"));
        }
        if let Some((fg, bg, cursor, ansi)) = dark {
            body.push_str("<key>Use Separate Colors for Light and Dark Mode</key><true/>");
            body.push_str(&format!(
                "<key>Foreground Color (Dark)</key>{fg}\
                 <key>Background Color (Dark)</key>{bg}\
                 <key>Cursor Color (Dark)</key>{cursor}"
            ));
            for (i, value) in ansi.iter().enumerate() {
                body.push_str(&format!("<key>Ansi {i} Color (Dark)</key>{value}"));
            }
        }
        format!("<dict>{body}</dict>")
    }

    fn plist(default: &str, profiles: &[String]) -> Vec<u8> {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
             <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
             \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\
             <plist version=\"1.0\"><dict>\
             <key>Default Bookmark Guid</key><string>{default}</string>\
             <key>New Bookmarks</key><array>{}</array>\
             </dict></plist>",
            profiles.join("")
        )
        .into_bytes()
    }

    fn ansi_light() -> Vec<String> {
        (0..16).map(|i| color(i as f64 / 15.0, 0.0, 0.0)).collect()
    }

    fn ansi_dark() -> Vec<String> {
        (0..16).map(|i| color(0.0, i as f64 / 15.0, 0.0)).collect()
    }

    #[test]
    fn the_default_profile_is_chosen_by_guid() {
        let other = profile(
            "other",
            &color(1.0, 0.0, 0.0),
            &color(0.0, 0.0, 0.0),
            &color(1.0, 1.0, 1.0),
            &ansi_light(),
            None,
        );
        let wanted = profile(
            "wanted",
            &color(0.0, 0.0, 1.0),
            &color(0.0, 0.0, 0.0),
            &color(1.0, 1.0, 1.0),
            &ansi_dark(),
            None,
        );
        let got = colors(&plist("wanted", &[other, wanted])).expect("default profile");
        assert_eq!(got.foreground, "#0000ff");
        assert_eq!(got.ansi[15], "#00ff00");
        assert_eq!(got.name, "Custom");
    }

    #[test]
    fn dark_keys_are_used_when_separate_mode_is_on() {
        let profile = profile(
            "wanted",
            &color(1.0, 0.0, 0.0),
            &color(1.0, 1.0, 1.0),
            &color(1.0, 0.0, 0.0),
            &ansi_light(),
            Some((
                &color(0.0, 0.0, 1.0),
                &color(0.0, 0.0, 0.0),
                &color(0.0, 1.0, 0.0),
                &ansi_dark(),
            )),
        );
        let got = colors(&plist("wanted", &[profile])).expect("dark colors");
        assert_eq!(got.foreground, "#0000ff");
        assert_eq!(got.background, "#000000");
        assert_eq!(got.cursor, "#00ff00");
        assert_eq!(got.ansi[15], "#00ff00");
    }

    #[test]
    fn a_missing_color_or_a_damaged_file_is_none() {
        assert!(colors(b"not a plist").is_none());
        let incomplete = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
             <plist version=\"1.0\"><dict>\
             <key>Default Bookmark Guid</key><string>wanted</string>\
             <key>New Bookmarks</key><array><dict>\
             <key>Guid</key><string>wanted</string>\
             <key>Foreground Color</key>{}\
             <key>Background Color</key>{}\
             </dict></array></dict></plist>",
            color(1.0, 1.0, 1.0),
            color(0.0, 0.0, 0.0)
        );
        assert!(colors(incomplete.as_bytes()).is_none());
    }

    #[test]
    fn components_are_rounded_and_clamped() {
        let profile = profile(
            "wanted",
            &color(0.5, 1.1, -0.1),
            &color(0.0, 0.0, 0.0),
            &color(1.0, 1.0, 1.0),
            &ansi_light(),
            None,
        );
        let got = colors(&plist("wanted", &[profile])).expect("rounded");
        // 0.5 * 255 = 127.5, which rounds to 128.
        assert_eq!(got.foreground, "#80ff00");
    }
}
