//! Core Rust Vault and Application state for Holocron.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use notify::RecommendedWatcher;
use notify_debouncer_mini::{new_debouncer, DebouncedEventKind, Debouncer};
use parking_lot::Mutex;
use rayon::prelude::*;
use serde_json::json;
use tauri::{AppHandle, Emitter};
use uuid::Uuid;

use holocron_core::attachment_usage::{
    AttachmentCleanupItem, AttachmentConfirmView, AttachmentOrganiseView,
};
use holocron_core::layout::{Layout, MAIN_PANE};
use holocron_core::link_rewriter;
use holocron_core::merge;
use holocron_core::paths;
use holocron_core::sync_conflicts;
use holocron_core::vault_index::VaultIndex;
use holocron_core::vault_scan::{scan_vault, TreeNode};

use crate::history::NoteHistory;
use crate::index_cache::IncrementalCache;
use crate::ipc::{
    AppState, ConflictView, DocView, EditorCall, NoteDetails, PaneInfo, PropertySummary,
    QuickCaptureView, RecentVault, SnippetView, SpellingView, TabView, ToastView, VaultView,
    Workspace, CH_EDITOR_CALL, CH_STATE, CH_TREE,
};
use crate::log;
use crate::media_index;
use crate::settings::Settings;
use crate::snippets;
use crate::store::FileStore;
use crate::updater::UpdaterState;

const MAX_RECENT_VAULTS: usize = 8;

#[derive(Debug, Clone)]
pub struct Tab {
    pub id: String,
    pub path: Option<String>,
    pub pinned: bool,
    pub back: Vec<String>,
    pub forward: Vec<String>,
}

#[derive(Debug, Clone)]
pub enum ToastAction {
    RevealFile(PathBuf),
}

#[derive(Debug, Clone)]
pub enum PendingAttachmentOp {
    EmptyUnused,
    UndoLast,
}

#[derive(Debug, Clone)]
pub struct DocConflict {
    pub disk_text: String,
    pub merged_text: Option<String>,
}

#[derive(Debug, Clone)]
pub struct OpenDoc {
    pub path: String,
    pub text: String,
    pub disk_base: String,
    pub is_dirty: bool,
    pub last_saved: Option<u64>,
    pub conflict: Option<DocConflict>,
}

pub struct Vault {
    pub root: PathBuf,
    pub tree: Vec<TreeNode>,
    pub all_notes: Vec<String>,
    pub attachments: Vec<String>,
    pub canvases: Vec<String>,
    pub bases: Vec<String>,
    pub index: VaultIndex,
    pub tabs: Vec<Tab>,
    pub active_tab_id: Option<String>,
    pub documents: HashMap<String, OpenDoc>,
    pub recent_notes: Vec<String>,
    pub bookmarks: Vec<String>,
    pub expanded_tags: Vec<String>,
    pub layout: Layout,
    pub stack_tabs: bool,
    pub workspaces: HashMap<String, Workspace>,
    pub last_workspace: Option<String>,
    pub ignored_conflicts: Vec<String>,
    pub hostname: Option<String>,
    pub selection: Option<String>,
    pub renaming: Option<String>,
    pub pending_deletion: Option<Vec<String>>,
    pub attachment_cleanup: Option<Vec<AttachmentCleanupItem>>,
    pub attachment_organise: Option<AttachmentOrganiseView>,
    pub attachment_confirm: Option<AttachmentConfirmView>,
    pub pending_attachment_op: Option<PendingAttachmentOp>,
    pub toast: Option<ToastView>,
    pub toast_action: Option<ToastAction>,
    pub next_toast_id: u64,
    pub tree_revision: u64,
    pub index_revision: u64,
    pub canvas_revision: u64,
    pub base_revision: u64,
    pub is_indexing: bool,
    pub is_indexing_media: bool,
    pub editor_ready: bool,
    pub pending_editor_doc: Option<(Option<String>, Option<String>)>,
    /// Tracks recent `old_rel -> new_rel` renames so in-flight editor `change` IPCs
    /// sent before the WebView processes `renameDocument` never resurrect the old file.
    pub recently_renamed: HashMap<String, String>,
    pub history: NoteHistory,
    pub snippets: Vec<SnippetView>,
}

