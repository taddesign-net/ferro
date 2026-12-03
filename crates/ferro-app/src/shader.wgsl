// Ferro viewport shader (working quality, D-48 / Q-G2).

struct Globals {
    view_proj: mat4x4<f32>,
    light_dir: vec4<f32>,
    eye: vec4<f32>,
    // Section plane: fragments with dot(n, p) > w are cut away.
    clip: vec4<f32>,
    // x = 1: flat white faces (hidden line); y = 1: crop region on.
    style: vec4<f32>,
    // Section box (w = 1 when on): fragments outside it are cut away.
    box_min: vec4<f32>,
    box_max: vec4<f32>,
    // Crop region (plan / section views): four planes, fragments with
    // dot(n, p) > w for any of them are cut away.
    crop: array<vec4<f32>, 4>,
};

@group(0) @binding(0) var<uniform> g: Globals;

struct VIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) world: vec3<f32>,
};

fn cut(p: vec3<f32>) -> bool {
    if (g.box_min.w > 0.5) {
        if (any(p < g.box_min.xyz) || any(p > g.box_max.xyz)) { return true; }
    }
    if (g.style.y > 0.5) {
        for (var k = 0; k < 4; k++) {
            if (dot(g.crop[k].xyz, p) > g.crop[k].w) { return true; }
        }
    }
    return dot(g.clip.xyz, p) > g.clip.w;
}

@vertex
fn vs_mesh(v: VIn) -> VOut {
    var o: VOut;
    o.clip = g.view_proj * vec4<f32>(v.pos, 1.0);
    o.normal = v.normal;
    o.color = v.color;
    o.world = v.pos;
    return o;
}

// Overlay faces (hover and selection highlights, the transform ghost, the
// section plane) are pulled 0.1 % towards the camera: they win against a
// model face they lie on (a Move ghost along its own wall used to z-fight
// in stair steps) and still lose against edges (0.15 %).
@vertex
fn vs_overlay(v: VIn) -> VOut {
    var o: VOut;
    let p = g.eye.xyz + (v.pos - g.eye.xyz) * 0.999;
    o.clip = g.view_proj * vec4<f32>(p, 1.0);
    o.normal = v.normal;
    o.color = v.color;
    o.world = v.pos;
    return o;
}

@fragment
fn fs_mesh(i: VOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    if (cut(i.world)) { discard; }
    if (g.style.x > 0.5) { return vec4<f32>(1.0, 1.0, 1.0, i.color.a); }
    var n = normalize(i.normal);
    if (!front) { n = -n; }
    let l = normalize(g.light_dir.xyz);
    let diffuse = max(dot(n, l), 0.0);
    // Sky / ground hemisphere fill so vertical faces read clearly.
    let hemi = 0.5 + 0.5 * n.z;
    let light = 0.42 + 0.48 * diffuse + 0.12 * hemi;
    var c = i.color.rgb * light;
    if (!front) { c = c * vec3<f32>(0.75, 0.78, 0.95); } // back faces tinted, like SketchUp
    return vec4<f32>(c, i.color.a);
}

@vertex
fn vs_line(v: VIn) -> VOut {
    var o: VOut;
    // Edges (normal.x = 1) are pulled 0.15 % towards the camera so they win
    // against their own faces on every GPU; grid lines (-1) are pushed 0.15 %
    // away so faces on the ground plane hide them.
    let pull = 1.0 - 0.0015 * v.normal.x;
    let p = g.eye.xyz + (v.pos - g.eye.xyz) * pull;
    o.clip = g.view_proj * vec4<f32>(p, 1.0);
    o.normal = v.normal;
    o.color = v.color;
    o.world = v.pos;
    return o;
}

@fragment
fn fs_line(i: VOut) -> @location(0) vec4<f32> {
    if (cut(i.world)) { discard; }
    return i.color;
}

// Scene text (ADR 0016 §8 wave 2): glyph quads painted on their plane.
// Depth tested, pulled 0.1 % towards the camera like overlay faces so
// they win against the face they lie on, and cut like the model.
@group(1) @binding(0) var glyph_tex: texture_2d<f32>;
@group(1) @binding(1) var glyph_samp: sampler;

struct TIn {
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
};

struct TOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) world: vec3<f32>,
};

@vertex
fn vs_text(v: TIn) -> TOut {
    var o: TOut;
    let p = g.eye.xyz + (v.pos - g.eye.xyz) * 0.999;
    o.clip = g.view_proj * vec4<f32>(p, 1.0);
    o.uv = v.uv;
    o.color = v.color;
    o.world = v.pos;
    return o;
}

@fragment
fn fs_text(i: TOut) -> @location(0) vec4<f32> {
    if (cut(i.world)) { discard; }
    let a = textureSample(glyph_tex, glyph_samp, i.uv).a * i.color.a;
    if (a < 0.02) { discard; }
    return vec4<f32>(i.color.rgb, a);
}
