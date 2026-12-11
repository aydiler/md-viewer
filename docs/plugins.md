# Native plugins

Use **File → Install Plugin…** to select a trusted executable for your operating system. MD Viewer runs the executable during installation and copies it into the user's application data directory under `md-viewer/plugins/<id>/`. Plugins run with the user's filesystem and network access. Opening a project folder never installs code from it.

The command line supports `md-viewer --install-plugin PATH` and `md-viewer --list-plugins`. Set `MD_VIEWER_PLUGIN_DIR` to try a separate registry. To remove a plugin, close the viewer and remove that plugin's installed directory. Its project files are separate.

## Protocol version 1

The host starts an executable with `--md-viewer-plugin` for each request. It writes one UTF-8 JSON object to stdin and closes the pipe. Return one JSON value on stdout and exit zero. For an error, write the explanation to stderr and exit nonzero. Each request includes `"api": 1` and an `op`. Paths refer to the local machine. A folder command receives the selected project root. Document operations receive the document path and the current draft. A document can be outside the open folder.

| Operation | Request fields | Response |
| --- | --- | --- |
| `describe` | | Object with `api`, lowercase `id`, tab label `tab`, optional `document_prefix`, optional `required_root_file` (a filename), and `commands`. Each command has `id`, `label`, optional `background` and optional `shortcut` (currently `Ctrl+N`). |
| `view` | `root` | `columns`, `rows`, visible command IDs in `commands`, optional `message`. Each column has a label and can declare `numeric`, `link`, `search`, or filter `choices` and `multi`. Each row supplies a document `path` and one array of strings per column in `cells`. |
| `command` | `root`, command ID in `key` | Optional document path in `open`, boolean `edit`, and status `message`. Background commands run outside the UI thread. |
| `document` | `root`, `path`, `draft` | `null` to decline, or a form with `controls`. `replace_metadata` hides the standard metadata table. `separate_editor` reserves Preview for the form and Edit for source. |
| `choices` | document fields plus control `key` | Array of objects with JSON `value` and display `label`, requested when a lazy picker opens. |
| `change` | document fields, `key`, new `value` | Updated Markdown in `draft`. The host owns the unsaved buffer and the normal save and discard prompts. |
| `save` | `path`, last `saved` text and current `draft` | `null` to decline, or `draft` and a sibling `filename`. The host commits the save and refuses rename collisions. |

Form controls have a stable `key`, a visible `label`, a `kind`, and a JSON `value`. Kinds are `read`, `text`, `single`, `multi`, and `search_multi`. Pickers accept inline `choices` or `lazy: true`. Multiple choices use arrays. The host checks document providers in plugin ID order and uses the first that accepts a document. Folder views refresh on filesystem events and on user request.

A plugin with `required_root_file` contributes tabs, commands and document hooks only when that file exists directly inside the opened folder. The host checks at startup, folder open and installation. Reopen a folder after adding or removing its marker. Omitting the requirement keeps the plugin available as before.
