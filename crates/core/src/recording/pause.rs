//! Pause as timestamp surgery: frames captured while paused are dropped and later
//! ones shifted back. Audio and video use the same intervals, so sync holds.

#[derive(Debug, Default)]
pub struct PauseLog {
    closed: Vec<(u64, u64)>,
    open: Option<u64>,
}

impl PauseLog {
    pub fn pause(&mut self, now: u64) {
        self.open.get_or_insert(now);
    }

    pub fn resume(&mut self, now: u64) {
        if let Some(start) = self.open.take() {
            self.closed.push((start, now.max(start)));
        }
    }

    pub fn is_paused(&self) -> bool {
        self.open.is_some()
    }

    /// How far to shift a buffer captured at `time`, or `None` to drop it.
    pub fn offset(&self, time: u64) -> Option<u64> {
        if self.open.is_some_and(|start| time >= start) {
            return None;
        }
        let mut offset = 0;
        for &(start, end) in &self.closed {
            if time >= end {
                offset += end - start;
            } else if time >= start {
                return None;
            }
        }
        Some(offset)
    }

    /// Total paused time up to `now`.
    pub fn total(&self, now: u64) -> u64 {
        let closed: u64 = self.closed.iter().map(|(s, e)| e - s).sum();
        closed + self.open.map_or(0, |s| now.saturating_sub(s))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_and_shifts() {
        let mut log = PauseLog::default();
        assert_eq!(log.offset(5), Some(0));
        log.pause(10);
        log.pause(12);
        assert_eq!(log.offset(9), Some(0));
        assert_eq!(log.offset(11), None);
        log.resume(20);
        assert_eq!(log.offset(15), None);
        assert_eq!(log.offset(20), Some(10));
        log.pause(30);
        log.resume(35);
        assert_eq!(log.offset(40), Some(15));
        assert_eq!(log.total(40), 15);
    }
}
