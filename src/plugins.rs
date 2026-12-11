//! Installed native programs provide views and document hooks over JSON on stdin/stdout.
use notify::Watcher;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    env, fs, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
};

#[derive(Clone, Deserialize, Serialize)]
pub struct Action {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub shortcut: String,
    #[serde(default)]
    pub background: bool,
}
#[derive(Clone, Deserialize, Serialize)]
pub struct Manifest {
    pub api: u32,
    pub id: String,
    pub tab: String,
    #[serde(default)]
    pub document_prefix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_root_file: Option<String>,
    pub commands: Vec<Action>,
}
#[derive(Clone)]
pub struct Plugin {
    pub manifest: Manifest,
    program: PathBuf,
}

fn folder() -> io::Result<PathBuf> {
    env::var_os("MD_VIEWER_PLUGIN_DIR")
        .map(PathBuf::from)
        .or_else(|| dirs::data_local_dir().map(|p| p.join("md-viewer/plugins")))
        .ok_or_else(|| io::Error::other("Cannot locate the plugin directory"))
}
fn binary(dir: &Path) -> PathBuf {
    dir.join(format!("plugin{}", env::consts::EXE_SUFFIX))
}
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
fn invoke(program: &Path, mut request: Value) -> io::Result<Value> {
    request["api"] = json!(1);
    let mut child = Command::new(program)
        .arg("--md-viewer-plugin")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let sent = serde_json::to_writer(child.stdin.take().unwrap(), &request);
    let result = child.wait_with_output()?;
    if !result.status.success() {
        return Err(io::Error::other(format!(
            "{}: {}",
            program.display(),
            String::from_utf8_lossy(&result.stderr).trim()
        )));
    }
    sent.map_err(io::Error::other)?;
    serde_json::from_slice(&result.stdout).map_err(io::Error::other)
}
pub fn install(source: &Path) -> io::Result<String> {
    let root = folder()?;
    fs::create_dir_all(&root)?;
    let stage = tempfile::Builder::new()
        .prefix(".install-")
        .tempdir_in(&root)?;
    let executable = binary(stage.path());
    fs::copy(source, &executable)?;
    let manifest: Manifest = serde_json::from_value(invoke(&executable, json!({"op":"describe"}))?)
        .map_err(io::Error::other)?;
    if manifest.api != 1 || !valid_id(&manifest.id) || manifest.tab.trim().is_empty() {
        return Err(io::Error::other(
            "Unsupported plugin version or invalid descriptor",
        ));
    }
    let target = root.join(&manifest.id);
    if target.exists() {
        return Err(io::Error::other(format!(
            "{} is already installed",
            manifest.id
        )));
    }
    fs::write(
        stage.path().join("manifest.json"),
        serde_json::to_vec(&manifest)?,
    )?;
    fs::rename(stage.path(), target)?;
    Ok(manifest.id)
}
pub fn installed() -> io::Result<Vec<Plugin>> {
    let mut result = Vec::new();
    let entries = match fs::read_dir(folder()?) {
        Ok(v) => v,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(result),
        Err(e) => return Err(e),
    };
    for entry in entries {
        let entry = entry?;
        if !entry.file_type()?.is_dir() || !valid_id(&entry.file_name().to_string_lossy()) {
            continue;
        }
        let path = entry.path();
        let manifest: Manifest = serde_json::from_slice(&fs::read(path.join("manifest.json"))?)
            .map_err(io::Error::other)?;
        if manifest.api != 1 || Some(manifest.id.as_str()) != entry.file_name().to_str() {
            return Err(io::Error::other(format!(
                "Invalid plugin descriptor in {}",
                path.display()
            )));
        }
        result.push(Plugin {
            program: binary(&path),
            manifest,
        });
    }
    result.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
    Ok(result)
}
/// Resolve folder-scoped providers once when the opened folder changes.
pub fn active_in(installed: &[Plugin], root: Option<&Path>) -> Vec<Plugin> {
    installed
        .iter()
        .filter(|plugin| {
            plugin
                .manifest
                .required_root_file
                .as_ref()
                .is_none_or(|name| {
                    Path::new(name).file_name().and_then(|part| part.to_str())
                        == Some(name.as_str())
                        && root.is_some_and(|dir| dir.join(name).is_file())
                })
        })
        .cloned()
        .collect()
}

