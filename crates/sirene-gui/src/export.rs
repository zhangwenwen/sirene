//! Exporting the drawing as PNG or SVG, and copying it as an image (GUISHE-9).

use std::path::{Path, PathBuf};

use sirene_core::{Error, Result};

use gpui::{ClipboardItem, Context, Image, ImageFormat, Task, Window};
use sirene_core::scene::font::Font;
use sirene_core::scene::png::{self, FontMetrics, Quality};
use sirene_core::scene::{self, Approx, Theme};

use crate::document::Document;
use crate::settings::{ExportBackground, ExportTheme};
use crate::viewer::Viewer;
use crate::{CopyImage, ExportPng, ExportSvg};

/// A file format the drawing can be exported as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Png,
    Svg,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Format::Png => "png",
            Format::Svg => "svg",
        }
    }

    /// `doc`'s diagram in this format, as `sirene png` and `sirene svg` write it, at `quality`
    /// for PNG.
    #[cfg(test)]
    pub fn render(self, doc: &Document, theme: &Theme, quality: Quality) -> Result<Vec<u8>> {
        let (bytes, _) =
            self.render_with_font(doc, theme, quality, None, ExportBackground::Theme)?;
        Ok(bytes)
    }

    /// [`render`](Self::render), with text in the font family `font` when one is given, and
    /// the characters no font has, which a PNG shows as empty boxes.
    pub fn render_with_font(
        self,
        doc: &Document,
        theme: &Theme,
        quality: Quality,
        font: Option<&str>,
        background: ExportBackground,
    ) -> Result<(Vec<u8>, Vec<char>)> {
        let page = |mut scene: scene::Scene| {
            if background == ExportBackground::Transparent {
                scene.background = scene.background.with_alpha(0);
            }
            scene
        };
        if let Some(font) = font.map(Font::load).transpose()? {
            let scene = page(doc.scene(&font, theme)?);
            return match self {
                Format::Png => {
                    let options =
                        png::Options::new(quality).with_scale(png::fit(&scene, quality.scale()));
                    let missing = png::missing_glyphs(&scene, Some(&font));
                    Ok((png::write_with_font(&scene, options, &font)?, missing))
                }
                Format::Svg => {
                    let svg = scene::svg::write_with_font(&scene, font.family());
                    Ok((svg.into_bytes(), Vec::new()))
                }
            };
        }
        match self {
            Format::Png => {
                let scene = page(doc.scene(&FontMetrics, theme)?);
                let options =
                    png::Options::new(quality).with_scale(png::fit(&scene, quality.scale()));
                let missing = png::missing_glyphs(&scene, None);
                Ok((png::write(&scene, options)?, missing))
            }
            Format::Svg => {
                let scene = page(doc.scene(&Approx, theme)?);
                Ok((scene::svg::write(&scene).into_bytes(), Vec::new()))
            }
        }
    }
}

/// `done`, and which characters the picture shows as empty boxes.
fn outcome(done: String, missing: &[char]) -> String {
    /// How many characters are named before `...`.
    const NAMED: usize = 8;
    if missing.is_empty() {
        return done;
    }
    let mut chars: Vec<String> = (missing.iter().take(NAMED))
        .map(|&c| format!("U+{:04X}", u32::from(c)))
        .collect();
    if missing.len() > NAMED {
        chars.push("...".to_owned());
    }
    let chars = chars.join(", ");
    log::warn!("no installed font has {chars}");
    format!("{done}; no installed font has {chars}")
}

/// Writes `doc`'s diagram to `path` in `format`, at the selected PNG quality. A path that is the
/// document's own file is refused, so an export never replaces the diagram's source.
/// Gives the characters no font has.
fn export_file(
    doc: &Document,
    format: Format,
    theme: &Theme,
    quality: Quality,
    font: Option<&str>,
    background: ExportBackground,
    path: &Path,
) -> Result<Vec<char>> {
    write_export(doc, path, || {
        format.render_with_font(doc, theme, quality, font, background)
    })
}

