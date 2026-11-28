use crate::{AskEntry, AskOwnerPage, AskPage, StateError, ASKS_PER_PAGE};

// Keep large page temporaries out of the caller's SBF stack frame.
#[inline(never)]
fn append_compacted_ask_pages(
    entries: &[(AskEntry, [u8; 32])],
    surviving_page_count: usize,
    result_pages: &mut Vec<AskPage>,
    result_sidecars: &mut Vec<AskOwnerPage>,
) -> Result<(), StateError> {
    for index in 0..surviving_page_count {
        // Initialize directly in heap-backed Vec storage: holding both page
        // structs as stack locals exceeds the 4 KiB SBF frame limit.
        result_pages.resize_with(index + 1, AskPage::default);
        result_sidecars.resize_with(index + 1, AskOwnerPage::default);
        let page = &mut result_pages[index];
        let owners = &mut result_sidecars[index];
        let links = crate::PageLinks::new(
            index as u32,
            index.checked_sub(1).map(|value| value as u32),
            (index + 1 < surviving_page_count).then_some((index + 1) as u32),
        );
        page.set_links(links);
        owners.set_links(links);
        let start = index * ASKS_PER_PAGE;
        let end = entries.len().min(start + ASKS_PER_PAGE);
        if start < end {
            // The input chain was validated, and fills only remove orders
            // or decrease quantities. Preserve the surviving sorted order
            // and parallel owners directly; the caller revalidates the
            // complete rebuilt chain before persisting any account.
            let live = &entries[start..end];
            for (slot, &(entry, owner)) in live.iter().enumerate() {
                page.entries[slot] = entry;
                owners.owners[slot] = owner;
            }
            page.len = live.len() as u16;
            owners.len = page.len;
        }
    }
    Ok(())
}

/// Atomically apply global-index active fills and repack canonical linked pages.
/// The caller writes the returned pages only after settlement checks succeed.
pub fn apply_linked_ask_fills(
    pages: &[AskPage],
    sidecars: &[AskOwnerPage],
    fills: &[hybrid_engine::ActiveFill],
) -> Result<(Vec<AskPage>, Vec<AskOwnerPage>, usize), StateError> {
    let mut pages = pages.to_vec();
    let mut sidecars = sidecars.to_vec();
    let mut entries = Vec::new();
    let removed = compact_linked_ask_fills(&mut pages, &mut sidecars, fills, &mut entries)?;
    Ok((pages, sidecars, removed))
}

/// Reuse instruction-local scratch; callers must discard scratch on error.
pub fn compact_linked_ask_fills(
    pages: &mut Vec<AskPage>,
    sidecars: &mut Vec<AskOwnerPage>,
    fills: &[hybrid_engine::ActiveFill],
    entries: &mut Vec<(AskEntry, [u8; 32])>,
) -> Result<usize, StateError> {
    if pages.is_empty() || pages.len() > 8 || pages.len() != sidecars.len() {
        return Err(StateError::Corrupt);
    }
    crate::validate_ask_chain(pages)?;
    for (page, sidecar) in pages.iter().zip(sidecars.iter()) {
        sidecar.validate_parallel(page)?;
    }

    entries.clear();
    if pages.len() == 1 {
        return compact_single_ask_page(&mut pages[0], &mut sidecars[0], fills);
    }
    entries.reserve_exact(pages.iter().map(AskPage::len).sum());
    for (page, sidecar) in pages.iter().zip(sidecars.iter()) {
        entries.extend(
            page.as_slice()
                .iter()
                .copied()
                .zip(sidecar.as_slice().iter().copied()),
        );
    }
    let initial_len = entries.len();
    let mut previous = None;
    for fill in fills {
        let index = usize::from(fill.ask_index);
        if fill.base_qty == 0
            || fill.quote_qty == 0
            || index >= initial_len
            || previous.is_some_and(|prior| index <= prior)
            || entries[index].0.base_qty < fill.base_qty
        {
            return Err(StateError::Corrupt);
        }
        previous = Some(index);
    }

    for fill in fills.iter().rev() {
        let index = usize::from(fill.ask_index);
        let remaining = entries[index].0.base_qty - fill.base_qty;
        if remaining == 0 {
            entries.remove(index);
        } else {
            entries[index].0.base_qty = remaining;
        }
    }

    // Preserve an already linked two-page maker ABI after partial fills.
    // Shrinking to a single page would prevent opcode 31 cancellation.
    // Constructing both pages here also avoids copying large page structs
    // into a second Vec during SBF execution.
    let surviving_page_count = entries
        .len()
        .max(1)
        .div_ceil(ASKS_PER_PAGE)
        .max(if pages.len() == 2 { 2 } else { 1 });
    pages.clear();
    sidecars.clear();
    append_compacted_ask_pages(entries, surviving_page_count, pages, sidecars)?;
    // The caller must retire the released page/sidecar accounts after a successful write.
    crate::validate_ask_chain(pages)?;
    for (page, owners) in pages.iter().zip(sidecars.iter()) {
        owners.validate_parallel(page)?;
    }
    Ok(initial_len - entries.len())
}

