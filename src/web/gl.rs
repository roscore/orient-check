//! WebGL2 renderer (wasm only): the shaded mesh with per-triangle tint flags, the bed grid and
//! thick overlay lines. Everything is drawn with plain web-sys calls, no JS libraries.

use wasm_bindgen::JsCast;
use web_sys::{
    HtmlCanvasElement, WebGl2RenderingContext as GL, WebGlBuffer, WebGlContextAttributes, WebGlProgram, WebGlShader,
    WebGlUniformLocation, WebGlVertexArrayObject,
};

use crate::math::Vec3;
use crate::mesh::Prepared;

type Loc = Option<WebGlUniformLocation>;

const MESH_VS: &str = r#"#version 300 es
precision highp float;
layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec3 a_nrm;
layout(location = 2) in float a_flags;
uniform mat4 u_vp;
uniform mat4 u_model;
uniform mat3 u_rot;
out vec3 v_nrm;
out vec3 v_world;
flat out float v_flags;
void main() {
    vec4 w = u_model * vec4(a_pos, 1.0);
    v_world = w.xyz;
    v_nrm = u_rot * a_nrm;
    v_flags = a_flags;
    gl_Position = u_vp * w;
}
"#;

const MESH_FS: &str = r#"#version 300 es
precision highp float;
in vec3 v_nrm;
in vec3 v_world;
flat in float v_flags;
uniform vec3 u_eye;
uniform int u_mask;
out vec4 o_col;
void main() {
    vec3 n = normalize(v_nrm);
    vec3 v = normalize(u_eye - v_world);
    float facing = dot(n, v);
    if (facing < 0.0) { n = -n; }
    int f = int(v_flags + 0.5) & u_mask;
    vec3 base = vec3(0.70, 0.74, 0.80);
    if ((f & 4) != 0) { base = vec3(0.98, 0.80, 0.22); }
    if ((f & 2) != 0) { base = vec3(0.93, 0.27, 0.27); }
    if ((f & 1) != 0) { base = vec3(0.22, 0.78, 0.50); }
    vec3 key = normalize(vec3(0.35, -0.45, 0.82));
    float hemi = 0.5 + 0.5 * n.z;
    float head = max(dot(n, v), 0.0);
    float diff = max(dot(n, key), 0.0);
    float lit = 0.20 + 0.30 * hemi + 0.30 * head + 0.28 * diff;
    vec3 col = base * lit;
    if (facing < 0.0) { col *= 0.55; }
    o_col = vec4(col, 1.0);
}
"#;

const BED_VS: &str = r#"#version 300 es
precision highp float;
layout(location = 0) in vec2 a_xy;
uniform mat4 u_vp;
uniform float u_half;
out vec2 v_xy;
void main() {
    v_xy = a_xy * u_half;
    gl_Position = u_vp * vec4(v_xy, 0.0, 1.0);
}
"#;

const BED_FS: &str = r#"#version 300 es
precision highp float;
in vec2 v_xy;
uniform float u_major;
uniform float u_half;
out vec4 o_col;

vec4 over(vec4 d, vec4 s) {
    float a = s.a + d.a * (1.0 - s.a);
    vec3 c = (s.rgb * s.a + d.rgb * d.a * (1.0 - s.a)) / max(a, 1e-5);
    return vec4(c, a);
}

float grid(vec2 p, float step, float w) {
    vec2 q = p / step;
    vec2 g = abs(fract(q - 0.5) - 0.5) / max(fwidth(q) * w, vec2(1e-6));
    return 1.0 - min(min(g.x, g.y), 1.0);
}

void main() {
    float fade = 1.0 - smoothstep(0.30, 1.0, length(v_xy) / u_half);
    vec2 fw = fwidth(v_xy);
    float px = max(max(fw.x, fw.y), 1e-6);
    float minor_step = u_major * 0.2;
    float vis = smoothstep(3.0, 9.0, minor_step / px);
    vec4 col = vec4(0.085, 0.115, 0.165, 0.86 * fade);
    col = over(col, vec4(0.62, 0.70, 0.84, 0.13 * grid(v_xy, minor_step, 1.0) * vis * fade));
    col = over(col, vec4(0.68, 0.76, 0.90, 0.34 * grid(v_xy, u_major, 1.4) * fade));
    float ax = 1.0 - clamp(abs(v_xy.y) / (px * 1.3), 0.0, 1.0);
    float ay = 1.0 - clamp(abs(v_xy.x) / (px * 1.3), 0.0, 1.0);
    col = over(col, vec4(0.95, 0.38, 0.38, 0.85 * ax * fade));
    col = over(col, vec4(0.38, 0.86, 0.50, 0.85 * ay * fade));
    o_col = col;
}
"#;

