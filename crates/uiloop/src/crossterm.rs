//! crossterm 接入（feature `crossterm`，crossterm 0.29）。
//!
//! 终端输入也是事件：独立线程阻塞读取 `crossterm::event::read()`，转换后投递到循环。
//! 主循环用 [`Runtime::run`](crate::Runtime::run) 阻塞等待事件，没有空闲轮询。
//!
//! ```no_run
//! # use uiloop::{App, Config, Ctx, Handler, Runtime};
//! enum Event { Input(::crossterm::event::Event), Quit }
//! # struct State;
//! # impl Handler<Event> for State { fn handle(&mut self, _: Event, _: &mut Ctx<'_, Event>) {} }
//! # impl App<Event> for State { fn render(&mut self, _: &mut Ctx<'_, Event>) {} }
//! let mut runtime = Runtime::new(Config::default());
//! uiloop::crossterm::spawn_input(runtime.sender(), |event| Some(Event::Input(event))).unwrap();
//! runtime.run(&mut State);
//! ```

use crate::Sender;
use std::io;
use std::thread::{self, JoinHandle};

/// 启动终端输入监听线程：每个 crossterm 事件经 `map` 转换后投递（`None` 表示丢弃）。
///
/// 循环结束（投递失败）或读取出错（终端已关闭）时线程退出。
///
/// 注意：必须在终端能力查询等直接读 tty 的步骤**之后**启动，否则查询回复会被当成按键。
pub fn spawn_input<E, F>(sender: Sender<E>, map: F) -> io::Result<JoinHandle<()>>
where
    E: Send + 'static,
    F: Fn(::crossterm::event::Event) -> Option<E> + Send + 'static,
{
    thread::Builder::new()
        .name("uiloop-crossterm-input".to_string())
        .spawn(move || {
            while let Ok(event) = ::crossterm::event::read() {
                let Some(event) = map(event) else {
                    continue;
                };
                if sender.send(event).is_err() {
                    break;
                }
            }
        })
}
