// Copyright (c) 2026 MDowser
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `app::shortcuts`: browser keyboard shortcuts.
//!
//! Consumed with `consume_key`, so typing in a focused field never triggers
//! navigation; zoom keys are handled here too. Every method is
//! `impl MdowserApp`; the split from `mod.rs` is only for readability.

use super::*;

impl MdowserApp {
    /// The tab that was active when this frame's keys were read, resolved
    /// AFTER the tab-mutating shortcuts have run. Never panics: the list is
    /// healed first and a stale index clamps to the last tab. Navigation
    /// keys (Back/Forward/Reload/Stop) must act on this tab, not on one
    /// opened/selected by another key in the same frame.
    fn tab_from_keys(&mut self, index: usize) -> Option<&mut Tab> {
        self.heal_active();
        let idx = index.min(self.tabs.len().saturating_sub(1));
        self.tabs.get_mut(idx)
    }

    /// Browser keyboard shortcuts. `consume_key` prevents the key from being
    /// typed into a focused text field.
    pub(super) fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let cmd = egui::Modifiers::COMMAND;
        let digits = [
            egui::Key::Num1,
            egui::Key::Num2,
            egui::Key::Num3,
            egui::Key::Num4,
            egui::Key::Num5,
            egui::Key::Num6,
            egui::Key::Num7,
            egui::Key::Num8,
            egui::Key::Num9,
        ];
        let mut want_new = false;
        let mut want_close = false;
        let mut want_reopen = false;
        let mut want_back = false;
        let mut want_forward = false;
        let mut want_next_tab = false;
        let mut want_prev_tab = false;
        let mut want_reload = false;
        let mut want_focus = false;
        let mut want_digit: Option<usize> = None;
        let mut want_stop = false;
        let mut want_history = false;
        let mut want_bookmark = false;
        let mut want_prefs = false;
        let mut want_close_windows = false;
        let mut want_zoom_in = false;
        let mut want_zoom_out = false;
        let mut want_zoom_reset = false;
        let mut want_find = false;
        let mut want_find_next = false;
        let mut want_find_prev = false;
        let mut want_save = false;
        // Select-all / whole-page copy only when no TEXT FIELD owns the
        // keyboard: focused fields keep their own Cmd+A/Cmd+C. `focused()`
        // alone is too broad (a focused button used to swallow the keys);
        // `text_edit_focused` is true only for a focused TextEdit.
        let no_text_focus = !ctx.text_edit_focused();
        // With a floating window open, Esc closes it instead of stopping the
        // load (the window owns the context while it is visible).
        let windows_open = self.windows.any_open();
        // A dropdown open inside the window keeps Esc: egui closes the popup
        // on this frame's key while the popup state (persisted in memory by
        // `Popup`; tooltips excluded) still reports it, so the Preferences
        // dialog must not close along with the menu. Read BEFORE `input_mut`:
        // both borrow the context.
        let popup_open = egui::Popup::is_any_open(ctx);
        // With the document context menu open, Esc belongs to the menu
        // (overlays closes it); never steal it for Stop.
        let menu_open = self.tabs.get(self.active).is_some_and(|t| t.context_open);
        // With the find bar open, Esc belongs to the bar's own ownership slot
        // in the cascade below (it closes there, never stops the load).
        let find_open = self.tabs.get(self.active).is_some_and(|t| t.find.open);
        // egui clears keyboard focus on Esc BEFORE `App::ui` runs, so
        // `no_text_focus` is already true on that frame: ask the tab whether
        // an address field owned the keyboard last frame (ui::omnibox
        // reverts it then) and leave the key alone.
        let address_focused = self
            .tabs
            .get(self.active)
            .is_some_and(|t| t.address_focused);
        // Same race for the inline tile editor: an open bookmark field must
        // receive Esc (it drops the draft) instead of App consuming it.
        let tile_editing = self.tabs.get(self.active).is_some_and(|t| t.tile_editing);
        // A focused bookmark tile owns Alt+Left/Right (its keyboard reorder):
        // Back/Forward must leave those keys alone on the Home grid.
        let tile_focused = self.tabs.get(self.active).is_some_and(|t| t.tile_focused);
        // The omnibox page-info popup owns Esc while it is open
        // (`ui::omnibox` closes it); Stop must not steal the key.
        let site_info_open = self.tabs.get(self.active).is_some_and(Tab::site_info_open);
        // Reset now: this frame's omniboxes (toolbar + home) OR it back in.
        // The find bar (drawn later) reads `esc_elsewhere`: another surface
        // owns the key this frame, so the bar leaves it alone and one Esc
        // never closes the bar AND acts behind it.
        let esc_elsewhere = address_focused
            || tile_editing
            || windows_open
            || site_info_open
            || menu_open
            || popup_open;
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.address_focused = false;
            tab.tile_editing = false;
            tab.find.esc_elsewhere = esc_elsewhere;
        }
        let mut want_select_all = false;
        // In-page find is a document action (Loaded/Licenses only): read here,
        // applied below after the other tab mutations.
        let findable = self
            .tabs
            .get(self.active)
            .is_some_and(|t| matches!(t.state, TabState::Loaded { .. } | TabState::Licenses));
        ctx.input_mut(|i| {
            // Shift chords FIRST: `consume_key` ignores an extra Shift, so
            // Cmd+Shift+T / Ctrl+Shift+Tab would otherwise be eaten by
            // their unshifted forms below.
            want_reopen = i.consume_key(cmd | egui::Modifiers::SHIFT, egui::Key::T);
            want_new = i.consume_key(cmd, egui::Key::T);
            want_prev_tab = i.consume_key(
                egui::Modifiers::CTRL | egui::Modifiers::SHIFT,
                egui::Key::Tab,
            );
            want_next_tab = i.consume_key(egui::Modifiers::CTRL, egui::Key::Tab);
            want_prev_tab |= i.consume_key(egui::Modifiers::CTRL, egui::Key::PageUp);
            want_next_tab |= i.consume_key(egui::Modifiers::CTRL, egui::Key::PageDown);
            // Browser Back/Forward: Alt+Left/Right everywhere; macOS also
            // accepts the system-standard Cmd+[ / Cmd+]. A focused text
            // field keeps Alt+arrows (Option+Left/Right move by word on
            // macOS), and a focused bookmark tile keeps them for its own
            // keyboard reorder.
            let arrows_free = no_text_focus && !tile_editing && !tile_focused;
            want_back = (arrows_free && i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowLeft))
                || (cfg!(target_os = "macos") && i.consume_key(cmd, egui::Key::OpenBracket));
            want_forward = (arrows_free
                && i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowRight))
                || (cfg!(target_os = "macos") && i.consume_key(cmd, egui::Key::CloseBracket));
            want_close = i.consume_key(cmd, egui::Key::W);
            want_reload = i.consume_key(cmd, egui::Key::R)
                || i.consume_key(egui::Modifiers::NONE, egui::Key::F5);
            want_focus = i.consume_key(cmd, egui::Key::L);
            if findable {
                // Like zoom: works even while a field is focused (a browser
                // moves focus into its own find box instead of typing `f`).
                want_find = i.consume_key(cmd, egui::Key::F);
                // Save is a document action too, and like find it must not
                // type an `s` into a focused field.
                want_save = i.consume_key(cmd, egui::Key::S);
            }
            // macOS uses Cmd+Y (`Cmd+H` hides the app); Ctrl+H elsewhere,
            // matching desktop browsers.
            let history_key = if cfg!(target_os = "macos") {
                egui::Key::Y
            } else {
                egui::Key::H
            };
            want_history = i.consume_key(cmd, history_key);
            want_bookmark = i.consume_key(cmd, egui::Key::D);
            want_prefs = i.consume_key(cmd, egui::Key::Comma);
            // Browser zoom: Ctrl/Cmd `+` or `=` (the Plus logical key arrives
            // with Shift on most layouts), `-` and `0`. They work even while
            // a field is focused, like in a browser.
            want_zoom_in =
                i.consume_key(cmd, egui::Key::Plus) || i.consume_key(cmd, egui::Key::Equals);
            want_zoom_out = i.consume_key(cmd, egui::Key::Minus);
            want_zoom_reset = i.consume_key(cmd, egui::Key::Num0);
            if no_text_focus {
                want_select_all = i.consume_key(cmd, egui::Key::A);
            }
            // `F3` steps through find matches when the bar is open (Shift
            // steps back); never typed into a field, so no focus guard.
            // SHIFT FIRST: `consume_key` ignores an extra Shift, so an
            // unshifted check would eat Shift+F3 and advance the cursor.
            if find_open {
                want_find_prev = i.consume_key(egui::Modifiers::SHIFT, egui::Key::F3);
                want_find_next = i.consume_key(egui::Modifiers::NONE, egui::Key::F3);
            }
            // Esc ownership cascade: exactly one surface acts per press. A
            // focused text field keeps the key (handled above and by the
            // omnibox); a popup consumes it; a floating window closes; the
            // context menu and the find bar own it through their own
            // handlers; anything else stops the load.
            if no_text_focus && !menu_open && !address_focused && !tile_editing {
                if windows_open {
                    if !popup_open {
                        want_close_windows =
                            i.consume_key(egui::Modifiers::NONE, egui::Key::Escape);
                    }
                } else if !find_open && !site_info_open {
                    want_stop = i.consume_key(egui::Modifiers::NONE, egui::Key::Escape);
                }
            }
            for (n, key) in digits.iter().enumerate() {
                if want_digit.is_none() && i.consume_key(cmd, *key) {
                    want_digit = Some(n);
                }
            }
        });
        // Captured before ANY tab mutation: a same-frame Ctrl+W must close the
        // tab that was active when the keys were read, not one just opened by
        // Ctrl+H/Ctrl+Y (which inserts and activates a History tab) or
        // selected by Ctrl+1..9 / created by Ctrl+T below.
        let active_before = self.active;
        if want_history {
            self.open_history();
        }
        if want_bookmark {
            self.toggle_bookmark();
        }
        if want_prefs {
            self.windows.toggle_prefs();
        }
        if want_close_windows {
            self.windows.close_windows();
        }
        if want_save {
            // The page on screen is read and written NOW, and it is the tab
            // that was active when the keys were read: a Ctrl+T/Ctrl+H in the
            // same frame activates a different tab afterwards.
            self.save_page_indexed(active_before);
        }
        // Zoom keys change the factor only: `App::ui` applies it to the
        // context before drawing, so the frame responds immediately.
        if want_zoom_in {
            self.zoom = (self.zoom + ZOOM_STEP).clamp(ZOOM_MIN, ZOOM_MAX);
        }
        if want_zoom_out {
            self.zoom = (self.zoom - ZOOM_STEP).clamp(ZOOM_MIN, ZOOM_MAX);
        }
        if want_zoom_reset {
            self.zoom = 1.0;
        }
        if want_reopen {
            self.reopen_closed_tab();
        }
        if want_new {
            self.new_tab();
        }
        if want_focus {
            self.focus_address = true;
        }
        // Find belongs to the tab the keys were read for, not to a tab
        // activated by a same-frame Ctrl+H / Ctrl+Y / Ctrl+T / restore.
        if want_find {
            if let Some(tab) = self.tabs.get_mut(active_before) {
                tab.find.show(tab.doc_generation);
            }
        }
        if want_find_next {
            if let Some(tab) = self.tabs.get_mut(active_before) {
                if tab.find.total > 0 {
                    tab.find.current = (tab.find.current + 1) % tab.find.total;
                    tab.find.scroll_to_current = true;
                }
            }
        }
        if want_find_prev {
            if let Some(tab) = self.tabs.get_mut(active_before) {
                if tab.find.total > 0 {
                    tab.find.current = (tab.find.current + tab.find.total - 1) % tab.find.total;
                    tab.find.scroll_to_current = true;
                }
            }
        }
        // Navigation keys belong to the tab the keys were read for. Using
        // `active_tab_mut()` here would act on a tab opened/selected earlier
        // in this very frame (Ctrl+T/Ctrl+H/Ctrl+1..9), which is the opposite
        // of the `active_before` rule used by save/find/copy below.
        if want_back {
            if let Some(tab) = self.tab_from_keys(active_before) {
                tab.go_back();
            }
        }
        if want_forward {
            if let Some(tab) = self.tab_from_keys(active_before) {
                tab.go_forward();
            }
        }
        if want_reload {
            if let Some(tab) = self.tab_from_keys(active_before) {
                tab.refresh();
            }
        }
        if want_stop {
            // Only meaningful while loading (`stop` is a no-op otherwise).
            if let Some(tab) = self.tab_from_keys(active_before) {
                tab.stop();
            }
        }
        if want_select_all {
            if let Some(tab) = self.tabs.get_mut(active_before) {
                crate::viewer::select_all(ctx, tab);
            }
        }
        // Whole-page copy while the "Select all" highlight is active: the
        // labels hold no native selection then, so egui alone would copy
        // nothing. A real drag selection is left to egui. The document comes
        // from the tab the shortcut was read for, as with find and save.
        if no_text_focus
            && self.tabs.get(active_before).is_some_and(|t| t.selected_all)
            && !crate::viewer::has_label_selection(ctx)
        {
            // Cmd/Ctrl+C arrives as `Event::Copy` (egui-winit maps it there).
            let copy_event = ctx.input_mut(|i| {
                if i.events.iter().any(|e| matches!(e, egui::Event::Copy)) {
                    i.events.retain(|e| !matches!(e, egui::Event::Copy));
                    true
                } else {
                    false
                }
            });
            if copy_event {
                let full = self.tabs.get(active_before).and_then(|t| match &t.state {
                    TabState::Loaded { fetched } => Some(fetched.plain_text.clone()),
                    TabState::Licenses => {
                        crate::licenses::document().map(|doc| doc.plain_text.clone())
                    }
                    _ => None,
                });
                if let Some(full) = full {
                    ctx.copy_text(full);
                    if let Some(tab) = self.tabs.get_mut(active_before) {
                        tab.set_toast("Text copied");
                    }
                }
            }
        }
        if want_close {
            self.close_tab(ctx, active_before);
        }
        if let Some(n) = want_digit {
            self.select_tab(n);
        }
        // Tab cycling after close/digit mutations: Ctrl+Tab walks the list
        // that is actually on screen now, wrapping at either end.
        if want_prev_tab {
            self.cycle_tab(-1);
        }
        if want_next_tab {
            self.cycle_tab(1);
        }
    }
}
