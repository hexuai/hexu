use super::{AppState, ConnectionState, TimelineRow, TimelineRowKind};
use crate::media::{self, DaemonImages, TabImage, TabImageInput, TabImages};
use crate::pane::{self, Pane};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::time::Duration;

const HOVER_DELAY: f64 = 0.050;
const WARMED_TABS: usize = 32;
const MAX_ROWS: usize = 24;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Viewport {
    preview_width_px: u32,
    height_bucket: u32,
    scale: u32,
}

impl Viewport {
    fn new(ctx: &egui::Context) -> Self {
        let scale = ctx.pixels_per_point();
        Self {
            preview_width_px: (media::chat_preview_bounds(ctx).x * scale).ceil() as u32,
            height_bucket: (ctx.viewport_rect().height() / 64.0).ceil() as u32,
            scale: scale.to_bits(),
        }
    }

    fn rows(self) -> usize {
        (self.height_bucket as usize * 2).clamp(15, MAX_ROWS)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Origin {
    Tab,
    PaletteAgent,
    PaletteWorkspace,
}

struct Hover {
    origin: Origin,
    target: String,
    workspace_agent: Option<Option<String>>,
    ready_at: f64,
    asked_history: bool,
    remote_left: usize,
}

impl Hover {
    fn agent_id(&self) -> Option<&str> {
        match self.origin {
            Origin::Tab | Origin::PaletteAgent => Some(&self.target),
            Origin::PaletteWorkspace => self
                .workspace_agent
                .as_ref()
                .and_then(|agent| agent.as_deref()),
        }
    }
}

struct Batch {
    agent_id: String,
    revision: u64,
    viewport: Viewport,
    cwd: Option<String>,
    preparing: Option<crossbeam_channel::Receiver<TabImages>>,
    pending: Vec<TabImage>,
    checked_at: u64,
}

#[derive(Default)]
pub(super) struct TabPrefetch {
    hover: Option<Hover>,
    batches: VecDeque<Batch>,
}

impl TabPrefetch {
    pub(super) fn is_hovering(&self, id: &str) -> bool {
        self.hover
            .as_ref()
            .is_some_and(|hover| hover.agent_id() == Some(id))
    }

    pub(super) fn awaiting_images(&self) -> bool {
        self.hover.as_ref().is_some_and(|hover| {
            self.batches.iter().any(|batch| {
                Some(batch.agent_id.as_str()) == hover.agent_id() && !batch.pending.is_empty()
            })
        })
    }

    fn observe(&mut self, origin: Origin, target: Option<&str>, now: f64) -> Option<f64> {
        let Some(target) = target else {
            if self
                .hover
                .as_ref()
                .is_some_and(|hover| (hover.origin == Origin::Tab) == (origin == Origin::Tab))
            {
                self.hover = None;
            }
            return None;
        };
        if self
            .hover
            .as_ref()
            .is_none_or(|hover| hover.origin != origin || hover.target != target)
        {
            self.hover = Some(Hover {
                origin,
                target: target.to_owned(),
                workspace_agent: None,
                ready_at: now + HOVER_DELAY,
                asked_history: false,
                remote_left: media::TAB_PREFETCH_IMAGES,
            });
        }
        self.hover.as_ref().map(|hover| hover.ready_at - now)
    }
}

fn tail_inputs(rows: &[TimelineRow], limit: usize) -> Vec<TabImageInput> {
    let mut inputs = Vec::new();
    let mut known_images = 0;
    for row in rows.iter().rev().take(limit) {
        let (text, cache_user_doc) = match &row.kind {
            TimelineRowKind::Assistant { md, .. } => {
                if let Some(sources) = md.parsed_tail_image_sources(64) {
                    for src in sources
                        .filter(|src| src.len() <= media::TAB_PREFETCH_MARKDOWN_BYTES)
                        .take(media::TAB_PREFETCH_IMAGES - known_images)
                    {
                        inputs.push(TabImageInput::Image(TabImage::Markdown(src.to_owned())));
                        known_images += 1;
                    }
                    if known_images == media::TAB_PREFETCH_IMAGES {
                        break;
                    }
                    continue;
                }
                (md.source.as_str(), false)
            }
            TimelineRowKind::User { text, images, .. } => {
                for image in images
                    .iter()
                    .take(media::TAB_PREFETCH_IMAGES - known_images)
                {
                    inputs.push(TabImageInput::Image(TabImage::Attachment(
                        image.clone(),
                        images.len(),
                    )));
                    known_images += 1;
                }
                (text.as_str(), true)
            }
            _ => continue,
        };
        if known_images == media::TAB_PREFETCH_IMAGES {
            break;
        }
        if text.len() <= media::TAB_PREFETCH_MARKDOWN_BYTES && text.contains("![") {
            inputs.push(TabImageInput::Markdown {
                text: text.to_owned(),
                cache_user_doc,
            });
        }
    }
    inputs
}

impl AppState {
    pub(crate) fn prefetch_hovered_tab(&mut self, ctx: &egui::Context, agent: Option<&str>) {
        if self.command_center.open || (self.tab_prefetch.hover.is_none() && agent.is_none()) {
            return;
        }
        let now = ctx.input(|input| input.time);
        self.prefetch_at(ctx, Origin::Tab, agent, now);
    }

    pub(crate) fn prefetch_palette_highlight(
        &mut self,
        ctx: &egui::Context,
        agent: Option<&str>,
        workspace: Option<&str>,
    ) {
        if agent.is_none() && workspace.is_none() {
            if self.command_center.open
                || self
                    .tab_prefetch
                    .hover
                    .as_ref()
                    .is_some_and(|hover| hover.origin != Origin::Tab)
            {
                self.tab_prefetch.hover = None;
            }
            return;
        }
        let (origin, target) = match workspace {
            Some(id) => (Origin::PaletteWorkspace, Some(id)),
            None => (Origin::PaletteAgent, agent),
        };
        self.prefetch_at(ctx, origin, target, ctx.input(|i| i.time));
    }

    fn prefetch_at(&mut self, ctx: &egui::Context, origin: Origin, target: Option<&str>, now: f64) {
        let Some(wait) = self.tab_prefetch.observe(origin, target, now) else {
            return;
        };
        if wait > 0.0 {
            let wait = Duration::from_secs_f64(wait);
            pane::changes_in_duration(wait);
            ctx.request_repaint_after(wait);
            return;
        }

        let target = target.expect("observe returned a hover deadline");
        let workspace_agent;
        let id = if origin == Origin::PaletteWorkspace {
            if self
                .tab_prefetch
                .hover
                .as_ref()
                .unwrap()
                .workspace_agent
                .is_none()
            {
                let agent = self.agent_for_workspace(target);
                self.tab_prefetch.hover.as_mut().unwrap().workspace_agent = Some(agent);
            }
            workspace_agent = self
                .tab_prefetch
                .hover
                .as_ref()
                .unwrap()
                .agent_id()
                .map(str::to_owned);
            let Some(agent) = workspace_agent
                .as_deref()
                .filter(|id| self.agents.contains_key(*id))
            else {
                return;
            };
            agent
        } else {
            target
        };
        let Some(timeline) = self.timelines.get(id).filter(|tl| tl.loaded) else {
            let hover = self.tab_prefetch.hover.as_mut().unwrap();
            if !hover.asked_history
                && matches!(self.connection, ConnectionState::Connected(_))
                && !self.timelines.get(id).is_some_and(|tl| tl.is_fetching())
            {
                hover.asked_history = true;
                self.fetch_hover_timeline(id);
            }
            return;
        };

        let viewport = Viewport::new(ctx);
        let revision = timeline.revision;
        let cwd = self.agents.get(id).map(|agent| agent.snapshot.cwd.as_str());
        let generation = media::inline_preview_generation();
        let batches = &mut self.tab_prefetch.batches;
        let mut batch = if let Some(index) = batches.iter().rposition(|batch| {
            batch.agent_id == id
                && batch.revision == revision
                && batch.viewport == viewport
                && batch.cwd.as_deref() == cwd
        }) {
            let batch = &batches[index];
            if batch.preparing.as_ref().is_none_or(|rx| rx.is_empty())
                && (batch.pending.is_empty() || generation == batch.checked_at)
            {
                return;
            }
            batches.remove(index).unwrap()
        } else {
            let inputs = tail_inputs(&timeline.rows, viewport.rows());
            let preparing = if inputs.is_empty() {
                None
            } else {
                let Some(receiver) = media::prepare_tab_images(ctx, inputs) else {
                    return;
                };
                Some(receiver)
            };
            if batches.len() == WARMED_TABS {
                batches.pop_front();
            }
            Batch {
                agent_id: id.to_owned(),
                revision,
                viewport,
                cwd: cwd.map(str::to_owned),
                preparing,
                pending: Vec::new(),
                checked_at: 0,
            }
        };

        let mut ready = false;
        if let Some(receiver) = &batch.preparing
            && let Ok(prepared) = receiver.try_recv()
        {
            for doc in prepared.user_docs {
                crate::ui::detail_render::install_markdown_doc(doc);
            }
            batch.preparing = None;
            batch.pending = prepared.images;
            ready = true;
        }
        if !batch.pending.is_empty() && (ready || generation != batch.checked_at) {
            batch.checked_at = generation;
            let requests = RefCell::new(Vec::new());
            let remote = DaemonImages {
                cache: &self.remote_images,
                requests: &requests,
            };
            let scale = f32::from_bits(viewport.scale);
            let can_request = self.tab_prefetch.hover.as_ref().unwrap().remote_left > 0;
            batch.pending.retain(|image| {
                let before = requests.borrow().len();
                let pending = image.prefetch(ctx, batch.cwd.as_deref(), remote, scale);
                pending && (can_request || requests.borrow().len() == before)
            });
            if matches!(self.connection, ConnectionState::Connected(_)) {
                for path in requests.into_inner() {
                    let hover = self.tab_prefetch.hover.as_mut().unwrap();
                    if hover.remote_left == 0 {
                        break;
                    }
                    if !self.remote_images.contains_key(&path) {
                        self.request_remote_image(&path);
                        if self.remote_images.contains_key(&path) {
                            self.tab_prefetch.hover.as_mut().unwrap().remote_left -= 1;
                        }
                    }
                }
            }
        }
        self.tab_prefetch.batches.push_back(batch);
    }

    pub(super) fn note_hover_history(&mut self, agent: &str) {
        if self.tab_prefetch.is_hovering(agent) {
            self.changes.pane(Pane::Tabs);
            self.changes.pane(Pane::Chrome);
        }
    }
}

#[cfg(test)]
mod tests;
