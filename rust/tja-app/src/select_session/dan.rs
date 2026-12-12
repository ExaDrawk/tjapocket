use super::*;

impl SelectSession {
    /// `standard_dan.enter(CB, true)` after the boards: the list shows at the current cursor and
    /// replays its bar entrance instead of the board menu.
    pub fn dan_enter_list(&mut self) -> bool {
        if self.filter != SelectFilter::Dan
            || !matches!(self.nodes.get(self.cursor), Some(SelectNode::Song(_)))
        {
            return false;
        }
        self.dan.stage = tja_skin::select::DanStage::List;
        self.dan.menu_out = false;
        self.dan.entered_ms = None;
        self.dan.scroll = None;
        self.dan.prev_songs.clear();
        self.dan.confirm = None;
        self.dan_challenge_choice = None;
        self.dan.ticked_slots = 0;
        true
    }

    /// Script.lua `activate` -> `standard_dan.enter(CB, true)`: returning from a played dan
    /// re-runs the list's bar entrance at the same cursor.
    pub fn dan_return_from_play(&mut self) -> bool {
        if self.filter != SelectFilter::Dan || self.dan.stage != tja_skin::select::DanStage::List {
            return false;
        }
        self.dan.entered_ms = None;
        self.dan.scroll = None;
        self.dan.prev_songs.clear();
        self.dan.confirm = None;
        self.dan_challenge_choice = None;
        self.dan.ticked_slots = 0;
        true
    }

    /// Whether the dan stage is showing the list (saved with the Activity's instance state).
    pub fn dan_list_active(&self) -> bool {
        self.filter == SelectFilter::Dan && self.dan.stage == tja_skin::select::DanStage::List
    }

    pub fn configure_play_options(&mut self, options: &tja_skin::play_options::PlayOptions) {
        self.play_options = options.clone();
        self.skin.configure_play_options(options);
    }

    /// The player's layout ini (`NativePlayerPreferences.layoutSettings`): the dan speed notice's
    /// `user_playback_rate` overrides the play option there (`dan_play_speed`).
    pub fn configure_play_layout(&mut self, layout: &str) {
        self.play_layout = layout.to_owned();
    }

    pub fn text_search_folder(&self) -> bool {
        matches!(self.nodes.get(self.cursor),Some(SelectNode::Box(index)) if self.folders.get(*index).is_some_and(|folder|folder.genre=="SearchT"))
    }
    pub fn set_text_search(&mut self, query: &str, field: usize) {
        self.text_search = Some(field.min(2));
        self.query.clear();
        self.set_search_query(query);
    }
    pub fn set_search_query(&mut self, query: &str) {
        let query = query.trim().chars().take(128).collect::<String>();
        if self.query == query {
            return;
        }
        self.query = query;
        self.rebuild_preserving_selection();
    }

    pub fn set_filter(&mut self, filter: SelectFilter) {
        if self.filter == filter {
            return;
        }
        self.filter = filter;
        self.dan_challenge_choice = None;
        self.dan = DanState::default();
        if filter == SelectFilter::Dan {
            if self.skin.has_dan_board_menu() {
                self.dan = DanState::with_board_menu();
            }
            self.skin.restart_dan_intro();
        }
        self.rebuild_preserving_selection();
    }

    /// `standard_dan.lua`'s confirm scroll: `Some` opens it on the option, `None` rolls it back up.
    pub fn set_dan_challenge(&mut self, choice: Option<usize>) {
        self.dan_challenge_choice = choice.filter(|&choice| {
            self.filter == SelectFilter::Dan && self.skin.dan_challenge_accepts_choice(choice)
        });
        match (self.dan_challenge_choice, self.dan.confirm.as_mut()) {
            (Some(choice), Some(confirm)) => {
                if confirm.choice != choice {
                    // standard_dan.lua's confirm walk: SHARED "Move".
                    self.dan.sfx.push(DAN_SFX_MOVE);
                    confirm.choice = choice;
                }
                if confirm.phase == DanConfirmPhase::Closing {
                    confirm.phase = if confirm.open >= 1.0 {
                        DanConfirmPhase::Open
                    } else {
                        DanConfirmPhase::Opening
                    };
                    confirm.since_ms = None;
                }
            }
            (Some(choice), None) => {
                self.dan.confirm = Some(DanConfirmState {
                    choice,
                    phase: DanConfirmPhase::Opening,
                    since_ms: None,
                    open: 0.0,
                });
            }
            (None, Some(confirm)) => {
                confirm.phase = DanConfirmPhase::Closing;
                confirm.since_ms = None;
            }
            (None, None) => {}
        }
    }

