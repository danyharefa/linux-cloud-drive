//! Pure in-memory SVG sparkline chart for the Real-time Sync & Storage Monitor card.

use iced::widget::svg;
use iced::{Length, Theme};

/// Builds a crisp SVG line+area chart from recent live transfer-rate samples (bytes/sec).
pub fn build_sync_sparkline_svg(samples: &[u64], dark_mode: bool) -> String {
    let width = 320.0_f32;
    let height = 92.0_f32;
    let pad_x = 8.0_f32;
    let pad_top = 12.0_f32;
    let pad_bottom = 12.0_f32;
    let usable_w = width - pad_x * 2.0;
    let usable_h = height - pad_top - pad_bottom;

    let stroke = if dark_mode { "#3B82F6" } else { "#2563EB" };
    let grid = if dark_mode { "#1E293B" } else { "#E2E8F0" };
    let fill_top = if dark_mode { "0.32" } else { "0.22" };

    let pts: Vec<(f32, f32)> = if samples.len() < 2 {
        let base_y = height - pad_bottom;
        vec![(pad_x, base_y), (width - pad_x, base_y)]
    } else {
        let max_v = samples.iter().copied().max().unwrap_or(0);
        let step_x = usable_w / ((samples.len() - 1) as f32);
        samples
            .iter()
            .enumerate()
            .map(|(i, &val)| {
                let x = pad_x + (i as f32) * step_x;
                let ratio = if max_v == 0 {
                    0.0
                } else {
                    (val as f32 / max_v as f32).clamp(0.0, 1.0)
                };
                let y = height - pad_bottom - ratio * usable_h;
                (x, y)
            })
            .collect()
    };

    let line_points: String = pts
        .iter()
        .map(|(x, y)| format!("{x:.1},{y:.1}"))
        .collect::<Vec<_>>()
        .join(" ");

    let first_x = pts.first().map(|p| p.0).unwrap_or(pad_x);
    let last_pt = pts.last().copied().unwrap_or((width - pad_x, height - pad_bottom));
    let base_y = height - pad_bottom;
    let area_path = format!(
        "M {first_x:.1},{base_y:.1} L {} L {:.1},{base_y:.1} Z",
        pts.iter()
            .map(|(x, y)| format!("{x:.1},{y:.1}"))
            .collect::<Vec<_>>()
            .join(" L "),
        last_pt.0
    );

    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}">
  <defs>
    <linearGradient id="syncArea" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0%" stop-color="{stroke}" stop-opacity="{fill_top}"/>
      <stop offset="100%" stop-color="{stroke}" stop-opacity="0.02"/>
    </linearGradient>
  </defs>
  <line x1="{pad_x}" y1="24" x2="{right}" y2="24" stroke="{grid}" stroke-width="1" stroke-dasharray="3 3"/>
  <line x1="{pad_x}" y1="52" x2="{right}" y2="52" stroke="{grid}" stroke-width="1" stroke-dasharray="3 3"/>
  <line x1="{pad_x}" y1="{base_y}" x2="{right}" y2="{base_y}" stroke="{grid}" stroke-width="1"/>
  <path d="{area_path}" fill="url(#syncArea)"/>
  <polyline points="{line_points}" fill="none" stroke="{stroke}" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"/>
  <circle cx="{lx:.1}" cy="{ly:.1}" r="3.6" fill="{stroke}"/>
</svg>"##,
        right = width - pad_x,
        lx = last_pt.0,
        ly = last_pt.1
    )
}

pub fn sparkline_widget<'a>(samples: &[u64], dark_mode: bool) -> svg::Svg<'a, Theme> {
    let raw = build_sync_sparkline_svg(samples, dark_mode).into_bytes();
    svg(svg::Handle::from_memory(raw))
        .width(Length::Fill)
        .height(Length::Fixed(92.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_valid_svg_for_idle_and_active_sync_series() {
        let idle = build_sync_sparkline_svg(&[0, 0, 0, 0], true);
        assert!(idle.contains("<svg"));
        assert!(idle.contains("<polyline"));
        assert!(idle.contains("#3B82F6"));

        let active = build_sync_sparkline_svg(&[0, 1024, 4096, 2048, 8192], false);
        assert!(active.contains("#2563EB"));
        assert!(active.contains("<circle"));
    }
}