impl Vault {
    pub fn new(root: PathBuf, data_dir: &Path, store: &FileStore) -> Self {
        let key_prefix = root.to_string_lossy().to_string();
        let recent_notes = store
            .get::<Vec<String>>(&format!("recentNotes:{key_prefix}"))
            .unwrap_or_default();
        let bookmarks = store
            .get::<Vec<String>>(&format!("bookmarks:{key_prefix}"))
            .unwrap_or_default();
        let expanded_tags = store
            .get::<Vec<String>>(&format!("expandedTags:{key_prefix}"))
            .unwrap_or_default();
        let layout = store
            .get::<Layout>(&format!("layout:{key_prefix}"))
            .unwrap_or_else(Layout::single_pane);
        let stack_tabs = store
            .get::<bool>(&format!("stackTabs:{key_prefix}"))
            .unwrap_or(false);
        let workspaces = store
            .get::<HashMap<String, Workspace>>(&format!("workspaces:{key_prefix}"))
            .unwrap_or_default();
        let last_workspace = store.get::<String>(&format!("lastWorkspace:{key_prefix}"));
        let ignored_conflicts = store
            .get::<Vec<String>>(&format!("ignoredConflicts:{key_prefix}"))
            .unwrap_or_default();
        let hostname = std::env::var("COMPUTERNAME")
            .or_else(|_| std::env::var("HOSTNAME"))
            .ok();
        let history = NoteHistory::new(&data_dir.join("history"), &root);
        let snippets = snippets::load_snippets(&root, store);

        Self {
            root,
            tree: Vec::new(),
            all_notes: Vec::new(),
            attachments: Vec::new(),
            canvases: Vec::new(),
            bases: Vec::new(),
            index: VaultIndex::default(),
            tabs: Vec::new(),
            active_tab_id: None,
            documents: HashMap::new(),
            recent_notes,
            bookmarks,
            expanded_tags,
            layout,
            stack_tabs,
            workspaces,
            last_workspace,
            ignored_conflicts,
            hostname,
            selection: None,
            renaming: None,
            pending_deletion: None,
            attachment_cleanup: None,
            attachment_organise: None,
            attachment_confirm: None,
            pending_attachment_op: None,
            toast: None,
            toast_action: None,
            next_toast_id: 1,
            tree_revision: 0,
            index_revision: 0,
            canvas_revision: 0,
            base_revision: 0,
            is_indexing: true,
            is_indexing_media: false,
            editor_ready: false,
            pending_editor_doc: None,
            recently_renamed: HashMap::new(),
            history,
            snippets,
        }
    }

    pub fn name(&self) -> String {
        self.root
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Vault")
            .to_string()
    }

    /// Records a file rename/move across in-memory references and the in-flight rename map.
    pub fn record_rename(&mut self, old_rel: &str, new_rel: &str) {
        if old_rel == new_rel {
            return;
        }
        // Repoint any earlier alias pointing to `old_rel` so chains resolve in one hop.
        for target in self.recently_renamed.values_mut() {
            if target == old_rel {
                *target = new_rel.to_string();
            }
        }
        self.recently_renamed.remove(new_rel);
        self.recently_renamed.insert(old_rel.to_string(), new_rel.to_string());

        for item in &mut self.recent_notes {
            if item == old_rel {
                *item = new_rel.to_string();
            }
        }
        for item in &mut self.bookmarks {
            if item == old_rel {
                *item = new_rel.to_string();
            }
        }
        if self.selection.as_deref() == Some(old_rel) {
            self.selection = Some(new_rel.to_string());
        }
        for (pane_id, pane_path, _, _) in self.layout.leaves() {
            if pane_path.as_deref() == Some(old_rel) {
                self.layout.set_pane_path(&pane_id, Some(new_rel.to_string()));
            }
        }
    }

    /// Clears a rename alias when a brand-new file is deliberately created at `rel`.
    pub fn clear_rename_alias(&mut self, rel: &str) {
        self.recently_renamed.remove(rel);
    }

    /// Resolves an incoming editor `change` document id, redirecting stale ids from
    /// in-flight IPC messages that crossed a rename/auto-title to the renamed path.
    pub fn resolve_edit_path(&self, id: &str) -> String {
        if self.documents.contains_key(id) {
            return id.to_string();
        }
        self.recently_renamed
            .get(id)
            .cloned()
            .unwrap_or_else(|| id.to_string())
    }

    pub fn display_path(&self) -> String {
        shorten_home(&self.root)
    }

