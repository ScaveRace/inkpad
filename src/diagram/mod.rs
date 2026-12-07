//! Interactive diagrams that live inside notes as fenced blocks:
//! ```network  (devices, links, animated packets)
//! ```db       (tables, columns, relationships)
//! The block body is a small line-based text format, so notes stay
//! readable and diff nicely in Git.

pub mod canvas;
pub mod db;
pub mod network;

/// Which kind of diagram a fence language means.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Kind {
    Network,
    Db,
}

impl Kind {
    pub fn from_fence(lang: &str) -> Option<Self> {
        match lang.trim().to_lowercase().as_str() {
            "network" | "net" => Some(Self::Network),
            "db" | "database" | "erd" => Some(Self::Db),
            _ => None,
        }
    }
}

impl Kind {
    pub fn title(self) -> &'static str {
        match self {
            Self::Network => "Network diagram",
            Self::Db => "Database diagram",
        }
    }

    /// Starting text for a new block of this kind.
    pub fn template(self) -> &'static str {
        match self {
            Self::Network => network::TEMPLATE,
            Self::Db => db::TEMPLATE,
        }
    }
}

enum Model {
    Net(network::Network, network::NetEditor),
    Db(db::Schema, db::DbEditor),
}

/// One diagram block of a note: the parsed model, its editor and the view
/// state. The note text stays the source of truth, `parsed` remembers which
/// body text the model was built from.
pub struct Diagram {
    pub kind: Kind,
    model: Model,
    parsed: String,
    pub popped: bool,
    pub source: bool,
}

impl Diagram {
    pub fn new(kind: Kind, body: &str) -> Self {
        let model = match kind {
            Kind::Network => Model::Net(network::parse(body), network::NetEditor::default()),
            Kind::Db => Model::Db(db::parse(body), db::DbEditor::default()),
        };
        Self { kind, model, parsed: body.to_string(), popped: false, source: false }
    }

    /// Re-parse when the note's block body is not what the model came from.
    pub fn sync(&mut self, body: &str) {
        if self.parsed == body {
            return;
        }
        match &mut self.model {
            Model::Net(n, _) => *n = network::parse(body),
            Model::Db(s, _) => *s = db::parse(body),
        }
        self.parsed = body.to_string();
    }

    /// Runs the editor in the ui's available rect. When the model changed,
    /// returns the new block body (already remembered as parsed).
    pub fn ui(&mut self, ui: &mut egui::Ui, dark: bool, embedded: bool) -> Option<String> {
        let text = match &mut self.model {
            Model::Net(n, e) => e.ui(ui, n, dark, embedded).then(|| network::serialize(n)),
            Model::Db(s, e) => e.ui(ui, s, dark, embedded).then(|| db::serialize(s)),
        }?;
        let mut body = text;
        if !body.is_empty() && !body.ends_with('\n') {
            body.push('\n');
        }
        self.parsed = body.clone();
        Some(body)
    }

    /// The block text the diagram was last parsed from or written to.
    pub fn body(&self) -> &str {
        &self.parsed
    }

    /// What is selected in this diagram's editor, in words, if anything.
    pub fn selection(&self) -> Option<String> {
        match &self.model {
            Model::Net(n, e) => e.selection(n),
            Model::Db(s, e) => e.selection(s),
        }
    }

    pub fn animating(&self) -> bool {
        match &self.model {
            Model::Net(_, e) => e.animating(),
            Model::Db(..) => false,
        }
    }

    /// CREATE TABLE statements, for database diagrams.
    pub fn sql(&self) -> Option<String> {
        match &self.model {
            Model::Db(s, _) => Some(db::to_sql(s)),
            Model::Net(..) => None,
        }
    }
}
