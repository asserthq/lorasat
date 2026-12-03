use std::{
    cell::Cell,
    future::Future,
    pin::pin,
    task::{Context, Poll, Waker},
};

use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use futures::{FutureExt, channel::oneshot, executor::block_on};
use sat_core::storage::{QueueErrorKind, QueueStorage};
use sat_drivers::storage::{RamQueueStorage, RamStorageError, RamStorageStats, SharedQueue};

fn stats(capacity_bytes: usize, used_bytes: usize, records: usize) -> RamStorageStats {
    RamStorageStats {
        capacity_bytes,
        used_bytes,
        free_bytes: capacity_bytes - used_bytes,
        records,
    }
}

fn assert_stats<const ENTRY_SIZE: usize, const BLOCK_COUNT: usize>(
    queue: &RamQueueStorage<ENTRY_SIZE, BLOCK_COUNT>,
    used_bytes: usize,
    records: usize,
) {
    let capacity = (ENTRY_SIZE + 4) * BLOCK_COUNT;
    assert_eq!(queue.stats(), stats(capacity, used_bytes, records));
    assert_eq!(queue.len(), records);
    assert_eq!(queue.is_empty(), records == 0);
}

async fn assert_head<Q: QueueStorage>(queue: &mut Q, expected: &[u8]) {
    let mut buffer = vec![0xa5; expected.len() + 3];
    let metadata = queue.peek(&mut buffer).await.unwrap().unwrap();
    assert_eq!(metadata.length(), expected.len());
    assert_eq!(metadata.is_empty(), expected.is_empty());
    assert_eq!(&buffer[..expected.len()], expected);
    assert_eq!(&buffer[expected.len()..], &[0xa5; 3]);
}

#[test]
fn short_records_use_byte_capacity_not_block_count() {
    block_on(async {
        let mut queue = RamQueueStorage::<16, 2>::new();
        assert_eq!(queue.max_entry_size(), Some(16));
        assert_stats(&queue, 0, 0);

        for value in 0..8_u8 {
            queue.append(&[value]).await.unwrap();
            assert_stats(&queue, (usize::from(value) + 1) * 5, usize::from(value) + 1);
        }
        assert_eq!(queue.append(&[]).await, Err(RamStorageError::Full));
        assert_stats(&queue, 40, 8);

        for value in 0..8_u8 {
            assert_head(&mut queue, &[value]).await;
            assert!(queue.pop().await.unwrap());
            let remaining = 7 - usize::from(value);
            assert_stats(&queue, remaining * 5, remaining);
        }
        assert_eq!(queue.peek(&mut []).await.unwrap(), None);
        assert!(!queue.pop().await.unwrap());
        assert_stats(&queue, 0, 0);
    });
}

#[test]
fn exact_full_mixed_records_reject_appends_without_overwriting() {
    block_on(async {
        let mut queue = RamQueueStorage::<8, 2>::new();
        let entries: [&[u8]; 3] = [b"12345678", b"\x00", b"\xff\x00\x7f"];
        for entry in entries {
            queue.append(entry).await.unwrap();
        }
        assert_stats(&queue, 24, 3);

        for entry in [b"".as_slice(), b"x", b"12345678"] {
            assert_eq!(queue.append(entry).await, Err(RamStorageError::Full));
            assert_stats(&queue, 24, 3);
            assert_head(&mut queue, entries[0]).await;
        }
        for entry in entries {
            assert_head(&mut queue, entry).await;
            assert!(queue.pop().await.unwrap());
        }
        assert_stats(&queue, 0, 0);
    });
}

#[test]
fn oversized_entry_is_rejected_even_when_the_byte_pool_has_room() {
    block_on(async {
        let mut queue = RamQueueStorage::<8, 3>::new();
        queue.append(b"head").await.unwrap();
        let before = queue.stats();
        assert_eq!(
            queue.append(b"123456789").await,
            Err(RamStorageError::EntryTooLong {
                length: 9,
                maximum: 8,
            })
        );
        assert_eq!(queue.stats(), before);
        assert_head(&mut queue, b"head").await;
        queue.append(b"12345678").await.unwrap();
        assert!(queue.pop().await.unwrap());
        assert_head(&mut queue, b"12345678").await;
        assert_stats(&queue, 12, 1);
    });
}

