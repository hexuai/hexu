use super::{ActiveView, AppState};
use crate::client::UiCommand;
use crate::tabs_layout::PaneContent;
use crate::toast::Toast;
use std::collections::{HashMap, HashSet};

/// UI state for the embedded Paseo Browser tab and MCP browser host.
#[derive(Default)]
pub struct BrowserUiState {
    pub handle: Option<crate::browser::BrowserHandle>,
    pub event_rx: Option<crossbeam_channel::Receiver<crate::browser::BrowserEvent>>,
    pub tabs: Vec<crate::browser::BrowserTabSummary>,
    /// Tabs that the user closed, while the engine still reports them.
    pub closing: HashSet<String>,
    pub selected_tab_id: Option<String>,
    pub url_draft: String,
    pub url_synced_for: Option<(String, String)>,
    /// Per-split-pane URL bar draft and `(browser_id, url)` sync key.
    pub pane_url_drafts: HashMap<u64, (String, Option<(String, String)>)>,
    pub binary_path: Option<String>,
    pub engine_running: bool,
    pub error: Option<String>,
    pub registered_host_label: Option<String>,
    pub textures: HashMap<String, egui::TextureHandle>,
    pub last_viewport_sizes: HashMap<(Option<u64>, String), (u32, u32, f32)>,
    pub screencast_targets: Vec<String>,
    pub focus_url_bar: bool,
    pub focus_url_bar_pane: Option<u64>,
    /// Split pane waiting for a newly opened browser tab to be assigned to it.
    pub pending_split_pane: Option<u64>,
    /// The answer typed for the `prompt` of a page, with the ID of its tab.
    pub prompt_draft: Option<(String, String)>,
}

impl AppState {
    pub fn attach_browser(
        &mut self,
        handle: Option<crate::browser::BrowserHandle>,
        event_rx: Option<crossbeam_channel::Receiver<crate::browser::BrowserEvent>>,
    ) {
        self.browser.handle = handle;
        self.browser.event_rx = event_rx;
    }

    pub fn shutdown_browser(&mut self) {
        if let Some(ref handle) = self.browser.handle {
            handle.send(crate::browser::BrowserCommand::Shutdown);
        }
    }

    pub fn open_browser_view(&mut self) {
        self.focus_mode = false;
        self.active_view = ActiveView::Browser;
        if let Some(handle) = &self.browser.handle {
            handle.send(crate::browser::BrowserCommand::EnsureStarted);
        }
    }

    /// Opens a URL in an embedded browser workspace tab.
    pub fn open_in_paseo_browser(&mut self, raw_url: String) {
        let Some(url) = crate::browser::normalize_browser_url(&raw_url) else {
            self.show_toast(Toast::warning("This address cannot be opened").detail(raw_url));
            return;
        };
        let ws_id = self
            .selected_workspace_id
            .clone()
            .unwrap_or_else(|| "default".to_owned());
        if self.browser.handle.is_some() {
            self.open_browser_view();
        }
        if let Some(ref handle) = self.browser.handle {
            handle.send(crate::browser::BrowserCommand::OpenTab {
                workspace_id: ws_id,
                url,
                activate: true,
            });
        } else {
            if let Err(err) = crate::browser::open_external_url(&url) {
                self.show_toast(Toast::failed("Could not open the browser").detail(err));
            }
        }
    }

    /// Keeps Chromium screencasting active only while the embedded Browser tab is visible.
    pub fn sync_browser_screencast(&mut self, visible: bool) {
        let desired = if visible {
            self.browser.selected_tab_id.clone().into_iter().collect()
        } else {
            Vec::new()
        };
        self.sync_browser_screencasts(desired);
    }

    /// Keeps Chromium screencasting active for every visible browser tab (single view or split panes).
    pub fn sync_browser_screencasts(&mut self, mut desired: Vec<String>) {
        desired.sort();
        desired.dedup();
        if self.browser.screencast_targets != desired {
            self.browser.screencast_targets = desired.clone();
            if let Some(ref handle) = self.browser.handle {
                handle.send(crate::browser::BrowserCommand::SetScreencasts {
                    browser_ids: desired,
                });
            }
        }
    }