    pub fn dan_challenge_buttons(&self) -> Option<Vec<f32>> {
        if self.filter != SelectFilter::Dan {
            return None;
        }
        self.skin.dan_challenge_buttons()
    }

    pub(super) fn selected_dan_songs(&self) -> &[tja_core::DanSong] {
        dan_songs_of(&self.nodes, &self.entries, self.cursor)
    }

    /// The dan stage's time-driven state for one frame: the boards' flight or the list's entry
    /// stagger, its scroll slide and the confirm scroll.
    pub(super) fn dan_views(
        &mut self,
        now_ms: f64,
        confirm_open_ms: f64,
        confirm_close_ms: f64,
        list_slide_ms: f64,
        menu_out_done_ms: f64,
    ) -> (
        tja_skin::select::DanStageAnim,
        Option<tja_skin::select::DanConfirmView>,
    ) {
        let frozen = self.debug_scene_ms;
        let now = frozen.unwrap_or(if now_ms.is_finite() { now_ms } else { 0.0 });
        // A frozen frame shows the stage at that one elapsed time, so the
        // eased glow settles instead of relying on the frames before it.
        let delta = if frozen.is_some() {
            1.0
        } else if self.dan.menu_last_ms.is_finite() {
            ((now - self.dan.menu_last_ms).clamp(0.0, 100.0) / 1000.0) as f32
        } else {
            0.0
        };
        // Stamps at 0 make `*_elapsed_ms` equal the frozen clock.
        let stamp = if frozen.is_some() { 0.0 } else { now };
        self.dan.menu_last_ms = now;
        // Script.lua tickGlow: each board's glow eases toward 1 while it is the choice.
        let rate = (delta * 12.0).min(1.0);
        for (index, glow) in self.dan.hover.iter_mut().enumerate() {
            let target = if index == self.dan.menu_choice {
                1.0
            } else {
                0.0
            };
            *glow += (target - *glow) * rate;
        }
        let menu_started = *self.dan.menu_started_ms.get_or_insert(stamp);
        let menu_elapsed = (now - menu_started).max(0.0);
        if self.dan.stage == tja_skin::select::DanStage::Menu
            && self.dan.menu_out
            && menu_elapsed >= menu_out_done_ms
        {
            // Script.lua afterFlyOut: the chosen board's destination takes over.
            match self.dan.menu_target {
                DanMenuTarget::Standard => {
                    self.dan.stage = tja_skin::select::DanStage::List;
                    self.dan.menu_out = false;
                    self.dan.menu_started_ms = Some(now);
                    self.dan.entered_ms = None;
                    self.dan.scroll = None;
                    self.dan.prev_songs.clear();
                    self.dan.ticked_slots = 0;
                }
                DanMenuTarget::Tower => {
                    // Pagoda of the Unknown has no Pocket stage; its board opens the 太鼓タワー
                    // select, the same hand-over the PC makes through the dan_doors transition.
                    self.filter = SelectFilter::Tower;
                    self.dan = DanState::default();
                    self.rebuild_preserving_selection();
                }
            }
        }
        let entered = *self.dan.entered_ms.get_or_insert(if frozen.is_some() {
            // The PC reference frame shows the list this far into the stage: the boards fly out
            // and the list starts at 1 957ms, so a frozen 48 857 renders it at 46 900ms — the
            // pulse phase the PC capture holds (dan_select_host.rs calibrates the same pair).
            FROZEN_DAN_LIST_ENTRY_MS
        } else {
            now
        });
        let list_elapsed = (now - entered).max(0.0);
        self.queue_dan_bar_ticks(list_elapsed);
        let scroll = self.dan.scroll.as_mut().and_then(|scroll| {
            let started = *scroll.started_at_ms.get_or_insert(stamp);
            let elapsed = (now - started).max(0.0);
            if elapsed >= list_slide_ms {
                return None;
            }
            Some(tja_skin::select::DanScrollView {
                direction: scroll.direction,
                elapsed_ms: elapsed,
            })
        });
        if scroll.is_none() {
            self.dan.scroll = None;
        }
        let mut confirm_elapsed = 0.0;
        if let Some(confirm) = self.dan.confirm.as_mut() {
            let since = *confirm.since_ms.get_or_insert(now);
            // The debug freeze can hold the confirm at a fixed age regardless
            // of when it was opened on the device.
            let elapsed = self
                .debug_confirm_ms
                .unwrap_or_else(|| (now - since).max(0.0));
            confirm_elapsed = elapsed;
            match confirm.phase {
                DanConfirmPhase::Opening => {
                    confirm.open = (elapsed / confirm_open_ms.max(1.0)).min(1.0) as f32;
                    if confirm.open >= 1.0 {
                        confirm.phase = DanConfirmPhase::Open;
                    }
                }
                DanConfirmPhase::Open => confirm.open = 1.0,
                DanConfirmPhase::Closing => {
                    confirm.open = (1.0 - elapsed / confirm_close_ms.max(1.0)).max(0.0) as f32;
                }
            }
        }
        if self
            .dan
            .confirm
            .as_ref()
            .is_some_and(|confirm| confirm.phase == DanConfirmPhase::Closing && confirm.open <= 0.0)
        {
            self.dan.confirm = None;
            self.dan_challenge_choice = None;
        }
        let (speed, bpm) = self.dan_speed_state();
        let anim = tja_skin::select::DanStageAnim {
            stage: self.dan.stage,
            menu_choice: self.dan.menu_choice,
            menu_hover: self.dan.hover,
            menu_elapsed_ms: menu_elapsed,
            menu_delay_ms: 0.0,
            menu_out: self.dan.menu_out,
            list_elapsed_ms: list_elapsed,
            scroll,
            speed: speed as f32,
            bpm: bpm as f32,
            speed_notice: tja_skin::dan_result::dan_speed_notice(speed),
        };
        let confirm = self
            .dan
            .confirm
            .as_ref()
            .map(|confirm| tja_skin::select::DanConfirmView {
                choice: confirm.choice,
                elapsed_ms: confirm_elapsed,
                closing: confirm.phase == DanConfirmPhase::Closing,
            });
        (anim, confirm)
    }

