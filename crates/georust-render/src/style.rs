/// The built-in symbolization used until the style registry arrives in Phase 7.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderStyle {
    /// The image background. Use a transparent color for `TRANSPARENT=TRUE`.
    pub background: [u8; 4],
    pub point_fill: [u8; 4],
    pub point_stroke: [u8; 4],
    pub point_radius: f32,
    pub line_color: [u8; 4],
    pub line_width: f32,
    pub polygon_fill: [u8; 4],
    pub polygon_stroke: [u8; 4],
    pub polygon_stroke_width: f32,
}

impl Default for RenderStyle {
    fn default() -> Self {
        Self {
            background: [255, 255, 255, 255],
            point_fill: [196, 48, 43, 255],
            point_stroke: [120, 24, 21, 255],
            point_radius: 4.0,
            line_color: [32, 84, 148, 255],
            line_width: 2.0,
            polygon_fill: [76, 153, 112, 170],
            polygon_stroke: [38, 96, 68, 255],
            polygon_stroke_width: 1.5,
        }
    }
}

impl RenderStyle {
    /// The default style with a transparent background.
    pub fn transparent() -> Self {
        Self {
            background: [0, 0, 0, 0],
            ..Self::default()
        }
    }
}
