//! Pure paired book-capacity and rent-transition planning.
//!
//! No account ownership, signer, PDA or link authentication occurs here.
//! A processor must validate those, decode both pages, and derive live
//! counts from the authenticated mutation before applying this plan.
//! Growth requires a consenting payer; shrink requires an explicitly
//! authorized policy. Never send released rent to an arbitrary keeper.

use crate::{
    compact_book_capacity, compact_page_capacity, StateError, ASK_ENTRY_BYTES, ASK_OWNER_BYTES,
    PAGE_HEADER_BYTES,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResizePolicy {
    GrowOnly,
    AllowShrink,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BookResizePlan {
    pub old_capacity: usize,
    pub new_capacity: usize,
    pub order_bytes: usize,
    pub owner_bytes: usize,
}

impl BookResizePlan {
    pub fn new(
        order_bytes: usize,
        owner_bytes: usize,
        current_live: usize,
        next_live: usize,
        policy: ResizePolicy,
    ) -> Result<Self, StateError> {
        let old_capacity = compact_book_capacity(order_bytes, owner_bytes)?;
        if current_live > old_capacity {
            return Err(StateError::Corrupt);
        }
        let needed = compact_page_capacity(next_live)?;
        let new_capacity = match policy {
            ResizePolicy::GrowOnly => old_capacity.max(needed),
            ResizePolicy::AllowShrink => needed,
        };
        Ok(Self {
            old_capacity,
            new_capacity,
            order_bytes: PAGE_HEADER_BYTES + new_capacity * ASK_ENTRY_BYTES,
            owner_bytes: PAGE_HEADER_BYTES + new_capacity * ASK_OWNER_BYTES,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RentChange {
    pub top_up: u64,
    /// Rent released to the authenticated market, never the resize caller.
    /// This is a ledger movement, not a realized external refund.
    pub market_credit: u64,
    pub remaining_lamports: u64,
}

/// The caller obtains both minima from the current trusted Rent sysvar.
/// Reject underfunded source accounts, arithmetic overflow and inconsistent
/// rent schedules. Preserve incidental prefunding/excess on shrink.
pub fn plan_rent_change(
    old_bytes: usize,
    new_bytes: usize,
    balance: u64,
    old_minimum: u64,
    new_minimum: u64,
) -> Result<RentChange, StateError> {
    if old_minimum == 0
        || new_minimum == 0
        || balance < old_minimum
        || (new_bytes > old_bytes && new_minimum < old_minimum)
        || (new_bytes < old_bytes && new_minimum > old_minimum)
        || (new_bytes == old_bytes && new_minimum != old_minimum)
    {
        return Err(StateError::Corrupt);
    }
    let top_up = new_minimum.saturating_sub(balance);
    let market_credit = old_minimum.saturating_sub(new_minimum);
    let remaining_lamports = balance
        .checked_add(top_up)
        .and_then(|value| value.checked_sub(market_credit))
        .ok_or(StateError::Corrupt)?;
    if remaining_lamports < new_minimum {
        return Err(StateError::Corrupt);
    }
    Ok(RentChange {
        top_up,
        market_credit,
        remaining_lamports,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ASKS_PER_PAGE;

    #[test]
    fn every_capacity_and_live_transition_is_canonical() {
        for capacity in [0, 1, 2, 4, 8, 16, 32] {
            for current in 0..=capacity {
                for next in 0..=ASKS_PER_PAGE {
                    for policy in [ResizePolicy::GrowOnly, ResizePolicy::AllowShrink] {
                        let plan = BookResizePlan::new(
                            PAGE_HEADER_BYTES + capacity * ASK_ENTRY_BYTES,
                            PAGE_HEADER_BYTES + capacity * ASK_OWNER_BYTES,
                            current,
                            next,
                            policy,
                        )
                        .unwrap();
                        let expected = compact_page_capacity(next).unwrap();
                        assert_eq!(plan.old_capacity, capacity);
                        assert_eq!(
                            plan.new_capacity,
                            if policy == ResizePolicy::GrowOnly {
                                expected.max(capacity)
                            } else {
                                expected
                            }
                        );
                        assert!(plan.new_capacity >= next);
                        assert_eq!(
                            compact_book_capacity(plan.order_bytes, plan.owner_bytes),
                            Ok(plan.new_capacity)
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn rejects_invalid_counts_and_mismatched_capacity() {
        assert!(BookResizePlan::new(16, 16, 1, 0, ResizePolicy::AllowShrink).is_err());
        assert!(BookResizePlan::new(16, 16, 0, 33, ResizePolicy::GrowOnly).is_err());
        assert!(BookResizePlan::new(64, 16, 0, 1, ResizePolicy::GrowOnly).is_err());
    }

    #[test]
    fn rent_growth_uses_excess_and_shrink_preserves_it() {
        let grow = plan_rent_change(16, 64, 110, 100, 150).unwrap();
        assert_eq!(grow.top_up, 40);
        assert_eq!(grow.market_credit, 0);
        assert_eq!(grow.remaining_lamports, 150);
        let shrink = plan_rent_change(64, 16, 175, 150, 100).unwrap();
        assert_eq!(shrink.top_up, 0);
        assert_eq!(shrink.market_credit, 50);
        assert_eq!(shrink.remaining_lamports, 125);
        assert_eq!(
            plan_rent_change(16, 16, 125, 100, 100)
                .unwrap()
                .remaining_lamports,
            125
        );
        assert_eq!(plan_rent_change(16, 64, 200, 100, 150).unwrap().top_up, 0);
    }

    #[test]
    fn rent_plan_rejects_underfunding_and_inconsistent_minima() {
        for (old, new, balance, old_min, new_min) in [
            (16, 64, 99, 100, 150),
            (16, 64, 100, 100, 99),
            (64, 16, 150, 150, 151),
            (16, 16, 100, 100, 101),
            (16, 64, 100, 0, 150),
            (64, 16, 150, 150, 0),
        ] {
            assert!(plan_rent_change(old, new, balance, old_min, new_min).is_err());
        }
    }
}
