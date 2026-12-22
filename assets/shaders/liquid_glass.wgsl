// Aether Player — Liquid Glass WGSL Shader Pipeline
// Pass 1: Dual-Kawase Downsample (5-tap)
// Pass 2: Dual-Kawase Upsample (8-tap)
// Pass 3: Live Video + Refractive Liquid Glass Composite (chromatic dispersion,
//         directional specular 1px inner border, ambient bleed, anti-banding grain)

struct Uniforms {
    resolution: vec2<f32>,
    texel_size: vec2<f32>,
    time: f32,
    has_video: f32,
    hud_opacity: f32,
    blur_offset: f32,
    ambient_color: vec4<f32>,
    // Up to 4 floating glass regions: (x, y, width, height) in physical pixels
    // and radii/alpha packed in glass_meta: (corner_radius, opacity, active, unused)
    glass_rect_0: vec4<f32>,
    glass_meta_0: vec4<f32>,
    glass_rect_1: vec4<f32>,
    glass_meta_1: vec4<f32>,
    glass_rect_2: vec4<f32>,
    glass_meta_2: vec4<f32>,
    glass_rect_3: vec4<f32>,
    glass_meta_3: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var src_tex: texture_2d<f32>;
@group(0) @binding(2) var blur_tex: texture_2d<f32>;
@group(0) @binding(3) var tex_sampler: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_fullscreen(@builtin(vertex_index) idx: u32) -> VsOut {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    var out: VsOut;
    let p = positions[idx];
    out.pos = vec4<f32>(p, 0.0, 1.0);
    // Flip Y so UV (0, 0) is top-left in pixel coordinates
    out.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return out;
}

// Idle liquid-glass ambient backdrop when no video is playing.
fn idle_backdrop(uv: vec2<f32>) -> vec3<f32> {
    let t = u.time * 0.18;
    let c1 = vec2<f32>(0.25 + 0.12 * sin(t), 0.30 + 0.10 * cos(t * 0.8));
    let c2 = vec2<f32>(0.76 + 0.10 * cos(t * 0.7), 0.72 + 0.12 * sin(t * 1.1));
    let d1 = exp(-dot(uv - c1, uv - c1) * 3.8);
    let d2 = exp(-dot(uv - c2, uv - c2) * 3.2);
    let base = vec3<f32>(0.035, 0.042, 0.062);
    let glow1 = u.ambient_color.rgb * 0.24 * d1;
    let glow2 = vec3<f32>(0.42, 0.26, 0.72) * 0.18 * d2;
    return base + glow1 + glow2;
}

// Pass 1: Dual-Kawase Downsample
@fragment
fn fs_kawase_down(in: VsOut) -> @location(0) vec4<f32> {
    let hp = u.texel_size * u.blur_offset;
    var sum = textureSample(src_tex, tex_sampler, in.uv) * 4.0;
    sum += textureSample(src_tex, tex_sampler, in.uv - hp);
    sum += textureSample(src_tex, tex_sampler, in.uv + hp);
    sum += textureSample(src_tex, tex_sampler, in.uv + vec2<f32>(hp.x, -hp.y));
    sum += textureSample(src_tex, tex_sampler, in.uv - vec2<f32>(hp.x, -hp.y));
    return sum / 8.0;
}

// Pass 2: Dual-Kawase Upsample
@fragment
fn fs_kawase_up(in: VsOut) -> @location(0) vec4<f32> {
    let hp = u.texel_size * u.blur_offset;
    var sum = textureSample(src_tex, tex_sampler, in.uv + vec2<f32>(-hp.x * 2.0, 0.0));
    sum += textureSample(src_tex, tex_sampler, in.uv + vec2<f32>(-hp.x, hp.y)) * 2.0;
    sum += textureSample(src_tex, tex_sampler, in.uv + vec2<f32>(0.0, hp.y * 2.0));
    sum += textureSample(src_tex, tex_sampler, in.uv + vec2<f32>(hp.x, hp.y)) * 2.0;
    sum += textureSample(src_tex, tex_sampler, in.uv + vec2<f32>(hp.x * 2.0, 0.0));
    sum += textureSample(src_tex, tex_sampler, in.uv + vec2<f32>(hp.x, -hp.y)) * 2.0;
    sum += textureSample(src_tex, tex_sampler, in.uv + vec2<f32>(0.0, -hp.y * 2.0));
    sum += textureSample(src_tex, tex_sampler, in.uv + vec2<f32>(-hp.x, -hp.y)) * 2.0;
    return sum / 12.0;
}

// Signed distance to a rounded rectangle in pixel space.
fn sd_rounded_box(p: vec2<f32>, center: vec2<f32>, half_size: vec2<f32>, radius: f32) -> f32 {
    let q = abs(p - center) - half_size + vec2<f32>(radius, radius);
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0, 0.0))) - radius;
}

