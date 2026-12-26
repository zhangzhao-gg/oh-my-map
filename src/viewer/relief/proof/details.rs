//! [INPUT]: 已生成的 proof JSON 中的通行对照、地形警告和模型提示
//! [OUTPUT]: 可离线展开的中文验收摘要，对 MOD 名称和消息做 HTML 文本转义
//! [POS]: 将 Agent 的结构化检查结果交给人阅读，不重复计算风险
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use serde_json::Value;
use std::fmt::Write;

fn list(data: &Value) -> &[Value] {
    data.as_array().map_or(&[], Vec::as_slice)
}

fn text(v: &Value) -> String {
    v.as_str()
        .unwrap_or_default()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn distance(v: &Value) -> String {
    v.as_f64()
        .map_or_else(|| "不通".into(), |n| format!("{n:.2}"))
}

fn route_row(route: &Value) -> String {
    let q = &route["query"];
    let mode = if q["land_only"] == true {
        "陆路"
    } else {
        "允许航线"
    };
    let class = if route["reachable_after"] == true {
        ""
    } else {
        "warn"
    };
    format!(
        "<li><span>{} → {} <small>{mode}</small></span><span class=\"{class}\">{} → {}</span></li>",
        text(&q["from"]),
        text(&q["to"]),
        distance(&route["distance_before"]),
        distance(&route["distance_after"])
    )
}

fn findings(data: &[Value]) -> String {
    let mut rows = String::new();
    for item in data.iter().take(40) {
        let class = if item["blocking"] == true { "warn" } else { "" };
        let _ = write!(
            rows,
            "<li class=\"{class}\">{}</li>",
            text(&item["message"])
        );
    }
    if data.len() > 40 {
        rows.push_str("<li>更多提示见原始数据。</li>");
    }
    rows
}

pub(super) fn render(report: &Value) -> String {
    let checks = &report["checks"];
    let routes = list(&checks["route_comparison"]);
    let total = routes.len();
    let ok = routes
        .iter()
        .filter(|r| r["reachable_after"] == true)
        .count();
    let label = if total == 0 {
        "未指定路线".to_string()
    } else {
        format!("指定路线 {ok}/{total} 可通行")
    };
    let mut html = format!(
        "<details><summary>{label}　·　超过 45° 的改动面 {} 个</summary>",
        checks["over_45_degrees"]
    );
    if total > 0 {
        html.push_str("<h3>路线距离 <small>原图 → 方案，按地图单位估算</small></h3><ul>");
        html.extend(routes.iter().map(route_row));
        html.push_str("</ul>");
    }
    let rows = findings(list(&report["findings"]));
    if !rows.is_empty() {
        let _ = write!(html, "<h3>本次改动</h3><ul>{rows}</ul>");
    }
    let warnings = list(&report["rendering"]["after"]["assets"]["warnings"]);
    if !warnings.is_empty() {
        html.push_str("<h3>模型与贴图</h3><ul>");
        for value in warnings.iter().take(5) {
            let _ = write!(html, "<li>{}</li>", text(value));
        }
        html.push_str("</ul>");
    }
    html.push_str("<p>通行按相邻三角面估算，实际寻路和脚本行为仍需进游戏验证。</p></details>");
    html
}
