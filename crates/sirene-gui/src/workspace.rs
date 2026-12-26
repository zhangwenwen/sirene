//! External content is resolved only inside the three managed workspace directories.
use crate::{
    document::write_atomic,
    project::{Graph, Project},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use sirene_core::{Error, Result, source};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

fn io(e: std::io::Error) -> Error {
    Error::with_source("workspace I/O failed", e)
}

/// Create a fresh project. Neither variant replaces existing content.
#[cfg(test)]
pub(crate) fn create(path: PathBuf, folder: bool) -> Result<PathBuf> {
    create_with(path, folder, crate::settings::ProjectStart::Flowchart)
}

pub(crate) fn create_with(
    mut path: PathBuf,
    folder: bool,
    start: crate::settings::ProjectStart,
) -> Result<PathBuf> {
    use std::io::Write;
    let mut project = crate::document::Document::starting(start.source()).to_project();
    if folder {
        return project.create_folder(&path);
    }
    if !crate::project::is_project(&path) {
        path.as_mut_os_string().push(".sirene");
    }
    let mut file =
        tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new("."))).map_err(io)?;
    file.write_all(project.encode()?.as_bytes()).map_err(io)?;
    file.persist_noclobber(&path).map_err(|e| io(e.error))?;
    Ok(path)
}

pub(crate) fn valid_directory(dir: &str) -> bool {
    !dir.is_empty()
        && dir.len() <= 512
        && dir.split('/').all(|name| {
            !name.is_empty()
                && name.len() <= 200
                && !name.starts_with('.')
                && !name.ends_with('.')
                && name.trim() == name
                && !name.contains(['\\', ':'])
                && !name.contains(char::is_control)
        })
}

/// Check every ancestor, including the managed directory itself.
fn safe_parent(root: &Path, parent: &str) -> Result<PathBuf> {
    let mut path = root.to_path_buf();
    for part in parent.split('/') {
        path.push(part);
        match path.symlink_metadata() {
            Ok(meta) if !meta.is_dir() => {
                return Err(Error::new(format!("unsafe workspace directory {parent}")));
            }
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(io(e)),
            _ => {}
        }
    }
    Ok(path)
}

impl Graph {
    pub(crate) fn directory(&self) -> &str {
        self.file
            .as_deref()
            .and_then(|f| f.split_once('/'))
            .and_then(|(_, f)| f.rsplit_once('/'))
            .map_or("", |(dir, _)| dir)
    }

    fn storage(&self) -> (&'static str, &'static str) {
        match self.language.as_str() {
            "markdown" => ("notes", "md"),
            "png" => ("assets", "png"),
            "jpeg" => ("assets", "jpg"),
            "dot" => ("diagrams", "dot"),
            "plantuml" => ("diagrams", "puml"),
            "latex" => ("diagrams", "tex"),
            _ => ("diagrams", "mmd"),
        }
    }
    fn resolved(&self, root: &Path, external: bool) -> Result<PathBuf> {
        let file = self
            .file
            .as_deref()
            .ok_or_else(|| Error::new("missing workspace file name"))?;
        let (dir, ext) = self.storage();
        let Some((parent, name)) = file.rsplit_once('/') else {
            return Err(Error::new("invalid relative path"));
        };
        if parent.split('/').next() != Some(dir)
            || (parent != dir && !valid_directory(self.directory()))
            || name.contains(['/', '\\', ':', '\0'])
            || name.starts_with('.')
            || !name.ends_with(&format!(".{ext}"))
        {
            return Err(Error::new(format!("invalid workspace path {file}")));
        }
        let base = if external {
            safe_parent(root, parent)?
        } else {
            root.join(parent)
        };
        let path = base.join(name);
        if external && (path.is_symlink() || (path.exists() && !path.is_file())) {
            return Err(Error::new(format!("unsafe workspace path {file}")));
        }
        Ok(path)
    }
    fn bytes(&self) -> Result<Vec<u8>> {
        if self.photo() {
            STANDARD
                .decode(&self.image)
                .map_err(|_| Error::new("invalid image data"))
        } else {
            Ok(self.source.as_bytes().to_vec())
        }
    }
    pub(crate) fn import(path: &Path) -> Result<Self> {
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Object");
        let lang = match path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase()
            .as_str()
        {
            "mmd" | "mermaid" => "mermaid",
            "md" | "markdown" => "markdown",
            "png" => "png",
            "jpg" | "jpeg" => "jpeg",
            "dot" => "dot",
            "puml" => "plantuml",
            "tex" => "latex",
            _ => return Err(Error::new("Choose a diagram, Markdown, PNG or JPEG file")),
        };
        let mut graph = Graph::new(0, "", sirene_core::diagram::Lang::Mermaid, [0., 0.]);
        graph.name = name.to_owned();
        graph.language = lang.into();
        graph.read_content(path)?;
        Ok(graph)
    }
    fn read_content(&mut self, path: &Path) -> Result<()> {
        if self.photo() {
            let data = source::read_bytes(fs::File::open(path).map_err(io)?)?;
            if !matches!(
                image::guess_format(&data),
                Ok(image::ImageFormat::Png | image::ImageFormat::Jpeg)
            ) {
                return Err(Error::new("expected PNG or JPEG data"));
            }
            self.image = STANDARD.encode(data);
        } else {
            self.source = source::read(path)?;
        }
        Ok(())
    }
}