impl Plugin {
    pub fn call(&self, req: Value) -> io::Result<Value> {
        invoke(&self.program, req)
    }
    fn matches(&self, draft: &str) -> bool {
        self.manifest
            .document_prefix
            .as_ref()
            .is_some_and(|p| draft.starts_with(p))
    }
}
pub fn prepare_save(
    plugins: &[Plugin],
    path: &Path,
    saved: &str,
    draft: &str,
) -> io::Result<(PathBuf, String)> {
    for plugin in plugins.iter().filter(|p| p.matches(draft)) {
        let result = plugin.call(json!({"op":"save","path":path,"draft":draft,"saved":saved}))?;
        if result.is_null() {
            continue;
        }
        let name = result["filename"]
            .as_str()
            .filter(|s| Path::new(s).file_name().and_then(|n| n.to_str()) == Some(*s))
            .ok_or_else(|| io::Error::other("Invalid plugin filename"))?;
        let draft = result["draft"]
            .as_str()
            .ok_or_else(|| io::Error::other("Missing plugin draft"))?;
        return Ok((path.with_file_name(name), draft.to_owned()));
    }
    Ok((path.to_owned(), draft.to_owned()))
}

#[derive(Default, Deserialize)]
struct Column {
    label: String,
    #[serde(default)]
    choices: Option<Vec<String>>,
    #[serde(default)]
    multi: bool,
    #[serde(default)]
    numeric: bool,
    #[serde(default)]
    search: bool,
    #[serde(default)]
    link: bool,
}
#[derive(Deserialize)]
struct Row {
    path: PathBuf,
    cells: Vec<Vec<String>>,
    #[serde(default)]
    hint: String,
}
#[derive(Default, Deserialize)]
struct View {
    columns: Vec<Column>,
    rows: Vec<Row>,
    commands: Vec<String>,
    #[serde(default)]
    message: String,
}
pub enum Event {
    Open(PathBuf),
    Command(Action),
}
/// A single background operation. Dropping the receiver discards its result
/// when a tab closes or live reload is disabled.
type Pending<T> = Option<mpsc::Receiver<io::Result<T>>>;

fn background<T: Send + 'static>(
    ctx: &egui::Context,
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> Pending<T> {
    let (sender, receiver) = mpsc::channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _ = sender.send(work());
        ctx.request_repaint();
    });
    Some(receiver)
}

fn poll<T>(pending: &mut Pending<T>) -> Option<io::Result<T>> {
    let result = match pending.as_ref()?.try_recv() {
        Ok(result) => result,
        Err(mpsc::TryRecvError::Empty) => return None,
        Err(mpsc::TryRecvError::Disconnected) => Err(io::Error::other("Plugin worker stopped")),
    };
    *pending = None;
    Some(result)
}