const LINE_VS: &str = r#"#version 300 es
precision highp float;
layout(location = 0) in vec3 a_p;
layout(location = 1) in vec3 a_q;
layout(location = 2) in vec2 a_k;
layout(location = 3) in vec4 a_col;
uniform mat4 u_vp;
uniform vec2 u_px;
uniform float u_w;
out vec4 v_col;
void main() {
    vec4 cp = u_vp * vec4(a_p, 1.0);
    vec4 cq = u_vp * vec4(a_q, 1.0);
    if (cp.w < 1e-3 || cq.w < 1e-3) {
        gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
        v_col = vec4(0.0);
        return;
    }
    vec2 sp = cp.xy / cp.w * u_px * 0.5;
    vec2 sq = cq.xy / cq.w * u_px * 0.5;
    vec2 d = sq - sp;
    float l = length(d);
    vec2 dir = l > 1e-4 ? d / l : vec2(1.0, 0.0);
    vec2 nrm = vec2(-dir.y, dir.x);
    bool at_q = a_k.x > 0.5;
    vec4 c = at_q ? cq : cp;
    vec2 s = at_q ? sq : sp;
    vec2 off = nrm * a_k.y * u_w * 0.5 + dir * (at_q ? 1.0 : -1.0) * u_w * 0.5;
    vec2 ndc = (s + off) / (u_px * 0.5);
    gl_Position = vec4(ndc * c.w, c.z, c.w);
    v_col = a_col;
}
"#;

const LINE_FS: &str = r#"#version 300 es
precision highp float;
in vec4 v_col;
out vec4 o_col;
void main() {
    o_col = v_col;
}
"#;

/// Floats per line vertex: p (3), q (3), end/side (2), colour (4).
const LINE_STRIDE: usize = 12;

/// Thick line segments, expanded to screen-space quads by the line shader.
#[derive(Default)]
pub struct LineBatch {
    pub data: Vec<f32>,
}

impl LineBatch {
    pub fn clear(&mut self) {
        self.data.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    pub fn vertex_count(&self) -> i32 {
        (self.data.len() / LINE_STRIDE) as i32
    }

    pub fn seg(&mut self, p: Vec3, q: Vec3, c: [f32; 4]) {
        if !(p.is_finite() && q.is_finite()) {
            return;
        }
        let (p, q) = ([p.x as f32, p.y as f32, p.z as f32], [q.x as f32, q.y as f32, q.z as f32]);
        for (end, side) in [(0.0f32, -1.0f32), (0.0, 1.0), (1.0, 1.0), (0.0, -1.0), (1.0, 1.0), (1.0, -1.0)] {
            self.data.extend_from_slice(&[p[0], p[1], p[2], q[0], q[1], q[2], end, side, c[0], c[1], c[2], c[3]]);
        }
    }

    pub fn poly(&mut self, pts: &[Vec3], closed: bool, c: [f32; 4]) {
        if pts.len() < 2 {
            return;
        }
        for i in 0..pts.len() - 1 {
            self.seg(pts[i], pts[i + 1], c);
        }
        if closed && pts.len() > 2 {
            self.seg(pts[pts.len() - 1], pts[0], c);
        }
    }

    /// A circle in a horizontal plane.
    pub fn ring(&mut self, center: Vec3, radius: f64, c: [f32; 4], n: usize) {
        let n = n.max(8);
        let pts: Vec<Vec3> = (0..n)
            .map(|i| {
                let a = i as f64 / n as f64 * std::f64::consts::TAU;
                center + Vec3::new(radius * a.cos(), radius * a.sin(), 0.0)
            })
            .collect();
        self.poly(&pts, true, c);
    }
}

/// Everything one frame needs.
pub struct Scene<'a> {
    pub width: i32,
    pub height: i32,
    pub vp: [f32; 16],
    pub model: [f32; 16],
    pub rot3: [f32; 9],
    pub eye: [f32; 3],
    pub mask: i32,
    pub draw_mesh: bool,
    pub bed_half: f32,
    pub bed_major: f32,
    pub lines: &'a LineBatch,
    /// Line width in device pixels.
    pub line_px: f32,
}

