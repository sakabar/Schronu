use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Mark {
    Zero,
    One,
}

pub(super) const CROSSINGS: [(Mark, f64); 2] = [(Mark::Zero, 0.0), (Mark::One, 1.0)];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Source {
    Overall,
    Single,
    Both,
}

pub(super) type AxisMarks = BTreeMap<(i64, Mark), Source>;

#[derive(Default)]
pub(super) struct MarkCollector {
    previous: [Option<(i64, f64)>; 2],
    pub(super) marks: AxisMarks,
}

impl MarkCollector {
    pub(super) fn observe(&mut self, elapsed: i64, visible_ratios: [f64; 2], first_in_path: bool) {
        for ((previous, ratio), source) in self
            .previous
            .iter_mut()
            .zip(visible_ratios)
            .zip([Source::Overall, Source::Single])
        {
            let point = (elapsed, ratio);
            let last = previous.replace(point);
            if first_in_path {
                continue;
            }
            let Some((time, from)) = last else { continue };
            if from == ratio {
                continue;
            }
            let mut record = |minute, mark| {
                self.marks
                    .entry((minute, mark))
                    .and_modify(|prior| {
                        if *prior != source {
                            *prior = Source::Both;
                        }
                    })
                    .or_insert(source);
            };
            for (mark, level) in CROSSINGS {
                let fraction = (level - from) / (ratio - from);
                if (0.0..=1.0).contains(&fraction) {
                    let seconds = time as f64 + fraction * (elapsed - time) as f64;
                    record((seconds / 60.).floor() as i64, mark);
                }
            }
        }
    }
}