pub struct Page {
    pub plugin: Plugin,
    pub root: PathBuf,
    view: View,
    query: String,
    filters: Vec<BTreeSet<String>>,
    sort: usize,
    descending: bool,
    dirty: Arc<AtomicBool>,
    watch: Option<notify::RecommendedWatcher>,
    pending_watch: Pending<notify::RecommendedWatcher>,
    pending_view: Pending<View>,
    watch_error: Option<String>,
    watching: bool,
    error: String,
}
impl Page {
    pub fn new(plugin: Plugin, root: PathBuf) -> Self {
        let dirty = Arc::new(AtomicBool::new(true));
        Self {
            plugin,
            root,
            view: View::default(),
            query: String::new(),
            filters: Vec::new(),
            sort: 0,
            descending: false,
            dirty,
            watch: None,
            pending_watch: None,
            pending_view: None,
            watch_error: None,
            watching: false,
            error: String::new(),
        }
    }
    pub fn set_watch(&mut self, enabled: bool, ctx: &egui::Context) {
        if enabled == self.watching {
            return;
        }
        self.watching = enabled;
        self.watch = None;
        self.pending_watch = None;
        self.watch_error = None;
        if !enabled {
            return;
        }
        let root = self.root.clone();
        let flag = self.dirty.clone();
        let repaint = ctx.clone();
        self.pending_watch = background(ctx, move || {
            let mut watcher =
                notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                    if event.is_ok_and(|e| !matches!(e.kind, notify::EventKind::Access(_))) {
                        flag.store(true, Ordering::Release);
                        repaint.request_repaint();
                    }
                })
                .map_err(io::Error::other)?;
            watcher
                .watch(&root, notify::RecursiveMode::Recursive)
                .map_err(io::Error::other)?;
            Ok(watcher)
        });
    }
    pub fn refresh(&self) {
        self.dirty.store(true, Ordering::Release);
    }
    fn update_view(&mut self, ctx: &egui::Context) {
        if let Some(result) = poll(&mut self.pending_watch) {
            match result {
                Ok(watcher) => {
                    self.watch = Some(watcher);
                    // Include changes made while the watch was being registered.
                    self.refresh();
                }
                Err(error) => self.watch_error = Some(error.to_string()),
            }
        }
        if let Some(result) = poll(&mut self.pending_view) {
            match result {
                Ok(view) => {
                    if !self
                        .view
                        .columns
                        .iter()
                        .map(|c| &c.label)
                        .eq(view.columns.iter().map(|c| &c.label))
                    {
                        self.filters.clear();
                        self.sort = 0;
                    }
                    self.filters
                        .resize_with(view.columns.len(), Default::default);
                    self.view = view;
                    self.error.clear();
                }
                Err(e) => self.error = e.to_string(),
            }
        }
        if self.pending_view.is_none() && self.dirty.swap(false, Ordering::AcqRel) {
            let plugin = self.plugin.clone();
            let root = self.root.clone();
            self.pending_view = background(ctx, move || {
                let value = plugin.call(json!({"op": "view", "root": root}))?;
                serde_json::from_value(value).map_err(io::Error::other)
            });
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui) -> Option<Event> {
        self.update_view(ui.ctx());
        if let Some(error) = &self.watch_error {
            ui.label(format!("Live reload unavailable: {error}"));
        }
        let mut event = None;
        ui.horizontal_wrapped(|ui| {
            for a in self
                .plugin
                .manifest
                .commands
                .iter()
                .filter(|a| self.view.commands.contains(&a.id))
            {
                if ui.button(&a.label).clicked() {
                    event = Some(Event::Command(a.clone()));
                }
            }
            if ui.button("Refresh").clicked() {
                self.refresh();
                ui.ctx().request_repaint();
            }
        });
        if !self.error.is_empty() {
            ui.label(&self.error);
        }
        if !self.view.message.is_empty() {
            ui.label(&self.view.message);
        }
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.query).hint_text("Search"));
            for (i, c) in self.view.columns.iter().enumerate() {
                if let Some(choices) = &c.choices {
                    let selected = &mut self.filters[i];
                    selected.retain(|v| choices.contains(v));
                    ui.label(&c.label);
                    egui::ComboBox::from_id_salt(("filter", i))
                        .selected_text(if selected.is_empty() {
                            "All".into()
                        } else {
                            selected.iter().cloned().collect::<Vec<_>>().join(", ")
                        })
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                        .show_ui(ui, |ui| {
                            if ui.selectable_label(selected.is_empty(), "All").clicked() {
                                selected.clear();
                            }
                            for v in choices {
                                let mut on = selected.contains(v);
                                if c.multi {
                                    if ui.checkbox(&mut on, v).changed() {
                                        if on {
                                            selected.insert(v.clone());
                                        } else {
                                            selected.remove(v);
                                        }
                                    }
                                } else if ui.selectable_label(on, v).clicked() {
                                    selected.clear();
                                    selected.insert(v.clone());
                                    ui.close();
                                }
                            }
                        });
                }
            }
        });
        let needle = self.query.to_lowercase();
        let mut rows: Vec<_> = self
            .view
            .rows
            .iter()
            .filter(|r| {
                r.cells.len() == self.view.columns.len()
                    && (needle.is_empty()
                        || self.view.columns.iter().zip(&r.cells).any(|(c, v)| {
                            c.search && v.iter().any(|s| s.to_lowercase().contains(&needle))
                        }))
                    && self
                        .filters
                        .iter()
                        .zip(&r.cells)
                        .all(|(sel, v)| sel.is_empty() || v.iter().any(|s| sel.contains(s)))
            })
            .collect();
        if let Some(col) = self.view.columns.get(self.sort) {
            rows.sort_by(|a, b| {
                let a = &a.cells[self.sort];
                let b = &b.cells[self.sort];
                let order = if col.numeric {
                    let n = |v: &Vec<String>| v.first().and_then(|s| s.parse::<u64>().ok());
                    n(a).cmp(&n(b))
                } else {
                    a.cmp(b)
                };
                if self.descending {
                    order.reverse()
                } else {
                    order
                }
            });
        }
        ui.label(format!(
            "{} {}",
            rows.len(),
            if rows.len() == 1 { "result" } else { "results" }
        ));
        if self.view.columns.is_empty() {
            return event;
        }
        let width = ui
            .available_width()
            .max(self.view.columns.len() as f32 * 100.);
        egui::ScrollArea::horizontal().show(ui, |ui| {
            ui.set_width(width);
            let mut table = egui_extras::TableBuilder::new(ui)
                .striped(true)
                .resizable(true);
            for c in &self.view.columns {
                table = table.column(if c.link {
                    egui_extras::Column::remainder().at_least(160.)
                } else {
                    egui_extras::Column::initial(95.).clip(true)
                });
            }
            table
                .header(24., |mut row| {
                    for (i, c) in self.view.columns.iter().enumerate() {
                        row.col(|ui| {
                            let label = if self.sort == i {
                                format!("{} {}", c.label, if self.descending { "↓" } else { "↑" })
                            } else {
                                c.label.clone()
                            };
                            if ui.button(label).clicked() {
                                self.descending = self.sort == i && !self.descending;
                                self.sort = i;
                            }
                        });
                    }
                })
                .body(|body| {
                    body.rows(22., rows.len(), |mut row| {
                        let r = rows[row.index()];
                        for (c, v) in self.view.columns.iter().zip(&r.cells) {
                            row.col(|ui| {
                                let text = v.join(", ");
                                if c.link {
                                    if ui.link(text).clicked() {
                                        event = Some(Event::Open(r.path.clone()));
                                    }
                                } else {
                                    ui.label(text).on_hover_text(&r.hint);
                                }
                            });
                        }
                    })
                });
        });
        event
    }
}