#[test]
fn headers_and_payloads_cross_allocation_segments_and_ring_end() {
    block_on(async {
        // Each allocation block has an 8-byte data segment and a 4-byte header segment.
        // The first case wraps payload at offset 35; the second wraps a header at 34.
        let cases: [([&[u8]; 3], &[u8]); 2] = [
            ([b"abc", b"12345678", b"\x00\xffabcdef"], b"\xff\x00XYZ"),
            ([b"abcdefgh", b"12345678", b"ABCDEF"], b"\x00\xffUVWXYZ"),
        ];
        for (initial, wrapped) in cases {
            let mut queue = RamQueueStorage::<8, 3>::new();
            let mut used = 0;
            for entry in initial {
                queue.append(entry).await.unwrap();
                used += entry.len() + 4;
            }
            assert_stats(&queue, used, 3);
            assert_head(&mut queue, initial[0]).await;
            assert!(queue.pop().await.unwrap());
            used -= initial[0].len() + 4;
            queue.append(wrapped).await.unwrap();
            used += wrapped.len() + 4;
            assert_stats(&queue, used, 3);

            for (index, entry) in [initial[1], initial[2], wrapped].into_iter().enumerate() {
                assert_head(&mut queue, entry).await;
                assert_head(&mut queue, entry).await;
                assert_stats(&queue, used, 3 - index);
                assert!(queue.pop().await.unwrap());
                used -= entry.len() + 4;
                assert_stats(&queue, used, 2 - index);
            }
            assert_eq!(queue.peek(&mut []).await.unwrap(), None);
        }
    });
}

#[test]
fn too_small_peek_preserves_every_buffer_byte_and_wrapped_head() {
    block_on(async {
        let mut queue = RamQueueStorage::<8, 3>::new();
        for entry in [b"abcdefgh".as_slice(), b"12345678", b"ABCDEF"] {
            queue.append(entry).await.unwrap();
        }
        assert!(queue.pop().await.unwrap());
        // Tail is 34 in a 36-byte pool: this record's header wraps around the ring.
        let entry = b"\x00\xffUVWXYZ";
        queue.append(entry).await.unwrap();
        assert!(queue.pop().await.unwrap());
        assert!(queue.pop().await.unwrap());
        assert_stats(&queue, 12, 1);
        let before = queue.stats();

        for length in 0..entry.len() {
            let mut buffer = vec![0x6d; length];
            assert_eq!(
                queue.peek(&mut buffer).await,
                Err(RamStorageError::BufferTooSmall {
                    length,
                    required: entry.len(),
                })
            );
            assert_eq!(buffer, vec![0x6d; length]);
            assert_eq!(queue.stats(), before);
            assert_head(&mut queue, entry).await;
            assert_eq!(queue.stats(), before);
        }
        assert!(queue.pop().await.unwrap());
        assert_stats(&queue, 0, 0);
    });
}

#[test]
fn pop_reclaims_exact_bytes_and_clear_reuses_a_wrapped_full_pool() {
    block_on(async {
        let mut queue = RamQueueStorage::<8, 2>::new();
        for value in 0..4_u8 {
            queue.append(&[value; 2]).await.unwrap();
        }
        assert_stats(&queue, 24, 4);
        assert_head(&mut queue, &[0; 2]).await;
        assert!(queue.pop().await.unwrap());
        assert_stats(&queue, 18, 3);
        assert_eq!(queue.append(&[9; 3]).await, Err(RamStorageError::Full));
        assert_stats(&queue, 18, 3);
        queue.append(&[4; 2]).await.unwrap();
        assert_stats(&queue, 24, 4);

        for value in 1..3_u8 {
            assert_head(&mut queue, &[value; 2]).await;
            assert!(queue.pop().await.unwrap());
        }
        assert_stats(&queue, 12, 2);
        queue.append(b"12345678").await.unwrap();
        assert_stats(&queue, 24, 3);
        assert_head(&mut queue, &[3; 2]).await;

        queue.clear().await.unwrap();
        assert_stats(&queue, 0, 0);
        assert_eq!(queue.peek(&mut []).await.unwrap(), None);
        assert!(!queue.pop().await.unwrap());
        queue.clear().await.unwrap();
        assert_stats(&queue, 0, 0);
        for entry in [b"ABCDEFGH", b"abcdefgh"] {
            queue.append(entry).await.unwrap();
        }
        assert_stats(&queue, 24, 2);
        for entry in [b"ABCDEFGH", b"abcdefgh"] {
            assert_head(&mut queue, entry).await;
            assert!(queue.pop().await.unwrap());
        }
        assert_stats(&queue, 0, 0);
    });
}

