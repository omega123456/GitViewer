use crate::error::{Error, Result};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

pub const SUPERSEDED: &str = "superseded";

#[derive(Debug, Default)]
pub struct Generations {
    latest: Arc<AtomicU64>,
}

impl Generations {
    pub fn issue(&self) -> Ticket {
        let issued = self.latest.fetch_add(1, Ordering::SeqCst) + 1;
        let latest = self.latest.clone();
        Ticket { latest, issued }
    }
}

#[derive(Debug, Clone)]
pub struct Ticket {
    latest: Arc<AtomicU64>,
    issued: u64,
}

impl Ticket {
    pub fn is_current(&self) -> bool {
        self.latest.load(Ordering::SeqCst) == self.issued
    }

    pub fn ensure_current(&self) -> Result<()> {
        if self.is_current() {
            return Ok(());
        }
        Err(Error::new(
            SUPERSEDED,
            "A newer file search replaced this one",
        ))
    }
}
