//! Consecutive Mermaid flowcharts share one editable source buffer.
use sirene_core::{diagram::Lang, flowchart, syntax::SyntaxKind};

#[derive(Clone, Debug)]
pub(crate) struct Flowcharts {
    pub text: String,
    // Byte offset and one-based line of each diagram in the editor.
    starts: Vec<(usize, usize)>,
    pub active: usize,
}

impl Flowcharts {
    pub fn detect(text: &str, lang: Option<Lang>, active: usize) -> Option<Self> {
        if !matches!(lang, None | Some(Lang::Mermaid)) {
            return None;
        }
        // A direction distinguishes a second header from a node named "graph".
        let mut candidates = Vec::new();
        let mut offset = 0;
        for (i, line) in text.split_inclusive('\n').enumerate() {
            let statement = line.split(';').next()?.trim_start();
            let mut words = statement.split_whitespace();
            if i > 0
                && matches!(words.next(), Some("flowchart" | "graph" | "flowchart-elk"))
                && matches!(
                    words.next(),
                    Some("LR" | "RL" | "TD" | "TB" | "BT" | ">" | "<" | "^" | "v")
                )
                && words.next().is_none()
            {
                candidates.push((offset + line.len() - line.trim_start().len(), offset, i + 1));
            }
            offset += line.len();
        }
        if candidates.is_empty() {
            return None;
        }
        // Only root statements can start diagrams. In particular a quoted label,
        // directive or nested subgraph can contain a line resembling a header.
        let root = flowchart::parse(text).syntax();
        let mut nodes = root.children();
        if nodes.next()?.kind() != SyntaxKind::HEADER {
            return None;
        }
        let mut starts = vec![(0, 1)];
        let mut candidates = candidates.into_iter().peekable();
        for node in nodes {
            let start = usize::from(node.text_range().start());
            while candidates.next_if(|&(pos, _, _)| pos < start).is_some() {}
            if let Some((_, offset, line)) = candidates.next_if(|&(pos, _, _)| pos == start) {
                starts.push((offset, line));
            }
        }
        (starts.len() > 1).then(|| Self {
            active: active.min(starts.len() - 1),
            starts,
            text: text.to_owned(),
        })
    }

    pub fn len(&self) -> usize {
        self.starts.len()
    }
    pub fn start(&self) -> (usize, usize) {
        self.starts[self.active]
    }
    pub fn code(&self, i: usize) -> &str {
        let end = self.starts.get(i + 1).map_or(self.text.len(), |s| s.0);
        &self.text[self.starts[i].0..end]
    }
    pub fn at_line(&self, line: usize) -> usize {
        self.starts
            .partition_point(|&(_, first)| first <= line)
            .saturating_sub(1)
    }
}
