//! In-engine HUD text: a procedural 5×7 bitmap font atlas plus simple
//! line layout, drawn by [`crate::renderer::Renderer::draw_hud`] into the
//! swapchain after the scene composite — no egui needed in games.
//!
//! Coordinates are physical pixels with the origin at the top-left.
//! Lowercase letters render as uppercase (classic HUD style); unknown
//! characters render as `?`.

/// Atlas layout: 16×8 cells of 8×8 px (128 glyphs, ASCII 32..127).
pub const ATLAS_COLS: u32 = 16;
pub const ATLAS_ROWS: u32 = 8;
pub const CELL_PX: f32 = 8.0;
/// Glyph bitmap box inside its cell (1px padding left/top).
const GLYPH_X: u32 = 1;
const GLYPH_Y: u32 = 1;

/// Map a char to its atlas glyph index (0..128). Lowercase folds to
/// uppercase; anything outside printable ASCII becomes `?`.
pub fn glyph_index(c: char) -> u8 {
    let mapped = match c {
        '·' | '•' => '.',
        '—' | '–' => '-',
        other => other,
    };
    let up = mapped.to_ascii_uppercase();
    if (' '..='~').contains(&up) {
        (up as u8) - 32
    } else {
        b'?' - 32
    }
}

/// 5×7 bitmap rows for printable ASCII as bitmasks (bit 4 = leftmost).
fn glyph_rows(c: u8) -> [u8; 7] {
    match c {
        b'A' => [14, 17, 17, 31, 17, 17, 17],
        b'B' => [30, 17, 17, 30, 17, 17, 30],
        b'C' => [14, 17, 16, 16, 16, 17, 14],
        b'D' => [28, 18, 17, 17, 17, 18, 28],
        b'E' => [31, 16, 16, 30, 16, 16, 31],
        b'F' => [31, 16, 16, 30, 16, 16, 16],
        b'G' => [14, 17, 16, 23, 17, 17, 15],
        b'H' => [17, 17, 17, 31, 17, 17, 17],
        b'I' => [14, 4, 4, 4, 4, 4, 14],
        b'J' => [7, 1, 1, 1, 1, 17, 14],
        b'K' => [17, 18, 20, 24, 20, 18, 17],
        b'L' => [16, 16, 16, 16, 16, 16, 31],
        b'M' => [17, 27, 21, 21, 17, 17, 17],
        b'N' => [17, 25, 21, 17, 17, 19, 17],
        b'O' => [14, 17, 17, 17, 17, 17, 14],
        b'P' => [30, 17, 17, 30, 16, 16, 16],
        b'Q' => [14, 17, 17, 17, 21, 18, 13],
        b'R' => [30, 17, 17, 30, 20, 18, 17],
        b'S' => [15, 16, 16, 14, 1, 1, 30],
        b'T' => [31, 4, 4, 4, 4, 4, 4],
        b'U' => [17, 17, 17, 17, 17, 17, 14],
        b'V' => [17, 17, 17, 17, 17, 10, 4],
        b'W' => [17, 17, 17, 21, 21, 21, 10],
        b'X' => [17, 10, 4, 4, 4, 10, 17],
        b'Y' => [17, 10, 4, 4, 4, 4, 4],
        b'Z' => [31, 1, 2, 4, 8, 16, 31],
        b'0' => [14, 17, 21, 21, 25, 17, 14],
        b'1' => [4, 12, 4, 4, 4, 4, 14],
        b'2' => [14, 17, 1, 2, 4, 8, 31],
        b'3' => [30, 1, 1, 14, 1, 1, 30],
        b'4' => [2, 6, 10, 18, 31, 2, 2],
        b'5' => [31, 16, 30, 1, 1, 17, 14],
        b'6' => [14, 16, 16, 30, 17, 17, 14],
        b'7' => [31, 1, 2, 4, 8, 8, 8],
        b'8' => [14, 17, 17, 14, 17, 17, 14],
        b'9' => [14, 17, 17, 15, 1, 1, 14],
        b' ' => [0; 7],
        b'.' => [0, 0, 0, 0, 0, 12, 12],
        b',' => [0, 0, 0, 0, 12, 4, 8],
        b'-' => [0, 0, 0, 14, 0, 0, 0],
        b'+' => [0, 4, 4, 14, 4, 4, 0],
        b'/' => [1, 2, 2, 4, 8, 8, 16],
        b'(' | b'[' => [2, 4, 8, 8, 8, 4, 2],
        b')' | b']' => [8, 4, 2, 2, 2, 4, 8],
        b'%' => [25, 26, 2, 4, 8, 11, 19],
        b'!' => [4, 4, 4, 4, 4, 0, 4],
        b'?' => [14, 17, 1, 6, 4, 0, 4],
        b'\'' => [4, 4, 8, 0, 0, 0, 0],
        b'"' => [10, 10, 10, 0, 0, 0, 0],
        b':' => [0, 12, 12, 0, 12, 12, 0],
        b';' => [0, 12, 12, 0, 12, 4, 8],
        b'_' => [0, 0, 0, 0, 0, 0, 31],
        b'=' => [0, 0, 31, 0, 31, 0, 0],
        b'<' => [2, 4, 8, 16, 8, 4, 2],
        b'>' => [8, 4, 2, 1, 2, 4, 8],
        b'*' => [4, 21, 14, 31, 14, 21, 4],
        b'#' => [10, 10, 31, 10, 31, 10, 10],
        b'@' => [14, 17, 23, 21, 22, 16, 14],
        b'\\' => [16, 8, 8, 4, 2, 2, 1],
        b'|' => [4, 4, 4, 4, 4, 4, 4],
        b'~' => [0, 0, 9, 22, 0, 0, 0],
        b'^' => [4, 10, 17, 0, 0, 0, 0],
        b'`' => [8, 8, 4, 0, 0, 0, 0],
        b'{' => [6, 4, 4, 24, 4, 4, 6],
        b'}' => [24, 4, 4, 14, 4, 4, 24],
        b'&' => [12, 18, 20, 8, 21, 18, 13],
        b'$' => [4, 15, 20, 14, 5, 30, 4],
        _ => [14, 17, 1, 6, 4, 0, 4], // '?' fallback
    }
}