fn stamp(path: &Path) -> Option<(u64, std::time::SystemTime)> {
    let m = fs::metadata(path).ok()?;
    Some((m.len(), m.modified().ok()?))
}

impl Project {
    pub fn folder(&self) -> bool {
        self.version == 2
    }
    pub fn assign_ids(&mut self) {
        let mut ids: std::collections::HashSet<_> =
            self.graphs.iter().filter_map(|g| g.id).collect();
        let mut n = 1;
        for g in &mut self.graphs {
            if g.id.is_none() {
                while ids.contains(&n) {
                    n += 1;
                }
                ids.insert(n);
                g.id = Some(n);
            }
        }
    }
    pub fn assign_files(&mut self, root: Option<&Path>) {
        self.assign_in(root, None);
    }
    pub(crate) fn assign_in(&mut self, root: Option<&Path>, destination: Option<(usize, &str)>) {
        self.assign_ids();
        let mut names: std::collections::HashSet<_> =
            self.graphs.iter().filter_map(|g| g.file.clone()).collect();
        for (i, g) in self.graphs.iter_mut().enumerate() {
            if g.file.is_some() || destination.is_some_and(|(target, _)| target != i) {
                continue;
            }
            let (dir, ext) = g.storage();
            let dir = match destination {
                Some((_, sub)) if !sub.is_empty() => format!("{dir}/{sub}"),
                _ => dir.to_owned(),
            };
            let stem: String = g
                .name
                .chars()
                .take(48)
                .map(|c| {
                    if c.is_alphanumeric() || c == '-' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            for n in 0.. {
                let suffix = if n == 0 {
                    String::new()
                } else {
                    format!("-{n}")
                };
                let file = format!("{dir}/{stem}-{}{suffix}.{ext}", g.id.unwrap_or_default());
                if !root.is_some_and(|p| p.join(&file).symlink_metadata().is_ok())
                    && names.insert(file.clone())
                {
                    g.file = Some(file);
                    break;
                }
            }
        }
    }
    pub fn pack(&mut self) {
        self.version = 1;
        self.stamps.clear();
    }
    pub fn hydrate(&mut self, path: &Path) -> Result<()> {
        let root = path.parent().unwrap_or(Path::new("."));
        let mut seen: BTreeMap<String, (&String, &String)> = BTreeMap::new();
        let mut size = 0;
        for g in &mut self.graphs {
            if self.version == 1 && g.file.is_none() {
                continue;
            }
            if !g.directory().is_empty() && !self.directories.contains(g.directory()) {
                return Err(Error::new("unknown project directory"));
            }
            let target = g.resolved(root, self.version == 2)?;
            let key = g
                .file
                .clone()
                .ok_or_else(|| Error::new("missing content path"))?;
            if self.version == 2 {
                if !g.image.is_empty() || (!g.photo() && !g.source.is_empty()) {
                    return Err(Error::new("ambiguous inline and external content"));
                }
                let meta =
                    stamp(&target).ok_or_else(|| Error::new(format!("missing file {key}")))?;
                self.stamps.insert(key.clone(), meta);
                size += meta.0;
                if size > source::MAX_INPUT {
                    return Err(Error::new("workspace content exceeds 64 MiB"));
                }
                if let Some(&(source, image)) = seen.get(&key) {
                    g.source.clone_from(source);
                    g.image.clone_from(image);
                } else {
                    g.read_content(&target)?;
                }
            }
            let content = (&g.source, &g.image);
            if let Some(previous) = seen.insert(key, content)
                && previous != content
            {
                return Err(Error::new("inconsistent shared content"));
            }
        }
        Ok(())
    }
    pub fn files_changed(&self, path: &Path) -> bool {
        let root = path.parent().unwrap_or(Path::new("."));
        self.stamps
            .iter()
            .any(|(name, old)| stamp(&root.join(name)).as_ref() != Some(old))
    }
    pub fn save_folder(&mut self, path: &Path) -> Result<String> {
        let root = path.parent().unwrap_or(Path::new("."));
        self.assign_files(Some(root));
        self.validate()?;
        let mut manifest = self.clone();
        let mut changes = BTreeMap::new();
        let mut stamps = BTreeMap::new();
        let mut size = 0;
        let mut checked = std::collections::HashSet::new();
        let previous: BTreeMap<_, _> = self
            .saved_graphs
            .iter()
            .filter_map(|g| g.file.as_deref().map(|k| (k, g)))
            .collect();
        for g in &mut manifest.graphs {
            if !g.directory().is_empty() && !self.directories.contains(g.directory()) {
                return Err(Error::new("unknown project directory"));
            }
            let target = g.resolved(root, self.version == 2)?;
            let key = g
                .file
                .clone()
                .ok_or_else(|| Error::new("missing content path"))?;
            let data = g.bytes()?;
            size += data.len() as u64;
            if size > source::MAX_INPUT {
                return Err(Error::new("workspace content exceeds 64 MiB"));
            }
            if !g.photo() {
                g.source.clear();
            }
            g.image.clear();
            if !checked.insert(key.clone()) {
                continue;
            }
            if let Some(old) = previous.get(key.as_str()) {
                let disk = source::read_bytes(fs::File::open(&target).map_err(io)?)?;
                if disk != data && disk != old.bytes()? {
                    return Err(Error::new(format!(
                        "{key} changed externally. Reload or pack a copy first."
                    )));
                }
                if disk == data {
                    continue;
                }
            } else if target.try_exists().map_err(io)? {
                return Err(Error::new(format!("file exists: {key}")));
            }
            changes.insert(target, data);
        }
        let text = manifest.encode()?;
        for (target, data) in changes {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(io)?;
            }
            write_atomic(&target, &data).map_err(io)?;
        }
        for g in &self.graphs {
            if let Some(file) = &g.file
                && let Some(meta) = stamp(&root.join(file))
            {
                stamps.insert(file.clone(), meta);
            }
        }
        self.stamps = stamps;
        Ok(text)
    }
    pub fn create_folder(&mut self, dir: &Path) -> Result<PathBuf> {
        self.validate()?;
        fs::create_dir(dir).map_err(io)?;
        for name in ["diagrams", "notes", "assets"] {
            fs::create_dir(dir.join(name)).map_err(io)?;
        }
        self.version = 2;
        self.saved_graphs.clear();
        let path = dir.join("project.sirene");
        let text = self.save_folder(&path)?;
        write_atomic(&path, text.as_bytes()).map_err(io)?;
        Ok(path)
    }
}

use sirene_core::scene::{Element, Owner, Primitive, Pt, Scene, TextMetrics, TextStyle, Theme};
impl Graph {
    pub(crate) fn display_width(&self, config: &crate::settings::Config) -> u16 {
        self.width.unwrap_or(if self.photo() {
            320
        } else {
            config.note_width as u16
        })
    }

