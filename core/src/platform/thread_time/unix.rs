use std::time::Duration;

use rustix::time::{ClockId, clock_gettime};

pub(super) fn thread_time() -> Duration {
    Duration::try_from(clock_gettime(ClockId::ThreadCPUTime))
        .expect("the thread's processor time is non-negative")
}
