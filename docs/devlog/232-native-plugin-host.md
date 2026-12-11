# Installable native plugins

The prototype lets a user install a local executable and open a folder view next to ordinary Markdown tabs. The first consumer is an issue workbench. Its project schema and publishing code live in the plugin. See [the protocol](../plugins.md) for installation and the request and response formats.

The viewer reads installed manifests at startup and after installation. Document saves use that same list. Folder views load on a worker. The last result stays visible while a request is in flight, and file changes during that request trigger another load. Registering a recursive watch also runs on a worker.

## Review notes

Document and save hooks still run synchronously. A slow or stalled provider can delay typing or saving. Before stabilizing the protocol, settle how a user can cancel a request, how late document responses interact with newer edits, and how overlapping providers claim a document. Native plugins run with the user's permissions.

The installation integration test uses a Unix executable in a temporary registry. Unit tests cover a missing unrelated document provider and a refresh requested while a folder scan is in flight. Windows and macOS installation still need native verification.