    pub fn abs(&self, rel: &str) -> PathBuf {
        if rel.is_empty() {
            self.root.clone()
        } else {
            self.root.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR))
        }
    }

    pub fn active_tab(&self) -> Option<&Tab> {
        let id = self.active_tab_id.as_deref()?;
        self.tabs.iter().find(|t| t.id == id)
    }

    pub fn active_path(&self) -> Option<&str> {
        self.active_tab()?.path.as_deref()
    }

    pub fn show_toast(&mut self, message: impl Into<String>, is_warning: bool) {
        let id = self.next_toast_id;
        self.next_toast_id += 1;
        self.toast = Some(ToastView {
            id,
            message: message.into(),
            action_title: None,
            is_warning,
        });
        self.toast_action = None;
    }

    pub fn show_toast_with_action(
        &mut self,
        message: impl Into<String>,
        action_title: impl Into<String>,
        action: ToastAction,
        is_warning: bool,
    ) {
        let id = self.next_toast_id;
        self.next_toast_id += 1;
        self.toast = Some(ToastView {
            id,
            message: message.into(),
            action_title: Some(action_title.into()),
            is_warning,
        });
        self.toast_action = Some(action);
    }

    pub fn view(&self, settings: &Settings) -> VaultView {
        let tabs: Vec<TabView> = self
            .tabs
            .iter()
            .map(|tab| {
                let doc = tab.path.as_deref().and_then(|p| self.documents.get(p));
                TabView {
                    id: tab.id.clone(),
                    path: tab.path.clone(),
                    title: tab
                        .path
                        .as_deref()
                        .map(|p| paths::stem(p).to_string())
                        .unwrap_or_else(|| "New Tab".to_string()),
                    is_dirty: doc.is_some_and(|d| d.is_dirty),
                    has_warning: false,
                    pinned: tab.pinned,
                }
            })
            .collect();

        let active_tab = self.active_tab();
        let active_path = active_tab.and_then(|t| t.path.as_deref());

        let doc = active_path
            .filter(|p| paths::is_note(p))
            .and_then(|p| self.documents.get(p))
            .map(|d| {
                let abs = self.abs(&d.path);
                let (created, modified) = file_stat_ms(&abs);
                DocView {
                    path: d.path.clone(),
                    title: paths::stem(&d.path).to_string(),
                    is_dirty: d.is_dirty,
                    save_error: None,
                    has_conflict: d.conflict.is_some(),
                    is_missing: !abs.exists(),
                    last_saved: d.last_saved,
                    last_sync_event: None,
                    created,
                    modified,
                }
            });

        let conflict = active_path
            .and_then(|p| self.documents.get(p))
            .and_then(|d| {
                let c = d.conflict.as_ref()?;
                Some(ConflictView {
                    path: d.path.clone(),
                    file_name: paths::basename(&d.path).to_string(),
                    mine: d.text.clone(),
                    theirs: c.disk_text.clone(),
                    can_merge: c.merged_text.is_some(),
                })
            });

        let mut panes = HashMap::new();
        for (pid, ppath, _, _) in self.layout.leaves() {
            if pid == MAIN_PANE {
                continue;
            }
            let (title, kind, is_dirty, has_warning, revision) = match ppath.as_deref() {
                Some(p) if paths::is_canvas(p) => (
                    paths::stem(p).to_string(),
                    "canvas".to_string(),
                    false,
                    false,
                    self.canvas_revision,
                ),
                Some(p) if paths::is_base(p) => (
                    paths::stem(p).to_string(),
                    "base".to_string(),
                    false,
                    false,
                    self.base_revision,
                ),
                Some(p) if media_index::media_tab_kind(p).is_some() => (
                    paths::basename(p).to_string(),
                    "media".to_string(),
                    false,
                    false,
                    self.tree_revision,
                ),
                Some(p) => {
                    let d = self.documents.get(p);
                    (
                        paths::stem(p).to_string(),
                        "note".to_string(),
                        d.is_some_and(|doc| doc.is_dirty),
                        d.is_some_and(|doc| doc.conflict.is_some()),
                        self.index_revision,
                    )
                }
                None => ("Empty".to_string(), "empty".to_string(), false, false, 0),
            };
            panes.insert(
                pid,
                PaneInfo {
                    path: ppath,
                    title,
                    is_dirty,
                    has_warning,
                    kind,
                    revision,
                },
            );
        }

        let mut workspace_names: Vec<String> = self.workspaces.keys().cloned().collect();
        workspace_names.sort_by(|a, b| paths::natural_cmp(a, b));

        let sync_conflicts = sync_conflicts::find_sync_conflicts(&self.all_notes, self.hostname.as_deref())
            .into_iter()
            .filter(|sc| !self.ignored_conflicts.iter().any(|ig| ig == &sc.copy))
            .collect();

        let canvas = active_path.filter(|p| paths::is_canvas(p)).map(|p| {
            json!({
                "path": p,
                "title": paths::stem(p),
                "revision": self.canvas_revision,
            })
        });

        let base = active_path.filter(|p| paths::is_base(p)).map(|p| {
            json!({
                "path": p,
                "title": paths::stem(p),
                "revision": self.base_revision,
            })
        });

        let media = active_path.and_then(|p| {
            let kind = media_index::media_tab_kind(p)?;
            Some(json!({
                "path": p,
                "title": paths::basename(p),
                "kind": kind,
                "revision": self.tree_revision,
            }))
        });

        let templates_prefix = if settings.templates_folder.is_empty() {
            None
        } else {
            Some(format!("{}/", settings.templates_folder.trim_end_matches('/')))
        };
        let templates = match templates_prefix {
            Some(prefix) => self
                .all_notes
                .iter()
                .filter(|p| p.starts_with(&prefix))
                .cloned()
                .collect(),
            None => Vec::new(),
        };

        VaultView {
            root: self.root.to_string_lossy().to_string(),
            name: self.name(),
            display_path: self.display_path(),
            note_count: self.all_notes.len(),
            tree_revision: self.tree_revision,
            index_revision: self.index_revision,
            tabs,
            active_tab_id: self.active_tab_id.clone(),
            can_go_back: active_tab.is_some_and(|t| !t.back.is_empty()),
            can_go_forward: active_tab.is_some_and(|t| !t.forward.is_empty()),
            selection: self.selection.clone(),
            renaming: self.renaming.clone(),
            pending_deletion: self.pending_deletion.clone(),
            pending_deletion_attachments: Vec::new(),
            attachment_cleanup: self.attachment_cleanup.clone(),
            attachment_organise: self.attachment_organise.clone(),
            attachment_confirm: self.attachment_confirm.clone(),
            recent_notes: self.recent_notes.clone(),
            bookmarks: self.bookmarks.clone(),
            layout: self.layout.clone(),
            panes,
            stack_tabs: self.stack_tabs,
            workspaces: workspace_names,
            last_workspace: self.last_workspace.clone(),
            sync_conflicts,
            toast: self.toast.clone(),
            doc,
            canvas,
            base,
            media,
            conflict,
            templates,
            is_indexing: self.is_indexing,
            is_indexing_media: self.is_indexing_media,
            media_indexed_count: self.index.attachment_texts.len(),
            properties: self.property_summary(),
        }
    }

    fn property_summary(&self) -> Vec<PropertySummary> {
        let mut by_key: HashMap<String, (usize, HashMap<String, usize>)> = HashMap::new();
        for info in self.index.notes.values() {
            for prop in &info.properties {
                let entry = by_key.entry(prop.key.clone()).or_insert_with(|| (0, HashMap::new()));
                entry.0 += 1;
                for val in &prop.values {
                    *entry.1.entry(val.clone()).or_insert(0) += 1;
                }
            }
        }
        let mut out: Vec<PropertySummary> = by_key
            .into_iter()
            .map(|(key, (count, vals))| {
                let mut v: Vec<(String, usize)> = vals.into_iter().collect();
                v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| paths::natural_cmp(&a.0, &b.0)));
                v.truncate(50);
                PropertySummary {
                    key,
                    count,
                    prop_type: "text".into(),
                    values: v,
                }
            })
            .collect();
        out.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| paths::natural_cmp(&a.key, &b.key)));
        out
    }

    pub fn note_details(&self, path: &str) -> NoteDetails {
        let info = self.index.notes.get(path);
        let mentions: Vec<serde_json::Value> = self
            .index
            .mentions(path)
            .into_iter()
            .filter_map(|m| serde_json::to_value(m).ok())
            .collect();
        NoteDetails {
            headings: info.map(|i| i.headings.clone()).unwrap_or_default(),
            backlinks: self.index.backlinks(path),
            mentions,
            outgoing: self.index.outgoing_links(path),
            attachments: Vec::new(),
            tags: info.map(|i| i.tags.clone()).unwrap_or_default(),
            aliases: info.map(|i| i.aliases.clone()).unwrap_or_default(),
            properties: info.map(|i| i.properties.clone()).unwrap_or_default(),
        }
    }

    pub fn completion_data(&self) -> serde_json::Value {
        let notes: Vec<serde_json::Value> = self
            .all_notes
            .iter()
            .map(|p| {
                let info = self.index.notes.get(p);
                let headings: Vec<String> = info
                    .map(|i| i.headings.iter().map(|h| h.text.clone()).collect())
                    .unwrap_or_default();
                let aliases: Vec<String> = info.map(|i| i.aliases.clone()).unwrap_or_default();
                json!({
                    "path": p,
                    "title": paths::stem(p),
                    "aliases": aliases,
                    "headings": headings,
                })
            })
            .collect();
        let tags: Vec<String> = self.index.tag_counts().into_iter().map(|t| t.tag).collect();
        json!({
            "notes": notes,
            "tags": tags,
            "attachments": self.attachments,
        })
    }

    /// Rewrites wikilinks across the vault when `old_path` moves/renames to `new_path`.
    pub fn rewrite_vault_links(&mut self, old_path: &str, new_path: &str, keep_history: bool) -> usize {
        let mut updated_count = 0usize;
        let paths_to_check: Vec<String> = self.all_notes.clone();
        for note_path in paths_to_check {
            if note_path == new_path {
                continue;
            }
            let current_text = self
                .documents
                .get(&note_path)
                .map(|d| d.text.clone())
                .or_else(|| self.index.texts.get(&note_path).cloned())
                .or_else(|| fs::read_to_string(self.abs(&note_path)).ok());
            let Some(text) = current_text else { continue };
            if let Some(rewritten) = link_rewriter::rewrite_links_in_text(&text, old_path, new_path) {
                let abs = self.abs(&note_path);
                if write_atomic(&abs, &rewritten).is_ok() {
                    if keep_history {
                        self.history.record(&note_path, &rewritten);
                    }
                    if let Some(doc) = self.documents.get_mut(&note_path) {
                        doc.text = rewritten.clone();
                        doc.disk_base = rewritten.clone();
                        doc.is_dirty = false;
                        doc.last_saved = Some(now_ms());
                    }
                    let all = self.all_notes.clone();
                    self.index.update_note(&note_path, rewritten, &all);
                    updated_count += 1;
                }
            }
        }
        if updated_count > 0 {
            self.index_revision += 1;
        }
        updated_count
    }
}

