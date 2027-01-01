//! What Codex brings along by itself (plugins, its built-in skills), whether it tells the model what each skill
//! is for, and the switches for both in Codex's own `config.toml`. The file is the only place they are kept: Settings shows what it says and edits just these
//! keys; the rest of the file stays as the user wrote it.
use std::path::{Path, PathBuf};
use toml_edit::{Array, ArrayOfTables, DocumentMut, InlineTable, Item, Table, TableLike, value};

/// One thing that can be turned off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodexExtra {
    /// All plugins: pages, sites, pets, sound, video, …; `features.plugins`.
    Plugins,
    /// The skill that looks things up in OpenAI's documentation.
    OpenaiDocs,
    /// The skill that writes skills.
    SkillCreator,
    /// The skill that installs skills.
    SkillInstaller,
    /// The skill that generates bitmap images.
    Imagegen,
    /// Every skill comes with its description, not only its name; `features.omit_skill_descriptions = false`.
    /// Without it the model chooses a skill by the name alone.
    Descriptions,
}

impl CodexExtra {
    /// In the order Settings shows them.
    pub const ALL: [Self; 6] = [
        Self::Plugins,
        Self::OpenaiDocs,
        Self::SkillCreator,
        Self::SkillInstaller,
        Self::Imagegen,
        Self::Descriptions,
    ];

    /// Its words in Settings, a key of `i18n`. Example: Imagegen -> "imagegen (generate images)".
    pub fn label(self) -> &'static str {
        match self {
            Self::Plugins => "Plugins (pages, sites, pets, sound, video…)",
            Self::OpenaiDocs => "openai-docs (OpenAI documentation)",
            Self::SkillCreator => "skill-creator (write skills)",
            Self::SkillInstaller => "skill-installer (install skills)",
            Self::Imagegen => "imagegen (generate images)",
            Self::Descriptions => "Tell Codex what each skill is for",
        }
    }

    /// Its name alone, where there is little room. Example: Plugins -> "Plugins", a key of `i18n`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Descriptions => "Skill texts",
            _ => self.skill().unwrap_or("Plugins"),
        }
    }

    /// Its key under `[features]`, what the key says when the thing is on, and whether it is on without the key.
    /// Example: Plugins -> Some(("plugins", true, true)); a skill -> None.
    fn feature(self) -> Option<(&'static str, bool, bool)> {
        match self {
            Self::Plugins => Some(("plugins", true, true)),
            Self::Descriptions => Some(("omit_skill_descriptions", false, false)),
            _ => None,
        }
    }

    /// The name of a built-in skill; the others are none. Example: OpenaiDocs -> Some("openai-docs").
    fn skill(self) -> Option<&'static str> {
        match self {
            Self::Plugins | Self::Descriptions => None,
            Self::OpenaiDocs => Some("openai-docs"),
            Self::SkillCreator => Some("skill-creator"),
            Self::SkillInstaller => Some("skill-installer"),
            Self::Imagegen => Some("imagegen"),
        }
    }
}

/// Which of them are on, in the order of `CodexExtra::ALL`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodexExtras([bool; 6]);

impl CodexExtras {
    /// Of the plugins and skills only images, and the skills that are left with their descriptions: what the
    /// button in Settings asks for.
    pub const ONLY_IMAGEGEN: Self = Self([false, false, false, false, true, true]);

    /// Example: ONLY_IMAGEGEN.is_on(Plugins) -> false.
    pub fn is_on(&self, extra: CodexExtra) -> bool {
        self.0[extra as usize]
    }

    /// Example: ONLY_IMAGEGEN with Plugins on -> plugins and images.
    pub fn with(mut self, extra: CodexExtra, on: bool) -> Self {
        self.0[extra as usize] = on;
        self
    }
}

/// Read the switches of the user's Codex. Blocking. Example: no config.toml -> all on but the descriptions, as Codex has it.
pub fn load() -> Result<CodexExtras, String> {
    let path = path()?;
    let text = read(&path)?;
    parse(&text, &path).map(|doc| extras(&doc))
}

/// Make the user's Codex follow `want` and return what the file says then. Blocking.
/// Example: plugins on in the file, ONLY_IMAGEGEN -> `plugins = false` under `[features]`.
pub fn save(want: CodexExtras) -> Result<CodexExtras, String> {
    let path = path()?;
    let text = read(&path)?;
    let mut doc = parse(&text, &path)?;
    let skills = path.with_file_name("skills").join(".system");
    apply(&mut doc, want, &skills);
    let after = doc.to_string();
    if after != text {
        // What Codex itself would refuse must never get into the file.
        parse(&after, &path)?;
        replace(&path, &after).map_err(|error| format!("{}: {error}", path.display()))?;
    }
    Ok(extras(&doc))
}

/// Codex's config file, the one behind a link. Example: -> /home/u/.codex/config.toml.
fn path() -> Result<PathBuf, String> {
    let path = crate::codex_config::user_config_path().ok_or("no home directory")?;
    Ok(std::fs::canonicalize(&path).unwrap_or(path))
}

/// Example: a missing file -> Ok("").
fn read(path: &Path) -> Result<String, String> {
    match std::fs::read_to_string(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        text => text.map_err(|error| format!("{}: {error}", path.display())),
    }
}

/// Example: "x = [" -> Err("/…/config.toml: TOML parse error …").
fn parse(text: &str, path: &Path) -> Result<DocumentMut, String> {
    text.parse()
        .map_err(|error| format!("{}: {error}", path.display()))
}