    /// Script.lua's boards are showing (the dan mode's entry screen).
    pub fn dan_menu_active(&self) -> bool {
        self.filter == SelectFilter::Dan && self.dan.stage == tja_skin::select::DanStage::Menu
    }

    /// The board the cursor is on (0 = Standard, 1 = Pagoda, 2 = Exit).
    pub fn dan_menu_choice(&self) -> usize {
        self.dan.menu_choice
    }

    /// The OpenTaiko effect the dan stage queued for the last input (`nativeMenuAudioEvent` code),
    /// or -1 when there is none. standard_dan.lua / Script.lua play SHARED Move/Decide/Cancel.
    pub fn take_dan_sound(&mut self) -> i32 {
        if self.dan.sfx.is_empty() {
            -1
        } else {
            self.dan.sfx.remove(0)
        }
    }

    /// A bar appeared during the list's setup: `standard_dan.lua:525-528` plays the module's
    /// `Sounds/tick.ogg` once for the frame (empty slots stay silent).
    pub(super) fn queue_dan_bar_ticks(&mut self, list_elapsed: f64) {
        if !self.dan.has_board_menu || self.dan.stage != tja_skin::select::DanStage::List {
            return;
        }
        let stagger = self.skin.dan_bar_stagger_ms().max(1.0);
        let (before, after) = self.skin.dan_bar_range();
        let slots = (before + after + 1).max(1) as usize;
        let appeared = (((list_elapsed / stagger).floor().max(0.0) as usize) + 1).min(slots);
        if appeared <= self.dan.ticked_slots {
            return;
        }
        let any = (self.dan.ticked_slots..appeared).any(|slot| {
            let offset = slot as isize - before;
            self.cursor
                .checked_add_signed(offset)
                .is_some_and(|index| self.songs.get(index).is_some())
        });
        self.dan.ticked_slots = appeared;
        if any {
            self.dan.sfx.push(DAN_SFX_TICK);
        }
    }

    /// `GetDanBestPlay(selected node)`: the selected dan's recorded exam bests.
    pub fn selected_dan_best(&self) -> Option<tja_skin::dan_result::DanBest> {
        let SelectNode::Song(index) = self.nodes.get(self.cursor)? else {
            return None;
        };
        tja_skin::dan_result::dan_best(&self.entries.get(*index)?.path)
    }

    /// `standard_dan.lua:752-755`'s note inputs: the effective song speed and the dan chart's BPM.
    pub fn dan_speed_state(&self) -> (f64, f64) {
        let speed = tja_skin::dan_result::dan_play_speed(&self.play_options, &self.play_layout);
        let bpm = self
            .songs
            .get(self.cursor)
            .map_or(0.0, |bar| bar.bpms[0] as f64);
        (speed, bpm)
    }

    pub(super) fn dan_clock(&self) -> f64 {
        if self.dan.menu_last_ms.is_finite() {
            self.dan.menu_last_ms
        } else {
            0.0
        }
    }

    /// Script.lua `flight()`'s `landed`: the boards take a choice only once they are in place.
    pub fn dan_menu_landed(&self) -> bool {
        self.dan
            .menu_started_ms
            .is_some_and(|start| self.dan_clock() - start >= self.skin.dan_menu_landed_ms())
    }

