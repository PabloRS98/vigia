//! SVG geometry helpers for circular donut gauges and full-width sparklines.

use std::f32::consts::PI;

/// Builds an SVG arc command inside a 100x100 viewbox centered at (50,50) with radius 40.
/// Clamps to [0, 99.9] so the arc remains valid even at 100%.
pub fn donut_arc_path(percent: f32) -> String {
    let p = if percent.is_finite() {
        percent.clamp(0.0, 99.9)
    } else {
        0.0
    };
    if p <= 0.1 {
        return String::new();
    }
    let angle_deg = p / 100.0 * 360.0;
    let rad = (angle_deg - 90.0) * PI / 180.0;
    let r = 40.0f32;
    let ex = 50.0 + r * rad.cos();
    let ey = 50.0 + r * rad.sin();
    let large = if angle_deg > 180.0 { 1 } else { 0 };
    format!("M 50 10 A 40 40 0 {large} 1 {ex:.2} {ey:.2}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn donut_arc_handles_bounds() {
        assert!(donut_arc_path(0.0).is_empty());
        assert!(donut_arc_path(25.0).contains("A 40 40 0 0 1"));
        assert!(donut_arc_path(75.0).contains("A 40 40 0 1 1"));
        assert!(donut_arc_path(100.0).contains("A 40 40 0 1 1"));
    }
}
