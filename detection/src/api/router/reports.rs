use serde::Deserialize;

#[derive(Deserialize)]
pub(super) struct StatsQuery {
    from: Option<i64>,
    to: Option<i64>,
}

mod stats;
pub(super) use stats::stats;

mod export_report;
pub(super) use export_report::export_report;