pub struct AppRuntime {
    pub data_dir: PathBuf,
    pub store: FileStore,
    pub settings: Settings,
    pub recent_vaults: Vec<String>,
    pub vault: Option<Vault>,
    pub error_message: Option<String>,
    pub watcher: Option<Debouncer<RecommendedWatcher>>,
    pub quick_capture_status: QuickCaptureView,
    pub spelling: SpellingView,
    pub updater: UpdaterState,
    pub os_is_dark: bool,
    pub always_on_top: bool,
    pub launched_at: Instant,
}

pub type SharedApp = Arc<Mutex<AppRuntime>>;

impl AppRuntime {
    pub fn new(launched_at: Instant) -> Self {
        let data_dir = std::env::var("HOLOCRON_USER_DATA")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                dirs::config_dir()
                    .unwrap_or_else(|| PathBuf::from("."))
                    .join("Holocron")
            });
        let store = FileStore::open(data_dir.join("holocron.json"));
        let settings = store.get::<Settings>("settings").unwrap_or_default();
        let recent_vaults: Vec<String> = store
            .get::<Vec<String>>("recentVaultPaths")
            .unwrap_or_default()
            .into_iter()
            .filter(|p| Path::new(p).is_dir())
            .collect();

        Self {
            data_dir,
            store,
            settings,
            recent_vaults,
            vault: None,
            error_message: None,
            watcher: None,
            quick_capture_status: QuickCaptureView {
                registered: false,
                error: None,
            },
            spelling: SpellingView {
                available: Vec::new(),
                active: Vec::new(),
            },
            updater: UpdaterState::new(),
            os_is_dark: true,
            always_on_top: false,
            launched_at,
        }
    }

    pub fn cache_dir(&self) -> PathBuf {
        self.data_dir.join("index-cache-rust")
    }

    pub fn is_dark(&self) -> bool {
        match self.settings.appearance.as_str() {
            "light" => false,
            "dark" => true,
            _ => self.os_is_dark,
        }
    }

    pub fn state_snapshot(&self) -> AppState {
        let snippets = self
            .vault
            .as_ref()
            .map(|v| v.snippets.clone())
            .unwrap_or_default();

        AppState {
            vault: self.vault.as_ref().map(|v| v.view(&self.settings)),
            recent_vaults: self
                .recent_vaults
                .iter()
                .map(|p| {
                    let pb = PathBuf::from(p);
                    RecentVault {
                        path: p.clone(),
                        name: pb
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or(p)
                            .to_string(),
                        display_path: shorten_home(&pb),
                    }
                })
                .collect(),
            settings: self.settings.clone(),
            error_message: self.error_message.clone(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            is_dark: self.is_dark(),
            always_on_top: self.always_on_top,
            update: self.updater.view.clone(),
            quick_capture: self.quick_capture_status.clone(),
            spelling: self.spelling.clone(),
            snippets,
        }
    }

    pub fn remember_vault(&mut self, root: &str) {
        let lower = root.to_ascii_lowercase();
        self.recent_vaults.retain(|r| r.to_ascii_lowercase() != lower);
        self.recent_vaults.insert(0, root.to_string());
        self.recent_vaults.truncate(MAX_RECENT_VAULTS);
        self.store.set("recentVaultPaths", &self.recent_vaults);
    }

    pub fn save_all(&mut self) {
        let keep_history = self.settings.keep_history;
        let Some(vault) = self.vault.as_mut() else { return };
        for doc in vault.documents.values_mut() {
            if doc.is_dirty {
                let abs = vault.root.join(doc.path.replace('/', std::path::MAIN_SEPARATOR_STR));
                if write_atomic(&abs, &doc.text).is_ok() {
                    if keep_history {
                        vault.history.record(&doc.path, &doc.text);
                    }
                    doc.disk_base = doc.text.clone();
                    doc.is_dirty = false;
                    doc.last_saved = Some(now_ms());
                }
            }
        }
    }
}

