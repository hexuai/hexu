#[cfg(test)]
mod tests;

use super::{ActiveView, AppState};
use crate::client::UiCommand;
use crate::clipboard::PastedImage;
use crate::display::plural;
use crate::protocol::UploadedImage;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct UserImage {
    pub id: String,
    pub file_name: String,
    pub mime_type: String,
    pub size: u64,
    pub path: String,
    /// In-memory bytes kept from local paste/drop so the preview works immediately.
    pub bytes: Option<Arc<[u8]>>,
    /// Known pixel dimensions when pasted/dropped locally.
    pub width: u32,
    pub height: u32,
    /// `bytes://` URI when `bytes` is present, or `file://` URI for local paths.
    pub uri: String,
}

impl UserImage {
    pub fn from_pasted(img: &PastedImage) -> Self {
        Self {
            id: format!("pasted-{}", img.id),
            file_name: "image.png".to_owned(),
            mime_type: "image/png".to_owned(),
            size: img.png_bytes.len() as u64,
            path: String::new(),
            bytes: Some(Arc::clone(&img.png_bytes)),
            width: img.width,
            height: img.height,
            uri: img.uri.clone(),
        }
    }

    pub fn from_uploaded(img: UploadedImage) -> Self {
        let uri = if img.path.is_empty() {
            String::new()
        } else {
            crate::media::resolve_image_uri(&img.path, None)
        };
        Self {
            id: img.id,
            file_name: img.file_name,
            mime_type: img.mime_type,
            size: img.size,
            path: img.path,
            bytes: None,
            width: 0,
            height: 0,
            uri,
        }
    }

    pub fn display_name(&self) -> &str {
        if !self.file_name.is_empty() {
            return &self.file_name;
        }
        if !self.path.is_empty()
            && let Some(name) = std::path::Path::new(&self.path)
                .file_name()
                .and_then(|n| n.to_str())
            && !name.is_empty()
        {
            return name;
        }
        "image"
    }

    pub fn is_local_file(&self) -> bool {
        !self.path.is_empty() && std::path::Path::new(&self.path).is_file()
    }

    fn extension_hint(&self) -> &str {
        if let Some(ext) = std::path::Path::new(self.display_name())
            .extension()
            .and_then(|e| e.to_str())
            .filter(|e| !e.is_empty())
        {
            return ext;
        }
        match self.mime_type.as_str() {
            "image/jpeg" | "image/jpg" => "jpg",
            "image/webp" => "webp",
            "image/gif" => "gif",
            "image/svg+xml" => "svg",
            _ => "png",
        }
    }

    /// Returns a loadable `(uri, bytes)` pair for `egui::Image` and the lightbox.
    pub fn load_source(
        &self,
        remote: Option<&Arc<[u8]>>,
    ) -> Option<(String, Option<Arc<[u8]>>)> {
        if let Some(bytes) = &self.bytes {
            let uri = if self.uri.starts_with("bytes://") {
                self.uri.clone()
            } else {
                let mut h = std::collections::hash_map::DefaultHasher::new();
                self.id.hash(&mut h);
                self.path.hash(&mut h);
                format!("bytes://paseo-user-img-{:016x}.{}", h.finish(), self.extension_hint())
            };
            return Some((uri, Some(Arc::clone(bytes))));
        }
        if self.is_local_file() {
            let uri = if self.uri.starts_with("file://") {
                self.uri.clone()
            } else {
                crate::media::resolve_image_uri(&self.path, None)
            };
            return Some((uri, None));
        }
        if let Some(bytes) = remote {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            self.id.hash(&mut h);
            self.path.hash(&mut h);
            let uri = format!(
                "bytes://paseo-remote-img-{:016x}.{}",
                h.finish(),
                self.extension_hint()
            );
            return Some((uri, Some(Arc::clone(bytes))));
        }
        None
    }
}