// Hash noise for subtle anti-banding glass grain.
fn hash12(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

fn composite_glass_panel(
    base_color: vec3<f32>,
    px: vec2<f32>,
    uv: vec2<f32>,
    rect: vec4<f32>,
    meta: vec4<f32>,
) -> vec3<f32> {
    let active = meta.z;
    let alpha = meta.y;
    if active < 0.5 || alpha <= 0.005 || rect.z <= 1.0 || rect.w <= 1.0 {
        return base_color;
    }

    let half_size = rect.zw * 0.5;
    let center = rect.xy + half_size;
    let radius = min(meta.x, min(half_size.x, half_size.y));
    let dist = sd_rounded_box(px, center, half_size, radius);

    // Soft outer drop shadow
    var col = base_color;
    let shadow_dist = sd_rounded_box(px - vec2<f32>(0.0, 8.0), center, half_size, radius);
    let shadow_mask = (1.0 - smoothstep(0.0, 28.0, shadow_dist)) * smoothstep(-1.0, 1.0, dist);
    col = mix(col, col * 0.52, shadow_mask * 0.55 * alpha);

    // Inside rounded glass pill
    let inside = 1.0 - smoothstep(-1.0, 0.8, dist);
    if inside <= 0.001 {
        return col;
    }

    // Subtle liquid refraction + chromatic dispersion near edges
    let rel = (px - center) / max(half_size, vec2<f32>(1.0, 1.0));
    let edge_factor = clamp(1.0 + dist / 18.0, 0.0, 1.0);
    let refract_offset = rel * edge_factor * 0.0045;
    let ca = vec2<f32>(0.0018, 0.0009) * edge_factor;

    var glass_bg: vec3<f32>;
    if u.has_video > 0.5 {
        let r = textureSample(blur_tex, tex_sampler, clamp(uv - refract_offset + ca, vec2<f32>(0.002), vec2<f32>(0.998))).r;
        let g = textureSample(blur_tex, tex_sampler, clamp(uv - refract_offset, vec2<f32>(0.002), vec2<f32>(0.998))).g;
        let b = textureSample(blur_tex, tex_sampler, clamp(uv - refract_offset - ca, vec2<f32>(0.002), vec2<f32>(0.998))).b;
        glass_bg = vec3<f32>(r, g, b);
    } else {
        glass_bg = idle_backdrop(clamp(uv - refract_offset, vec2<f32>(0.0), vec2<f32>(1.0))) * 1.18;
    }

    // Translucent dark refractive glass tint + subtle ambient bleed
    let dark_tint = vec3<f32>(0.07, 0.075, 0.095) + u.ambient_color.rgb * 0.07;
    var glass = mix(glass_bg, dark_tint, 0.48);

    // Top-left to bottom-right inner specular highlight border (1.5px)
    let border_band = (1.0 - smoothstep(0.0, 1.6, abs(dist + 0.75))) * inside;
    let light_dir = normalize(vec2<f32>(-0.72, -0.70));
    let grad = clamp(dot(normalize(rel + vec2<f32>(0.0001)), light_dir) * 0.5 + 0.5, 0.0, 1.0);
    let specular = mix(0.08, 0.42, grad) * border_band;
    glass += vec3<f32>(1.0, 1.0, 1.0) * specular;

    // Subtle top sheen
    let sheen = smoothstep(0.2, -0.9, rel.y) * 0.055;
    glass += vec3<f32>(1.0, 1.0, 1.0) * sheen;

    // Fine film grain to prevent color banding
    let grain = (hash12(px + vec2<f32>(u.time * 13.0, 0.0)) - 0.5) * 0.018;
    glass += vec3<f32>(grain);

    return mix(col, glass, inside * alpha);
}

// Pass 3: Main Viewport + Liquid Glass Composite
@fragment
fn fs_composite(in: VsOut) -> @location(0) vec4<f32> {
    let px = in.uv * u.resolution;
    var color: vec3<f32>;
    if u.has_video > 0.5 {
        color = textureSample(src_tex, tex_sampler, in.uv).rgb;
    } else {
        color = idle_backdrop(in.uv);
    }

    color = composite_glass_panel(color, px, in.uv, u.glass_rect_0, u.glass_meta_0);
    color = composite_glass_panel(color, px, in.uv, u.glass_rect_1, u.glass_meta_1);
    color = composite_glass_panel(color, px, in.uv, u.glass_rect_2, u.glass_meta_2);
    color = composite_glass_panel(color, px, in.uv, u.glass_rect_3, u.glass_meta_3);

    return vec4<f32>(color, 1.0);
}
