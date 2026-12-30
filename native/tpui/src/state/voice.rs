use super::{ActiveView, AppState, ConnectionState};
use crate::client::{NOT_CONNECTED, UiCommand};
use crate::dictation::ListenMode;
use crate::protocol::AgentStatus;
use crate::toast::Toast;

impl AppState {
    /// Polls active microphone dictation outside Vibe Mode (no-op when idle).
    pub fn poll_dictation(&mut self, ctx: &egui::Context) {
        if !self.dictation.is_active() {
            return;
        }
        let connected = matches!(self.connection, ConnectionState::Connected(_));
        let acts = self.dictation.poll_now(connected);
        self.apply_dictation_actions(ctx, acts);
        if !self.vibe.active
            && let crate::dictation::DictationPhase::Error(err) = self.dictation.phase.clone()
        {
            self.manager.dictation.auto_send_on_final = false;
            self.dictation.phase = crate::dictation::DictationPhase::Muted;
            self.show_toast(Toast::failed(err));
        }
    }

    /// Executes commands or delivers finalized transcripts from `DictationController`.
    pub fn apply_dictation_actions(
        &mut self,
        ctx: &egui::Context,
        actions: Vec<crate::dictation::DictationAction>,
    ) {
        for action in actions {
            match action {
                crate::dictation::DictationAction::SendCommand(cmd) => self.send_cmd(cmd),
                crate::dictation::DictationAction::RecordingLimitReached => {
                    self.manager.dictation.auto_send_on_final = false;
                    self.show_toast(Toast::warning("Dictation stopped after 30 minutes").detail("Check the text before you send it"));
                }
                crate::dictation::DictationAction::DraftTranscript(text) => {
                    if self.manager.dictation.open {
                        self.manager.dictation.auto_send_on_final = false;
                        self.handle_manager_dictation_final(ctx, text);
                    } else {
                        if self.vibe.active {
                            self.minimize_vibe_mode(ctx);
                        }
                        self.insert_dictated_text(&text);
                    }
                }
                crate::dictation::DictationAction::FinalTranscript(text) => {
                    if self.vibe.active {
                        let now = ctx.input(|i| i.time);
                        crate::ui::vibe::handle_final_transcript(ctx, self, text, now);
                    } else if self.manager.dictation.open {
                        self.handle_manager_dictation_final(ctx, text);
                    } else {
                        self.insert_dictated_text(&text);
                    }
                }
            }
        }
    }