#[derive(Deserialize)]
struct Choice {
    value: Value,
    label: String,
}
#[derive(Deserialize)]
struct Control {
    key: String,
    label: String,
    kind: String,
    value: Value,
    #[serde(default)]
    choices: Vec<Choice>,
    #[serde(default)]
    lazy: bool,
}
#[derive(Deserialize, Default)]
struct Form {
    controls: Vec<Control>,
    #[serde(default)]
    replace_metadata: bool,
    #[serde(default)]
    separate_editor: bool,
}
#[derive(Default)]
pub struct Document {
    cache: Option<(PathBuf, u64, Option<PathBuf>)>,
    owner: Option<Plugin>,
    form: Form,
    search: String,
}
impl Document {
    pub fn separate_editor(&self) -> bool {
        self.form.separate_editor
    }
    pub fn replaces_metadata(&self) -> bool {
        self.form.replace_metadata
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        column: egui::Rect,
        plugins: &[Plugin],
        path: &Path,
        root: Option<&Path>,
        version: u64,
        draft: &mut String,
    ) -> io::Result<bool> {
        let key = (path.to_owned(), version, root.map(Path::to_owned));
        if self.cache.as_ref() != Some(&key) {
            self.cache = Some(key);
            self.owner = None;
            self.form = Form::default();
            for p in plugins.iter().filter(|p| p.matches(draft)) {
                let result =
                    p.call(json!({"op":"document","path":path,"root":root,"draft":draft}))?;
                if result.is_null() {
                    continue;
                }
                self.form = serde_json::from_value(result).map_err(io::Error::other)?;
                self.owner = Some(p.clone());
                break;
            }
        }
        let Some(owner) = &self.owner else {
            return Ok(false);
        };
        let change = ui
            .scope_builder(egui::UiBuilder::new().max_rect(column), |ui| {
                egui::Grid::new(("plugin-document", path))
                    .show(ui, |ui| -> io::Result<_> {
                        let mut change = None;
                        for control in &mut self.form.controls {
                            ui.label(&control.label);
                            let key = control.key.clone();
                            let choices = || {
                                let response = owner.call(json!({
                            "op": "choices", "key": key, "path": path, "root": root, "draft": draft
                        }))?;
                                serde_json::from_value(response).map_err(io::Error::other)
                            };
                            if let Some(value) =
                                control.show(ui, path, &mut self.search, choices)?
                            {
                                change = Some((key, value));
                            }
                            ui.end_row();
                        }
                        Ok(change)
                    })
                    .inner
            })
            .inner?;
        if let Some((key, value)) = change {
            let result = owner.call(json!({
                "op": "change", "path": path, "root": root, "draft": draft,
                "key": key, "value": value
            }))?;
            *draft = result["draft"]
                .as_str()
                .ok_or_else(|| io::Error::other("Missing edited draft"))?
                .to_owned();
            return Ok(true);
        }
        Ok(false)
    }
}

