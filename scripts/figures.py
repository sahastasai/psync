#!/usr/bin/env python3
"""Draw the book's benchmark figures as inline SVG: book/src/figures/*.svg.

A chapter includes one with `{{#include ../figures/NAME.svg}}`, so the SVG sits in the page and
follows mdbook's theme (text in `currentColor`, bars in `--psync-series-1`, set per theme in
book/theme/quiz.css). Every number here is copied from the chapter that measured it, named next to
each data set; change both together.

    scripts/figures.py          # from the repository root
"""
import html
import pathlib

OUT = pathlib.Path(__file__).resolve().parent.parent / "book" / "src" / "figures"

# Measured in book/src/case-studies/graph-suite.md (graph_suite, sequential vs psync).
GRAPH_SUITE = [
    ("P1 independent awaits", [
        ("anza-xyz/agave", 3.41), ("matrix-org/matrix-rust-sdk", 4.50),
        ("loco-rs/loco", 1.57), ("LemmyNet/lemmy", 5.99)]),
    ("P2 await in a loop", [
        ("delta-io/delta-rs", 5.99), ("apache/datafusion", 5.98), ("LemmyNet/lemmy", 4.99),
        ("jdx/mise (fission)", 3.49), ("launchbadge/sqlx (fission, hinted)", 5.99),
        ("apache/iggy (fission)", 3.99)]),
    ("P3 per-item chains", [
        ("kube-rs/kube", 5.88), ("neondatabase/neon", 3.15), ("quickwit-oss/quickwit", 6.89)]),
    ("P4 late start", [
        ("GreptimeTeam/greptimedb", 1.57), ("sigp/lighthouse", 1.66), ("zed-industries/zed", 2.50)]),
]

# Measured in book/src/case-studies/kube-datafusion.md ("under load").
UNDER_LOAD = [
    ("Under load", [
        ("one client at a time (low end)", 3.4), ("busy server", 5.2),
        ("CPU-saturated client", 4.4), ("8 clients, kube-rs throughput", 2.0),
        ("8 clients, DataFusion throughput", 1.7), ("32 clients, kube-rs throughput", 1.03),
        ("32 clients, DataFusion refresh", 0.76)]),
]

# Measured in book/src/phase2/audit.md (speculated download, unlimited bandwidth).
PHASE2_SPEC = [
    ("Speculation, by added latency", [
        ("0 ms", 1.84), ("20 ms", 2.05), ("100 ms", 2.66),
        ("100 ms, 20 MB/s", 1.92), ("100 ms, 5 MB/s", 1.79)]),
]


def hbars(name, title, groups, xmax, note):
    """Horizontal bars, one row per measurement, grouped, with a reference line at 1x."""
    label_w, plot_w, row_h, gap, top = 250, 330, 22, 4, 34
    rows = sum(len(items) for _, items in groups) + (len(groups) if len(groups) > 1 else 0)
    height = top + rows * row_h + 30
    width = label_w + plot_w + 60
    x = lambda v: label_w + v / xmax * plot_w  # noqa: E731
    out = [
        f'<figure class="psync-figure psync-chart">',
        f'<svg viewBox="0 0 {width} {height}" role="img" aria-label="{html.escape(title)}" '
        f'style="max-width:{width}px;width:100%;font-size:12px">',
        f'<text x="0" y="16" fill="currentColor" font-weight="600" font-size="14">{html.escape(title)}</text>',
    ]
    y = top
    for group, items in groups:
        if len(groups) > 1:
            out.append(f'<text x="0" y="{y + 15}" fill="currentColor" font-weight="600">{html.escape(group)}</text>')
            y += row_h
        for label, v in items:
            x0, x1 = x(0), x(min(v, xmax))
            h = row_h - gap * 2
            r = min(4, (x1 - x0) / 2)
            # Rounded at the data end only, square at the baseline.
            path = (f"M{x0:.1f},{y + gap} H{x1 - r:.1f} Q{x1:.1f},{y + gap} {x1:.1f},{y + gap + r} "
                    f"V{y + gap + h - r} Q{x1:.1f},{y + gap + h} {x1 - r:.1f},{y + gap + h} H{x0:.1f} Z")
            tip = f"{label}: {v:.2f}×"
            out.append(f'<g><title>{html.escape(tip)}</title>'
                       f'<rect x="0" y="{y}" width="{width}" height="{row_h}" fill="transparent"/>'
                       f'<text x="{label_w - 8}" y="{y + 15}" fill="currentColor" text-anchor="end" opacity="0.85">{html.escape(label)}</text>'
                       f'<path d="{path}" fill="var(--psync-series-1)"/>'
                       f'<text x="{max(x1, x(1)) + 5:.1f}" y="{y + 15}" fill="currentColor">{v:.2f}×</text></g>')
            y += row_h
    # Axis: ticks at whole multiples, and the 1x line ("as fast as sequential").
    base = y + 4
    out.append(f'<line x1="{x(0)}" y1="{top}" x2="{x(0)}" y2="{base}" stroke="currentColor" opacity="0.4"/>')
    for t in range(0, int(xmax) + 1):
        out.append(f'<text x="{x(t):.1f}" y="{base + 14}" fill="currentColor" opacity="0.6" text-anchor="middle">{t}×</text>')
    out.append(f'<line x1="{x(1):.1f}" y1="{top}" x2="{x(1):.1f}" y2="{base}" stroke="currentColor" '
               f'stroke-dasharray="3 3" opacity="0.6"><title>1×: as fast as the sequential code</title></line>')
    out.append("</svg>")
    out.append(f"<figcaption>{note}</figcaption></figure>")
    (OUT / f"{name}.svg").write_text("\n".join(out) + "\n")


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    hbars("graph-suite", "Speedup over the sequential code, 16 real-world shapes", GRAPH_SUITE, 7,
          "Geometric mean 3.8×. The dashed line is 1×. Data: <a href=\"../case-studies/graph-suite.html\">Sixteen real-world shapes</a>.")
    hbars("under-load", "kube-rs and DataFusion under load", UNDER_LOAD, 6,
          "Below the dashed line psync is slower: 32 clients refreshing a catalog at once overload the server. Data: <a href=\"../case-studies/kube-datafusion.html\">kube-rs and DataFusion</a>.")
    hbars("phase2-spec", "Phase II: speculated download, by latency", PHASE2_SPEC, 3,
          "Speedup of the speculated version over the sequential original; the 0 ms row is within the machine's noise. Data: <a href=\"../phase2/audit.html\">The audit</a>.")


if __name__ == "__main__":
    main()