    /// The boards accept a choice once their flight is in place. A press that arrives before the
    /// first dan frame (nothing is on screen yet) is not dropped: the app always renders first.
    pub(super) fn dan_menu_accepts_choice(&self) -> bool {
        self.dan.menu_started_ms.is_none() || self.dan_menu_landed()
    }

    /// `standard_dan.lua`'s `song_select_setup` is over (every bar slot has appeared).
    pub fn dan_list_setup_done(&self) -> bool {
        if !self.dan.has_board_menu {
            return self.skin.legacy_dan_intro_ready(self.dan_clock());
        }
        self.dan
            .entered_ms
            .is_some_and(|entered| self.dan_clock() - entered >= self.skin.dan_list_setup_ms())
    }

    /// The list takes a move/decide only after its setup, and none while the confirm (or its
    /// roll-up) owns the input (standard_dan.lua's `confirm` state).
    pub fn dan_list_takes_input(&self) -> bool {
        self.filter == SelectFilter::Dan
            && self.dan.stage == tja_skin::select::DanStage::List
            && self.dan_list_setup_done()
            && self.dan.confirm.is_none()
            && self.dan_challenge_choice.is_none()
    }

    /// The confirm scroll takes input only once it has unrolled (standard_dan.lua:587-594).
    pub fn dan_confirm_ready(&self) -> bool {
        self.dan
            .confirm
            .as_ref()
            .is_some_and(|confirm| confirm.phase == DanConfirmPhase::Open)
    }

    /// A cancel/back press in the dan stage. The list returns to the boards; the boards have
    /// nothing behind them on Pocket, so the caller leaves the dan mode (PC's exit to the title).
    pub fn dan_cancel(&mut self) -> DanBack {
        if self.filter != SelectFilter::Dan {
            return DanBack::Leave;
        }
        match self.dan.stage {
            tja_skin::select::DanStage::Menu => {
                // Script.lua's menu accepts cancel even while the boards fly in, but ignores it
                // entirely once they fly out.
                if self.dan.menu_out {
                    DanBack::Handled
                } else {
                    // `leaveToTitle` plays SHARED "Cancel" before the exit.
                    self.dan.sfx.push(DAN_SFX_CANCEL);
                    DanBack::Leave
                }
            }
            tja_skin::select::DanStage::List => {
                // The confirm (and its roll-up) owns the input.
                if self.dan.confirm.is_some()
                    || self.dan_challenge_choice.is_some()
                    || !self.dan_list_setup_done()
                {
                    return DanBack::Handled;
                }
                // standard_dan.lua `_handle_cancel` at the list root: Cancel, then the list goes
                // away and the boards fly back in (Script.lua's "back" branch).
                self.dan.sfx.push(DAN_SFX_CANCEL);
                if !self.dan.has_board_menu {
                    return DanBack::Leave;
                }
                self.dan.stage = tja_skin::select::DanStage::Menu;
                self.dan.menu_out = false;
                self.dan.menu_started_ms = None;
                self.dan.entered_ms = None;
                self.dan.scroll = None;
                self.dan.prev_songs.clear();
                self.dan.hover = [0.0; 3];
                self.dan.ticked_slots = 0;
                DanBack::Handled
            }
        }
    }

    /// Script.lua `decide()` in the menu. `true` means the Exit board was chosen: the caller leaves
    /// the dan mode. The Standard and Pagoda boards fly out first; Standard then enters the list and
    /// Pagoda hands the selection over to the 太鼓タワー stage.
    pub fn dan_menu_decide(&mut self) -> bool {
        if !self.dan_menu_active() || self.dan.menu_out || !self.dan_menu_accepts_choice() {
            return false;
        }
        match self.dan.menu_choice {
            0 => {
                self.dan.menu_out = true;
                self.dan.menu_target = DanMenuTarget::Standard;
                self.dan.menu_started_ms = None;
                self.dan.sfx.push(DAN_SFX_DECIDE);
                false
            }
            1 => {
                self.dan.menu_out = true;
                self.dan.menu_target = DanMenuTarget::Tower;
                self.dan.menu_started_ms = None;
                self.dan.sfx.push(DAN_SFX_DECIDE);
                false
            }
            _ => {
                // `leaveToTitle` plays SHARED "Cancel".
                self.dan.sfx.push(DAN_SFX_CANCEL);
                true
            }
        }
    }

    pub fn set_sort(&mut self, sort: SelectSort) {
        if self.sort == sort {
            return;
        }
        self.sort = sort;
        self.rebuild_preserving_selection();
    }

    pub fn filter(&self) -> SelectFilter {
        self.filter
    }

    pub fn sort(&self) -> SelectSort {
        self.sort
    }
}