/// Keeps local bytes/dimensions or previously loaded image entries when an echo/reload has less metadata.
pub(super) fn merge_user_images(incoming: &mut Vec<UserImage>, existing: &[UserImage]) {
    if existing.is_empty() {
        return;
    }
    if incoming.is_empty() {
        *incoming = existing.to_vec();
        return;
    }
    let same_len = incoming.len() == existing.len();
    for (idx, inc) in incoming.iter_mut().enumerate() {
        let matched = if !inc.id.is_empty() {
            existing.iter().find(|old| old.id == inc.id)
        } else {
            None
        }
        .or_else(|| same_len.then(|| &existing[idx]));
        let Some(old) = matched else {
            continue;
        };
        if inc.path.is_empty() && !old.path.is_empty() {
            inc.path.clone_from(&old.path);
            if inc.uri.is_empty() {
                inc.uri = crate::media::resolve_image_uri(&inc.path, None);
            }
        }
        if inc.file_name.is_empty() && !old.file_name.is_empty() {
            inc.file_name.clone_from(&old.file_name);
        }
        if inc.mime_type.is_empty() && !old.mime_type.is_empty() {
            inc.mime_type.clone_from(&old.mime_type);
        }
        if inc.size == 0 && old.size > 0 {
            inc.size = old.size;
        }
        if inc.width == 0 && old.width > 0 {
            inc.width = old.width;
            inc.height = old.height;
        }
        if inc.bytes.is_none() && old.bytes.is_some() {
            inc.bytes.clone_from(&old.bytes);
            if old.uri.starts_with("bytes://") {
                inc.uri.clone_from(&old.uri);
            }
        }
    }
}

#[derive(Clone, Debug)]
pub enum RemoteImageState {
    Pending,
    Loaded(Arc<[u8]>),
    Failed(String),
}

impl AppState {
    pub fn request_remote_image(&mut self, path: &str) {
        if path.is_empty() || self.remote_images.contains_key(path) {
            return;
        }
        self.remote_images
            .insert(path.to_owned(), RemoteImageState::Pending);
        self.send_cmd(UiCommand::FetchUploadedImage {
            path: path.to_owned(),
        });
    }

    pub fn paste_images(&mut self, images: impl IntoIterator<Item = PastedImage>) {
        let target = match self.active_view {
            ActiveView::NewWorkspace if !self.creating => &mut self.new_workspace_images,
            ActiveView::Conversation if self.selected_agent_id.is_some() => &mut self.pasted_images,
            ActiveView::BugReports if self.bug_reports.form.open => {
                for image in images {
                    self.bug_reports.form.pictures.push(image);
                    self.next_pasted_image_id += 1;
                }
                return;
            }
            _ => return,
        };
        for image in images {
            target.push(image);
            self.next_pasted_image_id += 1;
            self.focus_composer = true;
        }
    }

    /// Attaches raw image bytes (PNG/JPEG/WebP/GIF) as a composer thumbnail chip.
    pub fn attach_image_bytes(&mut self, raw: Vec<u8>, is_png: bool) -> bool {
        use base64::Engine as _;
        let (w, h, png_vec) = if is_png {
            let dims = image::load_from_memory(&raw)
                .map(|im| (im.width(), im.height()))
                .unwrap_or((0, 0));
            (dims.0, dims.1, raw)
        } else if let Ok(dyn_im) = image::load_from_memory(&raw) {
            let mut buf = Vec::new();
            if dyn_im
                .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
                .is_ok()
            {
                (dyn_im.width(), dyn_im.height(), buf)
            } else {
                return false;
            }
        } else {
            return false;
        };
        let id = self.next_pasted_image_id;
        self.next_pasted_image_id += 1;
        let base64_png = base64::engine::general_purpose::STANDARD.encode(&png_vec);
        let uri = format!("bytes://paseo-dropped-img-{id}.png");
        let target = if self.active_view == ActiveView::NewWorkspace && !self.creating {
            &mut self.new_workspace_images
        } else if self.active_view == ActiveView::BugReports && self.bug_reports.form.open {
            &mut self.bug_reports.form.pictures
        } else {
            &mut self.pasted_images
        };
        target.push(PastedImage {
            id,
            width: w,
            height: h,
            png_bytes: Arc::from(png_vec),
            base64_png,
            uri,
        });
        true
    }

