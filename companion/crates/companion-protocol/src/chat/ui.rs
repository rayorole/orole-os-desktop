//! Cards a bot can show: the JSON text in the `spec` of a `ui` part.

use serde::Serialize;
use serde_json::{Map, Value};

macro_rules! cards {
    ($($card:ident $kind:literal,)*) => {
        #[derive(Clone, Debug, PartialEq, Serialize)]
        #[serde(untagged)]
        pub enum Card {
            $($card($card),)*
            /// A kind or a form this version does not know.
            Other(Value),
        }

        impl Card {
            /// `kind` is the name of the part. Only text that is not JSON is an error.
            pub fn parse(kind: &str, spec: &str) -> Result<Self, serde_json::Error> {
                let card = match kind {
                    $($kind => serde_json::from_str(spec).map(Self::$card).ok(),)*
                    _ => None,
                };
                card.map_or_else(|| serde_json::from_str(spec).map(Self::Other), Ok)
            }
        }
    };
}

cards! {
    Automation "automation",
    Chart "chart",
    Comparison "comparison",
    Diagram "diagram",
    Document "document",
    Flow "flow",
    Job "job",
    Math "math",
    Skill "skill",
    Spec "spec",
    Table "table",
    Timeline "timeline",
    Todo "todo",
}

wire! {
    struct Automation { proposal_id: String, bot_id: String, name: String, }

    struct Chart { label: String, value: String, points: Vec<f64>, }
    omit { delta: String, trend: String, up_is_good: Option<bool>, variant: String, }

    struct Comparison {
        trait_labels: Vec<String>,
        options: Vec<ComparisonOption>,
        recommended_id: String,
        reason: String,
    }

    struct ComparisonOption {
        id: String,
        name: String,
        headline: String,
        /// In the order of the labels.
        traits: Vec<Option<String>>,
    }

    struct Diagram { title: String, nodes: Vec<DiagramNode>, links: Vec<DiagramLink>, }

    struct DiagramNode { id: String, label: String, x: f64, y: f64, }
    omit { width: f64, height: f64, shape: String, }

    struct DiagramLink { from: String, to: String, }
    omit { label: String, }

    struct Document { title: String, content: String, }
    omit { version: i64, }

    struct Flow { nodes: Vec<FlowNode>, edges: Vec<FlowEdge>, }

    struct FlowNode { id: String, label: String, column: i64, row: i64, state: String, }

    struct FlowEdge { from: String, to: String, }

    struct Job { title: String, stages: Vec<JobStage>, stage_index: i64, stage_progress: f64, }
    omit { eta: String, elapsed_ms: f64, outcome: Option<JobOutcome>, }

    struct JobStage { name: String, weight: f64, }
    omit { description: String, }

    struct JobOutcome { status: String, }
    omit { summary: String, }

    struct Math { steps: Vec<MathStep>, }
    omit { label: String, }

    struct MathStep { expression: String, }
    omit { note: String, }

    struct Skill { proposal_id: String, bot_id: String, name: String, description: String, body: String, }
    omit {
        /// Replaces a skill that exists.
        updates: bool,
    }

    struct Spec { title: String, rows: Vec<SpecRow>, }
    omit { subtitle: String, }

    struct SpecRow { label: String, value: String, }
    omit { emphasis: bool, }

    struct Table { columns: Vec<TableColumn>, rows: Vec<Map<String, Value>>, }
    omit { caption: String, }

    struct TableColumn { key: String, label: String, }
    omit { format: Option<TableFormat>, priority: String, }

    struct TableFormat { kind: String, }
    omit {
        decimals: Option<i64>,
        compact: bool,
        unit: String,
        currency: String,
        basis: String,
        style: String,
        max: Option<i64>,
        true_label: String,
        false_label: String,
    }

    struct Timeline { events: Vec<TimelineEvent>, }
    omit { title: String, }

    struct TimelineEvent { id: String, when: String, time: String, title: String, }
    omit { detail: String, }

    struct Todo { items: Vec<TodoItem>, }
    omit { title: String, description: String, max_visible: i64, }

    struct TodoItem { id: String, text: String, status: String, }
    omit { description: String, reason: String, }
}
