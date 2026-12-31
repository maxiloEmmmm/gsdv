//! System font scan, settings normalization and font picker filter state (GUI only).
use crate::workspace::data::{self, FontSettings};
#[cfg(target_os = "windows")]
use std::env;
use std::{
    fs,
    path::{Path, PathBuf},
};
/// One installed font file offered by the settings font pickers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemFontEntry {
    /// 设置里展示的字体名称。
    pub name: String,
    /// 字体文件绝对路径。
    pub path: PathBuf,
    /// 字体文件大小，用来优先选择更轻量的自动 CJK 主字体。
    pub size_bytes: u64,
    /// 给筛选输入使用的小写搜索键。
    pub search_key: String,
}

/// Scans the platform font directories, e.g. macOS -> `/System/Library/Fonts/*.ttc` entries.
pub fn scan_system_fonts() -> Vec<SystemFontEntry> {
    let mut fonts = Vec::new();
    for root in system_font_roots() {
        collect_system_fonts(&root, &mut fonts);
    }
    fonts.sort_by_key(|font| font.name.to_lowercase());
    fonts.dedup_by(|a, b| a.path == b.path);
    fonts
}

/// 归一化已加载字体设置，只清理默认继承里的脏字段。
pub fn normalize_font_settings(
    settings: &mut FontSettings,
    system_fonts: &[SystemFontEntry],
) -> bool {
    let surface_changed = [
        (&mut settings.default_fonts, false),
        (&mut settings.agent, true),
        (&mut settings.terminal, true),
        (&mut settings.editor, true),
    ]
    .into_iter()
    .fold(false, |changed, (surface, allow_default)| {
        normalize_font_surface_primary(surface, system_fonts, allow_default) || changed
    });
    ensure_default_fallback_font(&mut settings.default_fonts, system_fonts) || surface_changed
}

/// 确保已有 store 里的默认字体链也能补上 CJK fallback。
pub fn ensure_default_fallback_font(
    settings: &mut data::FontSurfaceSettings,
    system_fonts: &[SystemFontEntry],
) -> bool {
    let Some(fallback) = preferred_fallback_font(system_fonts) else {
        return false;
    };
    // One gsdv chose itself follows what it would choose now.
    let chosen_by_gsdv = |path: &str| {
        !settings.fallback_picked
            && path != fallback.path.to_string_lossy()
            && former_fallback_font(system_fonts).is_some_and(|font| font.path == Path::new(path))
    };
    if settings
        .fallback_system_path
        .as_deref()
        .is_some_and(|path| font_path_is_available(path, system_fonts) && !chosen_by_gsdv(path))
    {
        return false;
    }
    settings.fallback_system_name = Some(fallback.name.clone());
    settings.fallback_system_path = Some(fallback.path.to_string_lossy().to_string());
    true
}

/// 判断字体路径当前是否可用，适用于跨平台迁移后的旧配置校正。
fn font_path_is_available(path: &str, system_fonts: &[SystemFontEntry]) -> bool {
    Path::new(path).is_file() || system_fonts.iter().any(|font| font.path == Path::new(path))
}

/// 清理旧配置里和默认继承冲突的字段。
pub fn normalize_font_surface_primary(
    settings: &mut data::FontSurfaceSettings,
    _system_fonts: &[SystemFontEntry],
    allow_default: bool,
) -> bool {
    if allow_default && settings.family == data::FontFamilySetting::Default {
        let mut changed = false;
        changed |= settings.system_name.take().is_some();
        changed |= settings.system_path.take().is_some();
        changed |= settings.fallback_system_name.take().is_some();
        changed |= settings.fallback_system_path.take().is_some();
        if changed {
            return true;
        }
        return false;
    }
    if !allow_default && settings.family == data::FontFamilySetting::Default {
        settings.family = data::FontFamilySetting::Monospace;
        return true;
    }
    false
}

/// The Chinese font to stand behind the others, the best drawn first: one weight for all text and
/// the punctuation of Simplified Chinese. Example: Fedora -> Noto Sans CJK, not Droid Sans Fallback;
/// macOS -> Hiragino Sans GB.
pub fn preferred_fallback_font(system_fonts: &[SystemFontEntry]) -> Option<&SystemFontEntry> {
    preferred_font_by_keywords(
        system_fonts,
        &[
            "notosanscjkregular",
            "notosanscjkscregular",
            "notosanscjkvf",
            "notosansscregular",
            "notosansscvf",
            "notosansscwght",
            "sourcehansansscregular",
            "sourcehansanscnregular",
            "pingfang",
            "hiraginosansgb",
            "microsoftyahei",
            "msyh",
            "notosanscjk",
            "notosanssc",
            "sourcehansans",
            "wqyzenhei",
            "wenquanyi",
            "stheitimedium",
            "droidsansfallbackfull",
            "arialunicode",
            "simsun",
        ],
    )
}