/// Put a new text in place of the file in one step, with the permissions it had (it may hold keys).
/// Example: a 0600 config.toml -> the new one is 0600 too; a new file is the user's alone.
fn replace(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let tmp = path.with_file_name(format!(".config.toml.gsdv-{}", std::process::id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let written = (|| {
        let mut file = options.open(&tmp)?;
        file.write_all(text.as_bytes())?;
        if let Ok(old) = std::fs::metadata(path) {
            file.set_permissions(old.permissions())?;
        }
        file.sync_all()?;
        std::fs::rename(&tmp, path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

/// What a config says. Example: `[features]\nplugins = false` -> plugins off, the skills on, no descriptions.
fn extras(doc: &DocumentMut) -> CodexExtras {
    CodexExtras(CodexExtra::ALL.map(|extra| {
        if let Some((key, when_on, unset)) = extra.feature() {
            return doc
                .get("features")
                .and_then(Item::as_table_like)
                .and_then(|features| features.get(key)?.as_bool())
                .map_or(unset, |says| says == when_on);
        }
        entries(doc)
            .into_iter()
            .rfind(|entry| extra.skill().is_some_and(|name| names(*entry, name)))
            .and_then(|entry| entry.get("enabled")?.as_bool())
            .unwrap_or(true)
    }))
}

/// Change what differs from `want`, and nothing else. Example: openai-docs to be off and not mentioned -> a new
/// `[[skills.config]]` with its path below `skills` and `enabled = false`.
fn apply(doc: &mut DocumentMut, want: CodexExtras, skills: &Path) {
    let now = extras(doc);
    for extra in CodexExtra::ALL {
        let on = want.is_on(extra);
        if now.is_on(extra) == on {
            continue;
        }
        if let Some((key, when_on, _)) = extra.feature() {
            if doc.get("features").is_none() {
                doc.insert("features", Item::Table(Table::new()));
            }
            if let Some(features) = doc["features"].as_table_like_mut() {
                set(features, key, on == when_on);
            }
            continue;
        }
        let Some(name) = extra.skill() else {
            continue;
        };
        let mut found = false;
        for entry in entries_mut(doc) {
            if names(entry, name) {
                set(entry, "enabled", on);
                found = true;
            }
        }
        if !found {
            add(doc, &skills.join(name).join("SKILL.md"), on);
        }
    }
}

/// Set a switch where it stands, its comment kept. Example: `plugins = true # mine` -> `plugins = false # mine`.
fn set(table: &mut dyn TableLike, key: &str, on: bool) {
    match table.get_mut(key).and_then(Item::as_value_mut) {
        Some(old) => {
            let decor = old.decor().clone();
            *old = on.into();
            *old.decor_mut() = decor;
        }
        None => {
            table.insert(key, value(on));
        }
    }
}

/// Whether an entry of `skills.config` is about a built-in skill, by its name or its file.
/// Example: path "/h/.codex/skills/.system/imagegen/SKILL.md", "imagegen" -> true.
fn names(entry: &dyn TableLike, skill: &str) -> bool {
    let text = |key| entry.get(key).and_then(Item::as_str);
    text("name") == Some(skill)
        || text("path").is_some_and(|path| {
            let path = Path::new(path);
            let folder = Path::new(".system").join(skill);
            path.ends_with(&folder) || path.ends_with(folder.join("SKILL.md"))
        })
}

/// The entries of `skills.config`, written as `[[skills.config]]` or as an array.
fn entries(doc: &DocumentMut) -> Vec<&dyn TableLike> {
    let config = doc
        .get("skills")
        .and_then(Item::as_table_like)
        .and_then(|skills| skills.get("config"));
    match config {
        Some(Item::ArrayOfTables(tables)) => tables.iter().map(|t| t as &dyn TableLike).collect(),
        Some(item) => item
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| Some(v.as_inline_table()? as &dyn TableLike))
            .collect(),
        None => Vec::new(),
    }
}

/// As `entries`, to change them.
fn entries_mut(doc: &mut DocumentMut) -> Vec<&mut dyn TableLike> {
    let config = doc
        .get_mut("skills")
        .and_then(Item::as_table_like_mut)
        .and_then(|skills| skills.get_mut("config"));
    match config {
        Some(Item::ArrayOfTables(tables)) => {
            tables.iter_mut().map(|t| t as &mut dyn TableLike).collect()
        }
        Some(item) => item
            .as_array_mut()
            .into_iter()
            .flat_map(|array| array.iter_mut())
            .filter_map(|v| Some(v.as_inline_table_mut()? as &mut dyn TableLike))
            .collect(),
        None => Vec::new(),
    }
}

/// Add one entry to `skills.config`, in the form the file already uses.
fn add(doc: &mut DocumentMut, file: &Path, on: bool) {
    let file = file.display().to_string();
    if doc.get("skills").is_none() {
        let mut skills = Table::new();
        skills.set_implicit(true);
        doc.insert("skills", Item::Table(skills));
    }
    let inline = doc["skills"].is_inline_table();
    let Some(skills) = doc["skills"].as_table_like_mut() else {
        return;
    };
    if skills.get("config").is_none() {
        let empty = if inline {
            value(Array::new())
        } else {
            Item::ArrayOfTables(ArrayOfTables::new())
        };
        skills.insert("config", empty);
    }
    match skills.get_mut("config") {
        Some(Item::ArrayOfTables(tables)) => {
            let mut entry = Table::new();
            entry.insert("path", value(file));
            entry.insert("enabled", value(on));
            tables.push(entry);
        }
        Some(item) => {
            if let Some(array) = item.as_array_mut() {
                let mut entry = InlineTable::new();
                entry.insert("path", file.into());
                entry.insert("enabled", on.into());
                array.push(entry);
            }
        }
        None => {}
    }
}

#[cfg(test)]
#[path = "codex_extras_test.rs"]
mod tests;