pub fn push_state(app: &AppHandle, shared: &SharedApp) {
    let snapshot = shared.lock().state_snapshot();
    let _ = app.emit(CH_STATE, snapshot);
}

pub fn push_tree(app: &AppHandle, shared: &SharedApp) {
    let tree = shared
        .lock()
        .vault
        .as_ref()
        .map(|v| v.tree.clone())
        .unwrap_or_default();
    let _ = app.emit(CH_TREE, tree);
}

pub fn emit_editor_call(app: &AppHandle, method: &str, args: Vec<serde_json::Value>) {
    emit_editor_call_pane(app, None, method, args);
}

pub fn emit_editor_call_pane(
    app: &AppHandle,
    pane: Option<String>,
    method: &str,
    args: Vec<serde_json::Value>,
) {
    let _ = app.emit(
        CH_EDITOR_CALL,
        EditorCall {
            method: method.to_string(),
            args,
            pane,
        },
    );
}

/// Opens a vault without blocking the UI thread: scans in parallel, reuses the
/// binary index cache for unchanged files, and parses only fresh notes via rayon.
pub fn open_vault_async(app: AppHandle, shared: SharedApp, root_str: String) {
    let root = PathBuf::from(&root_str);
    if !root.is_dir() {
        shared.lock().error_message = Some(format!("The folder “{root_str}” no longer exists."));
        push_state(&app, &shared);
        return;
    }

    let with_times;
    let saved_note: Option<String>;
    let cache_dir: PathBuf;
    {
        let mut rt = shared.lock();
        rt.save_all();
        rt.watcher = None;
        rt.error_message = None;
        rt.remember_vault(&root_str);
        with_times = matches!(rt.settings.file_sort.as_str(), "modified" | "created");
        saved_note = rt.store.get::<String>(&format!("activeNote:{root_str}"));
        cache_dir = rt.cache_dir();
        let data_dir = rt.data_dir.clone();
        rt.vault = Some(Vault::new(root.clone(), &data_dir, &rt.store));
    }

    push_state(&app, &shared);
    start_watcher(&app, &shared, root.clone());

    let app_bg = app.clone();
    let shared_bg = shared.clone();
    std::thread::spawn(move || {
        let t0 = Instant::now();
        let scan = scan_vault(&root, with_times);
        let scan_ms = t0.elapsed().as_millis();

        let note_paths = scan.notes.clone();
        let attachment_paths = scan.attachments.clone();
        let note_to_open = saved_note
            .filter(|p| note_paths.iter().any(|n| n == p))
            .or_else(|| note_paths.first().cloned());

        {
            let mut rt = shared_bg.lock();
            if let Some(vault) = rt.vault.as_mut() {
                if vault.root != root {
                    return;
                }
                vault.tree = scan.tree;
                vault.all_notes = scan.notes;
                vault.attachments = scan.attachments;
                vault.canvases = scan.canvases;
                vault.bases = scan.bases;
                vault.tree_revision += 1;
            }
        }

        push_tree(&app_bg, &shared_bg);
        push_state(&app_bg, &shared_bg);

        if let Some(note_path) = note_to_open {
            open_note(&app_bg, &shared_bg, &note_path, false);
        }

        // Load incremental redb cache so unchanged notes skip both disk reads and parsing!
        let t1 = Instant::now();
        let cache = IncrementalCache::open(&cache_dir, &root);

        enum Loaded {
            Hit(String, String, holocron_core::note_parser::NoteInfo),
            Miss(String, String),
        }

        let loaded: Vec<Loaded> = note_paths
            .par_iter()
            .filter_map(|rel| {
                let full = root.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
                if let Some((text, info)) = cache.get_note_if_current(rel, &full) {
                    Some(Loaded::Hit(rel.clone(), text, info))
                } else {
                    fs::read_to_string(&full).ok().map(|text| Loaded::Miss(rel.clone(), text))
                }
            })
            .collect();

        let mut cached = Vec::new();
        let mut fresh = Vec::new();
        for item in loaded {
            match item {
                Loaded::Hit(p, t, i) => cached.push((p, t, i)),
                Loaded::Miss(p, t) => fresh.push((p, t)),
            }
        }
        let hit_count = cached.len();
        let miss_count = fresh.len();
        let fresh_paths: Vec<String> = fresh.iter().map(|(p, _)| p.clone()).collect();

        let (completion_payload, newly_parsed) = {
            let mut rt = shared_bg.lock();
            let launched_at = rt.launched_at;
            if let Some(vault) = rt.vault.as_mut() {
                if vault.root != root {
                    return;
                }
                let all_paths = vault.all_notes.clone();
                vault.index.rebuild_from_cached(&all_paths, cached, fresh);
                vault.index_revision += 1;
                vault.is_indexing = false;
                let total_ms = launched_at.elapsed().as_millis();
                log::info(&format!(
                    "vault scanned in {scan_ms}ms, indexed {} notes ({hit_count} cached, {miss_count} parsed) in {}ms (total since launch: {total_ms}ms)",
                    vault.all_notes.len(),
                    t1.elapsed().as_millis()
                ));
                let data = vault.completion_data();
                let updated: Vec<(String, String, holocron_core::note_parser::NoteInfo)> = fresh_paths
                    .iter()
                    .filter_map(|p| {
                        let t = vault.index.texts.get(p)?.clone();
                        let i = vault.index.notes.get(p)?.clone();
                        Some((p.clone(), t, i))
                    })
                    .collect();
                (Some(data), updated)
            } else {
                (None, Vec::new())
            }
        };

        if let Some(data) = completion_payload {
            emit_editor_call(&app_bg, "setVaultData", vec![data]);
        }
        push_state(&app_bg, &shared_bg);

        let present_set: std::collections::HashSet<String> = note_paths.into_iter().collect();
        if !newly_parsed.is_empty() {
            cache.update_notes_batch(&root, &newly_parsed, &present_set);
        }

        // Background 100% local PDF + Windows OCR indexing for vault attachments (zero startup impact!).
        if !attachment_paths.is_empty() {
            run_media_index_job(&app_bg, &shared_bg, &root, &cache_dir, attachment_paths, false);
        }
    });
}

