//! Portable settings: `sizesight.ini` next to the executable when that folder is
//! writable, otherwise `%APPDATA%\SizeSight\sizesight.ini`.

use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeChoice {
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorMode {
    Type,
    Age,
    Folder,
}

impl ColorMode {
    pub fn label(self) -> &'static str {
        match self {
            ColorMode::Type => "Por tipo",
            ColorMode::Age => "Por idade",
            ColorMode::Folder => "Por pasta",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Settings {
    pub theme: ThemeChoice,
    pub color_mode: ColorMode,
    pub sidebar: bool,
    pub fast_scan: bool,
    path: Option<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { theme: ThemeChoice::System, color_mode: ColorMode::Type, sidebar: true, fast_scan: true, path: None }
    }
}

fn candidate_paths() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())) {
        v.push(dir.join("sizesight.ini"));
    }
    if let Ok(app) = std::env::var("APPDATA") {
        v.push(PathBuf::from(app).join("SizeSight").join("sizesight.ini"));
    }
    v
}

impl Settings {
    pub fn load() -> Self {
        let paths = candidate_paths();
        let mut s = Settings::default();
        for p in &paths {
            if let Ok(text) = std::fs::read_to_string(p) {
                s.parse(&text);
                s.path = Some(p.clone());
                return s;
            }
        }
        s
    }

    fn parse(&mut self, text: &str) {
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim();
            match k.trim() {
                "theme" => {
                    self.theme = match v {
                        "light" => ThemeChoice::Light,
                        "dark" => ThemeChoice::Dark,
                        _ => ThemeChoice::System,
                    }
                }
                "color_mode" => {
                    self.color_mode = match v {
                        "age" => ColorMode::Age,
                        "folder" => ColorMode::Folder,
                        _ => ColorMode::Type,
                    }
                }
                "sidebar" => self.sidebar = v != "false",
                "fast_scan" => self.fast_scan = v != "false",
                _ => {}
            }
        }
    }

    fn serialize(&self) -> String {
        let theme = match self.theme {
            ThemeChoice::System => "system",
            ThemeChoice::Light => "light",
            ThemeChoice::Dark => "dark",
        };
        let cm = match self.color_mode {
            ColorMode::Type => "type",
            ColorMode::Age => "age",
            ColorMode::Folder => "folder",
        };
        format!("# SizeSight\ntheme={theme}\ncolor_mode={cm}\nsidebar={}\nfast_scan={}\n", self.sidebar, self.fast_scan)
    }

    pub fn save(&mut self) {
        let text = self.serialize();
        if let Some(p) = &self.path
            && std::fs::write(p, &text).is_ok()
        {
            return;
        }
        for p in candidate_paths() {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if std::fs::write(&p, &text).is_ok() {
                self.path = Some(p);
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        let s = Settings { theme: ThemeChoice::Dark, color_mode: ColorMode::Age, sidebar: false, ..Default::default() };
        let mut t = Settings::default();
        t.parse(&s.serialize());
        assert_eq!(t.theme, ThemeChoice::Dark);
        assert_eq!(t.color_mode, ColorMode::Age);
        assert!(!t.sidebar);
    }
}
