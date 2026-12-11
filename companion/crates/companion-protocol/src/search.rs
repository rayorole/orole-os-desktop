//! Search over files, projects and more (`search.*`). For messages, see [`MessagesSearch`].
//!
//! [`MessagesSearch`]: crate::chat::MessagesSearch

use std::collections::BTreeMap;

use crate::Empty;

wire! {
    struct QueryRequest {
        query: String,
        /// Empty for all.
        providers: Vec<String>,
        limit: i64,
    }

    struct Response { results: Vec<Hit>, }
    omit {
        /// Per provider that failed.
        errors: BTreeMap<String, String>,
    }

    struct Hit {
        provider: String,
        id: String,
        title: String,
        kind: String,
        score: f64,
        action: BTreeMap<String, String>,
    }
    omit { subtitle: String, }
}

methods! {
    Providers "search.providers" Empty => [String];
    Query "search.query" QueryRequest => Response;
}