/// Runs 100% local PDF + Windows OCR indexing for vault attachments on a background thread.
pub fn spawn_media_reindex(app: AppHandle, shared: SharedApp, force: bool) {
    let info = {
        let rt = shared.lock();
        rt.vault
            .as_ref()
            .map(|v| (v.root.clone(), rt.cache_dir(), v.attachments.clone()))
    };
    let Some((root, cache_dir, attachments)) = info else { return };
    std::thread::spawn(move || {
        run_media_index_job(&app, &shared, &root, &cache_dir, attachments, force);
    });
}

fn run_media_index_job(
    app_bg: &AppHandle,
    shared_bg: &SharedApp,
    root: &Path,
    cache_dir: &Path,
    attachment_paths: Vec<String>,
    force: bool,
) {
    {
        let mut rt = shared_bg.lock();
        if let Some(v) = rt.vault.as_mut() {
            if v.root == root {
                v.is_indexing_media = true;
            }
        }
    }
    push_state(app_bg, shared_bg);

    let cache = IncrementalCache::open(cache_dir, root);
    let t_media = Instant::now();
    let mut extracted_all: HashMap<String, String> = HashMap::new();
    let mut newly_extracted: Vec<(String, String)> = Vec::new();
    let mut media_hits = 0usize;

    for rel in &attachment_paths {
        if !media_index::is_indexable_pdf(rel) && !media_index::is_ocr_image(rel) {
            continue;
        }
        let full = root.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
        if !force {
            if let Some(cached_text) = cache.get_media_if_current(rel, &full) {
                media_hits += 1;
                if !cached_text.is_empty() {
                    extracted_all.insert(rel.clone(), cached_text);
                }
                continue;
            }
        }
        let text = media_index::extract_attachment_text(rel, &full).unwrap_or_default();
        newly_extracted.push((rel.clone(), text.clone()));
        if !text.is_empty() {
            extracted_all.insert(rel.clone(), text);
        }
    }

    if !newly_extracted.is_empty() {
        let present_att: std::collections::HashSet<String> =
            attachment_paths.into_iter().collect();
        cache.update_media_batch(root, &newly_extracted, &present_att);
    }

    let media_count = extracted_all.len();
    {
        let mut rt = shared_bg.lock();
        if let Some(vault) = rt.vault.as_mut() {
            if vault.root == root {
                vault.is_indexing_media = false;
                if media_count > 0 || force {
                    vault.index.set_attachment_texts(extracted_all);
                    vault.index_revision += 1;
                }
                if force {
                    vault.show_toast(
                        format!(
                            "Indexed {media_count} PDF{}/image{} locally in {}ms",
                            if media_count == 1 { "" } else { "s" },
                            if media_count == 1 { "" } else { "s" },
                            t_media.elapsed().as_millis()
                        ),
                        false,
                    );
                }
                if media_count > 0 {
                    log::info(&format!(
                        "indexed {media_count} PDFs/images ({media_hits} cached, {} newly extracted) in {}ms",
                        newly_extracted.len(),
                        t_media.elapsed().as_millis()
                    ));
                }
            }
        }
    }
    push_state(app_bg, shared_bg);
}

