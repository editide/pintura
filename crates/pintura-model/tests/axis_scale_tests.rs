use pintura_model::{AxisScale, Chart, ChartSeries, ChartSeriesOptions, Scale};

fn make_chart(chart_type: &str, series: &[(&str, &[Option<f64>])]) -> Chart {
    let categories = (0..series[0].1.len()).map(|i| i.to_string()).collect();
    let series = series
        .iter()
        .map(|(name, values)| ChartSeries {
            name: (*name).to_string(),
            values: values.to_vec(),
        })
        .collect();
    Chart {
        chart_type: chart_type.to_string(),
        categories,
        series,
        ..Default::default()
    }
}

#[test]
fn a_stack_scales_from_zero_to_its_end_with_headroom_in_whole_steps() {
    let chart = make_chart(
        "stacked_bar",
        &[
            ("A", &[Some(830.0)]),
            ("B", &[Some(24.5)]),
            ("C", &[Some(66.18)]),
        ],
    );
    let scale = AxisScale::of(&chart, false, None, None, None);
    assert_eq!(scale, Scale::new(0.0, 1000.0, 100.0));
}

#[test]
fn a_total_leaves_the_axis_to_its_stack() {
    let mut chart = make_chart(
        "stacked_bar",
        &[
            ("A", &[Some(830.0)]),
            ("B", &[Some(90.68)]),
            ("Total", &[Some(920.68)]),
        ],
    );
    chart.series_options.insert(
        "Total".to_string(),
        ChartSeriesOptions {
            series_type: Some("total".to_string()),
            ..Default::default()
        },
    );
    let scale = AxisScale::of(&chart, false, None, None, None);
    assert_eq!(scale, Scale::new(0.0, 1000.0, 100.0));
}

#[test]
fn negatives_take_headroom_below_zero_on_the_same_step() {
    let chart = make_chart(
        "clustered_column",
        &[
            ("Space", &[Some(3796.0), Some(4086.0)]),
            ("AI", &[Some(2620.0), Some(-1237.0)]),
        ],
    );
    let scale = AxisScale::of(&chart, false, None, None, None);
    assert_eq!(scale, Scale::new(-2000.0, 5000.0, 1000.0));
}

#[test]
fn a_percent_stack_runs_to_one_exactly() {
    let chart = make_chart(
        "percent_stacked_column",
        &[
            ("A", &[Some(3.0), Some(1.0)]),
            ("B", &[Some(1.0), Some(3.0)]),
        ],
    );
    let scale = AxisScale::of(&chart, false, None, None, None);
    assert_eq!(scale, Scale::new(0.0, 1.0, 0.1));
}

#[test]
fn a_fixed_end_or_step_is_kept_and_the_rest_fit_around_it() {
    let chart = make_chart("line", &[("A", &[Some(12.0), Some(540.0)])]);
    let fixed_max = AxisScale::of(&chart, false, None, Some(800.0), None);
    let fixed_step = AxisScale::of(&chart, false, None, None, Some(150.0));
    assert_eq!(fixed_max, Scale::new(0.0, 800.0, 100.0));
    assert_eq!(fixed_step, Scale::new(0.0, 600.0, 150.0));
}

#[test]
fn powerpoints_automatic_axis_lifts_off_zero_when_every_stack_end_sits_near_the_top() {
    let chart = make_chart(
        "stacked_bar",
        &[
            ("A", &[Some(830.0)]),
            ("B", &[Some(24.5)]),
            ("C", &[Some(66.18)]),
        ],
    );
    let scale = AxisScale::power_point(&chart, false, None, None, None);
    assert_eq!(scale, Scale::new(780.0, 940.0, 20.0));
}

#[test]
fn powerpoints_automatic_axis_counts_a_total_on_bars_as_one_more_segment() {
    let mut chart = make_chart(
        "stacked_bar",
        &[
            ("A", &[Some(830.0)]),
            ("B", &[Some(90.68)]),
            ("Total", &[Some(920.68)]),
        ],
    );
    chart.series_options.insert(
        "Total".to_string(),
        ChartSeriesOptions {
            series_type: Some("total".to_string()),
            ..Default::default()
        },
    );
    let scale = AxisScale::power_point(&chart, false, None, None, None);
    assert_eq!(scale, Scale::new(0.0, 2000.0, 200.0));
}

#[test]
fn an_axis_with_nothing_on_it_runs_from_zero_to_one() {
    let chart = make_chart("clustered_column", &[("A", &[Some(0.0), None])]);
    let scale = AxisScale::of(&chart, false, None, None, None);
    assert_eq!(scale, Scale::new(0.0, 1.0, 0.1));
}

#[test]
fn a_waterfall_scales_to_the_highest_and_lowest_level_its_bars_reach() {
    let mut chart = make_chart(
        "waterfall",
        &[("Value", &[Some(100.0), Some(820.0), Some(-1100.0), Some(-150.0)])],
    );
    chart.totals.push("3".to_string());
    let scale = AxisScale::of(&chart, false, None, None, None);
    assert_eq!(scale, Scale::new(-200.0, 1000.0, 200.0));
}
