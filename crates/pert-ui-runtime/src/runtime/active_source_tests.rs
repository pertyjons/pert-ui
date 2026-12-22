use super::*;
struct Source {
    eligible: Cell<bool>,
    checks: Cell<usize>,
    serviced: Cell<usize>,
}
impl crate::live_data::series::Drainable for Source {
    fn eligible(&self) -> bool {
        self.checks.set(self.checks.get() + 1);
        self.eligible.get()
    }
    fn repace(&self, _: Duration) {}
    fn service(&self, _: Duration, _: bool) {
        self.serviced.set(self.serviced.get() + 1);
    }
    fn deadline(&self, _: Duration) -> Option<Duration> {
        None
    }
    fn inspect(&self) -> crate::SourceInspection {
        panic!("scheduling must not inspect sources")
    }
}
#[test]
fn ordinary_flushes_do_not_scan_dormant_source_registry() {
    let mut ui = crate::text::fonts::test_runtime();
    let sources: Vec<_> = (0..1000)
        .map(|_| {
            let source = Rc::new(Source {
                eligible: Cell::new(false),
                checks: Cell::new(0),
                serviced: Cell::new(0),
            });
            ui.shared.register_source(
                Rc::downgrade(&source) as Weak<dyn crate::live_data::series::Drainable>
            );
            source
        })
        .collect();
    sources[0].eligible.set(true);
    ui.shared.source_visibility_dirty.set(true);
    ui.flush(Duration::ZERO).unwrap();
    let dormant_checks = sources[1].checks.get();
    for tick in 1..61 {
        ui.flush(Duration::from_millis(tick)).unwrap();
        let _ = ui.next_deadline();
    }
    assert!(sources[0].serviced.get() > 1);
    assert!(
        sources[1..]
            .iter()
            .all(|s| s.serviced.get() == 0 && s.checks.get() == dormant_checks)
    );
}
