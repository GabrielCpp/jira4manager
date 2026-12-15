use super::{AppModel, Cmd, timer};

impl AppModel {
    pub(super) fn set_candidate_text(&mut self, typed: &str) -> Vec<Cmd> {
        let stamp = self.next_generation();
        let Some(picker) = self.picker_mut() else {
            return Vec::new();
        };
        let text = typed.replace(['\r', '\n'], " ");
        if text == picker.text {
            return Vec::new();
        }
        picker.text = text;
        picker.run.tick();
        timer(Some(picker.pause.restart(stamp)))
    }

    pub(super) fn candidate_pause_ended(&mut self, generation: u64) -> Option<Vec<Cmd>> {
        let ended = self
            .picker_mut()
            .is_some_and(|picker| picker.pause.ends(generation));
        ended.then(|| self.send_candidate_text())
    }

    pub(super) fn send_candidate_text(&mut self) -> Vec<Cmd> {
        let Some(picker) = self.picker_mut() else {
            return Vec::new();
        };
        let sent = picker.sent();
        picker.pause.stop();
        if picker.run.holds(&sent) {
            picker.run.stop();
            picker.land_restart();
            self.settle_attach_highlight();
            return Vec::new();
        }
        picker.run.send(&sent);
        self.restart_candidates()
    }

    pub(super) fn clear_candidate_text(&mut self) -> Vec<Cmd> {
        let Some(picker) = self.picker_mut() else {
            return Vec::new();
        };
        if picker.text.is_empty() && picker.run.answered().is_empty() && !picker.run.in_flight() {
            return Vec::new();
        }
        picker.text.clear();
        picker.revision += 1;
        self.send_candidate_text()
    }
}
