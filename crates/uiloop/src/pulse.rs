//! 循环线程此刻在做什么，供别的线程查看（卡顿记录用）。
//!
//! 每个回调开始时写两个原子变量，空闲时写一个：不加锁，循环线程不会等观察者。

use std::sync::atomic::{AtomicPtr, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// 一个线程的心跳：正在做的事和它开始的时刻。写的一方只有被观察的线程。
#[derive(Debug)]
pub struct Pulse {
    /// 毫秒刻度的起点。
    origin: Instant,
    /// 正在做的事开始的刻度加一；0 表示空闲（在等事件）。
    began: AtomicU64,
    /// 正在做的事的名字；空闲时留着上一个。
    what: AtomicPtr<&'static str>,
}

/// 一件还没做完的事，见 [`Pulse::busy`]。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Busy {
    /// 名字，例如 `"CheckFiles"`、`"draw"`。
    pub what: &'static str,
    /// 开始的刻度：两次看到的值相同，就是同一件事。
    pub began: u64,
    /// 到现在做了多久。
    pub lasted: Duration,
}

impl Default for Pulse {
    /// 空闲的心跳。示例：`Pulse::default().busy()` -> `None`。
    fn default() -> Self {
        Self {
            origin: Instant::now(),
            began: AtomicU64::new(0),
            what: AtomicPtr::new(std::ptr::from_ref(&"").cast_mut()),
        }
    }
}

impl Pulse {
    /// 开始做一件事；`at` 是调用方刚读过的时钟。
    ///
    /// 适用于每个可能卡住的步骤之前。示例：`begin(&"draw", now)` -> `busy()` 的 `what` 是 `"draw"`。
    pub fn begin(&self, what: &'static &'static str, at: Instant) {
        let began = at.saturating_duration_since(self.origin).as_millis() as u64 + 1;
        self.what
            .store(std::ptr::from_ref(what).cast_mut(), Ordering::Relaxed);
        self.began.store(began, Ordering::Release);
    }

    /// 做完了，开始等下一件事。示例：`idle()` -> `busy()` 是 `None`。
    pub fn idle(&self) {
        self.began.store(0, Ordering::Release);
    }

    /// 正在做的事；空闲时 `None`。别的线程隔一段时间调用一次。
    ///
    /// 示例：`"draw"` 开始 6 秒后 -> `Some(Busy { what: "draw", lasted: 6s, .. })`。
    pub fn busy(&self) -> Option<Busy> {
        let began = self.began.load(Ordering::Acquire);
        let started = Duration::from_millis(began.checked_sub(1)?);
        // SAFETY: 这个指针只来自 `&'static &'static str`（`begin` 的参数或默认值）。
        let what = unsafe { *self.what.load(Ordering::Relaxed) };
        Some(Busy {
            what,
            began,
            lasted: self.origin.elapsed().saturating_sub(started),
        })
    }
}
