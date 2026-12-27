//! A map from ranges of codes to values.

use std::collections::BTreeMap;

/// A later range replaces what it covers of the earlier ones.
#[derive(Debug)]
pub(super) struct RangeMap<T> {
    /// First code of a range, with its last code and value.
    ranges: BTreeMap<u32, (u32, T)>,
}

impl<T> Default for RangeMap<T> {
    fn default() -> Self {
        Self {
            ranges: BTreeMap::new(),
        }
    }
}

impl<T: Clone> RangeMap<T> {
    pub fn is_empty(&self) -> bool {
        self.ranges.is_empty()
    }

    pub fn insert(&mut self, first: u32, last: u32, value: T) {
        if last < first {
            return;
        }
        if self
            .ranges
            .last_key_value()
            .is_none_or(|(_, (end, _))| *end < first)
        {
            // Most tables are in order.
            self.ranges.insert(first, (last, value));
            return;
        }
        // What an earlier range has before and after the new one stays.
        if let Some((_, (end, old))) = self.ranges.range_mut(..first).next_back() {
            let (old_end, old) = (*end, old.clone());
            *end = old_end.min(first - 1);
            if old_end > last {
                self.ranges.insert(last + 1, (old_end, old));
            }
        }
        while let Some((&start, _)) = self.ranges.range(first..=last).next() {
            if let Some((end, old)) = self.ranges.remove(&start)
                && end > last
            {
                self.ranges.insert(last + 1, (end, old));
            }
        }
        self.ranges.insert(first, (last, value));
    }

    pub fn get(&self, code: u32) -> Option<&T> {
        let (_, (last, value)) = self.ranges.range(..=code).next_back()?;
        (code <= *last).then_some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::RangeMap;
    use rstest::rstest;

    #[rstest]
    #[case::apart(&[(1, 2, 'a'), (4, 5, 'b')], "-aa-bb-")]
    #[case::inside(&[(0, 5, 'a'), (2, 3, 'b')], "aabbaa-")]
    #[case::over_the_start(&[(2, 5, 'a'), (0, 3, 'b')], "bbbbaa-")]
    #[case::over_the_end(&[(0, 3, 'a'), (2, 5, 'b')], "aabbbb-")]
    #[case::over_all(&[(1, 1, 'a'), (3, 4, 'b'), (0, 5, 'c')], "cccccc-")]
    #[case::same_range(&[(1, 3, 'a'), (1, 3, 'b')], "-bbb---")]
    #[case::to_the_last_code(&[(5, u32::MAX, 'a'), (6, u32::MAX, 'b')], "-----ab")]
    #[case::backwards(&[(3, 1, 'a')], "-------")]
    fn a_later_range_wins(#[case] ranges: &[(u32, u32, char)], #[case] expected: &str) {
        let mut map = RangeMap::default();
        for &(first, last, value) in ranges {
            map.insert(first, last, value);
        }
        let values: String = (0..7).map(|code| *map.get(code).unwrap_or(&'-')).collect();
        assert_eq!(values, expected);
    }
}
