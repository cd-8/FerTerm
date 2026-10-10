//! Horizontal tab stops.

/// The distance between the stops a terminal starts with.
const INTERVAL: usize = 8;

/// The columns the cursor stops at when tabbing.
pub(super) struct TabStops {
    stops: Vec<bool>,
}

impl TabStops {
    /// The default stops for a screen `cols` wide: one every eight columns.
    pub fn new(cols: usize) -> Self {
        let mut tabs = Self { stops: Vec::new() };
        tabs.resize(cols);
        tabs
    }

    /// Adapts to a new screen width. Existing stops are kept and columns that
    /// are new get the default ones.
    pub fn resize(&mut self, cols: usize) {
        let old = self.stops.len();
        self.stops.truncate(cols);
        self.stops
            .extend((old..cols).map(|col| col % INTERVAL == 0));
    }

    pub fn set(&mut self, col: usize) {
        if let Some(stop) = self.stops.get_mut(col) {
            *stop = true;
        }
    }

    pub fn clear(&mut self, col: usize) {
        if let Some(stop) = self.stops.get_mut(col) {
            *stop = false;
        }
    }

    pub fn clear_all(&mut self) {
        self.stops.fill(false);
    }

    /// The nearest stop right of `col`, or the last column when there is none.
    pub fn next(&self, col: usize) -> usize {
        let last = self.stops.len().saturating_sub(1);
        (col + 1..=last).find(|&c| self.stops[c]).unwrap_or(last)
    }

    /// The nearest stop left of `col`, or the first column when there is none.
    pub fn previous(&self, col: usize) -> usize {
        (0..col.min(self.stops.len()))
            .rev()
            .find(|&c| self.stops[c])
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_stops_are_eight_columns_apart() {
        let tabs = TabStops::new(20);
        assert_eq!(tabs.next(0), 8);
        assert_eq!(tabs.next(7), 8);
        assert_eq!(tabs.next(8), 16);
        assert_eq!(tabs.next(16), 19);
        assert_eq!(tabs.next(19), 19);
        assert_eq!(tabs.previous(19), 16);
        assert_eq!(tabs.previous(16), 8);
        assert_eq!(tabs.previous(3), 0);
        assert_eq!(tabs.previous(0), 0);
    }

    #[test]
    fn stops_can_be_set_and_cleared() {
        let mut tabs = TabStops::new(20);
        tabs.set(3);
        tabs.clear(8);
        assert_eq!(tabs.next(0), 3);
        assert_eq!(tabs.next(3), 16);
        tabs.clear_all();
        assert_eq!(tabs.next(0), 19);
        assert_eq!(tabs.previous(19), 0);
    }

    #[test]
    fn widening_adds_default_stops_and_keeps_the_others() {
        let mut tabs = TabStops::new(10);
        tabs.set(3);
        tabs.clear(8);
        tabs.resize(20);
        assert_eq!(tabs.next(0), 3);
        assert_eq!(tabs.next(3), 16);
        tabs.resize(2);
        assert_eq!(tabs.next(0), 1);
    }
}
