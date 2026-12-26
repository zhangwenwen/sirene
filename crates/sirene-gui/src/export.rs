//! Exporting the drawing as PNG or SVG, and copying it as an image (GUISHE-9).

use std::path::{Path, PathBuf};

use sirene_core::{Error, Result};

use gpui::{ClipboardItem, Context, Image, ImageFormat, Task, Window};
use sirene_core::scene::font::Font;
use sirene_core::scene::png::{self, FontMetrics, Quality};
use sirene_core::scene::{self, Approx, Theme};

use crate::document::Document;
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
        self.render_with_font(doc, theme, quality, None)
    }

    /// [`render`](Self::render), with text in the font family `font` when one is given.
    pub fn render_with_font(
        self,
        doc: &Document,
        theme: &Theme,
        quality: Quality,
        font: Option<&str>,
    ) -> Result<Vec<u8>> {
        if let Some(font) = font.map(Font::load).transpose()? {
            let scene = doc.scene(&font, theme)?;
            return match self {
                Format::Png => {
                    let scale = png::fit(&scene, quality.scale());
                    png::write_with_font(&scene, png::Options { scale, quality }, &font)
                }
                Format::Svg => Ok(scene::svg::write_with_font(&scene, font.family()).into_bytes()),
            };
        }
        match self {
            Format::Png => {
                let scene = doc.scene(&FontMetrics, theme)?;
                let scale = png::fit(&scene, quality.scale());
                png::write(&scene, png::Options { scale, quality })
            }
            Format::Svg => {
                let scene = doc.scene(&Approx, theme)?;
                Ok(scene::svg::write(&scene).into_bytes())
            }
        }
    }
}

/// Writes `doc`'s diagram to `path` in `format`, at fine quality for PNG. A path that is the
/// document's own file is refused, so an export never replaces the diagram's source.
fn export_file(
    doc: &Document,
    format: Format,
    theme: &Theme,
    font: Option<&str>,
    path: &Path,
) -> Result<()> {
    write_export(doc, path, || {
        format.render_with_font(doc, theme, Quality::Fine, font)
    })
}

fn write_export(
    doc: &Document,
    path: &Path,
    render: impl FnOnce() -> Result<Vec<u8>>,
) -> Result<()> {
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
    let bytes = render()?;
    crate::document::write_atomic(path, &bytes)
        .map_err(|e| Error::with_source(format!("cannot write {}", path.display()), e))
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

    /// Writes the drawing to `path`, reporting the outcome in the status bar.
    pub fn export_to(&mut self, format: Format, path: &Path, cx: &mut Context<Self>) -> bool {
        let written = export_file(
            &self.doc,
            format,
            &self.theme(),
            self.diagram_font.family.as_deref(),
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
            let scene = self.board.composite(&self.theme());
            self.render_part(format, &scene)
        });
        self.finish_export(written, path, cx)
    }

    fn render_part(&self, format: Format, scene: &scene::Scene) -> Result<Vec<u8>> {
        let font = self
            .diagram_font
            .family
            .as_deref()
            .map(Font::load)
            .transpose()?;
        match format {
            Format::Svg => Ok(match font {
                Some(f) => scene::svg::write_with_font(scene, f.family()),
                None => scene::svg::write(scene),
            }
            .into_bytes()),
            Format::Png => {
                let quality = Quality::Fine;
                let options = png::Options {
                    quality,
                    scale: png::fit(scene, quality.scale()),
                };
                match font {
                    Some(f) => png::write_with_font(scene, options, &f),
                    None => png::write(scene, options),
                }
            }
        }
    }

    pub(crate) fn export_selection(
        &mut self,
        format: Format,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(part) = self.selection_scene(w) else {
            self.notice = Some("Select visible nodes or a subgraph".into());
            cx.notify();
            return;
        };
        self.choose_export(format, false, Some(part), w, cx)
            .detach();
    }

    fn finish_export(&mut self, written: Result<()>, path: &Path, cx: &mut Context<Self>) -> bool {
        let ok = written.is_ok();
        self.notice = Some(match written {
            Ok(()) => {
                log::debug!("exported {}", path.display());
                format!("exported {}", path.display())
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
    pub(crate) fn copy_image(&mut self, _: &CopyImage, _: &mut Window, cx: &mut Context<Self>) {
        self.notice = Some(
            match Format::Png.render_with_font(
                &self.doc,
                &self.theme(),
                Quality::Normal,
                self.diagram_font.family.as_deref(),
            ) {
                Ok(bytes) => {
                    log::debug!("copied a {} byte PNG", bytes.len());
                    cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(
                        ImageFormat::Png,
                        bytes,
                    )));
                    "copied the drawing as an image".to_owned()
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
        let err = export_file(&doc, Format::Svg, &Theme::LIGHT, None, &path).unwrap_err();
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
        export_file(&doc, Format::Svg, &Theme::LIGHT, None, &svg).unwrap();
        assert!(std::fs::read_to_string(&svg).unwrap().starts_with("<svg"));
    }
}
