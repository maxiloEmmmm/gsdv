//! sequenceDiagram 的解析（[`parse`]），产出 [`diagram::sequence::Sequence`]。
//!
//! 语句按换行或 `;` 分隔，`%%` 之后是注释。不认识或不支持的写法给出带行列与改法建议的警告并跳过；
//! 只有超过不可信输入上限（语句数、参与者数、嵌套深度）才是错误。消息缺少发送方或接收方
//! （`A->>: hi`）是警告，那一行跳过。

mod parse;
#[cfg(test)]
mod tests;

pub use parse::parse;
