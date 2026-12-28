#!/usr/bin/env python3
"""Generate 12-decade (10^0..10^11) scaling tables and offline SVG/HTML report for native/tpui."""

import argparse
import json
import math
import subprocess
import sys
from pathlib import Path

DECADES = [10**k for k in range(12)]
DECADE_LABELS = ["1", "10", "100", "1K", "10K", "100K", "1M", "10M", "100M", "1B", "10B", "100B"]


def fit_power_law(points):
    """Log-log linear regression: log10(y) = a + b * log10(x). Returns (a, b, r2)."""
    xs = [math.log10(max(p["n"], 1)) for p in points if p["n"] >= 10 and p["p50_us"] > 0]
    ys = [math.log10(p["p50_us"]) for p in points if p["n"] >= 10 and p["p50_us"] > 0]
    if len(xs) < 2:
        return (0.0, 1.0, 0.0)
    mx = sum(xs) / len(xs)
    my = sum(ys) / len(ys)
    sxx = sum((x - mx) ** 2 for x in xs)
    sxy = sum((x - mx) * (y - my) for x, y in zip(xs, ys))
    b = sxy / sxx if sxx > 0 else 1.0
    a = my - b * mx
    ss_tot = sum((y - my) ** 2 for y in ys)
    ss_res = sum((y - (a + b * x)) ** 2 for x, y in zip(xs, ys))
    r2 = 1.0 - (ss_res / ss_tot) if ss_tot > 0 else 1.0
    return (a, b, r2)


def build_12_decade_series(measured_pts, max_project_n, na_reason):
    by_n = {p["n"]: p["p50_us"] for p in measured_pts}
    a, b, r2 = fit_power_law(measured_pts)
    rows = []
    for n, lbl in zip(DECADES, DECADE_LABELS):
        if n in by_n:
            rows.append({"n": n, "label": lbl, "status": "M", "us": by_n[n], "note": ""})
        elif n <= max_project_n and len(measured_pts) >= 2:
            proj = 10 ** (a + b * math.log10(n))
            rows.append({"n": n, "label": lbl, "status": "P", "us": proj, "note": f"power-law b={b:.2f}"})
        else:
            rows.append({"n": n, "label": lbl, "status": "N/A", "us": None, "note": na_reason})
    return {"slope": b, "r2_log": r2, "rows": rows}


def render_svg_chart(title, series_map, width=820, height=340):
    pad_l, pad_r, pad_t, pad_b = 72, 24, 38, 48
    plot_w = width - pad_l - pad_r
    plot_h = height - pad_t - pad_b

    all_y = [r["us"] for s in series_map.values() for r in s["rows"] if r["us"] and r["us"] > 0]
    min_log_y = math.floor(math.log10(min(all_y))) if all_y else -1
    max_log_y = math.ceil(math.log10(max(all_y))) if all_y else 6

    def x_pos(n):
        return pad_l + (math.log10(n) / 11.0) * plot_w

    def y_pos(us):
        ly = math.log10(max(us, 10**min_log_y))
        return pad_t + plot_h * (1.0 - (ly - min_log_y) / max(max_log_y - min_log_y, 1))

    colors = ["#4f8cff", "#34d399", "#f59e0b", "#f472b6"]
    lines = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" width="{width}" height="{height}" style="background:#0f1117;border-radius:10px;font-family:system-ui,sans-serif">',
        f'<text x="{pad_l}" y="24" fill="#e5e7eb" font-size="14" font-weight="600">{title}</text>',
    ]
    # Grid
    for k, lbl in enumerate(DECADE_LABELS):
        x = x_pos(10**k)
        lines.append(f'<line x1="{x:.1f}" y1="{pad_t}" x2="{x:.1f}" y2="{pad_t+plot_h}" stroke="#1f2430" stroke-width="1"/>')
        lines.append(f'<text x="{x:.1f}" y="{height-16}" fill="#9ca3af" font-size="10" text-anchor="middle">{lbl}</text>')
    for ly in range(min_log_y, max_log_y + 1):
        y = y_pos(10**ly)
        lines.append(f'<line x1="{pad_l}" y1="{y:.1f}" x2="{width-pad_r}" y2="{y:.1f}" stroke="#1f2430" stroke-width="1"/>')
        unit = f"10^{ly} µs"
        lines.append(f'<text x="{pad_l-8}" y="{y+3:.1f}" fill="#9ca3af" font-size="10" text-anchor="end">{unit}</text>')

    # Series
    legend_x = pad_l
    for idx, (name, s) in enumerate(series_map.items()):
        color = colors[idx % len(colors)]
        m_pts = [(x_pos(r["n"]), y_pos(r["us"])) for r in s["rows"] if r["status"] == "M" and r["us"]]
        p_pts = [(x_pos(r["n"]), y_pos(r["us"])) for r in s["rows"] if r["status"] in ("M", "P") and r["us"]]
        if len(p_pts) >= 2:
            pts_str = " ".join(f"{x:.1f},{y:.1f}" for x, y in p_pts)
            lines.append(f'<polyline fill="none" stroke="{color}" stroke-width="1.5" stroke-dasharray="4,4" opacity="0.65" points="{pts_str}"/>')
        if len(m_pts) >= 2:
            pts_str = " ".join(f"{x:.1f},{y:.1f}" for x, y in m_pts)
            lines.append(f'<polyline fill="none" stroke="{color}" stroke-width="2.2" points="{pts_str}"/>')
        for x, y in m_pts:
            lines.append(f'<circle cx="{x:.1f}" cy="{y:.1f}" r="3.2" fill="{color}"/>')
        lines.append(f'<rect x="{legend_x}" y="{height-34}" width="10" height="10" rx="2" fill="{color}"/>')
        lines.append(f'<text x="{legend_x+14}" y="{height-25}" fill="#d1d5db" font-size="10.5">{name} (b={s["slope"]:.2f}, R²={s["r2_log"]:.3f})</text>')
        legend_x += 245

    lines.append("</svg>")
    return "\n".join(lines)


