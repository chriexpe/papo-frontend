//! Which bytes of a streamed representation are on disk: disjoint, sorted half-open spans.
//! Pure; writing the bytes is the pump's.

/// The spans of a file written so far, each `[start, end)`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Coverage {
    spans: Vec<(u64, u64)>,
}

impl Coverage {
    /// `[start, end)` is written.
    pub(super) fn insert(&mut self, start: u64, end: u64) {
        if start >= end {
            return;
        }
        let (mut start, mut end) = (start, end);
        // Spans touching or overlapping the new one merge into it.
        self.spans.retain(|&(from, to)| {
            if to < start || from > end {
                return true;
            }
            start = start.min(from);
            end = end.max(to);
            false
        });
        let at = self.spans.partition_point(|&(from, _)| from < start);
        self.spans.insert(at, (start, end));
    }

    /// Whether every byte of `[start, end)` is written.
    pub(super) fn covers(&self, start: u64, end: u64) -> bool {
        start >= end
            || self
                .spans
                .iter()
                .any(|&(from, to)| from <= start && end <= to)
    }

    /// The end of the span holding byte `at`, when one does.
    pub(super) fn end_of(&self, at: u64) -> Option<u64> {
        self.spans
            .iter()
            .find(|&&(from, to)| from <= at && at < to)
            .map(|&(_, to)| to)
    }

    /// Whether the whole of a `total`-byte file is written.
    pub(super) fn complete(&self, total: u64) -> bool {
        total > 0 && self.spans == [(0, total)]
    }
}

#[cfg(test)]
mod tests {
    use super::Coverage;

    #[test]
    fn spans_merge_and_answer_what_is_written() {
        let mut coverage = Coverage::default();
        coverage.insert(0, 10);
        coverage.insert(90, 100);
        assert!(coverage.covers(2, 8));
        assert!(!coverage.covers(5, 15));
        assert_eq!(coverage.end_of(4), Some(10));
        assert_eq!(coverage.end_of(10), None);
        assert!(!coverage.complete(100));
        // A seek filled the middle, touching both sides: one span.
        coverage.insert(10, 90);
        assert!(coverage.complete(100));
        assert!(coverage.covers(0, 100));
    }

    #[test]
    fn an_overlapping_write_extends_a_span_once() {
        let mut coverage = Coverage::default();
        coverage.insert(20, 30);
        coverage.insert(25, 40);
        coverage.insert(5, 21);
        assert_eq!(coverage.spans, [(5, 40)]);
        coverage.insert(50, 50);
        assert_eq!(coverage.spans, [(5, 40)], "an empty write changes nothing");
    }
}
