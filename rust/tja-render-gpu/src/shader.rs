pub(super) const SHADER: &str = r#"
struct Uniforms {
    frame_size: vec2<f32>,
    _pad: vec2<f32>,
};
@group(0) @binding(0) var source_texture: texture_2d<f32>;
@group(0) @binding(1) var source_sampler: sampler;
@group(0) @binding(2) var<uniform> uniforms: Uniforms;

struct Instance {
    @location(0) src_rect: vec4<f32>,
    @location(1) color: vec4<f32>,
    @location(2) clip: vec4<f32>,
    @location(3) dst_center: vec2<f32>,
    @location(4) dst_size: vec2<f32>,
    @location(5) tex_size: vec2<f32>,
    @location(6) rotation: f32,
    @location(7) flags: u32,
};

struct VsOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) clip: vec4<f32>,
    @location(3) local: vec2<f32>,
    @location(4) @interpolate(flat) flags: u32,
    @location(5) radius: f32,
    @location(6) quad_center: vec2<f32>,
    @location(7) quad_size: vec2<f32>,
    @location(8) src_origin: vec2<f32>,
    @location(9) src_size: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, inst: Instance) -> VsOut {
    let x = f32(vi == 1u || vi == 3u || vi == 4u);
    let y = f32(vi == 2u || vi == 4u || vi == 5u);
    let corner = vec2<f32>(x, y);
    let local = (corner - vec2<f32>(0.5)) * inst.dst_size;
    let s = sin(inst.rotation);
    let c = cos(inst.rotation);
    let rotated = vec2<f32>(local.x * c - local.y * s, local.x * s + local.y * c);
    let pos = inst.dst_center + rotated;
    let ndc = vec2<f32>(
        pos.x / uniforms.frame_size.x * 2.0 - 1.0,
        1.0 - pos.y / uniforms.frame_size.y * 2.0,
    );
    var uv = corner;
    if ((inst.flags & 1u) != 0u) { uv.x = 1.0 - uv.x; }
    var out: VsOut;
    out.position = vec4<f32>(ndc, 0.0, 1.0);
    out.uv = (inst.src_rect.xy + uv * inst.src_rect.zw) / inst.tex_size;
    out.color = inst.color;
    out.clip = inst.clip;
    out.local = local;
    out.flags = inst.flags;
    out.radius = inst.dst_size.x * 0.5;
    out.quad_center = inst.dst_center;
    out.quad_size = inst.dst_size;
    out.src_origin = inst.src_rect.xy;
    out.src_size = inst.src_rect.zw;
    return out;
}

fn in_clip(frag: vec4<f32>, clip: vec4<f32>) -> bool {
    if (clip.z <= clip.x || clip.w <= clip.y) { return true; }
    return frag.x >= clip.x && frag.y >= clip.y && frag.x < clip.z && frag.y < clip.w;
}

@fragment
fn fs_fixed(in: VsOut) -> @location(0) vec4<f32> {
    if ((in.flags & 2u) != 0u) {
        // Circle: `local` is the fragment position relative to the centre;
        // the CPU rasterizer tests integer pixel coordinates, so drop the
        // half-pixel centre offset.
        let p = in.local - vec2<f32>(0.5, 0.5);
        if (length(p) > in.radius) { discard; }
    }
    let texel = sample_source(in);
    if ((in.flags & 32u) != 0u) {
        // A rasterized text layer: the texture holds premultiplied ARGB, so
        // composite it exactly as the CPU scratch surface left it.
        if (texel.a == 0.0) { discard; }
        return texel;
    }
    let rgb = texel.rgb * in.color.rgb;
    let alpha = texel.a * in.color.a;
    // A zero-alpha fragment blends nothing; dropping it saves the destination read/write.
    if (alpha == 0.0) { discard; }
    if ((in.flags & 4u) != 0u) {
        // Solid shape: the bound texture is 1x1 white.
        return vec4<f32>(in.color.rgb * in.color.a, in.color.a);
    }
    return vec4<f32>(rgb * alpha, alpha);
}

fn sample_source(in: VsOut) -> vec4<f32> {
    return textureSample(source_texture, source_sampler, in.uv);
}

@group(1) @binding(0) var dst_texture: texture_2d<f32>;

@fragment
fn fs_read(in: VsOut) -> @location(0) vec4<f32> {
    if (!in_clip(in.position, in.clip)) { discard; }
    let texel = sample_source(in);
    let s = texel.rgb * in.color.rgb;
    let a = texel.a * in.color.a;
    let dst = textureLoad(dst_texture, vec2<i32>(floor(in.position.xy)), 0);
    let d = dst.rgb;
    let da = dst.a;
    var out_rgb: vec3<f32>;
    if ((in.flags & 16u) != 0u) {
        // Multiply, matching composite_premultiplied.
        out_rgb = d * (1.0 - a) + a * (d * s + (1.0 - da) * s);
    } else {
        out_rgb = d * (1.0 - a) + a * (d + s - d * s);
    }
    let out_a = a + da * (1.0 - a);
    return vec4<f32>(clamp(out_rgb, vec3<f32>(0.0), vec3<f32>(1.0)), out_a);
}
"#;

pub(super) const PRESENT_SHADER: &str = r#"
struct Present {
    scale: f32,
    left: f32,
    top: f32,
    dest_w: f32,
    dest_h: f32,
    src_w: f32,
    src_h: f32,
    scale_y: f32,
};
@group(0) @binding(0) var source_texture: texture_2d<f32>;
@group(0) @binding(1) var source_sampler: sampler;
@group(0) @binding(2) var<uniform> present: Present;

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    var corners = array<vec2<f32>, 3>(vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
    return vec4<f32>(corners[vi], 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    // `at` is the pixel centre (index + 0.5), and the CPU blit maps a
    // destination index as floor((index + 0.5) / scale).
    let x = at.x - present.left;
    let y = at.y - present.top;
    if (x < 0.0 || y < 0.0 || x >= present.dest_w || y >= present.dest_h) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let sx = clamp(floor(x / present.scale), 0.0, present.src_w - 1.0);
    let sy = clamp(floor(y / present.scale_y), 0.0, present.src_h - 1.0);
    let texel = textureSample(
        source_texture,
        source_sampler,
        vec2<f32>((sx + 0.5) / present.src_w, (sy + 0.5) / present.src_h),
    );
    return vec4<f32>(texel.rgb, 1.0);
}
"#;
