use std::time::{Duration, SystemTime, UNIX_EPOCH};

use chrono::{Local, Offset as _, TimeZone as _};
use futures::future::BoxFuture;

use crate::ports::Clock;

#[derive(Debug, Clone, Copy, Default)]
pub struct TokioClock;

impl Clock for TokioClock {
    fn sleep(&self, duration: Duration) -> BoxFuture<'static, ()> {
        Box::pin(tokio::time::sleep(duration))
    }

    fn now_unix(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|elapsed| i64::try_from(elapsed.as_secs()).ok())
            .unwrap_or(0)
    }

    fn offset_at(&self, unix: i64) -> i64 {
        Local.timestamp_opt(unix, 0).single().map_or(0, |moment| {
            i64::from(moment.offset().fix().local_minus_utc())
        })
    }
}