fn write_export(
    doc: &Document,
    path: &Path,
    render: impl FnOnce() -> Result<(Vec<u8>, Vec<char>)>,
) -> Result<Vec<char>> {
    if doc
        .path
        .as_deref()
        .is_some_and(|own| crate::document::same_path(own, path))
    {
        return Err(Error::new(format!(
            "cannot export to {}: it is the diagram's own file",
            path.display()
        )));
    }
    let (bytes, missing) = render()?;
    crate::document::write_atomic(path, &bytes)
        .map_err(|e| Error::with_source(format!("cannot write {}", path.display()), e))?;
    Ok(missing)
}

/// Stage complete files and publish without replacing an existing name.
fn save_unique(dir: &Path, name: &str, format: Format, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let stem: String = name
        .chars()
        .take(48)
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let stem = if stem.is_empty() { "diagram" } else { &stem };
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(data)?;
    let mut n = 1;
    loop {
        let suffix = if n == 1 {
            String::new()
        } else {
            format!("-{n}")
        };
        let path = dir.join(format!("{stem}{suffix}.{}", format.extension()));
        match file.persist_noclobber(path) {
            Ok(_) => return Ok(()),
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => {
                file = e.file;
                n += 1;
            }
            Err(e) => return Err(e.error),
        }
    }
}

impl Viewer {
    /// The file name an export suggests: the document's, with the format's extension; for a
    /// Markdown file's block, `STEM-N` as `sirene svg FILE.md` names it.
    pub fn export_name(&self, format: Format) -> String {
        let mut stem = self
            .doc
            .path
            .as_deref()
            .and_then(Path::file_stem)
            .map_or_else(
                || "diagram".to_owned(),
                |s| s.to_string_lossy().into_owned(),
            );
        if let Some((n, _, _)) = self.doc.block_info() {
            stem = format!("{stem}-{n}");
        }
        format!("{stem}.{}", format.extension())
    }

    pub(crate) fn export_theme(&self) -> Theme {
        let dark = match self.config.export_theme {
            ExportTheme::Window => self.dark,
            ExportTheme::Dark => true,
            ExportTheme::Light => false,
        };
        let mut theme = if dark { Theme::DARK } else { Theme::LIGHT };
        if let Some(size) = self.config.diagram_font.size {
            theme = theme.with_font_size(size);
        }
        theme
    }

    /// Writes the drawing to `path`, reporting the outcome in the status bar.
    pub fn export_to(&mut self, format: Format, path: &Path, cx: &mut Context<Self>) -> bool {
        let written = export_file(
            &self.doc,
            format,
            &self.export_theme(),
            self.config.png_quality,
            self.config.diagram_font.family.as_deref(),
            self.config.export_background,
            path,
        );
        self.finish_export(written, path, cx)
    }

    pub(crate) fn export_canvas_to(
        &mut self,
        format: Format,
        path: &Path,
        cx: &mut Context<Self>,
    ) -> bool {
        let written = write_export(&self.doc, path, || {
            if !self.board.enabled() {
                return Err(Error::new("no canvas to export"));
            }
            let scene = match self.config.diagram_font.family.as_deref() {
                Some(name) => self.export_board(&Font::load(name)?),
                None if format == Format::Png => self.export_board(&FontMetrics),
                None => self.export_board(&Approx),
            };
            self.render_part(format, &scene)
        });
        self.finish_export(written, path, cx)
    }

    fn render_part(&self, format: Format, scene: &scene::Scene) -> Result<(Vec<u8>, Vec<char>)> {
        Self::encode_part(&self.config, format, scene)
    }
    fn encode_part(
        config: &crate::settings::Config,
        format: Format,
        scene: &scene::Scene,
    ) -> Result<(Vec<u8>, Vec<char>)> {
        let font = config
            .diagram_font
            .family
            .as_deref()
            .map(Font::load)
            .transpose()?;
        match format {
            Format::Svg => Ok((
                match font {
                    Some(f) => scene::svg::write_with_font(scene, f.family()),
                    None => scene::svg::write(scene),
                }
                .into_bytes(),
                Vec::new(),
            )),
            Format::Png => {
                let quality = config.png_quality;
                let options =
                    png::Options::new(quality).with_scale(png::fit(scene, quality.scale()));
                let missing = png::missing_glyphs(scene, font.as_ref());
                let bytes = match font {
                    Some(f) => png::write_with_font(scene, options, &f),
                    None => png::write(scene, options),
                }?;
                Ok((bytes, missing))
            }
        }
    }