fn start_watcher(app: &AppHandle, shared: &SharedApp, root: PathBuf) {
    let app_w = app.clone();
    let shared_w = shared.clone();
    let root_w = root.clone();

    let debouncer = new_debouncer(
        Duration::from_millis(250),
        move |res: Result<Vec<notify_debouncer_mini::DebouncedEvent>, _>| {
            let Ok(events) = res else { return };
            let relevant = events.iter().any(|ev| {
                ev.kind == DebouncedEventKind::Any
                    && !ev
                        .path
                        .strip_prefix(&root_w)
                        .map(|p| p.to_string_lossy().starts_with('.'))
                        .unwrap_or(true)
            });
            if !relevant {
                return;
            }
            let (with_times, auto_merge, keep_history) = {
                let rt = shared_w.lock();
                (
                    matches!(rt.settings.file_sort.as_str(), "modified" | "created"),
                    rt.settings.auto_merge_external_changes,
                    rt.settings.keep_history,
                )
            };
            let scan = scan_vault(&root_w, with_times);
            let mut external_edits: Vec<(String, String, String)> = Vec::new();
            {
                let mut rt = shared_w.lock();
                if let Some(vault) = rt.vault.as_mut() {
                    if vault.root != root_w {
                        return;
                    }
                    vault.tree = scan.tree;
                    vault.all_notes = scan.notes;
                    vault.attachments = scan.attachments;
                    vault.canvases = scan.canvases;
                    vault.bases = scan.bases;
                    vault.tree_revision += 1;
                    vault.canvas_revision += 1;
                    vault.base_revision += 1;

                    // Detect external changes on open documents and auto-reload / 3-way merge / conflict.
                    let open_paths: Vec<String> = vault.documents.keys().cloned().collect();
                    let all_paths = vault.all_notes.clone();
                    for rel in open_paths {
                        let abs = vault.abs(&rel);
                        let Ok(disk_text) = fs::read_to_string(&abs) else { continue };
                        let mut index_update: Option<String> = None;
                        if let Some(doc) = vault.documents.get_mut(&rel) {
                            if disk_text == doc.disk_base || disk_text == doc.text {
                                continue;
                            }
                            if !doc.is_dirty {
                                let old = doc.text.clone();
                                doc.text = disk_text.clone();
                                doc.disk_base = disk_text.clone();
                                doc.conflict = None;
                                external_edits.push((rel.clone(), old, disk_text.clone()));
                                index_update = Some(disk_text);
                            } else {
                                let merged = merge::three_way_merge(&doc.disk_base, &doc.text, &disk_text);
                                if auto_merge {
                                    if let Some(merged_text) = merged {
                                        let old = doc.text.clone();
                                        let _ = write_atomic(&abs, &merged_text);
                                        if keep_history {
                                            vault.history.record(&rel, &merged_text);
                                        }
                                        doc.text = merged_text.clone();
                                        doc.disk_base = merged_text.clone();
                                        doc.is_dirty = false;
                                        doc.conflict = None;
                                        external_edits.push((rel.clone(), old, merged_text.clone()));
                                        index_update = Some(merged_text);
                                    } else {
                                        doc.conflict = Some(DocConflict {
                                            disk_text,
                                            merged_text: None,
                                        });
                                    }
                                } else {
                                    doc.conflict = Some(DocConflict {
                                        disk_text,
                                        merged_text: merged,
                                    });
                                }
                            }
                        }
                        if let Some(updated) = index_update {
                            vault.index.update_note(&rel, updated, &all_paths);
                            vault.index_revision += 1;
                        }
                    }
                }
            }
            for (path, _old_text, new_text) in external_edits {
                let is_active = shared_w
                    .lock()
                    .vault
                    .as_ref()
                    .is_some_and(|v| v.active_path() == Some(path.as_str()));
                if is_active {
                    emit_editor_call(&app_w, "applyExternalEdits", vec![json!([]), json!(new_text), json!(path)]);
                }
            }
            push_tree(&app_w, &shared_w);
            push_state(&app_w, &shared_w);
        },
    );

    if let Ok(mut deb) = debouncer {
        let _ = deb.watcher().watch(&root, notify::RecursiveMode::Recursive);
        shared.lock().watcher = Some(deb);
    }
}