#[test]
fn empty_entry_costs_a_header_and_is_not_an_empty_queue() {
    block_on(async {
        let mut queue = RamQueueStorage::<4, 1>::new();
        assert_eq!(queue.peek(&mut []).await.unwrap(), None);
        assert!(!queue.pop().await.unwrap());
        for _ in 0..2 {
            queue.append(&[]).await.unwrap();
        }
        assert_stats(&queue, 8, 2);
        assert_eq!(queue.append(&[]).await, Err(RamStorageError::Full));
        for remaining in (0..2).rev() {
            for _ in 0..2 {
                let metadata = queue.peek(&mut []).await.unwrap().unwrap();
                assert_eq!(metadata.length(), 0);
                assert!(metadata.is_empty());
                assert_stats(&queue, (remaining + 1) * 4, remaining + 1);
            }
            assert!(queue.pop().await.unwrap());
            assert_stats(&queue, remaining * 4, remaining);
        }
        assert_eq!(queue.peek(&mut []).await.unwrap(), None);
        assert!(!queue.pop().await.unwrap());
        queue.append(b"data").await.unwrap();
        assert_head(&mut queue, b"data").await;
        assert_stats(&queue, 8, 1);
    });
}

#[test]
fn zero_entry_size_accepts_only_header_only_records_and_can_be_reused() {
    block_on(async {
        let mut queue = RamQueueStorage::<0, 2>::new();
        assert_eq!(queue.max_entry_size(), Some(0));
        assert_stats(&queue, 0, 0);
        assert_eq!(
            queue.append(b"x").await,
            Err(RamStorageError::EntryTooLong {
                length: 1,
                maximum: 0,
            })
        );
        for _ in 0..2 {
            queue.append(&[]).await.unwrap();
        }
        assert_stats(&queue, 8, 2);
        assert_eq!(queue.append(&[]).await, Err(RamStorageError::Full));
        assert_head(&mut queue, &[]).await;
        assert!(queue.pop().await.unwrap());
        assert_stats(&queue, 4, 1);
        queue.append(&[]).await.unwrap();
        assert_stats(&queue, 8, 2);
        for _ in 0..2 {
            assert_head(&mut queue, &[]).await;
            assert!(queue.pop().await.unwrap());
        }
        assert_stats(&queue, 0, 0);
        queue.clear().await.unwrap();
        queue.append(&[]).await.unwrap();
        assert_stats(&queue, 4, 1);
        queue.clear().await.unwrap();
        assert_stats(&queue, 0, 0);
    });
}

async fn assert_zero_capacity<const ENTRY_SIZE: usize>() {
    let mut queue = RamQueueStorage::<ENTRY_SIZE, 0>::new();
    assert_eq!(queue.max_entry_size(), Some(ENTRY_SIZE));
    assert_stats(&queue, 0, 0);
    assert_eq!(queue.append(&[]).await, Err(RamStorageError::Full));
    assert_eq!(
        queue.append(&vec![0; ENTRY_SIZE + 1]).await,
        Err(RamStorageError::EntryTooLong {
            length: ENTRY_SIZE + 1,
            maximum: ENTRY_SIZE,
        })
    );
    if ENTRY_SIZE != 0 {
        assert_eq!(queue.append(b"x").await, Err(RamStorageError::Full));
    }
    let mut buffer = [0x6d; 3];
    assert_eq!(queue.peek(&mut buffer).await.unwrap(), None);
    assert_eq!(buffer, [0x6d; 3]);
    assert!(!queue.pop().await.unwrap());
    queue.clear().await.unwrap();
    queue.clear().await.unwrap();
    assert_stats(&queue, 0, 0);
}