    pub fn preview(
        &self,
        metrics: &impl TextMetrics,
        t: &Theme,
        config: &crate::settings::Config,
    ) -> Scene {
        let width = self.display_width(config) as f32;
        let body_size = config.note_font.size.unwrap_or(15.);
        let mut scene = Scene::new(width, 12., t.node_fill, Vec::new());
        if self.collapsed {
            return scene;
        }
        let mut y = if self.photo() {
            width * 0.72 + 18.
        } else {
            14.
        };
        let mut code = false;
        let body = if self.source.is_empty() && !self.photo() {
            "Double-click to write a note"
        } else {
            &self.source
        };
        let mut widths = std::collections::HashMap::new();
        let mut lines = body.lines();
        let mut math_budget = 32;
        'lines: while let Some(raw) = lines.next() {
            if y > 4800. {
                break;
            }
            if raw.starts_with("```") {
                code = !code;
                continue;
            }
            if !code
                && config.note_math
                && math_budget > 0
                && let Some((formula, inline, rest)) = note_formula(raw, lines.clone())
            {
                math_budget -= 1;
                let lowered = sirene_core::diagram::lower_formula(&formula, inline);
                let mut theme = t.with_font_size(body_size);
                theme.background = t.node_fill;
                if lowered.diagnostics.is_empty()
                    && let Ok(eq) = lowered.scene(metrics, &theme)
                    && eq.width <= width - 16.
                    && eq.height < 1024.
                {
                    scene.append_at(&eq, Pt::new((width - eq.width) / 2., y));
                    y += eq.height + 7.;
                    lines = rest;
                    continue;
                }
            }
            let heading =
                !code && raw.trim_start_matches('#').starts_with(' ') && raw.starts_with('#');
            let size = if heading {
                body_size + 4.
            } else if code {
                (body_size - 2.).max(6.)
            } else {
                body_size
            };
            let style = if heading || raw.starts_with("**") {
                TextStyle::BOLD
            } else {
                TextStyle::default()
            };
            let raw = if heading {
                raw.trim_start_matches('#').trim()
            } else {
                raw
            };
            let raw = if code {
                raw.to_owned()
            } else {
                raw.trim_matches('*')
                    .replacen("- ", "• ", usize::from(raw.starts_with("- ")))
            };
            let mut line = String::new();
            let mut flush = |line: &mut String| {
                let x = 14. + metrics.styled_width(line, size, style) / 2.;
                let mut label = Primitive::text(
                    std::mem::take(line),
                    Pt::new(x, y + size / 2.),
                    size,
                    if code { t.accent } else { t.text },
                );
                if let Primitive::Text { style: face, .. } = &mut label {
                    *face = style;
                }
                scene.elements.push(Element::new(Owner::Diagram, label));
                y += size + 7.;
                y
            };
            let mut used = 0.;
            for c in raw.chars() {
                let advance = *widths
                    .entry((c, size as u32, style))
                    .or_insert_with(|| metrics.styled_width(&c.to_string(), size, style));
                if used + advance > width - 28. || line.len() >= 512 {
                    let bottom = flush(&mut line);
                    used = 0.;
                    if bottom > 4800. {
                        break 'lines;
                    }
                }
                used += advance;
                line.push(c);
            }
            flush(&mut line);
        }
        if y > 4800. {
            scene.elements.push(Element::new(
                Owner::Diagram,
                Primitive::text(
                    "… Open to read more",
                    Pt::new(width / 2., y + 8.),
                    13.,
                    t.accent,
                ),
            ));
            y += 22.;
        }
        scene.height = y + 12.;
        scene
    }

