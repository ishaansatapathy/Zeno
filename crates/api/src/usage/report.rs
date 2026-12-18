use chrono::{DateTime, NaiveDate, Utc};
use sqlx::PgExecutor;
use uuid::Uuid;

/// `YYYY-MM` as the first day of that month and of the next. Nothing else is accepted: not `2026-1`, not a date.
pub fn parse_month(raw: &str) -> Option<(NaiveDate, NaiveDate)> {
    if raw.len() != 7 || raw.as_bytes()[4] != b'-' {
        return None;
    }
    let year: i32 = raw[..4].parse().ok()?;
    let month: u32 = raw[5..].parse().ok()?;
    if !raw[..4].bytes().all(|b| b.is_ascii_digit())
        || !raw[5..].bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let first = NaiveDate::from_ymd_opt(year, month, 1)?;
    let next = if month == 12 {
        NaiveDate::from_ymd_opt(year + 1, 1, 1)?
    } else {
        NaiveDate::from_ymd_opt(year, month + 1, 1)?
    };
    Some((first, next))
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Month {
    pub as_of: Option<DateTime<Utc>>,
    pub watch_seconds: i64,
    pub transcode_media_seconds: i64,
    pub storage_bytes_latest: i64,
    pub storage_bytes_peak: i64,
    pub videos_latest: i64,
    pub daily: Vec<Day>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Day {
    pub day: NaiveDate,
    pub watch_seconds: i64,
    pub storage_bytes: i64,
    pub videos: i64,
    pub transcode_media_seconds: i64,
}

#[derive(sqlx::FromRow)]
struct Row {
    day: NaiveDate,
    metric: String,
    quantity: i64,
    computed_at: DateTime<Utc>,
}

/// One creator's rows for a month, folded into totals. A day with nothing to report has no row, and shows as no day.
pub async fn month<'e>(
    db: impl PgExecutor<'e>,
    owner: Uuid,
    first: NaiveDate,
    next: NaiveDate,
) -> Result<Month, sqlx::Error> {
    let rows: Vec<Row> = sqlx::query_as(
        "select day, metric, quantity, computed_at from usage_daily \
         where owner_id = $1 and day >= $2 and day < $3 order by day, metric",
    )
    .bind(owner)
    .bind(first)
    .bind(next)
    .fetch_all(db)
    .await?;
    Ok(fold(rows))
}

fn fold(rows: Vec<Row>) -> Month {
    let mut month = Month::default();
    for row in rows {
        month.as_of = month.as_of.max(Some(row.computed_at));
        if month.daily.last().map(|d| d.day) != Some(row.day) {
            month.daily.push(Day {
                day: row.day,
                ..Day::default()
            });
        }
        let day = month.daily.last_mut().expect("just pushed");
        match row.metric.as_str() {
            "watch_seconds" => {
                day.watch_seconds = row.quantity;
                month.watch_seconds += row.quantity;
            }
            "transcode_media_seconds" => {
                day.transcode_media_seconds = row.quantity;
                month.transcode_media_seconds += row.quantity;
            }
            "storage_bytes" => {
                day.storage_bytes = row.quantity;
                month.storage_bytes_peak = month.storage_bytes_peak.max(row.quantity);
            }
            "videos" => day.videos = row.quantity,
            _ => {}
        }
    }
    // Days come in order, so the last day that has a storage figure is the latest one.
    if let Some(last) = month
        .daily
        .iter()
        .rev()
        .find(|d| d.storage_bytes > 0 || d.videos > 0)
    {
        month.storage_bytes_latest = last.storage_bytes;
        month.videos_latest = last.videos;
    }
    month
}

/// Where the month is heading at the pace so far, for the month that is still going: the total so far, spread over the
/// days that have begun (today counts as a whole day, so early in a day this is low). Not given until three days have
/// begun: one or two say too little to stretch to thirty.
pub fn projection(total: i64, first: NaiveDate, next: NaiveDate, today: NaiveDate) -> Option<i64> {
    if today < first || today >= next {
        return None;
    }
    let elapsed = i128::from((today - first).num_days() + 1);
    let length = i128::from((next - first).num_days());
    if elapsed < 3 {
        return None;
    }
    i64::try_from(i128::from(total) * length / elapsed).ok()
}

#[derive(Debug, PartialEq, Eq)]
pub struct Alert {
    pub metric: &'static str,
    /// `warning` from 80% of the limit, `limit` from 100%.
    pub level: &'static str,
    pub used: i64,
    pub limit: i64,
    pub percent: i64,
}

pub fn alert(metric: &'static str, used: i64, limit: i64) -> Option<Alert> {
    let percent = if limit == 0 {
        if used > 0 {
            100
        } else {
            return None;
        }
    } else {
        i64::try_from(i128::from(used.max(0)) * 100 / i128::from(limit)).unwrap_or(i64::MAX)
    };
    let level = match percent {
        100.. => "limit",
        80..=99 => "warning",
        _ => return None,
    };
    Some(Alert {
        metric,
        level,
        used,
        limit,
        percent,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn a_month_is_exactly_year_dash_month() {
        assert_eq!(
            parse_month("2026-12"),
            Some((date(2026, 12, 1), date(2027, 1, 1)))
        );
        assert_eq!(
            parse_month("2026-02"),
            Some((date(2026, 2, 1), date(2026, 3, 1)))
        );
        for bad in [
            "",
            "2026-1",
            "2026-13",
            "2026-00",
            "2026-12-01",
            "26-12",
            "2026/12",
            "2026-1a",
            "+026-12",
            "２０２６-12",
        ] {
            assert_eq!(parse_month(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_projection_stretches_the_pace_so_far_over_the_whole_month() {
        let (first, next) = parse_month("2026-12").unwrap();
        // 10 days in with 100 a day so far: 3100 for the 31 days.
        assert_eq!(
            projection(1000, first, next, date(2026, 12, 10)),
            Some(3100)
        );
        // Too early to say anything, and the wrong month.
        assert_eq!(projection(1000, first, next, date(2026, 12, 2)), None);
        assert_eq!(projection(1000, first, next, date(2027, 1, 5)), None);
        assert_eq!(projection(1000, first, next, date(2026, 11, 30)), None);
        // The last day of the month is the whole month.
        assert_eq!(
            projection(3100, first, next, date(2026, 12, 31)),
            Some(3100)
        );
        // A huge total does not wrap.
        assert_eq!(projection(i64::MAX, first, next, date(2026, 12, 3)), None);
    }

    #[test]
    fn alerts_begin_at_eighty_percent_and_say_limit_at_a_hundred() {
        assert_eq!(alert("videos", 79, 100), None);
        assert_eq!(alert("videos", 80, 100).unwrap().level, "warning");
        assert_eq!(alert("videos", 99, 100).unwrap().level, "warning");
        let full = alert("videos", 100, 100).unwrap();
        assert_eq!((full.level, full.percent), ("limit", 100));
        assert_eq!(
            alert("videos", 250, 100).unwrap().percent,
            250,
            "over the limit says by how much"
        );
        // A limit of zero (a restricted creator) is full as soon as there is anything, and silent when there is nothing.
        assert_eq!(alert("videos", 0, 0), None);
        assert_eq!(alert("videos", 3, 0).unwrap().level, "limit");
        // Rounding goes down: 79.9% is not eighty.
        assert_eq!(alert("storage_bytes", 799, 1000), None);
    }

    #[test]
    fn days_fold_into_totals_peaks_and_the_latest_storage() {
        let at = Utc::now();
        let rows = vec![
            Row {
                day: date(2026, 12, 1),
                metric: "storage_bytes".into(),
                quantity: 500,
                computed_at: at,
            },
            Row {
                day: date(2026, 12, 1),
                metric: "videos".into(),
                quantity: 2,
                computed_at: at,
            },
            Row {
                day: date(2026, 12, 1),
                metric: "watch_seconds".into(),
                quantity: 60,
                computed_at: at,
            },
            Row {
                day: date(2026, 12, 2),
                metric: "watch_seconds".into(),
                quantity: 40,
                computed_at: at,
            },
            Row {
                day: date(2026, 12, 3),
                metric: "storage_bytes".into(),
                quantity: 300,
                computed_at: at,
            },
            Row {
                day: date(2026, 12, 3),
                metric: "videos".into(),
                quantity: 1,
                computed_at: at,
            },
            Row {
                day: date(2026, 12, 3),
                metric: "transcode_media_seconds".into(),
                quantity: 90,
                computed_at: at,
            },
        ];
        let month = fold(rows);
        assert_eq!(month.watch_seconds, 100);
        assert_eq!(month.transcode_media_seconds, 90);
        assert_eq!(
            (
                month.storage_bytes_peak,
                month.storage_bytes_latest,
                month.videos_latest
            ),
            (500, 300, 1)
        );
        assert_eq!(
            month.daily.len(),
            3,
            "a day with only watching is still a day"
        );
        assert_eq!(fold(Vec::new()), Month::default());
    }
}
