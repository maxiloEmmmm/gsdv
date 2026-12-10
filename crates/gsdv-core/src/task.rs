//! Non-generic task spawning: every background future and blocking closure goes through one
//! erased task type, so tokio's task machinery (cell, harness, vtable, panic catching) is
//! instantiated once here instead of once per spawn site in gsdv-core, gsdv-gui and gsdv-tui.
//!
//! Behaviour matches the tokio calls these replace: tasks start immediately, panics surface
//! as `JoinError`, handles can be awaited, dropped (detach) or aborted. The only cost is one
//! extra heap allocation per spawn (and per blocking result).

use std::any::Any;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use tokio::runtime::{Handle, Runtime};
use tokio::task::{JoinError, JoinHandle};

/// The single future type every background task is spawned as.
type BoxTask = Pin<Box<dyn Future<Output = ()> + Send + 'static>>;

/// The single closure type every blocking task is spawned as; the result is boxed as `Any`.
type BoxBlocking = Box<dyn FnOnce() -> Box<dyn Any + Send> + Send + 'static>;

/// Anything that can hand out a tokio runtime handle (`Runtime`, `Handle`, `Arc<Runtime>`).
///
/// Example: `spawn_on(&self.background_runtime, fut)` with `background_runtime: Arc<Runtime>`.
pub trait AsHandle {
    /// Returns the handle tasks are spawned on. Example: `runtime.as_handle()` -> `runtime.handle()`.
    fn as_handle(&self) -> &Handle;
}

impl AsHandle for Handle {
    /// A handle is its own handle. Example: `handle.as_handle()` -> `handle`.
    fn as_handle(&self) -> &Handle {
        self
    }
}

impl AsHandle for Runtime {
    /// The runtime's handle. Example: `runtime.as_handle()` -> `runtime.handle()`.
    fn as_handle(&self) -> &Handle {
        self.handle()
    }
}

impl<T: AsHandle + ?Sized> AsHandle for &T {
    /// Forwards through the reference. Example: `&Handle` -> the handle.
    fn as_handle(&self) -> &Handle {
        (**self).as_handle()
    }
}

impl<T: AsHandle + ?Sized> AsHandle for Arc<T> {
    /// Forwards through the `Arc`. Example: `Arc<Runtime>` -> the runtime's handle.
    fn as_handle(&self) -> &Handle {
        (**self).as_handle()
    }
}

/// Spawns a fire-and-forget background future on `runtime` (replaces `runtime.spawn(fut)`).
///
/// Example: `spawn_on(&self.background_runtime, async move { tx.send(load().await) })` -> handle
/// that may be dropped to detach.
pub fn spawn_on<R, F>(runtime: &R, future: F) -> JoinHandle<()>
where
    R: AsHandle + ?Sized,
    F: Future<Output = ()> + Send + 'static,
{
    spawn_boxed(runtime.as_handle(), Box::pin(future))
}

/// Spawns a fire-and-forget future on the current runtime (replaces `tokio::spawn(fut)`).
///
/// Example: inside a runtime, `spawn(async move { writer.run().await })` -> detached task.
pub fn spawn<F>(future: F) -> JoinHandle<()>
where
    F: Future<Output = ()> + Send + 'static,
{
    spawn_boxed(&Handle::current(), Box::pin(future))
}

/// Runs a blocking closure on `runtime`'s blocking pool (replaces `runtime.spawn_blocking(f)`).
///
/// Example: `spawn_blocking_on(&runtime, move || std::fs::read(path)).await` -> `Ok(bytes)`.
pub fn spawn_blocking_on<R, T, F>(runtime: &R, f: F) -> BlockingHandle<T>
where
    R: AsHandle + ?Sized,
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    BlockingHandle::new(spawn_blocking_boxed(runtime.as_handle(), erase(f)))
}

/// Runs a blocking closure on the current runtime (replaces `tokio::task::spawn_blocking(f)`).
///
/// Example: `spawn_blocking(move || scope.stamp()).await` -> `Ok(stamps)`; a panic -> `Err(JoinError)`.
pub fn spawn_blocking<T, F>(f: F) -> BlockingHandle<T>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    BlockingHandle::new(spawn_blocking_boxed(&Handle::current(), erase(f)))
}

/// Boxes a closure and its result into the shared blocking type. Example: `|| 3` -> `|| Box::new(3)`.
fn erase<T, F>(f: F) -> BoxBlocking
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    Box::new(move || Box::new(f()) as Box<dyn Any + Send>)
}

/// The only place a future is handed to tokio. Example: boxed future -> its join handle.
#[inline(never)]
fn spawn_boxed(handle: &Handle, task: BoxTask) -> JoinHandle<()> {
    handle.spawn(task)
}

/// The only place a blocking closure is handed to tokio. Example: boxed closure -> its join handle.
#[inline(never)]
fn spawn_blocking_boxed(handle: &Handle, task: BoxBlocking) -> JoinHandle<Box<dyn Any + Send>> {
    handle.spawn_blocking(task)
}

/// Join handle of a blocking task whose result type was erased for spawning.
///
/// Awaiting it yields the closure's value or the task's `JoinError`, like tokio's `JoinHandle<T>`;
/// dropping it detaches the task.
pub struct BlockingHandle<T> {
    /// The erased tokio handle.
    inner: JoinHandle<Box<dyn Any + Send>>,
    /// Remembers the result type for the downcast.
    result: std::marker::PhantomData<fn() -> T>,
}

impl<T: 'static> BlockingHandle<T> {
    /// Wraps an erased handle. Example: `JoinHandle<Box<dyn Any>>` -> `BlockingHandle<T>`.
    fn new(inner: JoinHandle<Box<dyn Any + Send>>) -> Self {
        Self {
            inner,
            result: std::marker::PhantomData,
        }
    }

    /// Whether the closure has finished. Example: a finished read -> `true`.
    pub fn is_finished(&self) -> bool {
        self.inner.is_finished()
    }

    /// Requests cancellation (only effective before the closure starts, as with tokio).
    /// Example: `handle.abort()` on a queued task -> awaiting it gives a cancelled `JoinError`.
    pub fn abort(&self) {
        self.inner.abort();
    }
}

impl<T: 'static> Future for BlockingHandle<T> {
    type Output = Result<T, JoinError>;

    /// Polls the erased handle and restores the result type. Example: `Box<dyn Any>(3)` -> `Ok(3)`.
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.inner).poll(cx).map(|result| {
            // The closure was erased from `F: FnOnce() -> T`, so the box always holds a `T`.
            result.map(|value| *value.downcast::<T>().expect("blocking task result type"))
        })
    }
}