#[test]
fn zero_blocks_including_zero_by_zero_are_safe_and_always_full() {
    block_on(async {
        assert_zero_capacity::<8>().await;
        assert_zero_capacity::<0>().await;
    });
}

#[test]
fn ram_errors_keep_the_portable_queue_classification() {
    type Queue = RamQueueStorage<8, 2>;
    for (error, expected) in [
        (RamStorageError::Full, QueueErrorKind::Full),
        (
            RamStorageError::EntryTooLong {
                length: 9,
                maximum: 8,
            },
            QueueErrorKind::EntryTooLong,
        ),
        (
            RamStorageError::BufferTooSmall {
                length: 1,
                required: 8,
            },
            QueueErrorKind::BufferTooSmall,
        ),
        (RamStorageError::CorruptEntry, QueueErrorKind::CorruptEntry),
    ] {
        assert_eq!(Queue::error_kind(&error), expected);
    }
}

#[test]
fn shared_producer_progresses_during_tx_and_only_consumer_pops_in_fifo_order() {
    let mut queue = RamQueueStorage::<8, 3>::new();
    block_on(queue.append(b"first")).unwrap();
    block_on(queue.append(b"second")).unwrap();
    let mut shared = SharedQueue::<CriticalSectionRawMutex, _>::new(queue);
    let (mut producer, mut consumer) = shared.split();
    let (finish_tx, tx_finished) = oneshot::channel::<()>();
    let tx_started = Cell::new(false);

    {
        let delivery = async {
            let mut copied_head = [0xa5; 8];
            let metadata = consumer.peek(&mut copied_head).await.unwrap().unwrap();
            assert_eq!(metadata.length(), 5);
            assert_eq!(&copied_head[..metadata.length()], b"first");
            tx_started.set(true);
            tx_finished.await.unwrap();
            assert_eq!(&copied_head[..metadata.length()], b"first");
            assert_eq!(&copied_head[metadata.length()..], &[0xa5; 3]);
            assert!(consumer.pop().await.unwrap());
        };
        let mut delivery = pin!(delivery);
        let mut context = Context::from_waker(Waker::noop());
        assert_eq!(delivery.as_mut().poll(&mut context), Poll::Pending);
        assert!(tx_started.get(), "consumer must be waiting on TX, not peek");

        // Single polls make a leaked mutex fail immediately instead of hanging block_on.
        assert_eq!(producer.max_entry_size(), Some(8));
        assert_eq!(producer.stats().now_or_never(), Some(stats(36, 19, 2)));
        assert_eq!(producer.append(b"third").now_or_never(), Some(Ok(())));
        assert_eq!(producer.stats().now_or_never(), Some(stats(36, 28, 3)));
        assert_eq!(
            producer.append(b"overflow").now_or_never(),
            Some(Err(RamStorageError::Full))
        );
        assert_eq!(delivery.as_mut().poll(&mut context), Poll::Pending);
        assert_eq!(producer.stats().now_or_never(), Some(stats(36, 28, 3)));

        finish_tx.send(()).unwrap();
        assert_eq!(delivery.as_mut().poll(&mut context), Poll::Ready(()));
    }

    block_on(async {
        assert_eq!(producer.stats().await, stats(36, 19, 2));
        assert_eq!(consumer.stats().await, stats(36, 19, 2));
        for entry in [b"second".as_slice(), b"third"] {
            assert_head(&mut consumer, entry).await;
            assert!(consumer.pop().await.unwrap());
        }
        assert_eq!(consumer.peek(&mut []).await.unwrap(), None);
        assert!(!consumer.pop().await.unwrap());
        assert_eq!(producer.stats().await, stats(36, 0, 0));
    });
}
