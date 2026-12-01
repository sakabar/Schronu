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
const MIN_REVERSAL_SECONDS: i64 = 60;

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
    rising: Option<bool>,
    pending_turn: Option<(i64, f64)>,
}

impl Trend {
    fn turn(&mut self, (time, from): (i64, f64), (elapsed, to): (i64, f64)) -> Option<(i64, Mark)> {
        if from != to {
            let rising = to > from;
            if *self.rising.get_or_insert(rising) == rising {
                self.pending_turn = None;
                return None;
            }
            self.pending_turn.get_or_insert((time, from));
        }
        // A plateau holds a reversal. A return to the old direction discards it.
        let (pivot_time, pivot_ratio) = self.pending_turn?;
        if elapsed - pivot_time < MIN_REVERSAL_SECONDS {
            return None;
        }
        let was_rising = self.rising?;
        let (mark, incoming) = if was_rising {
            (Mark::Peak, pivot_ratio - self.start_ratio)
        } else {
            (Mark::Trough, self.start_ratio - pivot_ratio)
        };
        self.start_ratio = pivot_ratio;
        self.rising = Some(!was_rising);
        self.pending_turn = None;
        // Account for subtraction rounding at the inclusive 0.1 threshold.
        (incoming + f64::EPSILON >= MIN_TURN).then_some((pivot_time, mark))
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
                *trend = Trend {
                    previous: Some(point),
                    start_ratio: ratio,
                    ..Trend::default()
                };
                continue;
            };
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
            if let Some((pivot_time, mark)) = trend.turn((time, from), point) {
                if (1..duration).contains(&pivot_time) {
                    record(pivot_time / 60, mark);
                }
            }
            if from == ratio {
                continue;
            }
            for (mark, level) in CROSSINGS {
                if mark == Mark::One && (from >= level || ratio < level) {
                    continue;
                }
                let fraction = (level - from) / (ratio - from);
                if (0.0..=1.0).contains(&fraction) {
                    let seconds = time as f64 + fraction * (elapsed - time) as f64;
                    record((seconds / 60.).floor() as i64, mark);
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
            (165, [0.5, 0.7], false),
            (165, [0.5, 0.6], false),
            (185, [0.49, 0.59], false),
            (245, [0.55, 0.55], false),
            // The forecast starts at a different height. No segment joins the paths.
            (245, [1.05, 0.55], true),
            (305, [1.04, 0.54], false),
        ] {
            collector.observe(t, pair, new_path, 305);
        }
        assert_eq!(
            collector.marks,
            AxisMarks::from([
                ((2, Mark::Peak), Source::Both),
                ((3, Mark::Trough), Source::Overall),
            ])
        );
    }

    #[test]
    fn 一の印は下から達した系列だけを表示分ごとにまとめる() {
        let mut collector = MarkCollector::default();
        for (t, pair) in [
            (0, [0.98, 1.02]),
            (60, [1.0, 1.0]),
            (120, [1.0, 0.98]),
            (180, [1.02, 0.98]),
            (240, [0.98, 0.98]),
            (270, [0.98, 1.02]),
            (300, [0.98, 0.98]),
            (360, [1.0, 1.0]),
        ] {
            collector.observe(t, pair, t == 0, 360);
        }
        assert_eq!(
            collector.marks,
            AxisMarks::from([
                ((1, Mark::One), Source::Overall),
                ((4, Mark::One), Source::Single),
                ((6, Mark::One), Source::Both),
            ])
        );
    }

    #[test]
    fn 山も谷も一分を待ち交点は即時に記録する() {
        let mut collector = MarkCollector::default();
        for (t, pair) in [
            (0, [0.8, 0.3]),
            (125, [1.05, 0.0]),
            (125, [0.9, 0.2]),
            (184, [0.9, 0.2]),
        ] {
            collector.observe(t, pair, t == 0, 185);
        }
        assert_eq!(
            collector.marks,
            AxisMarks::from([
                ((1, Mark::One), Source::Overall),
                ((2, Mark::Zero), Source::Single),
            ])
        );
        collector.observe(185, [0.9, 0.2], false, 185);
        assert_eq!(
            collector.marks.get(&(2, Mark::Peak)),
            Some(&Source::Overall)
        );
        assert_eq!(
            collector.marks.get(&(2, Mark::Trough)),
            Some(&Source::Single)
        );
    }
}
