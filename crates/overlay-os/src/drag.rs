//! Decides when a file drag plus the user's trigger key should open the quick wheel.

/// What the watcher thread reports. Coordinates are physical screen pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragEvent {
    Triggered { x: i32, y: i32 },
    Ended,
}

/// What happens over the drop surface. Positions run from -1 to 1 around its centre.
#[derive(Debug, Clone, PartialEq)]
pub enum DropEvent {
    Enter(Vec<std::path::PathBuf>),
    Over(f64, f64),
    Leave,
    Drop(f64, f64),
}

/// Movement that still counts as "holding still".
const STILL_PX: i32 = 12;
/// How many samples in a row the pointer must hold still: about 150 ms at the watcher's pace.
const REST_SAMPLES: u32 = 6;

/// Opens once per key press. A press during the drag opens at once; a key held since before the
/// drag waits until the pointer rests, or the wheel would open where the file still lies.
#[derive(Debug, Default)]
pub(crate) struct DragTracker {
    rest_at: Option<(i32, i32)>,
    rested: u32,
    /// The key has been up at some moment of this drag.
    released: bool,
    fired: bool,
    open: bool,
}

impl DragTracker {
    pub(crate) fn sample(
        &mut self,
        dragging: bool,
        key: bool,
        escape: bool,
        pos: (i32, i32),
    ) -> Option<DragEvent> {
        if !dragging {
            let was_open = self.open;
            *self = Self::default();
            return was_open.then_some(DragEvent::Ended);
        }
        if escape && std::mem::take(&mut self.open) {
            return Some(DragEvent::Ended);
        }
        let still = self.rest_at.is_some_and(|(x, y)| {
            (x - pos.0).abs() <= STILL_PX && (y - pos.1).abs() <= STILL_PX
        });
        if still {
            self.rested += 1;
        } else {
            self.rest_at = Some(pos);
            self.rested = 0;
        }
        if !key {
            self.released = true;
            self.fired = false;
            return None;
        }
        if self.fired || !(self.released || self.rested >= REST_SAMPLES) {
            return None;
        }
        self.fired = true;
        self.open = true;
        Some(DragEvent::Triggered { x: pos.0, y: pos.1 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_once_per_press_and_reports_the_end() {
        let mut t = DragTracker::default();
        assert_eq!(t.sample(true, false, false, (5, 5)), None);
        assert_eq!(t.sample(true, true, false, (6, 5)), Some(DragEvent::Triggered { x: 6, y: 5 }));
        assert_eq!(t.sample(true, true, false, (6, 5)), None);
        assert_eq!(t.sample(true, false, false, (6, 5)), None);
        assert_eq!(t.sample(true, true, false, (6, 5)), Some(DragEvent::Triggered { x: 6, y: 5 }));
        assert_eq!(t.sample(false, true, false, (6, 5)), Some(DragEvent::Ended));
        assert_eq!(t.sample(false, true, false, (6, 5)), None);
    }

    #[test]
    fn a_key_held_before_the_drag_waits_for_a_real_rest() {
        let mut t = DragTracker::default();
        // A slow start looks like resting for a moment. Opening there would lose the wheel as soon
        // as the pointer moves on, and it opens only once per press.
        for x in 0..40 {
            assert_eq!(t.sample(true, true, false, (x * 5, 0)), None, "{x}");
        }
        let rested = (0..=REST_SAMPLES).find(|_| t.sample(true, true, false, (197, 1)).is_some());
        assert!(rested.is_some());
    }

    #[test]
    fn a_press_during_the_drag_opens_at_once_even_while_moving() {
        let mut t = DragTracker::default();
        assert_eq!(t.sample(true, false, false, (0, 0)), None);
        assert_eq!(t.sample(true, true, false, (300, 0)), Some(DragEvent::Triggered { x: 300, y: 0 }));
        assert_eq!(t.sample(true, true, false, (300, 0)), None);
    }

    /// With Alt held Windows takes Esc for switching windows, and the drag never hears of it.
    #[test]
    fn escape_closes_an_open_wheel_for_the_rest_of_the_press() {
        let mut t = DragTracker::default();
        assert_eq!(t.sample(true, false, true, (0, 0)), None);
        assert!(t.sample(true, true, false, (0, 0)).is_some());
        assert_eq!(t.sample(true, true, true, (0, 0)), Some(DragEvent::Ended));
        assert_eq!(t.sample(true, true, false, (0, 0)), None);
        assert_eq!(t.sample(false, true, false, (0, 0)), None);
    }
}
