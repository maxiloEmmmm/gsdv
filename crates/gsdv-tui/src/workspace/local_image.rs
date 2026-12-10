//! 本地图片解码、缓存与画廊状态。
//!
//! 文件读取和图片解码只在后台任务执行；TUI 绘制只读取 core 缓存里已经解码的像素。

pub(crate) use gsdv_core::workspace::local_image::*;