    pub(crate) fn copy_tiles(&mut self, w: &Window, cx: &mut Context<Self>) {
        let Some(scene) = self.tile_selection_scene(w) else {
            self.notice = Some("No objects match the export options".into());
            cx.notify();
            return;
        };
        self.notice = Some(match self.render_part(Format::Png, &scene) {
            Ok((bytes, missing)) => {
                cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(
                    ImageFormat::Png,
                    bytes,
                )));
                outcome("Copied selection as PNG".into(), &missing)
            }
            Err(e) => e.report(),
        });
        cx.notify();
    }

    pub(crate) fn export_tiles_separately(
        &mut self,
        format: Format,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(project) = &self.doc.project else {
            return;
        };
        let scenes: Vec<_> = self
            .selected_bodies(w)
            .into_iter()
            .map(|(i, scene)| (project.graphs[i].name.clone(), scene))
            .collect();
        if scenes.is_empty() {
            self.notice = Some("No objects match the export options".into());
            cx.notify();
            return;
        }
        let chosen = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Export Here".into()),
        });
        let config = self.config.clone();
        cx.spawn_in(w, async move |this, cx| {
            let dir = match crate::dialog_result(chosen.await, "export folder dialog failed") {
                Ok(Some(paths)) => match paths.into_iter().next() {
                    Some(p) => p,
                    None => return,
                },
                Ok(None) => return,
                Err(e) => {
                    let _ = this.update(cx, |v, cx| v.report_error(e, cx));
                    return;
                }
            };
            let result = cx
                .background_executor()
                .spawn(async move {
                    let mut missing = Vec::new();
                    for (index, (name, scene)) in scenes.iter().enumerate() {
                        let save = || -> Result<Vec<char>> {
                            let (data, missing) = Self::encode_part(&config, format, scene)?;
                            save_unique(&dir, name, format, &data).map_err(|e| {
                                Error::with_source(format!("cannot export {name}"), e)
                            })?;
                            Ok(missing)
                        };
                        match save() {
                            Ok(chars) => missing.extend(chars),
                            Err(e) => {
                                return format!(
                                    "Exported {index} of {}. {}",
                                    scenes.len(),
                                    e.report()
                                );
                            }
                        }
                    }
                    missing.sort_unstable();
                    missing.dedup();
                    outcome(
                        format!("Exported {} files to {}", scenes.len(), dir.display()),
                        &missing,
                    )
                })
                .await;
            let _ = this.update(cx, |v, cx| {
                v.notice = Some(result);
                cx.notify();
            });
        })
        .detach();
    }
    pub(crate) fn export_selection(
        &mut self,
        format: Format,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(part) = self.selection_scene(w) else {
            self.notice = Some(
                if self.tiles_selected.is_empty() {
                    "Select visible nodes or a subgraph"
                } else {
                    "No objects match the export options"
                }
                .into(),
            );
            cx.notify();
            return;
        };
        self.choose_export(format, false, Some(part), w, cx)
            .detach();
    }

    fn finish_export(
        &mut self,
        written: Result<Vec<char>>,
        path: &Path,
        cx: &mut Context<Self>,
    ) -> bool {
        let ok = written.is_ok();
        self.notice = Some(match written {
            Ok(missing) => {
                log::debug!("exported {}", path.display());
                outcome(format!("exported {}", path.display()), &missing)
            }
            Err(e) => {
                log::error!("export failed: {}", e.report());
                e.report()
            }
        });
        cx.notify();
        ok
    }

    /// Asks for a path, beside the document by default, and exports there. Resolves to the path
    /// written, if any.
    pub fn export(
        &mut self,
        format: Format,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Option<PathBuf>> {
        if !self.tiles_selected.is_empty() {
            let Some(scene) = self.tile_selection_scene(window) else {
                self.notice = Some("No objects match the export options".into());
                cx.notify();
                return Task::ready(None);
            };
            return self.choose_export(format, false, Some(scene), window, cx);
        }
        self.export_dialog(format, false, window, cx)
    }

    pub(crate) fn export_dialog(
        &mut self,
        format: Format,
        canvas: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Option<PathBuf>> {
        self.choose_export(format, canvas, None, window, cx)
    }

    fn choose_export(
        &mut self,
        format: Format,
        canvas: bool,
        part: Option<scene::Scene>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Option<PathBuf>> {
        let name = if part.is_some() {
            format!("selection.{}", format.extension())
        } else if canvas {
            let stem = self
                .doc
                .path
                .as_deref()
                .and_then(Path::file_stem)
                .and_then(|s| s.to_str())
                .unwrap_or("diagram");
            format!("{stem}-canvas.{}", format.extension())
        } else {
            self.export_name(format)
        };
        let dir = crate::dialog_dir(self.doc.path.as_deref());
        let chosen = cx.prompt_for_new_path(&dir, Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let path = match crate::dialog_result(chosen.await, "export dialog failed") {
                Ok(Some(path)) => path,
                Ok(None) => {
                    log::debug!("export cancelled");
                    return None;
                }
                Err(error) => {
                    let _ = this.update(cx, |v, cx| v.report_error(error, cx));
                    return None;
                }
            };
            this.update(cx, |v, cx| {
                if let Some(scene) = part {
                    let written = write_export(&v.doc, &path, || v.render_part(format, &scene));
                    v.finish_export(written, &path, cx)
                } else if canvas {
                    v.export_canvas_to(format, &path, cx)
                } else {
                    v.export_to(format, &path, cx)
                }
                .then_some(path)
            })
            .ok()
            .flatten()
        })
    }

    pub(crate) fn export_png(
        &mut self,
        _: &ExportPng,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.export(Format::Png, window, cx).detach();
    }

    pub(crate) fn export_svg(
        &mut self,
        _: &ExportSvg,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.export(Format::Svg, window, cx).detach();
    }

    /// Puts the drawing on the clipboard as a PNG, at normal quality.
    pub(crate) fn copy_image(&mut self, _: &CopyImage, w: &mut Window, cx: &mut Context<Self>) {
        if !self.tiles_selected.is_empty() {
            self.copy_tiles(w, cx);
            return;
        }
        self.notice = Some(
            match Format::Png.render_with_font(
                &self.doc,
                &self.export_theme(),
                Quality::Normal,
                self.config.diagram_font.family.as_deref(),
                self.config.export_background,
            ) {
                Ok((bytes, missing)) => {
                    log::debug!("copied a {} byte PNG", bytes.len());
                    cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(
                        ImageFormat::Png,
                        bytes,
                    )));
                    outcome("copied the drawing as an image".to_owned(), &missing)
                }
                Err(e) => {
                    let error = e.context("cannot copy the drawing");
                    log::error!("{}", error.report());
                    error.report()
                }
            },
        );
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An export to the document's own file is refused and leaves it as it was; another path
    /// gets the drawing.
    #[test]
    fn export_refuses_the_documents_own_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.mmd");
        std::fs::write(&path, "flowchart LR\nA --> B\n").unwrap();
        let doc = Document::open(&path);
        let err = export_file(
            &doc,
            Format::Svg,
            &Theme::LIGHT,
            Quality::Fine,
            None,
            ExportBackground::Theme,
            &path,
        )
        .unwrap_err();
        assert_eq!(
            err.report(),
            format!(
                "cannot export to {}: it is the diagram's own file",
                path.display()
            )
        );
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "flowchart LR\nA --> B\n"
        );
        let svg = dir.path().join("a.svg");
        export_file(
            &doc,
            Format::Svg,
            &Theme::LIGHT,
            Quality::Fine,
            None,
            ExportBackground::Theme,
            &svg,
        )
        .unwrap();
        assert!(std::fs::read_to_string(&svg).unwrap().starts_with("<svg"));
    }
}