    pub fn thumbnail(&self) -> Option<std::sync::Arc<gpui::RenderImage>> {
        if !self.photo() || self.collapsed {
            return None;
        }
        let mut reader = image::ImageReader::new(std::io::Cursor::new(self.bytes().ok()?))
            .with_guessed_format()
            .ok()?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(12000);
        limits.max_image_height = Some(12000);
        limits.max_alloc = Some(160 << 20);
        reader.limits(limits);
        let mut data = reader.decode().ok()?.thumbnail(1280, 960).to_rgba8();
        for pixel in data.pixels_mut() {
            pixel.0.swap(0, 2);
        }
        Some(std::sync::Arc::new(gpui::RenderImage::new(vec![
            image::Frame::new(data),
        ])))
    }
}

/// Only consume a display block once it can be rendered. Incomplete or
/// oversized formulas remain editable as text while the user is typing.
fn note_formula<'a>(
    raw: &str,
    mut lines: std::str::Lines<'a>,
) -> Option<(String, bool, std::str::Lines<'a>)> {
    let raw = raw.trim();
    if raw.len() > 4096 || !raw.starts_with('$') {
        return None;
    }
    if raw == "$$" {
        let mut text = String::new();
        for _ in 0..64 {
            let next = lines.next()?;
            if next.trim() == "$$" {
                return (!text.trim().is_empty()).then_some((text, false, lines));
            }
            if next.starts_with("```") || text.len() + next.len() > 4096 {
                return None;
            }
            text.push_str(next);
            text.push('\n');
        }
        return None;
    }
    let delimiter = if raw.starts_with("$$") { "$$" } else { "$" };
    let text = raw.strip_prefix(delimiter)?.strip_suffix(delimiter)?.trim();
    (!text.is_empty()).then(|| (text.to_owned(), delimiter == "$", lines))
}
