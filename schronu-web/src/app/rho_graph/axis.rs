use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Mark {
    Zero,
    One,
    Peak,
    Trough,
}

pub(super) const CROSSINGS: [(Mark, f64); 2] = [(Mark::Zero, 0.0), (Mark::One, 1.0)];
const MIN_TURN: f64 = 0.1;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Source {
    Overall,
    Single,
    Both,
}

pub(super) type AxisMarks = BTreeMap<(i64, Mark), Source>;

#[derive(Default)]
struct Trend {
    previous: Option<(i64, f64)>,
    start_ratio: f64,
}

impl Trend {
    fn turn(&mut self, from: f64, to: f64) -> Option<Mark> {
        let incoming = from - self.start_ratio;
        let mark = if incoming > 0. && to < from {
            Mark::Peak
        } else if incoming < 0. && to > from {
            Mark::Trough
        } else {
            return None;
        };
        self.start_ratio = from;
        // Account for subtraction rounding at the inclusive 0.1 threshold.
        (incoming.abs() + f64::EPSILON >= MIN_TURN).then_some(mark)
    }
}

#[derive(Default)]
pub(super) struct MarkCollector {
    trends: [Trend; 2],
    pub(super) marks: AxisMarks,
}

impl MarkCollector {
    pub(super) fn observe(
        &mut self,
        elapsed: i64,
        visible_ratios: [f64; 2],
        first_in_path: bool,
        duration: i64,
    ) {
        for ((trend, ratio), source) in self
            .trends
            .iter_mut()
            .zip(visible_ratios)
            .zip([Source::Overall, Source::Single])
        {
            let point = (elapsed, ratio);
            // Only carry a trend across the actual/forecast boundary if the paths touch.
            let Some((time, from)) = trend
                .previous
                .replace(point)
                .filter(|last| !first_in_path || *last == point)
            else {
                trend.start_ratio = ratio;
                continue;
            };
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
            if let Some(mark) = trend.turn(from, ratio) {
                if (1..duration).contains(&time) {
                    record(time / 60, mark);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 反転前の幅だけで山谷を選び小さな折り返しも次の起点にする() {
        let ratios = [
            // An exact 0.1 rise/fall followed by a tiny reversal.
            [0.6, 0.7],
            [0.7, 0.6],
            [0.699, 0.601],
            // Both following legs fall just short of 0.1.
            [0.798999, 0.501001],
            [0.7, 0.6],
        ];
        let mut collector = MarkCollector::default();
        for (i, pair) in ratios.into_iter().enumerate() {
            collector.observe(i as i64 * 60, pair, i == 0, 240);
        }
        assert_eq!(
            collector.marks,
            AxisMarks::from([
                ((1, Mark::Peak), Source::Overall),
                ((1, Mark::Trough), Source::Single),
            ])
        );
    }

    #[test]
    fn 同じ分に異なる秒の山を統合し谷や途切れた区間は独立に扱う() {
        let mut collector = MarkCollector::default();
        for (t, pair, new_path) in [
            (0, [0.5, 0.5], true),
            (120, [0.7, 0.7], false),
            (125, [0.5, 0.7], false),
            (126, [0.55, 0.7], false),
            (165, [0.55, 0.7], false),
            (165, [0.55, 0.6], false),
            // The forecast starts at a different height. No segment joins the paths.
            (165, [1.05, 0.6], true),
            (180, [1.04, 0.59], false),
        ] {
            collector.observe(t, pair, new_path, 180);
        }
        assert_eq!(
            collector.marks,
            AxisMarks::from([
                ((2, Mark::Peak), Source::Both),
                ((2, Mark::Trough), Source::Overall),
            ])
        );
    }
}
