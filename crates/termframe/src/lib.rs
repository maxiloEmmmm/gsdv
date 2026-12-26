//! termframe：高性能 crossterm TUI 渲染工具集。
//!
//! 设计原则（详见仓库 `docs/tui-crate-design.md`）：
//! - 以行为单位比较和输出，不按格子建缓冲区；
//! - 帧内存与渲染器缓冲区跨帧复用，稳态不分配；
//! - 输出端用足终端能力：滚动区域、ECH、按重叠关系重画、同步输出、一帧一次写出；
//! - 库而非框架：不接管主循环，后台线程只通过 channel 交出事件。

#![warn(missing_docs)]

pub mod caps;
pub mod diff;
#[cfg(all(feature = "term", unix))]
pub mod embed;
pub mod frame;
pub mod geom;
#[cfg(feature = "image")]
pub mod image;
pub mod input;
#[cfg(feature = "markdown")]
pub mod markdown;
pub mod pacing;
pub mod session;
pub mod style;
#[cfg(feature = "markdown")]
pub mod table;
#[cfg(feature = "term")]
pub mod term;
pub mod text;
#[cfg(feature = "widgets")]
pub mod widgets;

pub use caps::Capabilities;
pub use diff::{DiffOptions, FrameStats, Renderer};
pub use frame::{Frame, Line, Overlay, OverlayText};
pub use geom::{Rect, weighted_lengths};
pub use pacing::FramePacer;
pub use session::{Session, SessionBuilder};
pub use style::{Rgb, Style};
