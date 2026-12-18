//! IPC payload types matching `src/shared/ipc.ts` (camelCase JSON).

use std::collections::HashMap;
use serde::{Deserialize, Serialize};
use holocron_core::attachment_usage::{
    AttachmentCleanupItem, AttachmentConfirmView, AttachmentOrganiseView,
};
use holocron_core::layout::Layout;
use holocron_core::note_parser::{Heading, Property};
use holocron_core::sync_conflicts::SyncConflict;
use holocron_core::vault_index::{Backlink, OutgoingLink};

pub const CH_STATE: &str = "holocron:state";
pub const CH_TREE: &str = "holocron:tree";
pub const CH_EDITOR_CALL: &str = "holocron:editor-call";
#[allow(dead_code)]
pub const CH_UI: &str = "holocron:ui";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentVault {
    pub path: String,
    pub name: String,
    pub display_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateView {
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release_notes: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub percent: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_checked: Option<u64>,
    pub current_version: String,
    pub show_prompt: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickCaptureView {
    pub registered: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpellingView {
    pub available: Vec<String>,
    pub active: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnippetView {
    pub name: String,
    pub enabled: bool,
    pub css: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabView {
    pub id: String,
    pub path: Option<String>,
    pub title: String,
    pub is_dirty: bool,
    pub has_warning: bool,
    pub pinned: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocView {
    pub path: String,
    pub title: String,
    pub is_dirty: bool,
    pub save_error: Option<String>,
    pub has_conflict: bool,
    pub is_missing: bool,
    pub last_saved: Option<u64>,
    pub last_sync_event: Option<serde_json::Value>,
    pub created: Option<u64>,
    pub modified: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToastView {
    pub id: u64,
    pub message: String,
    pub action_title: Option<String>,
    pub is_warning: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaneInfo {
    pub path: Option<String>,
    pub title: String,
    pub is_dirty: bool,
    pub has_warning: bool,
    pub kind: String,
    pub revision: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictView {
    pub path: String,
    pub file_name: String,
    pub mine: String,
    pub theirs: String,
    pub can_merge: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    pub layout: Layout,
    pub tabs: Vec<String>,
    pub pinned: usize,
    pub active: usize,
    pub ui: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PropertySummary {
    pub key: String,
    pub count: usize,
    #[serde(rename = "type")]
    pub prop_type: String,
    pub values: Vec<(String, usize)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultView {
    pub root: String,
    pub name: String,
    pub display_path: String,
    pub note_count: usize,
    pub tree_revision: u64,
    pub index_revision: u64,
    pub tabs: Vec<TabView>,
    pub active_tab_id: Option<String>,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub selection: Option<String>,
    pub renaming: Option<String>,
    pub pending_deletion: Option<Vec<String>>,
    pub pending_deletion_attachments: Vec<String>,
    pub attachment_cleanup: Option<Vec<AttachmentCleanupItem>>,
    pub attachment_organise: Option<AttachmentOrganiseView>,
    pub attachment_confirm: Option<AttachmentConfirmView>,
    pub recent_notes: Vec<String>,
    pub bookmarks: Vec<String>,
    pub layout: Layout,
    pub panes: HashMap<String, PaneInfo>,
    pub stack_tabs: bool,
    pub workspaces: Vec<String>,
    pub last_workspace: Option<String>,
    pub sync_conflicts: Vec<SyncConflict>,
    pub toast: Option<ToastView>,
    pub doc: Option<DocView>,
    pub canvas: Option<serde_json::Value>,
    pub base: Option<serde_json::Value>,
    pub media: Option<serde_json::Value>,
    pub conflict: Option<ConflictView>,
    pub templates: Vec<String>,
    pub is_indexing: bool,
    pub is_indexing_media: bool,
    pub media_indexed_count: usize,
    pub properties: Vec<PropertySummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppState {
    pub vault: Option<VaultView>,
    pub recent_vaults: Vec<RecentVault>,
    pub settings: crate::settings::Settings,
    pub error_message: Option<String>,
    pub version: String,
    pub is_dark: bool,
    pub always_on_top: bool,
    pub update: UpdateView,
    pub quick_capture: QuickCaptureView,
    pub spelling: SpellingView,
    pub snippets: Vec<SnippetView>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteDetails {
    pub headings: Vec<Heading>,
    pub backlinks: Vec<Backlink>,
    pub mentions: Vec<serde_json::Value>,
    pub outgoing: Vec<OutgoingLink>,
    pub attachments: Vec<serde_json::Value>,
    pub tags: Vec<String>,
    pub aliases: Vec<String>,
    pub properties: Vec<Property>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorCall {
    pub method: String,
    pub args: Vec<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pane: Option<String>,
}