struct MeshProg {
    p: WebGlProgram,
    vp: Loc,
    model: Loc,
    rot: Loc,
    eye: Loc,
    mask: Loc,
}

struct BedProg {
    p: WebGlProgram,
    vp: Loc,
    major: Loc,
    half: Loc,
}

struct LineProg {
    p: WebGlProgram,
    vp: Loc,
    px: Loc,
    w: Loc,
}

pub struct Renderer {
    gl: GL,
    mesh: MeshProg,
    bed: BedProg,
    line: LineProg,
    vao_mesh: WebGlVertexArrayObject,
    buf_geo: WebGlBuffer,
    buf_flags: WebGlBuffer,
    verts: i32,
    vao_bed: WebGlVertexArrayObject,
    vao_line: WebGlVertexArrayObject,
    buf_line: WebGlBuffer,
}

fn as_bytes(f: &[f32]) -> &[u8] {
    // SAFETY: f32 has no padding or invalid bit patterns, u8 has alignment 1 and the length is scaled by 4.
    unsafe { std::slice::from_raw_parts(f.as_ptr() as *const u8, f.len() * 4) }
}

fn compile(gl: &GL, kind: u32, src: &str) -> Result<WebGlShader, String> {
    let sh = gl.create_shader(kind).ok_or("could not create a shader")?;
    gl.shader_source(&sh, src);
    gl.compile_shader(&sh);
    if gl.get_shader_parameter(&sh, GL::COMPILE_STATUS).as_bool().unwrap_or(false) {
        Ok(sh)
    } else {
        Err(gl.get_shader_info_log(&sh).unwrap_or_else(|| "shader compile error".to_string()))
    }
}

fn link(gl: &GL, vs: &str, fs: &str) -> Result<WebGlProgram, String> {
    let v = compile(gl, GL::VERTEX_SHADER, vs)?;
    let f = compile(gl, GL::FRAGMENT_SHADER, fs)?;
    let p = gl.create_program().ok_or("could not create a program")?;
    gl.attach_shader(&p, &v);
    gl.attach_shader(&p, &f);
    gl.link_program(&p);
    if gl.get_program_parameter(&p, GL::LINK_STATUS).as_bool().unwrap_or(false) {
        Ok(p)
    } else {
        Err(gl.get_program_info_log(&p).unwrap_or_else(|| "program link error".to_string()))
    }
}