// Caller has checked the input chain and parallel owner sidecar. Preserve the
// same output as the general repack, including canonical links and zero tails.
#[inline(never)]
fn compact_single_ask_page(
    page: &mut AskPage,
    owners: &mut AskOwnerPage,
    fills: &[hybrid_engine::ActiveFill],
) -> Result<usize, StateError> {
    let initial_len = page.len();
    let mut previous = None;
    for fill in fills {
        let index = usize::from(fill.ask_index);
        if fill.base_qty == 0
            || fill.quote_qty == 0
            || index >= initial_len
            || previous.is_some_and(|prior| index <= prior)
            || page.entries[index].base_qty < fill.base_qty
        {
            return Err(StateError::Corrupt);
        }
        previous = Some(index);
    }

    let mut write = 0;
    let mut next_fill = 0;
    for read in 0..initial_len {
        let mut entry = page.entries[read];
        if let Some(fill) = fills.get(next_fill) {
            if usize::from(fill.ask_index) == read {
                entry.base_qty -= fill.base_qty;
                next_fill += 1;
            }
        }
        if entry.base_qty != 0 {
            page.entries[write] = entry;
            owners.owners[write] = owners.owners[read];
            write += 1;
        }
    }
    page.entries[write..].fill(AskEntry::EMPTY);
    owners.owners[write..].fill([0; 32]);
    page.len = write as u16;
    owners.len = page.len;
    let links = crate::PageLinks::new(0, None, None);
    page.set_links(links);
    owners.set_links(links);
    page.validate_order()?;
    owners.validate_parallel(page)?;
    Ok(initial_len - write)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hybrid_engine::Q64;

    fn linked_pair(
        index: u32,
        prev: Option<u32>,
        next: Option<u32>,
        qty: u64,
        sequence: u64,
    ) -> (AskPage, AskOwnerPage) {
        let links = crate::PageLinks::new(index, prev, next);
        let mut page = AskPage::default();
        let mut owners = AskOwnerPage::default();
        page.set_links(links);
        owners.set_links(links);
        let sqrt = if index == 0 { Q64 } else { Q64 * 2 };
        let price = if index == 0 { Q64 } else { Q64 * 4 };
        crate::insert_owned_ask(
            &mut page,
            &mut owners,
            AskEntry {
                price_x64: price,
                sqrt_price_x64: sqrt,
                base_qty: qty,
                sequence,
            },
            [index as u8 + 1; 32],
        )
        .unwrap();
        (page, owners)
    }

    #[test]
    fn single_page_compaction_matches_reverse_removal_reference() {
        for count in 1..=ASKS_PER_PAGE {
            let mut original = AskPage::default();
            let mut original_owners = AskOwnerPage::default();
            let links = crate::PageLinks::new(0, None, None);
            original.set_links(links);
            original_owners.set_links(links);
            for i in 0..count {
                crate::insert_owned_ask(
                    &mut original,
                    &mut original_owners,
                    AskEntry {
                        price_x64: Q64,
                        sqrt_price_x64: Q64,
                        base_qty: 10,
                        sequence: i as u64 + 1,
                    },
                    [i as u8 + 1; 32],
                )
                .unwrap();
            }
            for first in 0..count {
                for last in first..count {
                    let mut fills = vec![hybrid_engine::ActiveFill {
                        ask_index: first as u16,
                        base_qty: 10,
                        quote_qty: 10,
                    }];
                    if last != first {
                        fills.push(hybrid_engine::ActiveFill {
                            ask_index: last as u16,
                            base_qty: 4,
                            quote_qty: 4,
                        });
                    }
                    let mut expected: Vec<_> = original
                        .as_slice()
                        .iter()
                        .copied()
                        .zip(original_owners.as_slice().iter().copied())
                        .collect();
                    for fill in fills.iter().rev() {
                        let index = usize::from(fill.ask_index);
                        expected[index].0.base_qty -= fill.base_qty;
                        if expected[index].0.base_qty == 0 {
                            expected.remove(index);
                        }
                    }
                    let mut pages = vec![original];
                    let mut owners = vec![original_owners];
                    let mut scratch = Vec::new();
                    let removed =
                        compact_linked_ask_fills(&mut pages, &mut owners, &fills, &mut scratch)
                            .unwrap();
                    let actual: Vec<_> = pages[0]
                        .as_slice()
                        .iter()
                        .copied()
                        .zip(owners[0].as_slice().iter().copied())
                        .collect();
                    assert_eq!(actual, expected);
                    assert_eq!(removed, count - expected.len());
                    assert!(scratch.is_empty());
                    assert_eq!(pages[0].links(), links);
                    assert_eq!(owners[0].links(), links);
                    assert!(pages[0].entries[expected.len()..]
                        .iter()
                        .all(|entry| *entry == AskEntry::EMPTY));
                    assert!(owners[0].owners[expected.len()..]
                        .iter()
                        .all(|owner| *owner == [0; 32]));
                }
            }
            let mut pages = vec![original];
            let mut owners = vec![original_owners];
            let invalid = [
                hybrid_engine::ActiveFill {
                    ask_index: 0,
                    base_qty: 1,
                    quote_qty: 1,
                },
                hybrid_engine::ActiveFill {
                    ask_index: 0,
                    base_qty: 1,
                    quote_qty: 1,
                },
            ];
            assert_eq!(
                compact_linked_ask_fills(&mut pages, &mut owners, &invalid, &mut Vec::new()),
                Err(StateError::Corrupt)
            );
            assert_eq!(pages, vec![original]);
            assert_eq!(owners, vec![original_owners]);
        }
    }

    #[test]
    fn direct_repack_matches_sorted_insertion_reference() {
        for count in 0..=2 * ASKS_PER_PAGE {
            let entries: Vec<_> = (0..count)
                .map(|i| {
                    (
                        AskEntry {
                            price_x64: Q64,
                            sqrt_price_x64: Q64,
                            base_qty: i as u64 + 1,
                            sequence: i as u64 + 1,
                        },
                        [(i % 255 + 1) as u8; 32],
                    )
                })
                .collect();
            let page_count = count.max(1).div_ceil(ASKS_PER_PAGE);
            let mut actual = Vec::new();
            let mut actual_owners = Vec::new();
            append_compacted_ask_pages(&entries, page_count, &mut actual, &mut actual_owners)
                .unwrap();
            for index in 0..page_count {
                let mut expected = AskPage::default();
                let mut expected_owners = AskOwnerPage::default();
                let links = crate::PageLinks::new(
                    index as u32,
                    index.checked_sub(1).map(|i| i as u32),
                    (index + 1 < page_count).then_some((index + 1) as u32),
                );
                expected.set_links(links);
                expected_owners.set_links(links);
                let start = index * ASKS_PER_PAGE;
                let end = entries.len().min(start + ASKS_PER_PAGE);
                for &(entry, owner) in &entries[start..end] {
                    crate::insert_owned_ask(&mut expected, &mut expected_owners, entry, owner)
                        .unwrap();
                }
                assert_eq!(actual[index], expected);
                assert_eq!(actual_owners[index], expected_owners);
            }
        }
    }

    #[test]
    fn fills_across_boundary_and_compacts_owner_sidecars() {
        let (p0, o0) = linked_pair(0, None, Some(1), 100, 1);
        let (p1, o1) = linked_pair(1, Some(0), None, 200, 2);
        let fills = [
            hybrid_engine::ActiveFill {
                ask_index: 0,
                base_qty: 100,
                quote_qty: 100,
            },
            hybrid_engine::ActiveFill {
                ask_index: 1,
                base_qty: 50,
                quote_qty: 200,
            },
        ];
        let (pages, owners, removed) =
            apply_linked_ask_fills(&[p0, p1], &[o0, o1], &fills).unwrap();
        assert_eq!(removed, 1);
        assert_eq!(pages[0].len(), 1);
        assert_eq!(pages[0].entries[0].base_qty, 150);
        assert_eq!(pages[0].entries[0].sequence, 2);
        assert_eq!(owners[0].owners[0], [2; 32]);
        assert_eq!(pages.len(), 2);
        assert_eq!(owners.len(), 2);
        assert_eq!(pages[0].links(), crate::PageLinks::new(0, None, Some(1)));
        assert_eq!(pages[1].links(), crate::PageLinks::new(1, Some(0), None));
        assert_eq!(pages[1].len(), 0);
    }

    #[test]
    fn retires_multiple_trailing_pages_after_compaction() {
        let (p0, o0) = linked_pair(0, None, Some(1), 100, 1);
        let (p1, o1) = linked_pair(1, Some(0), Some(2), 200, 2);
        let (p2, o2) = linked_pair(2, Some(1), None, 300, 3);
        let fills = [
            hybrid_engine::ActiveFill {
                ask_index: 0,
                base_qty: 100,
                quote_qty: 100,
            },
            hybrid_engine::ActiveFill {
                ask_index: 1,
                base_qty: 200,
                quote_qty: 800,
            },
        ];
        let (pages, owners, removed) =
            apply_linked_ask_fills(&[p0, p1, p2], &[o0, o1, o2], &fills).unwrap();
        assert_eq!(removed, 2);
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].entries[0].sequence, 3);
        assert_eq!(owners[0].owners[0], [3; 32]);
        assert_eq!(pages[0].links(), crate::PageLinks::new(0, None, None));
    }

    #[test]
    fn rejects_overfill_without_mutating_input() {
        let (p0, o0) = linked_pair(0, None, Some(1), 100, 1);
        let (p1, o1) = linked_pair(1, Some(0), None, 200, 2);
        let fills = [hybrid_engine::ActiveFill {
            ask_index: 1,
            base_qty: 201,
            quote_qty: 804,
        }];
        assert!(apply_linked_ask_fills(&[p0, p1], &[o0, o1], &fills).is_err());
        assert_eq!(p0.entries[0].base_qty, 100);
        assert_eq!(p1.entries[0].base_qty, 200);
    }
}
