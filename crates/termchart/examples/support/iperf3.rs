//! iperf3 `--json-stream` 解析（使用者代码示例）。
//!
//! iperf3 3.17 起的 `--json-stream` 每行一个 JSON 事件：`start`、每个统计区间一个 `interval`、
//! 结束时 `end`。`interval.data.streams[]` 是各个并发流（`-P N`）在该区间的统计，
//! `interval.data.sum` 是合计。这里只取图表需要的字段。

/// 一个流在一个区间的吞吐。
#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    /// 流名（socket 编号；合计为 "SUM"）。
    pub stream: String,
    /// 区间结束时刻（秒，从测试开始算）。
    pub t: f64,
    /// 吞吐（Mbit/s）。
    pub mbps: f64,
    /// 重传次数（TCP 发送端才有）。
    pub retransmits: Option<f64>,
}

/// 解析一行；不是 interval 事件或格式不对时返回空。`with_sum` 为真时附带合计流。
pub fn parse_line(line: &str, with_sum: bool) -> Vec<Sample> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
        return Vec::new();
    };
    if v.get("event").and_then(|e| e.as_str()) != Some("interval") {
        return Vec::new();
    }
    let data = &v["data"];
    let sample = |s: &serde_json::Value, name: String| -> Option<Sample> {
        Some(Sample {
            stream: name,
            t: s.get("end")?.as_f64()?,
            mbps: s.get("bits_per_second")?.as_f64()? / 1e6,
            retransmits: s.get("retransmits").and_then(|r| r.as_f64()),
        })
    };
    let mut out: Vec<Sample> = data["streams"]
        .as_array()
        .map(|streams| {
            streams
                .iter()
                .filter_map(|s| {
                    sample(
                        s,
                        format!("#{}", s.get("socket").and_then(|x| x.as_i64()).unwrap_or(0)),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    if with_sum {
        out.extend(sample(&data["sum"], "SUM".to_string()));
    }
    out
}

/// 生成与 iperf3 格式一致的模拟数据（`--demo` 与测试用）：`streams` 个流、第 `second` 秒。
pub fn demo_line(second: u32, streams: u32) -> String {
    let mut items = Vec::new();
    let mut total = 0.0;
    for i in 0..streams {
        // 每个流一条不同相位的波动，模拟拥塞窗口变化。
        let base = 220.0 + 60.0 * f64::from(i);
        let wave = (f64::from(second) * (0.35 + 0.07 * f64::from(i)) + f64::from(i)).sin() * 70.0;
        let dip = if (second + i * 7).is_multiple_of(23) {
            -150.0
        } else {
            0.0
        };
        let mbps = (base + wave + dip).max(5.0);
        total += mbps;
        items.push(format!(
            r#"{{"socket":{},"start":{},"end":{},"seconds":1.0,"bytes":{},"bits_per_second":{},"retransmits":{},"omitted":false,"sender":true}}"#,
            5 + i * 2,
            second.saturating_sub(1),
            second,
            (mbps * 1e6 / 8.0) as u64,
            mbps * 1e6,
            u32::from(dip < 0.0) * 3,
        ));
    }
    format!(
        r#"{{"event":"interval","data":{{"streams":[{}],"sum":{{"start":{},"end":{},"seconds":1.0,"bytes":{},"bits_per_second":{},"retransmits":0,"omitted":false,"sender":true}}}}}}"#,
        items.join(","),
        second.saturating_sub(1),
        second,
        (total * 1e6 / 8.0) as u64,
        total * 1e6
    )
}
