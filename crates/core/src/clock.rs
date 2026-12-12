use std::time::Duration;

use futures::future::BoxFuture;

pub trait Clock: Send + Sync {
    fn sleep(&self, duration: Duration) -> BoxFuture<'static, ()>;
    fn now_unix(&self) -> i64;
    fn offset_at(&self, unix: i64) -> i64;
}