/// Build the RGBA8 atlas pixels (white glyphs on transparent), row-major.
pub fn generate_atlas() -> Vec<u8> {
    let w = (ATLAS_COLS * CELL_PX as u32) as usize;
    let h = (ATLAS_ROWS * CELL_PX as u32) as usize;
    let mut pixels = vec![0u8; w * h * 4];
    for code in 32u32..128 {
        let idx = (code - 32) as usize;
        let cell_x = (idx % ATLAS_COLS as usize) * CELL_PX as usize;
        let cell_y = (idx / ATLAS_COLS as usize) * CELL_PX as usize;
        let rows = glyph_rows(code as u8);
        for (ry, row) in rows.iter().enumerate() {
            for rx in 0..5u32 {
                if row & (16 >> rx) != 0 {
                    let px = cell_x + GLYPH_X as usize + rx as usize;
                    let py = cell_y + GLYPH_Y as usize + ry;
                    let at = (py * w + px) * 4;
                    pixels[at..at + 4].copy_from_slice(&[255, 255, 255, 255]);
                }
            }
        }
    }
    pixels
}

/// One line of HUD text in pixel coordinates.
#[derive(Clone, Debug)]
pub struct HudLine {
    pub text: String,
    pub x: f32,
    pub y: f32,
    /// Scale factor: 1.0 = 8px cells (5×7 glyphs), 2.0 = 16px, …
    pub scale: f32,
    /// RGBA tint in 0..1 (linear, multiplied by the white glyphs).
    pub color: [f32; 4],
}

impl HudLine {
    pub fn new(text: impl Into<String>, x: f32, y: f32, scale: f32) -> Self {
        Self {
            text: text.into(),
            x,
            y,
            scale: scale.max(0.1),
            color: [1.0, 1.0, 1.0, 1.0],
        }
    }

    pub fn with_color(mut self, color: [f32; 4]) -> Self {
        self.color = color;
        self
    }
}

/// Width of a line in pixels at the given scale.
pub fn text_width(text: &str, scale: f32) -> f32 {
    text.chars().count() as f32 * CELL_PX * scale
}

/// Per-glyph instance fed to the HUD pipeline (screen-space quad).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct HudInstance {
    pub offset: [f32; 2],
    pub size: [f32; 2],
    pub uv_offset: [f32; 2],
    pub uv_scale: [f32; 2],
    pub color: [f32; 4],
}