impl Control {
    fn show(
        &mut self,
        ui: &mut egui::Ui,
        path: &Path,
        search: &mut String,
        mut choices: impl FnMut() -> io::Result<Vec<Choice>>,
    ) -> io::Result<Option<Value>> {
        match self.kind.as_str() {
            "read" => {
                ui.label(self.value.as_str().unwrap_or_default());
                Ok(None)
            }
            "text" => {
                let mut text = self.value.as_str().unwrap_or_default().to_owned();
                let edit = egui::TextEdit::singleline(&mut text).id_salt((&self.key, path));
                Ok(ui.add(edit).changed().then_some(Value::String(text)))
            }
            "single" | "multi" | "search_multi" => self.pick(ui, path, search, &mut choices),
            _ => Ok(None),
        }
    }

    fn pick(
        &mut self,
        ui: &mut egui::Ui,
        path: &Path,
        search: &mut String,
        load: &mut impl FnMut() -> io::Result<Vec<Choice>>,
    ) -> io::Result<Option<Value>> {
        let multi = self.kind != "single";
        let searchable = self.kind == "search_multi";
        let mut selected = if multi {
            self.value.as_array().cloned().unwrap_or_default()
        } else if self.value.is_null() {
            Vec::new()
        } else {
            vec![self.value.clone()]
        };
        let label = |v: &Value| {
            v.as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| v.to_string())
        };
        let summary = selected
            .iter()
            .map(|v| {
                self.choices
                    .iter()
                    .find(|c| &c.value == v)
                    .map(|c| c.label.clone())
                    .unwrap_or_else(|| label(v))
            })
            .collect::<Vec<_>>()
            .join(", ");
        let mut change = None;
        let popup = egui::ComboBox::from_id_salt((&self.key, path))
            .selected_text(if summary.is_empty() { "None" } else { &summary })
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show_ui(ui, |ui| -> io::Result<()> {
                if self.lazy {
                    self.choices = load()?;
                    self.lazy = false;
                    search.clear();
                }
                if searchable {
                    ui.add(egui::TextEdit::singleline(search).hint_text("Search choices"));
                }
                if ui.selectable_label(selected.is_empty(), "None").clicked() {
                    change = Some(if multi { json!([]) } else { Value::Null });
                }
                for v in &selected {
                    if !self.choices.iter().any(|c| c.value == *v) {
                        self.choices.push(Choice {
                            value: v.clone(),
                            label: label(v),
                        });
                    }
                }
                let needle = search.to_lowercase();
                for option in &self.choices {
                    if searchable && !option.label.to_lowercase().contains(&needle) {
                        continue;
                    }
                    let mut checked = selected.contains(&option.value);
                    if multi {
                        if ui.checkbox(&mut checked, &option.label).changed() {
                            if checked {
                                selected.push(option.value.clone());
                            } else {
                                selected.retain(|v| v != &option.value);
                            }
                            change = Some(json!(selected));
                        }
                    } else if ui.selectable_label(checked, &option.label).clicked() {
                        change = Some(option.value.clone());
                        ui.close();
                    }
                }
                Ok(())
            });
        if let Some(result) = popup.inner {
            result?;
        }
        Ok(change)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Plugin {
        Plugin {
            program: PathBuf::from("missing-plugin-program"),
            manifest: Manifest {
                api: 1,
                id: "example".into(),
                tab: "Example".into(),
                commands: Vec::new(),
                document_prefix: Some("---".into()),
                required_root_file: None,
            },
        }
    }

    #[test]
    fn plain_markdown_can_save_with_an_unavailable_unrelated_plugin() {
        let path = Path::new("note.md");
        let result = prepare_save(&[fixture()], path, "before", "after").unwrap();
        assert_eq!(result, (path.to_owned(), "after".to_owned()));
    }

    #[test]
    fn refresh_during_a_view_load_is_kept_until_the_worker_finishes() {
        let ctx = egui::Context::default();
        let mut page = Page::new(fixture(), PathBuf::from("."));
        let (sender, receiver) = mpsc::channel();
        page.pending_view = Some(receiver);
        page.refresh();
        page.update_view(&ctx);
        assert!(page.dirty.load(Ordering::Acquire));

        sender
            .send(Ok(View {
                message: "first".into(),
                ..View::default()
            }))
            .unwrap();
        page.update_view(&ctx);
        assert_eq!(page.view.message, "first");
        assert!(page.pending_view.is_some());
        assert!(!page.dirty.load(Ordering::Acquire));
    }
}
