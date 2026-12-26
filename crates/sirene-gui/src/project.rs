//! Versioned, self-contained editor projects. Coordinates are in unscaled canvas units.
use serde::{Deserialize, Serialize};
use sirene_core::{Error, Result, diagram::Lang};
use std::collections::BTreeMap;
use std::path::Path;

use crate::viewer::{MAX_ZOOM, MIN_ZOOM};

pub fn is_project(path: &Path) -> bool {
    path.extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("sirene"))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Graph {
    pub name: String,
    pub language: String,
    pub source: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub folds: BTreeMap<String, bool>,
    #[serde(default, skip_serializing_if = "Extras::empty")]
    pub extras: Extras,
    pub position: [f32; 2],
}

pub fn apply_folds(folds: &BTreeMap<String, bool>, chart: &mut sirene_core::flowchart::Flowchart) {
    for s in &mut chart.subgraphs {
        if let Some(&closed) = folds.get(&s.id) {
            s.metadata.push((
                "view".into(),
                if closed { "collapsed" } else { "expanded" }.into(),
            ));
        }
    }
}

pub(crate) fn simplify(chart: &mut sirene_core::flowchart::Flowchart) {
    for g in &mut chart.subgraphs {
        g.metadata.push(("view".into(), "collapsed".into()));
    }
}

impl Graph {
    pub fn lang(&self) -> Lang {
        match self.language.as_str() {
            "dot" => Lang::Dot,
            "plantuml" => Lang::PlantUml,
            "latex" => Lang::Latex,
            _ => Lang::Mermaid,
        }
    }

    pub fn new(index: usize, source: &str, lang: Lang, position: [f32; 2]) -> Self {
        let language = match lang {
            Lang::Dot => "dot",
            Lang::PlantUml => "plantuml",
            Lang::Latex => "latex",
            _ => "mermaid",
        };
        Self {
            name: format!("Diagram {}", index + 1),
            language: language.into(),
            source: source.into(),
            folds: Default::default(),
            extras: Extras::default(),
            position,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Extras {
    pub slots: [Option<View>; 3],
    pub notes: BTreeMap<String, String>,
}

impl Extras {
    fn empty(&self) -> bool {
        self.notes.is_empty() && self.slots.iter().all(Option::is_none)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct View {
    pub zoom: f32,
    pub pan: [f32; 2],
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    version: u32,
    #[serde(default)]
    pub active: usize,
    pub view: Option<View>,
    pub graphs: Vec<Graph>,
    // A selection or a camera change alone should never prompt on close.
    #[serde(skip)]
    pub saved_graphs: Vec<Graph>,
}

impl Project {
    pub fn new(graphs: Vec<Graph>, active: usize) -> Self {
        Self {
            version: 1,
            active,
            view: None,
            graphs,
            saved_graphs: Vec::new(),
        }
    }

    pub fn decode(text: &str) -> Result<Self> {
        let mut p: Self = serde_json::from_str(text)
            .map_err(|e| Error::new(format!("invalid Sirene project: {e}")))?;
        p.validate()?;
        p.saved_graphs.clone_from(&p.graphs);
        Ok(p)
    }

    fn validate(&self) -> Result<()> {
        if self.version != 1 {
            return Err(Error::new(format!(
                "unsupported Sirene project version {}",
                self.version
            )));
        }
        if self.active >= self.graphs.len() {
            return Err(Error::new("project needs a valid active diagram"));
        }
        if let Some(view) = self.view
            && (!(MIN_ZOOM..=MAX_ZOOM).contains(&view.zoom)
                || !view.pan.iter().all(|v| v.is_finite()))
        {
            return Err(Error::new("invalid project camera"));
        }
        for g in &self.graphs {
            if g.extras.slots.iter().flatten().any(|v| {
                !(MIN_ZOOM..=MAX_ZOOM).contains(&v.zoom) || !v.pan.iter().all(|n| n.is_finite())
            }) {
                return Err(Error::new("invalid bookmark camera"));
            }
            if !matches!(
                g.language.as_str(),
                "mermaid" | "dot" | "plantuml" | "latex"
            ) || g.name.trim().is_empty()
                || g.name.contains(['\n', '\r'])
                || !g.position.iter().all(|v| v.is_finite())
            {
                return Err(Error::new(
                    "invalid project diagram name, language or position",
                ));
            }
        }
        Ok(())
    }

    pub fn encode(&self) -> Result<String> {
        self.validate()?;
        let mut text = serde_json::to_string_pretty(self)
            .map_err(|e| Error::new(format!("cannot encode project: {e}")))?;
        text.push('\n');
        if text.len() as u64 > sirene_core::source::MAX_INPUT {
            return Err(Error::new("project exceeds the file size limit"));
        }
        Ok(text)
    }
}
