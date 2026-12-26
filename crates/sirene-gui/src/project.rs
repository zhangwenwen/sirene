//! Versioned, self-contained editor projects. Coordinates are in unscaled canvas units.
use serde::{Deserialize, Serialize};
use sirene_core::{Error, Result, diagram::Lang};
use std::collections::{BTreeMap, BTreeSet};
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
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<Link>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u16>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub collapsed: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub image: String,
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub target: u64,
    pub node: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_node: Option<String>,
    pub kind: String,
}

impl Graph {
    pub fn card(&self) -> bool {
        matches!(self.language.as_str(), "markdown" | "png" | "jpeg")
    }
    pub fn photo(&self) -> bool {
        matches!(self.language.as_str(), "png" | "jpeg")
    }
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
            file: None,
            id: None,
            links: Vec::new(),
            width: None,
            collapsed: false,
            image: String::new(),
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
    pub(super) version: u32,
    #[serde(skip)]
    pub stamps: BTreeMap<String, (u64, std::time::SystemTime)>,
    #[serde(default)]
    pub active: usize,
    pub view: Option<View>,
    pub graphs: Vec<Graph>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub directories: BTreeSet<String>,
    #[serde(skip)]
    pub saved_directories: BTreeSet<String>,
    // A selection or a camera change alone should never prompt on close.
    #[serde(skip)]
    pub saved_graphs: Vec<Graph>,
}

impl Project {
    pub fn new(graphs: Vec<Graph>, active: usize) -> Self {
        Self {
            version: 1,
            stamps: Default::default(),
            active,
            view: None,
            graphs,
            saved_graphs: Vec::new(),
            directories: Default::default(),
            saved_directories: Default::default(),
        }
    }

    #[cfg(test)]
    pub fn decode(text: &str) -> Result<Self> {
        Self::decode_at(text, Path::new("test.sirene"))
    }
    pub fn decode_at(text: &str, path: &Path) -> Result<Self> {
        let mut p: Self = serde_json::from_str(text)
            .map_err(|e| Error::new(format!("invalid Sirene project: {e}")))?;
        p.validate()?;
        p.hydrate(path)?;
        p.saved_graphs.clone_from(&p.graphs);
        p.saved_directories.clone_from(&p.directories);
        Ok(p)
    }

    pub(super) fn validate(&self) -> Result<()> {
        if !matches!(self.version, 1 | 2) {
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
        for dir in &self.directories {
            if !crate::workspace::valid_directory(dir)
                || dir
                    .rsplit_once('/')
                    .is_some_and(|(parent, _)| !self.directories.contains(parent))
            {
                return Err(Error::new("invalid project directory"));
            }
        }
        let mut ids = std::collections::HashSet::new();
        for g in &self.graphs {
            if g.id.is_some_and(|i| !ids.insert(i))
                || g.width.is_some_and(|w| !(160..=1200).contains(&w))
            {
                return Err(Error::new("invalid object ID or width"));
            }
            if g.extras.slots.iter().flatten().any(|v| {
                !(MIN_ZOOM..=MAX_ZOOM).contains(&v.zoom) || !v.pan.iter().all(|n| n.is_finite())
            }) {
                return Err(Error::new("invalid bookmark camera"));
            }
            if !matches!(
                g.language.as_str(),
                "mermaid" | "dot" | "plantuml" | "latex" | "markdown" | "png" | "jpeg"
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