/// Lay out HUD lines into glyph instances (spaces advance without emitting).
pub fn layout_instances(lines: &[HudLine]) -> Vec<HudInstance> {
    let mut out = Vec::new();
    for line in lines {
        let cell = CELL_PX * line.scale;
        let atlas_w = (ATLAS_COLS as f32) * CELL_PX;
        let atlas_h = (ATLAS_ROWS as f32) * CELL_PX;
        for (i, ch) in line.text.chars().enumerate() {
            if ch == ' ' {
                continue;
            }
            let idx = glyph_index(ch) as usize;
            let col = (idx % ATLAS_COLS as usize) as f32;
            let row = (idx / ATLAS_COLS as usize) as f32;
            out.push(HudInstance {
                offset: [line.x + i as f32 * cell, line.y],
                size: [cell, cell],
                uv_offset: [col * CELL_PX / atlas_w, row * CELL_PX / atlas_h],
                uv_scale: [CELL_PX / atlas_w, CELL_PX / atlas_h],
                color: line.color,
            });
        }
    }
    out
}

pub const HUD_SHADER: &str = r#"
struct Uniforms { viewport: vec2<f32> };
@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var tex: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;

struct VSIn {
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) offset: vec2<f32>,
    @location(3) size: vec2<f32>,
    @location(4) uv_off: vec2<f32>,
    @location(5) uv_scale: vec2<f32>,
    @location(6) color: vec4<f32>,
};

struct VSOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_main(in: VSIn) -> VSOut {
    let px = in.offset + in.pos * in.size;
    var out: VSOut;
    out.clip = vec4<f32>(px.x / u.viewport.x * 2.0 - 1.0, 1.0 - px.y / u.viewport.y * 2.0, 0.0, 1.0);
    out.uv = in.uv_off + in.uv * in.uv_scale;
    out.color = in.color;
    return out;
}

@fragment
fn fs_main(in: VSOut) -> @location(0) vec4<f32> {
    let t = textureSample(tex, samp, in.uv);
    return vec4<f32>(in.color.rgb, in.color.a * t.a);
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyph_index_folds_case_and_falls_back() {
        assert_eq!(glyph_index('A'), glyph_index('a'));
        assert_eq!(glyph_index('1'), b'1' - 32);
        assert_eq!(glyph_index(' '), 0);
        assert_eq!(glyph_index('·'), glyph_index('.'));
        assert_eq!(glyph_index('—'), glyph_index('-'));
        assert_eq!(glyph_index('€'), b'?' - 32);
        assert_eq!(glyph_index('\n'), b'?' - 32);
    }

    #[test]
    fn atlas_has_expected_shape_and_glyphs() {
        let atlas = generate_atlas();
        assert_eq!(atlas.len(), (128 * 64 * 4) as usize);
        let px = |glyph: u8, dx: usize, dy: usize| -> u8 {
            let idx = glyph as usize;
            let cell_x = (idx % 16) * 8;
            let cell_y = (idx / 16) * 8;
            atlas[(((cell_y + dy) * 128 + cell_x + dx) * 4) + 3]
        };
        // 'A' top row: .XXX. -> px(1,1) blank, px(2,1) lit (glyph origin (1,1)).
        let a = glyph_index('A');
        assert_eq!(px(a, 1, 1), 0);
        assert_eq!(px(a, 2, 1), 255);
        // Space cell fully transparent.
        let any_lit = (0..8).any(|y| (0..8).any(|x| px(0, x, y) > 0));
        assert!(!any_lit);
    }

    #[test]
    fn layout_advances_and_skips_spaces() {
        let lines = vec![
            HudLine::new("A B", 10.0, 20.0, 2.0),
            HudLine::new("42", 0.0, 40.0, 1.0).with_color([1.0, 0.0, 0.0, 0.5]),
        ];
        let inst = layout_instances(&lines);
        assert_eq!(inst.len(), 4); // space emits nothing
        assert_eq!(inst[0].offset, [10.0, 20.0]);
        assert_eq!(inst[1].offset, [10.0 + 32.0, 20.0]); // 'B' after the space
        assert_eq!(inst[0].size, [16.0, 16.0]);
        assert_eq!(inst[2].color, [1.0, 0.0, 0.0, 0.5]);
        assert_eq!(text_width("A B", 2.0), 48.0);
    }
}
