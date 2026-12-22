use crate::model::{Chart, ChartSeries};

/// A value axis's ends and the step between its labels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scale {
    pub min: f64,
    pub max: f64,
    pub step: f64,
}

impl Scale {
    pub fn new(min: f64, max: f64, step: f64) -> Self {
        Self { min, max, step }
    }
}

/// Pintura's automatic value axis, matching `AxisScale.cs` 1:1.
pub struct AxisScale;

impl AxisScale {
    pub fn of(
        chart: &Chart,
        secondary: bool,
        min: Option<f64>,
        max: Option<f64>,
        step: Option<f64>,
    ) -> Scale {
        let (low, high) = Self::extent(chart, secondary);
        let exact = chart.grouping() == "percent_stacked" && !secondary;
        Self::fit(
            if exact { low } else { low * 1.05 },
            if exact { high } else { high * 1.05 },
            min,
            max,
            step,
        )
    }

    pub fn fit(
        low: f64,
        high: f64,
        min: Option<f64>,
        max: Option<f64>,
        step: Option<f64>,
    ) -> Scale {
        let low = min.unwrap_or(low);
        let mut high = max.unwrap_or(high);
        if high <= low {
            high = low + 1.0;
        }
        let unit = step.unwrap_or_else(|| Self::step(low, high));
        let first = min.unwrap_or_else(|| Self::tidy(Self::tidy(low / unit).floor() * unit));
        let last = max.unwrap_or_else(|| Self::tidy(Self::tidy(high / unit).ceil() * unit));
        Scale::new(first, last, unit)
    }

    /// Of the candidates giving five to ten steps over the range, the one nearest seven and a half,
    /// the smaller on a tie; with none, the one nearest five.
    pub fn step(low: f64, high: f64) -> f64 {
        let range = high - low;
        let power = range.log10().round_ties_even() as i32;
        let candidates = [
            5.0 * 10_f64.powi(power - 2),
            10_f64.powi(power - 1),
            2.0 * 10_f64.powi(power - 1),
            5.0 * 10_f64.powi(power - 1),
        ];
        let fitting: Vec<f64> = candidates
            .iter()
            .copied()
            .filter(|&c| {
                let ratio = range / c;
                (5.0 - 1e-9..=10.0 + 1e-9).contains(&ratio)
            })
            .collect();

        let best = if !fitting.is_empty() {
            *fitting
                .iter()
                .min_by(|&&a, &&b| {
                    let da = ((range / a - 7.5).abs() * 1e9).round_ties_even() / 1e9;
                    let db = ((range / b - 7.5).abs() * 1e9).round_ties_even() / 1e9;
                    da.total_cmp(&db)
                })
                .unwrap()
        } else {
            *candidates
                .iter()
                .min_by(|&&a, &&b| {
                    let da = (range / a - 5.0).abs();
                    let db = (range / b - 5.0).abs();
                    da.total_cmp(&db)
                })
                .unwrap()
        };
        Self::tidy(best)
    }

    pub fn power_point(
        chart: &Chart,
        secondary: bool,
        min: Option<f64>,
        max: Option<f64>,
        step: Option<f64>,
    ) -> Scale {
        let ends = Self::ends(chart, secondary, true);
        if chart.grouping() == "percent_stacked" && !secondary {
            let low = if ends.iter().any(|&e| e < 0.0) { -1.0 } else { 0.0 };
            return Self::fit(low, 1.0, min, max, step);
        }
        let mut data_min = ends.iter().copied().reduce(f64::min).unwrap_or(0.0);
        let mut data_max = ends.iter().copied().reduce(f64::max).unwrap_or(0.0);
        if data_min == data_max {
            data_min = 0.0_f64.min(data_min);
            data_max = 0.0_f64.max(data_max);
        }
        let range = data_max - data_min;
        let low = if data_min >= 0.0 {
            if range == 0.0 || range / data_max > 1.0 / 6.0 {
                0.0
            } else {
                0.0_f64.max(data_min - range / 2.0)
            }
        } else {
            data_min - range * 0.05
        };
        let high = if data_max <= 0.0 {
            if range == 0.0 || range / -data_min > 1.0 / 6.0 {
                0.0
            } else {
                0.0_f64.min(data_max + range / 2.0)
            }
        } else {
            data_max + range * 0.05
        };
        Self::fit(low, high, min, max, step)
    }

    pub fn extent(chart: &Chart, secondary: bool) -> (f64, f64) {
        let ends = Self::ends(chart, secondary, false);
        if chart.grouping() == "percent_stacked" && !secondary {
            let low = if ends.iter().any(|&e| e < 0.0) { -1.0 } else { 0.0 };
            return (low, 1.0);
        }
        let min = ends.iter().copied().reduce(f64::min).unwrap_or(0.0).min(0.0);
        let max = ends.iter().copied().reduce(f64::max).unwrap_or(0.0).max(0.0);
        (min, max)
    }

    fn ends(chart: &Chart, secondary: bool, power_point: bool) -> Vec<f64> {
        if chart.chart_type == "waterfall" {
            if secondary {
                return Vec::new();
            }
            return chart
                .bars()
                .into_iter()
                .flatten()
                .flat_map(|(from, to)| [from, to])
                .collect();
        }
        let family = chart.family();
        let grouping = chart.grouping();

        let series_type = |series: &ChartSeries| -> &str {
            chart
                .series_options
                .get(&series.name)
                .and_then(|o| o.series_type.as_deref())
                .unwrap_or(family)
        };
        let is_secondary = |series: &ChartSeries| -> bool {
            chart
                .series_options
                .get(&series.name)
                .and_then(|o| o.axis.as_deref())
                == Some("secondary")
        };
        let stacks = |series: &ChartSeries| -> bool {
            let t = series_type(series);
            grouping != "clustered"
                && (t == family || (power_point && t == "total" && family == "bar"))
        };

        let own: Vec<&ChartSeries> = chart
            .series
            .iter()
            .filter(|s| {
                is_secondary(s) == secondary && (power_point || series_type(s) != "total")
            })
            .collect();

        let percent = grouping == "percent_stacked";
        let count = chart.categories.len();
        let mut sizes = vec![0.0_f64; count];
        for series in own.iter().copied().filter(|s| stacks(s)) {
            for point in 0..count.min(series.values.len()) {
                sizes[point] += series.values[point].unwrap_or(0.0).abs();
            }
        }

        let mut ends = Vec::new();
        let mut above = vec![0.0_f64; count];
        let mut below = vec![0.0_f64; count];
        for series in own {
            let is_stacked = stacks(series);
            for (point, raw_opt) in series.values.iter().enumerate() {
                let Some(raw) = *raw_opt else {
                    continue;
                };
                let mut end = raw;
                if is_stacked && point < count {
                    let value = if percent {
                        if sizes[point] == 0.0 {
                            0.0
                        } else {
                            raw / sizes[point]
                        }
                    } else {
                        raw
                    };
                    let side = if family == "line" || value >= 0.0 {
                        &mut above
                    } else {
                        &mut below
                    };
                    side[point] += value;
                    end = side[point];
                }
                ends.push(end);
            }
        }
        ends
    }

    pub fn tidy(value: f64) -> f64 {
        if value == 0.0 {
            return 0.0;
        }
        let s = format!("{:.11e}", value);
        let parsed = s.parse::<f64>().unwrap_or(value);
        if parsed == 0.0 { 0.0 } else { parsed }
    }
}
