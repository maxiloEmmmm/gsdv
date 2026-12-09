//! flowchart / graph 的解析（[`parse`]），产出 [`diagram::flowchart::Flowchart`]：节点与形状
//! （含 `@{ shape: … }` 形状表）、边（id、`e1@{ curve / animate / animation }`）、子图、`classDef` / `style` / `linkStyle`。

mod edge_id;
mod flow;
mod parse;
mod shapes;
#[cfg(test)]
mod tests;

pub use parse::{parse, parse_direction};
#[cfg(test)]
#[path = "animation_test.rs"]
mod animation_test;