    /// Appends finalized dictation into the active message composer with smart spacing.
    pub fn insert_dictated_text(&mut self, text: &str) {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return;
        }
        let target = match self.active_view {
            ActiveView::NewWorkspace => &mut self.new_workspace.prompt,
            _ => {
                if self.active_view != ActiveView::Conversation {
                    self.active_view = ActiveView::Conversation;
                }
                &mut self.composer_text
            }
        };
        if !target.is_empty() && !target.ends_with(char::is_whitespace) {
            target.push(' ');
        }
        target.push_str(trimmed);
        self.focus_composer = true;
        self.cursor_to_end = true;
    }

    /// Starts one-shot voice dictation, or finishes it if already recording.
    pub fn toggle_dictation(&mut self, ctx: &egui::Context) {
        let connected = matches!(self.connection, ConnectionState::Connected(_));
        if self.vibe.active {
            let acts = self
                .dictation
                .toggle_primary_action(Some(ctx.clone()), connected);
            self.apply_dictation_actions(ctx, acts);
            return;
        }
        if self.dictation.is_recording() {
            let acts = self.dictation.finish_recording();
            self.apply_dictation_actions(ctx, acts);
            return;
        }
        if self.dictation.is_transcribing() {
            return;
        }
        if !connected {
            self.show_toast(Toast::warning("Dictation needs a daemon").detail(NOT_CONNECTED));
            return;
        }
        if !matches!(
            self.active_view,
            ActiveView::Conversation | ActiveView::NewWorkspace
        ) {
            self.active_view = ActiveView::Conversation;
        }
        let acts = self.dictation.start_one_shot(Some(ctx.clone()), true);
        self.apply_dictation_actions(ctx, acts);
    }

    /// Finishes an active recording and waits for the final transcript.
    pub fn finish_dictation(&mut self, ctx: &egui::Context) {
        let acts = self.dictation.finish_recording();
        self.apply_dictation_actions(ctx, acts);
    }

    /// Cancels an active dictation stream and stops microphone capture in regular mode.
    pub fn cancel_dictation(&mut self, ctx: &egui::Context) {
        self.manager.dictation.auto_send_on_final = false;
        let acts = self.dictation.cancel_current();
        self.apply_dictation_actions(ctx, acts);
    }

    /// Opens Vibe Mode, or restores it if it is currently minimized.
    pub fn enter_vibe_mode(&mut self, ctx: &egui::Context) {
        if self.vibe.active {
            return;
        }
        if self.vibe.minimized {
            self.restore_vibe_mode(ctx);
            return;
        }
        self.command_center.open = false;
        self.add_project.open = false;
        self.block_details = None;
        self.active_view = ActiveView::Conversation;
        let acts = self.dictation.cancel_current();
        self.apply_dictation_actions(ctx, acts);
        let hands_free = self.vibe.enter(ctx, self.config.animates_interface());
        let mut busy: Vec<_> = self
            .agents
            .iter()
            .filter_map(|(id, agent)| {
                let status = agent.snapshot.agent_status();
                matches!(status, AgentStatus::Running | AgentStatus::NeedsInput)
                    .then_some((status != AgentStatus::NeedsInput, std::cmp::Reverse(agent.updated_secs), id, status))
            })
            .collect();
        busy.sort_unstable_by(|a, b| (a.0, a.1, a.2.as_str()).cmp(&(b.0, b.1, b.2.as_str())));
        for (_, _, id, status) in busy {
            self.vibe.band.seat(id, status);
        }
        self.send_cmd(UiCommand::PlayFor(Some(self.vibe.band.clone())));
        self.dictation.listen_mode = ListenMode::TapToTalk;
        if hands_free {
            self.dictation.listen_mode = ListenMode::HandsFree;
            self.dictation.start_mic(Some(ctx.clone()));
        }
        self.changes.pane(crate::pane::Pane::Sidebar);
    }

    /// Minimizes fullscreen Vibe Mode into the footer dock orb while keeping the music playing.
    pub fn minimize_vibe_mode(&mut self, ctx: &egui::Context) {
        if !self.vibe.active {
            return;
        }
        let acts = self.dictation.stop_all();
        self.apply_dictation_actions(ctx, acts);
        self.vibe.minimize(ctx, &self.palette, self.config.animates_interface());
        self.changes.pane(crate::pane::Pane::Sidebar);
    }

    /// Reopens minimized Vibe Mode in fullscreen without restarting the music.
    pub fn restore_vibe_mode(&mut self, ctx: &egui::Context) {
        if !self.vibe.minimized {
            return;
        }
        self.command_center.open = false;
        self.add_project.open = false;
        self.block_details = None;
        self.active_view = ActiveView::Conversation;
        let acts = self.dictation.cancel_current();
        self.apply_dictation_actions(ctx, acts);
        let hands_free = self.vibe.restore(ctx, self.config.animates_interface());
        self.dictation.listen_mode = ListenMode::TapToTalk;
        if hands_free {
            self.dictation.listen_mode = ListenMode::HandsFree;
            self.dictation.start_mic(Some(ctx.clone()));
        }
        self.changes.pane(crate::pane::Pane::Sidebar);
    }

    /// Leaves Vibe Mode (from fullscreen or minimized), closes the microphone, fades music out, and restores the window.
    pub fn exit_vibe_mode(&mut self, ctx: &egui::Context) {
        if !self.vibe.is_running() {
            return;
        }
        let was_fullscreen_vibe = self.vibe.active;
        if was_fullscreen_vibe {
            let acts = self.dictation.stop_all();
            self.apply_dictation_actions(ctx, acts);
        }
        self.send_cmd(UiCommand::PlayFor(None));
        let summary = crate::ui::vibe::summary(self.vibe.band.tally());
        if !summary.is_empty() {
            self.show_toast(Toast::note("While Vibe mode was on").detail(summary));
        }
        let was_following = !self.vibe.following.is_empty();
        self.vibe.exit(ctx, &self.palette, self.config.animates_interface());
        if was_following {
            self.subscribe_timelines();
        }
        self.changes.pane(crate::pane::Pane::Sidebar);
    }

    pub fn toggle_zen_mode(&mut self, ctx: &egui::Context) {
        self.config.zen_mode = !self.config.zen_mode;
        self.config.save();
        self.changes.pane(crate::pane::Pane::Sidebar);
        ctx.request_repaint();
    }

    pub fn toggle_vibe_mode(&mut self, ctx: &egui::Context) {
        if self.vibe.active {
            self.exit_vibe_mode(ctx);
        } else if self.vibe.minimized {
            self.restore_vibe_mode(ctx);
        } else {
            self.enter_vibe_mode(ctx);
        }
    }
}
