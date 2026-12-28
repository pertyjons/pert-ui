//! Giving out space by weight.

/// One child's claim on space given out by weight.
pub(crate) struct Share {
    pub(crate) index: usize,
    /// Finite and positive.
    pub(crate) weight: f64,
    /// The most it takes, not negative.
    pub(crate) room: f64,
}

/// Gives out `amount` by weight, none more than its room, and shares what
/// a full child leaves again among the others. Returns what each of `count`
/// children got and what nobody had room for.
///
/// The arithmetic is in f64: a length of hundreds of millions of pixels less
/// nearly as much would otherwise lose the few hundred that remain to
/// cancellation.
pub(crate) fn distribute(mut amount: f64, count: usize, mut shares: Vec<Share>) -> (Vec<f64>, f64) {
    let mut given = vec![0.0; count];
    while amount > 0.0 && !shares.is_empty() {
        let total: f64 = shares.iter().map(|share| share.weight).sum();
        // The weight's fraction first, so a large amount cannot overflow.
        let part = |share: &Share| amount * (share.weight / total);
        let (full, open): (Vec<_>, Vec<_>) = shares
            .into_iter()
            .partition(|share| part(share) >= share.room);
        if full.is_empty() {
            for share in &open {
                given[share.index] = part(share);
            }
            return (given, 0.0);
        }
        for share in full {
            given[share.index] = share.room;
            amount -= share.room;
        }
        shares = open;
    }
    (given, amount.max(0.0))
}

#[cfg(test)]
mod tests;
