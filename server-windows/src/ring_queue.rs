use std::collections::VecDeque;
use std::sync::{Condvar, Mutex};
use std::time::Duration;

use crate::protocol::PACKET_WIRE_BYTES;

/// Tiny bounded packet queue between WASAPI capture and TCP sender.
/// If the queue is full (capacity = 3 packets = 15 ms max), the OLDEST
/// packet is dropped so latency can NEVER accumulate.
pub struct PacketQueue {
    inner: Mutex<QueueState>,
    condvar: Condvar,
    capacity: usize,
}

struct QueueState {
    packets: VecDeque<[u8; PACKET_WIRE_BYTES]>,
    closed: bool,
}

impl PacketQueue {
    pub fn new(capacity: usize) -> Self {
        Self {
            inner: Mutex::new(QueueState {
                packets: VecDeque::with_capacity(capacity),
                closed: false,
            }),
            condvar: Condvar::new(),
            capacity: capacity.max(1),
        }
    }

    /// Pushes a packet. Returns (dropped_oldest, current_len).
    pub fn push_drop_oldest(&self, pkt: [u8; PACKET_WIRE_BYTES]) -> (bool, usize) {
        let mut guard = self.inner.lock().unwrap();
        let mut dropped = false;
        while guard.packets.len() >= self.capacity {
            guard.packets.pop_front();
            dropped = true;
        }
        guard.packets.push_back(pkt);
        let len = guard.packets.len();
        self.condvar.notify_one();
        (dropped, len)
    }

    /// Waits up to `timeout` for the next packet. Returns `None` on timeout or close.
    pub fn pop_timeout(&self, timeout: Duration) -> Option<([u8; PACKET_WIRE_BYTES], usize)> {
        let mut guard = self.inner.lock().unwrap();
        if guard.packets.is_empty() && !guard.closed {
            let (g, _) = self.condvar.wait_timeout(guard, timeout).unwrap();
            guard = g;
        }
        let pkt = guard.packets.pop_front()?;
        let len = guard.packets.len();
        Some((pkt, len))
    }

    pub fn clear(&self) {
        let mut guard = self.inner.lock().unwrap();
        guard.packets.clear();
    }

    pub fn close(&self) {
        let mut guard = self.inner.lock().unwrap();
        guard.closed = true;
        self.condvar.notify_all();
    }

    pub fn reopen(&self) {
        let mut guard = self.inner.lock().unwrap();
        guard.closed = false;
        guard.packets.clear();
    }
}
