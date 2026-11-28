use sqlx::PgConnection;
use uuid::Uuid;

/// Record a session start independently of playback-session retention.
pub async fn started(db: &mut PgConnection, lesson: Uuid, user: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query(
        "insert into lesson_analytics_samples(lesson_id,viewer_key,is_view) \
         select id, sha256(convert_to('course:' || course_id::text || ':' || $2::uuid::text,'UTF8')), true \
         from lessons where id=$1",
    )
    .bind(lesson)
    .bind(user)
    .execute(db)
    .await?;
    Ok(())
}

/// Use consecutive positions on the same screen. Large jumps and the first heartbeat
/// after a resume give no coverage. The progress row serializes samples across screens.
pub fn watched_span(previous: i32, current: i32, elapsed: i64) -> i32 {
    let delta = i64::from(current) - i64::from(previous);
    let limit = elapsed.max(0).saturating_mul(2).min(120);
    if (1..=limit).contains(&delta) {
        delta as i32
    } else {
        0
    }
}

pub async fn progress(
    db: &mut PgConnection,
    lesson: Uuid,
    user: Uuid,
    end: i32,
    duration: Option<i32>,
    watched: i32,
    completed: bool,
) -> Result<(), sqlx::Error> {
    if watched == 0 && !completed {
        return Ok(());
    }
    let coverage = if let Some(duration) = duration.filter(|d| *d > 0 && watched > 0) {
        let duration = i64::from(duration);
        let from = ((i64::from(end - watched) * 100) / duration).clamp(0, 99) as usize;
        let until = ((i64::from(end) * 100 + duration - 1) / duration).clamp(1, 100) as usize;
        format!(
            "{}{}{}",
            "0".repeat(from),
            "1".repeat(until - from),
            "0".repeat(100 - until)
        )
    } else {
        "0".repeat(100)
    };
    sqlx::query(
        "insert into lesson_analytics_samples(lesson_id,viewer_key,watch_seconds,is_completion,coverage) \
         select id, sha256(convert_to('course:' || course_id::text || ':' || $2::uuid::text,'UTF8')), \
                $3,$4,$5::text::bit(100) from lessons where id=$1",
    )
    .bind(lesson)
    .bind(user)
    .bind(watched)
    .bind(completed)
    .bind(coverage)
    .execute(db)
    .await?;
    Ok(())
}