impl Renderer {
    pub fn new(canvas: &HtmlCanvasElement) -> Result<Renderer, String> {
        let attrs = WebGlContextAttributes::new();
        attrs.set_alpha(false);
        attrs.set_antialias(true);
        attrs.set_depth(true);
        attrs.set_preserve_drawing_buffer(false);
        let ctx = canvas
            .get_context_with_context_options("webgl2", &attrs)
            .map_err(|_| "getContext failed".to_string())?
            .ok_or_else(|| "WebGL2 is not available".to_string())?;
        let gl: GL = ctx.dyn_into::<GL>().map_err(|_| "unexpected context type".to_string())?;

        let mp = link(&gl, MESH_VS, MESH_FS)?;
        let bp = link(&gl, BED_VS, BED_FS)?;
        let lp = link(&gl, LINE_VS, LINE_FS)?;
        let u = |p: &WebGlProgram, name: &str| gl.get_uniform_location(p, name);
        let mesh = MeshProg {
            vp: u(&mp, "u_vp"),
            model: u(&mp, "u_model"),
            rot: u(&mp, "u_rot"),
            eye: u(&mp, "u_eye"),
            mask: u(&mp, "u_mask"),
            p: mp,
        };
        let bed = BedProg { vp: u(&bp, "u_vp"), major: u(&bp, "u_major"), half: u(&bp, "u_half"), p: bp };
        let line = LineProg { vp: u(&lp, "u_vp"), px: u(&lp, "u_px"), w: u(&lp, "u_w"), p: lp };

        let vao_mesh = gl.create_vertex_array().ok_or("no vertex array")?;
        let buf_geo = gl.create_buffer().ok_or("no buffer")?;
        let buf_flags = gl.create_buffer().ok_or("no buffer")?;
        gl.bind_vertex_array(Some(&vao_mesh));
        gl.bind_buffer(GL::ARRAY_BUFFER, Some(&buf_geo));
        gl.enable_vertex_attrib_array(0);
        gl.vertex_attrib_pointer_with_i32(0, 3, GL::FLOAT, false, 24, 0);
        gl.enable_vertex_attrib_array(1);
        gl.vertex_attrib_pointer_with_i32(1, 3, GL::FLOAT, false, 24, 12);
        gl.bind_buffer(GL::ARRAY_BUFFER, Some(&buf_flags));
        gl.enable_vertex_attrib_array(2);
        gl.vertex_attrib_pointer_with_i32(2, 1, GL::UNSIGNED_BYTE, false, 0, 0);

        let vao_bed = gl.create_vertex_array().ok_or("no vertex array")?;
        let buf_bed = gl.create_buffer().ok_or("no buffer")?;
        gl.bind_vertex_array(Some(&vao_bed));
        gl.bind_buffer(GL::ARRAY_BUFFER, Some(&buf_bed));
        let quad: [f32; 12] = [-1.0, -1.0, 1.0, -1.0, 1.0, 1.0, -1.0, -1.0, 1.0, 1.0, -1.0, 1.0];
        gl.buffer_data_with_u8_array(GL::ARRAY_BUFFER, as_bytes(&quad), GL::STATIC_DRAW);
        gl.enable_vertex_attrib_array(0);
        gl.vertex_attrib_pointer_with_i32(0, 2, GL::FLOAT, false, 8, 0);

        let vao_line = gl.create_vertex_array().ok_or("no vertex array")?;
        let buf_line = gl.create_buffer().ok_or("no buffer")?;
        gl.bind_vertex_array(Some(&vao_line));
        gl.bind_buffer(GL::ARRAY_BUFFER, Some(&buf_line));
        let stride = (LINE_STRIDE * 4) as i32;
        gl.enable_vertex_attrib_array(0);
        gl.vertex_attrib_pointer_with_i32(0, 3, GL::FLOAT, false, stride, 0);
        gl.enable_vertex_attrib_array(1);
        gl.vertex_attrib_pointer_with_i32(1, 3, GL::FLOAT, false, stride, 12);
        gl.enable_vertex_attrib_array(2);
        gl.vertex_attrib_pointer_with_i32(2, 2, GL::FLOAT, false, stride, 24);
        gl.enable_vertex_attrib_array(3);
        gl.vertex_attrib_pointer_with_i32(3, 4, GL::FLOAT, false, stride, 32);
        gl.bind_vertex_array(None);

        Ok(Renderer { gl, mesh, bed, line, vao_mesh, buf_geo, buf_flags, verts: 0, vao_bed, vao_line, buf_line })
    }

    /// Upload the geometry (positions relative to the bounding-box centre, face normals) and reset the tint flags.
    pub fn upload_mesh(&mut self, p: &Prepared) -> Result<(), String> {
        let n = p.tris.len();
        let verts = n * 3;
        if verts == 0 || verts > (i32::MAX as usize) / 24 {
            return Err("the mesh cannot be uploaded".to_string());
        }
        let gl = &self.gl;
        let c = p.bounds.center();
        gl.bind_vertex_array(Some(&self.vao_mesh));
        gl.bind_buffer(GL::ARRAY_BUFFER, Some(&self.buf_geo));
        gl.buffer_data_with_i32(GL::ARRAY_BUFFER, (verts * 24) as i32, GL::STATIC_DRAW);
        const CHUNK: usize = 32_768;
        let mut tmp: Vec<f32> = Vec::with_capacity(CHUNK * 18);
        let mut i = 0;
        while i < n {
            let end = (i + CHUNK).min(n);
            tmp.clear();
            for k in i..end {
                let nrm = p.normals[k];
                for v in &p.tris[k] {
                    let u = *v - c;
                    tmp.extend_from_slice(&[u.x as f32, u.y as f32, u.z as f32, nrm.x as f32, nrm.y as f32, nrm.z as f32]);
                }
            }
            gl.buffer_sub_data_with_i32_and_u8_array(GL::ARRAY_BUFFER, (i * 72) as i32, as_bytes(&tmp));
            i = end;
        }
        gl.bind_buffer(GL::ARRAY_BUFFER, Some(&self.buf_flags));
        gl.buffer_data_with_i32(GL::ARRAY_BUFFER, verts as i32, GL::DYNAMIC_DRAW);
        gl.bind_vertex_array(None);
        self.verts = verts as i32;
        Ok(())
    }