    /// Drains browser engine updates (tab metadata, decoded frames, status) and opens the URLs that
    /// other widgets asked for in the embedded browser.
    pub fn poll_browser_events(&mut self, ctx: &egui::Context) {
        if let Some(url) = crate::browser::take_pending_open_in_paseo_browser(ctx) {
            self.open_in_paseo_browser(url);
        }
        if self.last_reported_browser_workspace != self.selected_workspace_id {
            self.last_reported_browser_workspace = self.selected_workspace_id.clone();
            self.send_cmd(UiCommand::SetActiveWorkspace(
                self.selected_workspace_id.clone(),
            ));
        }
        let mut events = Vec::new();
        if let Some(ref rx) = self.browser.event_rx {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }
        if !events.is_empty() {
            self.changes.pane(crate::pane::Pane::Page);
        }
        for ev in events {
            match ev {
                crate::browser::BrowserEvent::TabsChanged(mut tabs) => {
                    let prev_ids: HashSet<String> =
                        self.browser.tabs.iter().map(|t| t.browser_id.clone()).collect();
                    let closing = &mut self.browser.closing;
                    closing.retain(|id| tabs.iter().any(|tab| tab.browser_id == *id));
                    tabs.retain(|tab| !closing.contains(&tab.browser_id));
                    let existing_selected = self
                        .browser
                        .selected_tab_id
                        .as_ref()
                        .filter(|id| tabs.iter().any(|t| &t.browser_id == *id))
                        .cloned();
                    self.browser.selected_tab_id = existing_selected
                        .or_else(|| tabs.last().map(|t| t.browser_id.clone()));
                    let live: HashSet<&str> = tabs.iter().map(|t| t.browser_id.as_str()).collect();
                    self.browser.textures.retain(|k, _| live.contains(k.as_str()));
                    self.browser
                        .last_viewport_sizes
                        .retain(|(_, id), _| live.contains(id.as_str()));
                    if let Some(pane_id) = self.browser.pending_split_pane {
                        if let Some(new_tab) =
                            tabs.iter().rev().find(|t| !prev_ids.contains(&t.browser_id))
                        {
                            self.browser.pending_split_pane = None;
                            let bid = new_tab.browser_id.clone();
                            if let Some(layout) = &mut self.split_layout
                                && layout.pane_ids().contains(&pane_id)
                            {
                                layout.set_pane_content(pane_id, Some(PaneContent::browser(Some(bid))));
                                layout.active_pane = pane_id;
                            }
                        }
                    }
                    self.browser.tabs = tabs;
                    if self.is_split_showing_browser() {
                        self.changes.pane(crate::pane::Pane::Conversation);
                        self.changes.pane(crate::pane::Pane::Tabs);
                    }
                }
                crate::browser::BrowserEvent::TabActivated(id) => {
                    if self.browser.tabs.iter().any(|tab| tab.browser_id == id) {
                        self.browser.selected_tab_id = Some(id);
                    }
                }
                crate::browser::BrowserEvent::Alert(message) => {
                    let message = crate::display::head(&message, 300);
                    self.show_toast(Toast::note("The page says").detail(message));
                }
                crate::browser::BrowserEvent::Frame(frame) => {
                    if self.browser.closing.contains(&frame.browser_id) {
                        continue;
                    }
                    if self.is_split_showing_browser() {
                        self.changes.pane(crate::pane::Pane::Conversation);
                    }
                    let image = egui::ColorImage::from_rgba_unmultiplied(
                        [frame.width, frame.height],
                        &frame.rgba,
                    );
                    if let Some(tex) = self.browser.textures.get_mut(&frame.browser_id) {
                        tex.set(image, egui::TextureOptions::LINEAR);
                    } else {
                        let tex = ctx.load_texture(
                            format!("paseo_browser_{}", frame.browser_id),
                            image,
                            egui::TextureOptions::LINEAR,
                        );
                        self.browser.textures.insert(frame.browser_id, tex);
                    }
                }
                crate::browser::BrowserEvent::Status {
                    binary,
                    error,
                    running,
                } => {
                    self.browser.binary_path = binary;
                    self.browser.error = error;
                    self.browser.engine_running = running;
                }
            }
        }
    }
}
