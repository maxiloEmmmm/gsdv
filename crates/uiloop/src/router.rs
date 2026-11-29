//! 应用持有的类型化导航历史，供事件处理器修改、视图读取。

/// 保存访问过的目的地。应用可用枚举表达嵌套路由和页面参数。
///
/// ```
/// use uiloop::Router;
///
/// #[derive(Debug, PartialEq)]
/// enum Page { List, Detail(u64) }
///
/// let mut router = Router::new(Page::List);
/// router.push(Page::Detail(42));
/// assert_eq!(router.current(), &Page::Detail(42));
/// router.back();
/// assert_eq!(router.current(), &Page::List);
/// ```
#[derive(Debug, Clone)]
pub struct Router<R> {
    /// 按访问顺序保存的路由，始终包含当前目的地。
    history: Vec<R>,
    /// 当前显示的目的地在历史中的下标。
    cursor: usize,
}

impl<R> Router<R> {
    /// 以首个目的地创建导航历史，例如 `Router::new(Page::List)`。
    pub fn new(initial: R) -> Self {
        Self {
            history: vec![initial],
            cursor: 0,
        }
    }

    /// 供根视图读取当前目的地，例如 `match router.current() { … }`。
    pub fn current(&self) -> &R {
        &self.history[self.cursor]
    }

    /// 查看返回操作的目的地，例如从详情页判断上一项是否属于同一文档。
    pub fn previous(&self) -> Option<&R> {
        self.cursor.checked_sub(1).map(|index| &self.history[index])
    }

    /// 返回按钮是否可用，例如位于初始页时返回 `false`。
    pub fn can_back(&self) -> bool {
        self.cursor > 0
    }

    /// 前进按钮是否可用，例如从详情返回列表后返回 `true`。
    pub fn can_forward(&self) -> bool {
        self.cursor + 1 < self.history.len()
    }

    /// 回到上一目的地。例如列表 → 详情 → back，回到列表；已在起点时返回 `false`。
    pub fn back(&mut self) -> bool {
        if !self.can_back() {
            return false;
        }
        self.cursor -= 1;
        true
    }

    /// 前往下一目的地。例如从详情返回列表后可前进到详情；已在终点时返回 `false`。
    pub fn forward(&mut self) -> bool {
        if !self.can_forward() {
            return false;
        }
        self.cursor += 1;
        true
    }
}

impl<R: PartialEq> Router<R> {
    /// 打开新目的地并截断前进分支。例如列表 → 详情，详情成为当前页。
    /// 重复打开当前路由时返回 `false`，原有前进分支仍然可访问。
    pub fn push(&mut self, route: R) -> bool {
        if self.current() == &route {
            return false;
        }
        self.history.truncate(self.cursor + 1);
        self.history.push(route);
        self.cursor += 1;
        true
    }

    /// 将当前目的地换成另一页，例如编辑 → 预览，两者共用一个历史位置。
    /// 与新目的地相同的相邻记录会合并。当前路由相同则返回 `false`。
    pub fn replace(&mut self, route: R) -> bool {
        if self.current() == &route {
            return false;
        }
        // 合并两侧等价记录，让一次前进或返回始终能到达另一个目的地。
        let mut last = self.cursor;
        if self.history.get(last + 1) == Some(&route) {
            last += 1;
        }
        if self.previous() == Some(&route) {
            self.cursor -= 1;
        }
        self.history[self.cursor] = route;
        self.history.drain(self.cursor + 1..last + 1);
        true
    }

    /// 依次更新历史里的每个目的地并保留有效项，例如列表删除条目后修正路由下标。
    /// 当当前项失效时使用更新后的 `fallback`。合并相邻的相同目的地，并保留游标位置。
    pub fn retain_mut(&mut self, mut fallback: R, mut keep: impl FnMut(&mut R) -> bool) {
        let mut kept = 0;
        let mut new_cursor = 0;
        for index in 0..self.history.len() {
            if !keep(&mut self.history[index]) {
                if index != self.cursor {
                    continue;
                }
                std::mem::swap(&mut self.history[index], &mut fallback);
            }
            // 原地压紧并折叠相邻记录；相等时保留当前项自身携带的数据。
            if kept > 0 && self.history[kept - 1] == self.history[index] {
                if index == self.cursor {
                    self.history.swap(kept - 1, index);
                }
            } else {
                self.history.swap(kept, index);
                kept += 1;
            }
            if index == self.cursor {
                new_cursor = kept - 1;
            }
        }
        self.history.truncate(kept);
        self.cursor = new_cursor;
    }
}
