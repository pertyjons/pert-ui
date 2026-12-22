//! Native runs that check or record the gallery instead of leaving it open:
//! interaction and workspace checks, screenshots and the watchdog that ends a
//! check whose frames stop.

pub(crate) mod interaction;
pub(crate) mod screenshot;
mod watchdog;
pub(crate) mod workspace;
