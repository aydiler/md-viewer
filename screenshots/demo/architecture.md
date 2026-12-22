# Architecture

A file goes through the parser once. Each kind of block then has its own layout, and the window draws only what is in view, so a long document scrolls as easily as a short one.

## Pipeline

```mermaid
flowchart LR
  A[Markdown file] --> B[Parser]
  B --> C{Block type}
  C -->|Code| D[Highlighter]
  C -->|Table| E[Column layout]
  C -->|Text| F[Text layout]
  D --> G[Window]
  E --> G
  F --> G
```

## Header parser

```rust
/// The headings of a document, for the outline.
fn parse_headers(content: &str) -> Vec<Header> {
    let mut headers = Vec::new();
    for (line, text) in content.lines().enumerate() {
        let level = text.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&level) {
            headers.push(Header { level, line, title: text[level..].trim().into() });
        }
    }
    headers
}
```

## Configuration

```yaml
# Window state
window:
  zoom: 1.0
  look: paper
```

## Render loop

```mermaid
sequenceDiagram
  File watcher->>App: file changed
  App->>App: keep the place
  App->>Renderer: draw what is in view
  Renderer-->>App: where each block lies
```
