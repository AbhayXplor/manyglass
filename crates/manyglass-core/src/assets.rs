//! Embedded web UI assets and the example scenario.
//!
//! The browser UI and the example ship inside the binary. Both the CLI server
//! and the desktop shell use these helpers, so there is one source of truth.

use crate::server::StaticFile;

/// The web UI HTML page (`/`).
pub const INDEX_HTML: &str = include_str!("../../../web/index.html");
/// The web UI script (`/app.js`).
pub const APP_JS: &str = include_str!("../../../web/app.js");
/// The web UI stylesheet (`/style.css`).
pub const STYLE_CSS: &str = include_str!("../../../web/style.css");
/// Example scenario shown in the UI and used in quick-start commands.
pub const EXAMPLE_SCENARIO: &str = include_str!("../../../examples/harbor-fees.json");

/// Static files that make up the web UI: `/`, `/app.js`, `/style.css`.
pub fn web_assets() -> Vec<StaticFile> {
    vec![
        StaticFile {
            path: "/",
            content_type: "text/html; charset=utf-8",
            body: INDEX_HTML,
        },
        StaticFile {
            path: "/app.js",
            content_type: "text/javascript; charset=utf-8",
            body: APP_JS,
        },
        StaticFile {
            path: "/style.css",
            content_type: "text/css; charset=utf-8",
            body: STYLE_CSS,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embeds_the_ui_and_the_example() {
        let assets = web_assets();
        assert_eq!(assets.len(), 3);
        assert!(assets
            .iter()
            .any(|a| a.path == "/" && a.body.contains("Manyglass")));
        assert!(assets
            .iter()
            .any(|a| a.path == "/app.js" && a.body.contains("/api/runs")));
        assert!(assets.iter().any(|a| a.path == "/style.css"));
        let scenario: crate::Scenario = serde_json::from_str(EXAMPLE_SCENARIO).unwrap();
        assert!(!scenario.agents.is_empty());
    }
}
