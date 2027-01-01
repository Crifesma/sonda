//! Opt-in, path-free timings. Nested phase totals must not be added to their parents.
use std::time::Instant;

pub(crate) struct Timer(Option<Instant>);
impl Timer {
    pub(crate) fn start() -> Self {
        Self(
            (std::env::var_os("QUALITY_TIMINGS").as_deref() == Some(std::ffi::OsStr::new("1")))
                .then(Instant::now),
        )
    }
    pub(crate) fn mark(&mut self, phase: &'static str) {
        if let Some(start) = &mut self.0 {
            eprintln!("quality_ms {phase} {}", start.elapsed().as_millis());
            *start = Instant::now();
        }
    }
}
