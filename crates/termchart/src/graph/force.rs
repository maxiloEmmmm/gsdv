//! 力导向布局：移植 d3-force v3（forceSimulation、forceLink、forceManyBody、forceCenter、
//! forceX / forceY；ISC 许可，Mike Bostock）。与 G2 `forceGraph` 一样，停止计时器后同步迭代
//! `ceil(log(alphaMin) / log(1 - alphaDecay))` = 300 步。
//!
//! 与 d3 的差别：多体斥力按节点对精确求和（不用 Barnes-Hut 四叉树近似），节点数在几百以内时
//! 开销可接受；随机抖动用与 d3 相同的 LCG，结果确定。

use super::Lcg;

/// 力导向参数。
#[derive(Debug, Clone, Copy)]
pub struct ForceOptions {
    /// 连通（`forceCenter`）；为假时用 `forceX` / `forceY` 把分离的子图拉向中心。
    pub joint: bool,
    /// 多体力强度（负数为斥力）。
    pub node_strength: f64,
    /// 连线力强度；`None` 用 d3 默认 `1 / min(度(源), 度(目标))`。
    pub link_strength: Option<f64>,
    /// 连线目标长度。
    pub link_distance: f64,
}

impl Default for ForceOptions {
    fn default() -> Self {
        ForceOptions {
            joint: true,
            node_strength: -30.0,
            link_strength: None,
            link_distance: 30.0,
        }
    }
}

/// 运行模拟，返回每个节点的 (x, y)。`links` 为节点下标对。
pub fn simulate(n: usize, links: &[(usize, usize)], o: ForceOptions) -> Vec<(f64, f64)> {
    let mut random = Lcg::default();
    let mut jiggle = move || (random.next_f64() - 0.5) * 1e-6;
    // 初始位置：叶序螺旋（d3 `initializeNodes`）。
    let initial_angle = std::f64::consts::PI * (3.0 - 5f64.sqrt());
    let mut x: Vec<f64> = Vec::with_capacity(n);
    let mut y: Vec<f64> = Vec::with_capacity(n);
    for i in 0..n {
        let radius = 10.0 * (0.5 + i as f64).sqrt();
        let angle = i as f64 * initial_angle;
        x.push(radius * angle.cos());
        y.push(radius * angle.sin());
    }
    let (mut vx, mut vy) = (vec![0.0; n], vec![0.0; n]);
    let links: Vec<(usize, usize)> = links
        .iter()
        .copied()
        .filter(|&(s, t)| s < n && t < n)
        .collect();
    let mut count = vec![0usize; n];
    for &(s, t) in &links {
        count[s] += 1;
        count[t] += 1;
    }
    let bias: Vec<f64> = links
        .iter()
        .map(|&(s, t)| count[s] as f64 / (count[s] + count[t]) as f64)
        .collect();
    let strengths: Vec<f64> = links
        .iter()
        .map(|&(s, t)| {
            o.link_strength
                .unwrap_or_else(|| 1.0 / count[s].min(count[t]).max(1) as f64)
        })
        .collect();
    let alpha_min: f64 = 0.001;
    let alpha_decay = 1.0 - alpha_min.powf(1.0 / 300.0);
    let velocity_decay = 0.6;
    let steps = (alpha_min.ln() / (1.0 - alpha_decay).ln()).ceil() as usize;
    let mut alpha = 1.0;
    for _ in 0..steps {
        alpha += (0.0 - alpha) * alpha_decay;
        // forceLink
        for (k, &(s, t)) in links.iter().enumerate() {
            let mut dx = x[t] + vx[t] - x[s] - vx[s];
            if dx == 0.0 {
                dx = jiggle();
            }
            let mut dy = y[t] + vy[t] - y[s] - vy[s];
            if dy == 0.0 {
                dy = jiggle();
            }
            let l = (dx * dx + dy * dy).sqrt();
            let l = (l - o.link_distance) / l * alpha * strengths[k];
            let (dx, dy) = (dx * l, dy * l);
            let b = bias[k];
            vx[t] -= dx * b;
            vy[t] -= dy * b;
            vx[s] += dx * (1.0 - b);
            vy[s] += dy * (1.0 - b);
        }
        // forceManyBody（精确两两求和）
        for i in 0..n {
            let (mut fx, mut fy) = (0.0, 0.0);
            for j in 0..n {
                if i == j {
                    continue;
                }
                let mut dx = x[j] - x[i];
                let mut dy = y[j] - y[i];
                let mut l = dx * dx + dy * dy;
                if dx == 0.0 {
                    dx = jiggle();
                    l += dx * dx;
                }
                if dy == 0.0 {
                    dy = jiggle();
                    l += dy * dy;
                }
                if l < 1.0 {
                    l = l.sqrt();
                }
                let w = o.node_strength * alpha / l;
                fx += dx * w;
                fy += dy * w;
            }
            vx[i] += fx;
            vy[i] += fy;
        }
        if o.joint {
            // forceCenter(0, 0)
            if n > 0 {
                let sx = x.iter().sum::<f64>() / n as f64;
                let sy = y.iter().sum::<f64>() / n as f64;
                for i in 0..n {
                    x[i] -= sx;
                    y[i] -= sy;
                }
            }
        } else {
            // forceX(0) / forceY(0)，强度 0.1
            for i in 0..n {
                vx[i] += -x[i] * 0.1 * alpha;
                vy[i] += -y[i] * 0.1 * alpha;
            }
        }
        for i in 0..n {
            vx[i] *= velocity_decay;
            x[i] += vx[i];
            vy[i] *= velocity_decay;
            y[i] += vy[i];
        }
    }
    x.into_iter().zip(y).collect()
}