    /// Handles dropped files (images -> thumbnail chips; other files -> `@path`).
    pub fn handle_dropped_paths(&mut self, paths: &[std::path::PathBuf]) {
        let mut attached_imgs = 0usize;
        let mut attached_paths = 0usize;
        let in_new_workspace = self.active_view == ActiveView::NewWorkspace && !self.creating;
        let in_report = self.active_view == ActiveView::BugReports && self.bug_reports.form.open;
        let agent = self.selected_agent_id.as_ref().and_then(|id| self.agents.get(id)).filter(|_| !in_new_workspace);
        // An agent knows the files of its own folder by a shorter path.
        let home = agent.map(|agent| agent.snapshot.cwd.clone()).filter(|cwd| !cwd.is_empty());

        for path in paths {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            let is_img = matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif");
            if is_img
                && let Ok(raw) = std::fs::read(path)
                && self.attach_image_bytes(raw, ext == "png")
            {
                attached_imgs += 1;
                continue;
            }
            if in_report {
                continue;
            }
            let within = home.as_ref().and_then(|home| path.strip_prefix(home).ok());
            let s = within.filter(|path| !path.as_os_str().is_empty()).unwrap_or(path).to_string_lossy();
            if !s.is_empty() {
                let text = if in_new_workspace {
                    &mut self.new_workspace.prompt
                } else {
                    &mut self.composer_text
                };
                if !text.is_empty() && !text.ends_with(' ') {
                    text.push(' ');
                }
                text.push('@');
                text.push_str(&s);
                text.push(' ');
                attached_paths += 1;
            }
        }

        if in_report {
            if attached_imgs < paths.len() {
                self.show_toast("Only pictures can go with a bug report");
            }
            return;
        }
        if attached_imgs > 0 || attached_paths > 0 {
            if !in_new_workspace {
                self.active_view = ActiveView::Conversation;
            }
            self.focus_composer = true;
            self.cursor_to_end |= attached_paths > 0;
            let images = plural(attached_imgs, "image");
            let files = plural(attached_paths, "file");
            self.show_toast(match (attached_imgs, attached_paths) {
                (_, 0) => format!("Attached {images}"),
                (0, _) => format!("Attached {files}"),
                _ => format!("Attached {images} and {files}"),
            });
        }
    }

    /// Drains native Wayland drag-and-drop events (zero cost when idle).
    pub fn drain_wayland_dnd_events(&mut self) {
        let events: Vec<_> = match &self.wayland_dnd_rx {
            Some(rx) => std::iter::from_fn(|| rx.try_recv().ok()).collect(),
            None => return,
        };
        for ev in events {
            let in_new_workspace = self.active_view == ActiveView::NewWorkspace && !self.creating;
            match ev {
                crate::wayland_dnd::WaylandDndEvent::Hovering(h) => {
                    self.wayland_dnd_hovering = h;
                }
                crate::wayland_dnd::WaylandDndEvent::DroppedPaths(paths) => {
                    self.wayland_dnd_hovering = false;
                    self.handle_dropped_paths(&paths);
                }
                crate::wayland_dnd::WaylandDndEvent::DroppedImage { bytes, mime } => {
                    self.wayland_dnd_hovering = false;
                    if self.attach_image_bytes(bytes, mime == "image/png") {
                        if !in_new_workspace {
                            self.active_view = ActiveView::Conversation;
                        }
                        self.focus_composer = true;
                        self.show_toast("Attached 1 image");
                    }
                }
                crate::wayland_dnd::WaylandDndEvent::DroppedText(text) => {
                    self.wayland_dnd_hovering = false;
                    let target = if in_new_workspace {
                        &mut self.new_workspace.prompt
                    } else {
                        &mut self.composer_text
                    };
                    if !target.is_empty() && !target.ends_with(' ') {
                        target.push(' ');
                    }
                    target.push_str(text.trim());
                    if !in_new_workspace {
                        self.active_view = ActiveView::Conversation;
                    }
                    self.focus_composer = true;
                    self.cursor_to_end = true;
                    self.show_toast("Inserted dropped text");
                }
            }
        }
    }
}
