use super::*;
use crate::Capacity;

fn near_limit() -> (SeriesEndpoint<f32>, SeriesConsumer<f32>) {
    let capacity = Capacity::new(8).expect("a valid capacity");
    let (mut endpoint, mut consumer) = series_bridge::<f32>(SeriesConfig::new(capacity));
    // Reaching the limit by publishing would take centuries, so the test
    // places both sides two steps before it.
    endpoint.last_sequence = Sequence::new(u64::MAX - 2);
    consumer.next_expected = Some(u64::MAX - 1);
    (endpoint, consumer)
}

#[test]
fn the_final_sequence_is_delivered_and_exhausts_both_sides_without_wrapping() {
    let (mut endpoint, mut consumer) = near_limit();
    assert_eq!(
        endpoint.publish(1.0, Timestamp::new(1)),
        PublishOutcome::Accepted
    );
    assert_eq!(
        endpoint.publish(2.0, Timestamp::new(2)),
        PublishOutcome::Accepted
    );
    assert_eq!(endpoint.last_sequence().map(Sequence::get), Some(u64::MAX));
    let report = *consumer.drain();
    assert_eq!((report.accepted, report.missing), (2, 0));
    assert!(report.exhausted && consumer.is_exhausted());
    assert_eq!(consumer.next_expected, None);
    // The producer's counter cannot advance either, and says so terminally.
    assert_eq!(
        endpoint.publish(3.0, Timestamp::new(3)),
        PublishOutcome::Exhausted
    );
    let report = *consumer.drain();
    assert_eq!((report.accepted, report.missing), (0, 0));
    assert!(report.exhausted);
}

#[test]
fn an_incarnation_at_its_limit_closes_the_source_instead_of_wrapping() {
    let (mut endpoint, mut consumer) = near_limit();
    endpoint.incarnation = Incarnation::from_raw(u64::MAX).expect("nonzero");
    assert_eq!(endpoint.restart(), Err(LiveError::Exhausted));
    assert_eq!(
        endpoint.publish(1.0, Timestamp::new(1)),
        PublishOutcome::Exhausted
    );
    let report = *consumer.drain();
    assert_eq!(report.accepted, 0);
    assert!(report.exhausted && consumer.is_exhausted());
}

#[test]
fn a_final_sequence_that_was_lost_is_counted_once() {
    let (mut endpoint, mut consumer) = near_limit();
    assert_eq!(
        endpoint.publish(f32::NAN, Timestamp::new(1)),
        PublishOutcome::Invalid
    );
    assert_eq!(
        endpoint.publish(f32::NAN, Timestamp::new(2)),
        PublishOutcome::Invalid
    );
    let report = *consumer.drain();
    assert_eq!((report.accepted, report.missing), (0, 2));
    assert!(report.exhausted);
    // A second drain and a resume must not count the same loss again.
    assert_eq!(consumer.drain().missing, 0);
    assert_eq!(consumer.resume().missing, 0);
}