    /// One byte per triangle, expanded to the three corners.
    pub fn upload_flags(&self, flags: &[u8]) {
        if self.verts == 0 || flags.len() * 3 != self.verts as usize {
            return;
        }
        let mut exp: Vec<u8> = Vec::with_capacity(flags.len() * 3);
        for f in flags {
            exp.extend_from_slice(&[*f, *f, *f]);
        }
        let gl = &self.gl;
        gl.bind_buffer(GL::ARRAY_BUFFER, Some(&self.buf_flags));
        gl.buffer_sub_data_with_i32_and_u8_array(GL::ARRAY_BUFFER, 0, &exp);
    }

    pub fn render(&self, s: &Scene) {
        let gl = &self.gl;
        gl.viewport(0, 0, s.width, s.height);
        gl.disable(GL::SCISSOR_TEST);
        gl.depth_mask(true);
        gl.clear_color(0.055, 0.070, 0.098, 1.0);
        gl.clear(GL::COLOR_BUFFER_BIT | GL::DEPTH_BUFFER_BIT);
        gl.enable(GL::DEPTH_TEST);
        gl.depth_func(GL::LEQUAL);
        gl.disable(GL::CULL_FACE);
        gl.disable(GL::BLEND);

        if s.draw_mesh && self.verts > 0 {
            gl.use_program(Some(&self.mesh.p));
            gl.uniform_matrix4fv_with_f32_array(self.mesh.vp.as_ref(), false, &s.vp);
            gl.uniform_matrix4fv_with_f32_array(self.mesh.model.as_ref(), false, &s.model);
            gl.uniform_matrix3fv_with_f32_array(self.mesh.rot.as_ref(), false, &s.rot3);
            gl.uniform3f(self.mesh.eye.as_ref(), s.eye[0], s.eye[1], s.eye[2]);
            gl.uniform1i(self.mesh.mask.as_ref(), s.mask);
            gl.bind_vertex_array(Some(&self.vao_mesh));
            gl.draw_arrays(GL::TRIANGLES, 0, self.verts);
        }

        gl.enable(GL::BLEND);
        gl.blend_func(GL::SRC_ALPHA, GL::ONE_MINUS_SRC_ALPHA);
        gl.depth_mask(false);
        gl.enable(GL::POLYGON_OFFSET_FILL);
        gl.polygon_offset(1.0, 1.0);
        gl.use_program(Some(&self.bed.p));
        gl.uniform_matrix4fv_with_f32_array(self.bed.vp.as_ref(), false, &s.vp);
        gl.uniform1f(self.bed.major.as_ref(), s.bed_major);
        gl.uniform1f(self.bed.half.as_ref(), s.bed_half);
        gl.bind_vertex_array(Some(&self.vao_bed));
        gl.draw_arrays(GL::TRIANGLES, 0, 6);
        gl.disable(GL::POLYGON_OFFSET_FILL);

        if !s.lines.is_empty() {
            gl.disable(GL::DEPTH_TEST);
            gl.use_program(Some(&self.line.p));
            gl.uniform_matrix4fv_with_f32_array(self.line.vp.as_ref(), false, &s.vp);
            gl.uniform2f(self.line.px.as_ref(), s.width as f32, s.height as f32);
            gl.uniform1f(self.line.w.as_ref(), s.line_px);
            gl.bind_vertex_array(Some(&self.vao_line));
            gl.bind_buffer(GL::ARRAY_BUFFER, Some(&self.buf_line));
            gl.buffer_data_with_u8_array(GL::ARRAY_BUFFER, as_bytes(&s.lines.data), GL::DYNAMIC_DRAW);
            gl.draw_arrays(GL::TRIANGLES, 0, s.lines.vertex_count());
        }

        gl.bind_vertex_array(None);
        gl.depth_mask(true);
        gl.enable(GL::DEPTH_TEST);
        gl.disable(GL::BLEND);
    }
}
