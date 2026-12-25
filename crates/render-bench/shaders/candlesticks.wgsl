// Neon Swarm V8 — Hardware-Accelerated Instanced Candlestick Shader (WGSL / wgpu / Metal)
// Matches Rust `#[repr(C)] struct GpuCandleInstance` (32 bytes, 8 x 4-byte fields):
//   @location(0) x_norm: f32
//   @location(1) open_y: f32
//   @location(2) high_y: f32
//   @location(3) low_y: f32
//   @location(4) close_y: f32
//   @location(5) body_width: f32
//   @location(6) flags: u32 (bit 0 = bullish, bit 1 = selected/highlighted)

struct ChartViewportUniforms {
    bull_color: vec4<f32>,
    bear_color: vec4<f32>,
    wick_width_ndc: f32,
    dpi_scale: f32,
    theme_mode: u32,
    _pad: u32,
};

@group(0) @binding(0)
var<uniform> u_viewport: ChartViewportUniforms;

struct CandleInstanceInput {
    @location(0) x_norm: f32,
    @location(1) open_y: f32,
    @location(2) high_y: f32,
    @location(3) low_y: f32,
    @location(4) close_y: f32,
    @location(5) body_width: f32,
    @location(6) flags: u32,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) local_uv: vec2<f32>,
    @location(2) is_wick: f32,
};

// 12 vertices per candlestick instance: 6 vertices (2 triangles) for wick + 6 vertices (2 triangles) for body.
@vertex
fn vs_main(
    @builtin(vertex_index) v_idx: u32,
    inst: CandleInstanceInput,
) -> VertexOutput {
    var out: VertexOutput;
    let is_bull = (inst.flags & 1u) != 0u;
    out.color = select(u_viewport.bear_color, u_viewport.bull_color, is_bull);

    let quad_idx = v_idx % 6u;
    let is_body = v_idx >= 6u;
    out.is_wick = select(1.0, 0.0, is_body);

    // Map quad corner index (0..5) to unit square (-0.5..+0.5, 0..1)
    var ux: f32 = -0.5;
    var uy: f32 = 0.0;
    if (quad_idx == 1u || quad_idx == 2u || quad_idx == 4u) {
        ux = 0.5;
    }
    if (quad_idx == 2u || quad_idx == 3u || quad_idx == 5u) {
        uy = 1.0;
    }

    let y_body_lo = min(inst.open_y, inst.close_y);
    let y_body_hi = max(max(inst.open_y, inst.close_y), y_body_lo + 0.002);

    let half_w = select(u_viewport.wick_width_ndc, inst.body_width, is_body);
    let y0 = select(inst.low_y, y_body_lo, is_body);
    let y1 = select(inst.high_y, y_body_hi, is_body);

    let x_ndc = inst.x_norm + ux * half_w;
    let y_ndc = mix(y0, y1, uy) * 2.0 - 1.0;

    out.clip_position = vec4<f32>(x_ndc, y_ndc, 0.0, 1.0);
    out.local_uv = vec2<f32>(ux + 0.5, uy);
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // Crisp solid monochrome/recovered-palette candle body & wick with subtle edge alpha
    let alpha = select(in.color.a, in.color.a * 0.92, in.is_wick > 0.5);
    return vec4<f32>(in.color.rgb, alpha);
}