def fmt_us(us):
    if us is None:
        return "—"
    if us >= 1e6:
        return f"{us/1e6:.2f} s"
    if us >= 1e3:
        return f"{us/1e3:.2f} ms"
    return f"{us:.2f} µs"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--bin", default="native/tpui/target/release/tpui")
    ap.add_argument("--out-json", default="docs/tpui-scale.json")
    ap.add_argument("--out-html", default="docs/tpui-scale.html")
    ap.add_argument("--from-json", default=None)
    args = ap.parse_args()

    if args.from_json:
        raw = json.loads(Path(args.from_json).read_text())
    else:
        proc = subprocess.run([args.bin, "--bench-scale"], check=True, capture_output=True, text=True)
        raw = json.loads(proc.stdout)
        Path(args.out_json).write_text(json.dumps(raw, indent=2) + "\n")

    series = {
        "workspace_index_rebuild": build_12_decade_series(
            raw["workspace_index_rebuild"], 1_000_000, "Exceeds single-desktop workspace RAM budget"
        ),
        "streaming_markdown": build_12_decade_series(
            raw["streaming_markdown"], 10_000_000, "Exceeds single-message UI text buffer limit"
        ),
        "galley_cache_lookup": build_12_decade_series(
            raw["galley_cache_lookup"], 100_000_000_000, ""
        ),
    }

    svg = render_svg_chart("native/tpui — 12-Decade Scaling (1 to 100B, Solid = Measured M, Dashed = Projected P)", series)
    tables = []
    for name, s in series.items():
        rows_html = "\n".join(
            f"<tr><td>{r['label']}</td><td>{r['status']}</td><td>{fmt_us(r['us'])}</td><td>{r['note']}</td></tr>"
            for r in s["rows"]
        )
        tables.append(
            f"<h3>{name} (slope={s['slope']:.2f}, R²_log={s['r2_log']:.4f})</h3>"
            f"<table><thead><tr><th>Scale</th><th>Label</th><th>Latency (p50)</th><th>Notes</th></tr></thead>"
            f"<tbody>{rows_html}</tbody></table>"
        )

    html = f"""<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>tpui 12-Decade Scaling Report</title>
<style>body{{background:#0b0d12;color:#e5e7eb;font-family:system-ui,sans-serif;max-width:900px;margin:28px auto;padding:0 16px}}
table{{border-collapse:collapse;width:100%;margin-bottom:24px;font-size:13px}}
th,td{{border:1px solid #232836;padding:6px 10px;text-align:left}}th{{background:#151924}}</style></head>
<body><h1>native/tpui 12-Decade Scaling Report</h1>{svg}{''.join(tables)}</body></html>
"""
    Path(args.out_html).write_text(html)
    print(f"Wrote {args.out_json} and {args.out_html}")


if __name__ == "__main__":
    main()