pub fn open_note(app: &AppHandle, shared: &SharedApp, rel_path: &str, new_tab: bool) {
    let is_note = paths::is_note(rel_path);
    let to_show = {
        let mut rt = shared.lock();
        let Some(vault) = rt.vault.as_mut() else { return };

        let text = if is_note {
            let abs = vault.abs(rel_path);
            if let Some(doc) = vault.documents.get(rel_path) {
                Some(doc.text.clone())
            } else {
                let Ok(disk) = fs::read_to_string(&abs) else { return };
                vault.documents.insert(
                    rel_path.to_string(),
                    OpenDoc {
                        path: rel_path.to_string(),
                        text: disk.clone(),
                        disk_base: disk.clone(),
                        is_dirty: false,
                        last_saved: file_stat_ms(&abs).1,
                        conflict: None,
                    },
                );
                Some(disk)
            }
        } else {
            None
        };

        if !new_tab {
            if let Some(existing) = vault.tabs.iter().find(|t| t.path.as_deref() == Some(rel_path)) {
                vault.active_tab_id = Some(existing.id.clone());
            } else if let Some(active_id) = vault.active_tab_id.clone() {
                if let Some(tab) = vault.tabs.iter_mut().find(|t| t.id == active_id && !t.pinned) {
                    if let Some(prev) = tab.path.take() {
                        if prev != rel_path {
                            tab.back.push(prev);
                            tab.forward.clear();
                        }
                    }
                    tab.path = Some(rel_path.to_string());
                } else {
                    let id = Uuid::new_v4().to_string();
                    vault.tabs.push(Tab {
                        id: id.clone(),
                        path: Some(rel_path.to_string()),
                        pinned: false,
                        back: Vec::new(),
                        forward: Vec::new(),
                    });
                    vault.active_tab_id = Some(id);
                }
            } else {
                let id = Uuid::new_v4().to_string();
                vault.tabs.push(Tab {
                    id: id.clone(),
                    path: Some(rel_path.to_string()),
                    pinned: false,
                    back: Vec::new(),
                    forward: Vec::new(),
                });
                vault.active_tab_id = Some(id);
            }
        } else {
            let id = Uuid::new_v4().to_string();
            vault.tabs.push(Tab {
                id: id.clone(),
                path: Some(rel_path.to_string()),
                pinned: false,
                back: Vec::new(),
                forward: Vec::new(),
            });
            vault.active_tab_id = Some(id);
        }

        vault.selection = Some(rel_path.to_string());
        if is_note {
            vault.recent_notes.retain(|p| p != rel_path);
            vault.recent_notes.insert(0, rel_path.to_string());
            vault.recent_notes.truncate(50);
        }

        let root_str = vault.root.to_string_lossy().to_string();
        let recents = vault.recent_notes.clone();
        let ready = vault.editor_ready;
        if let Some(t) = text {
            if !ready {
                vault.pending_editor_doc = Some((Some(rel_path.to_string()), Some(t.clone())));
            }
            rt.store.set(format!("activeNote:{root_str}"), &rel_path.to_string());
            rt.store.set(format!("recentNotes:{root_str}"), &recents);
            if ready {
                Some((rel_path.to_string(), t))
            } else {
                None
            }
        } else {
            None
        }
    };

    if let Some((path, text)) = to_show {
        emit_editor_call(app, "setDocument", vec![json!(text), json!(path)]);
    }
    push_state(app, shared);
}

pub fn write_atomic(path: &Path, content: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("note");
    let tmp = path.with_file_name(format!(".{file_name}.{}.tmp", Uuid::new_v4()));
    fs::write(&tmp, content)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn file_stat_ms(path: &Path) -> (Option<u64>, Option<u64>) {
    let Ok(meta) = fs::metadata(path) else {
        return (None, None);
    };
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64);
    let created = meta
        .created()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .or(modified);
    (created, modified)
}

fn shorten_home(path: &Path) -> String {
    let full = path.to_string_lossy().to_string();
    if let Some(home) = dirs::home_dir() {
        let home_str = home.to_string_lossy().to_string();
        if full.to_ascii_lowercase().starts_with(&home_str.to_ascii_lowercase()) {
            return format!("~{}", &full[home_str.len()..]);
        }
    }
    full
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rename_redirects_inflight_edits_and_clears_on_new_note() {
        let tmp = std::env::temp_dir().join(format!("holocron-test-{}", Uuid::new_v4()));
        let store = FileStore::open(tmp.join("holocron.json"));
        let mut vault = Vault::new(tmp.clone(), &tmp, &store);

        vault.record_rename("Untitled.md", "My Note.md");
        // In-flight edit referencing the pre-rename id resolves to the renamed file.
        assert_eq!(vault.resolve_edit_path("Untitled.md"), "My Note.md");

        // Chained rename also resolves in one hop.
        vault.record_rename("My Note.md", "Folder/My Note.md");
        assert_eq!(vault.resolve_edit_path("Untitled.md"), "Folder/My Note.md");
        assert_eq!(vault.resolve_edit_path("My Note.md"), "Folder/My Note.md");

        // Creating a fresh Untitled.md clears the old alias.
        vault.clear_rename_alias("Untitled.md");
        assert_eq!(vault.resolve_edit_path("Untitled.md"), "Untitled.md");
    }
}
