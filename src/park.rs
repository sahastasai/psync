/// Parking must preserve an unpark notification delivered just before park.
pub trait Park: Default + Send + Sync + 'static {
    /// Block until [`unpark`](Park::unpark) is called, or return at once if it was called since the last park.
    fn park(&self);
    /// Wake a parked thread, or make its next [`park`](Park::park) return at once.
    fn unpark(&self);
}

/// Uses WFE/SEV on RP2350 ARM, and spins on other targets.
#[derive(Debug, Default)]
pub struct DefaultPark;
impl Park for DefaultPark {
    fn park(&self) {
        crate::os::park();
    }
    fn unpark(&self) {
        crate::os::unpark();
    }
}