/// What gsdv chose before it looked at how the fonts are drawn, and wrote into the settings as if
/// it had been picked there.
fn former_fallback_font(system_fonts: &[SystemFontEntry]) -> Option<&SystemFontEntry> {
    preferred_font_by_keywords(
        system_fonts,
        &[
            "droidsansfallbackfull",
            "arialunicode",
            "hiraginosansgb",
            "stheitimedium",
            "pingfang",
            "notosanscjk",
            "notosanssc",
            "sourcehansanssc",
            "wqyzenhei",
            "wenquanyi",
            "microsoftyahei",
            "msyh",
            "simsun",
        ],
    )
}

/// 按旧逻辑选择第一个命中关键字的系统字体。
pub fn preferred_font_by_keywords<'a>(
    system_fonts: &'a [SystemFontEntry],
    keywords: &[&str],
) -> Option<&'a SystemFontEntry> {
    keywords.iter().find_map(|keyword| {
        system_fonts
            .iter()
            .find(|font| system_font_matches_keyword(font, keyword))
    })
}

/// 用归一化关键字检查系统字体。
pub fn system_font_matches_keyword(font: &SystemFontEntry, keyword: &str) -> bool {
    normalized_font_search_text(font).contains(keyword)
}

/// 从展示名和文件名构建归一化搜索文本。
pub fn normalized_font_search_text(font: &SystemFontEntry) -> String {
    let file = font
        .path
        .file_name()
        .and_then(|file_name| file_name.to_str())
        .unwrap_or_default();
    format!(
        "{}{}",
        normalized_font_match_text(&font.name),
        normalized_font_match_text(file)
    )
}

/// 归一化字体名和文件名，供偏好匹配使用。
pub fn normalized_font_match_text(text: &str) -> String {
    text.chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Recursively appends font files under `root`, e.g. /Library/Fonts -> [Menlo, PingFang].
pub fn collect_system_fonts(root: &Path, fonts: &mut Vec<SystemFontEntry>) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_system_fonts(&path, fonts);
        } else if is_font_file(&path) {
            let name = system_font_display_name(&path);
            let search_key = name.to_lowercase();
            let size_bytes = entry
                .metadata()
                .map(|metadata| metadata.len())
                .unwrap_or(u64::MAX);
            fonts.push(SystemFontEntry {
                name,
                path,
                size_bytes,
                search_key,
            });
        }
    }
}

/// Platform font directories to scan, e.g. Linux -> /usr/share/fonts and ~/.fonts.
pub fn system_font_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    #[cfg(target_os = "windows")]
    {
        if let Some(windir) = env::var_os("WINDIR") {
            roots.push(PathBuf::from(windir).join("Fonts"));
        }
        if let Some(system_root) = env::var_os("SystemRoot") {
            roots.push(PathBuf::from(system_root).join("Fonts"));
        }
        if let Some(local) = env::var_os("LOCALAPPDATA") {
            roots.push(
                PathBuf::from(local)
                    .join("Microsoft")
                    .join("Windows")
                    .join("Fonts"),
            );
        }
    }
    #[cfg(target_os = "macos")]
    {
        roots.push(PathBuf::from("/System/Library/Fonts"));
        roots.push(PathBuf::from("/Library/Fonts"));
        if let Some(home) = gsdv_core::home::home_dir() {
            roots.push(home.join("Library").join("Fonts"));
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        roots.push(PathBuf::from("/usr/share/fonts"));
        roots.push(PathBuf::from("/usr/local/share/fonts"));
        if let Some(home) = gsdv_core::home::home_dir() {
            roots.push(home.join(".local").join("share").join("fonts"));
            roots.push(home.join(".fonts"));
        }
    }
    roots
}

/// Whether a path is a supported font file, e.g. a.TTF -> true, a.woff -> false.
pub fn is_font_file(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "ttf" | "otf" | "ttc" | "otc"
            )
        })
        .unwrap_or(false)
}

/// Picker label from the file stem, e.g. Noto_Sans-CJK.ttc -> "Noto Sans CJK".
pub fn system_font_display_name(path: &Path) -> String {
    path.file_stem()
        .map(|name| name.to_string_lossy().replace(['_', '-'], " "))
        .unwrap_or_else(|| path.to_string_lossy().to_string())
}

/// Filter text typed into one font picker popup, e.g. " Menlo " -> normalized "menlo".
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct FontPickerFilter {
    /// User-entered filter text.
    pub text: String,
    /// Trimmed lowercase filter updated only when text changes.
    pub normalized: String,
}

impl FontPickerFilter {
    /// Clears both raw and normalized font filter text, e.g. "Me" -> "".
    pub fn clear(&mut self) {
        self.text.clear();
        self.normalized.clear();
    }

    /// Updates the prepared search key after input changes, e.g. " Menlo " -> "menlo".
    pub fn sync_normalized(&mut self) {
        self.normalized = self.text.trim().to_lowercase();
    }
}
