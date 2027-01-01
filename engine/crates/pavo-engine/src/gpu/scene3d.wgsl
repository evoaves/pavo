// Pass 3D (ADR 0020): lưới tam giác đặc, một đèn hướng và ánh sáng nền, màu tuyến tính. Mọi dữ liệu của vật đi trong bản ghi
// theo instance (`scene3d.rs`, `record`), nên pipeline của vật không ảnh không có bind group.
//
// Vật có ảnh đi qua cặp `vs_textured`/`fs_textured` với pipeline riêng (QĐ-16). Cặp đó chép lại phép đặt đỉnh và phép tính đèn
// thay vì dùng chung hàm: mã của vật không ảnh không đổi một dòng, nên ảnh của nó không đổi một bit.

struct Vertex {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    // Ma trận camera × ma trận vật, theo cột.
    @location(2) clip_x: vec4<f32>,
    @location(3) clip_y: vec4<f32>,
    @location(4) clip_z: vec4<f32>,
    @location(5) clip_w: vec4<f32>,
    // Ma trận phụ hợp của phần 3×3 (xyz), theo cột.
    @location(6) normal_x: vec4<f32>,
    @location(7) normal_y: vec4<f32>,
    @location(8) normal_z: vec4<f32>,
    // Màu vật; w: cường độ đèn.
    @location(9) color: vec4<f32>,
    // Hướng tới đèn, dài 1 (hoặc 0); w: ánh sáng nền.
    @location(10) light: vec4<f32>,
};

struct Fragment {
    @builtin(position) position: vec4<f32>,
    // `centroid`: ở mép không ngoại suy ra ngoài tam giác.
    @location(0) @interpolate(perspective, centroid) normal: vec3<f32>,
    @location(1) @interpolate(flat) color: vec4<f32>,
    @location(2) @interpolate(flat) light: vec4<f32>,
};

// Vectơ dài 1 cùng hướng; vectơ 0 giữ nguyên.
fn unit(v: vec3<f32>) -> vec3<f32> {
    let size = length(v);
    if size > 0.0 {
        return v / size;
    }
    return vec3(0.0);
}

@vertex
fn vs_scene3d(in: Vertex) -> Fragment {
    var out: Fragment;
    let p = in.position;
    out.position = in.clip_x * p.x + in.clip_y * p.y + in.clip_z * p.z + in.clip_w;
    let n = in.normal;
    out.normal = unit(in.normal_x.xyz * n.x + in.normal_y.xyz * n.y + in.normal_z.xyz * n.z);
    out.color = in.color;
    out.light = in.light;
    return out;
}

@fragment
fn fs_scene3d(in: Fragment, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    // Mặt sau dùng pháp tuyến lật về phía camera (QĐ-2).
    let side = select(-1.0, 1.0, front);
    let facing = max(0.0, dot(unit(in.normal) * side, in.light.xyz));
    let k = min(1.0, in.light.w + in.color.w * facing);
    return vec4(in.color.rgb * k, 1.0);
}

// ---- vật có ảnh ----

@group(0) @binding(0) var image: texture_2d<f32>;
@group(1) @binding(0) var image_sampler: sampler;

struct TexturedFragment {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(perspective, centroid) normal: vec3<f32>,
    @location(1) @interpolate(flat) color: vec4<f32>,
    @location(2) @interpolate(flat) light: vec4<f32>,
    @location(3) @interpolate(perspective, centroid) uv: vec2<f32>,
    // Cùng giá trị, lấy ở tâm pixel: bước giữa hai pixel kề nhau chỉ đều khi điểm lấy không dời theo phần bị phủ.
    @location(4) @interpolate(perspective, center) uv_centre: vec2<f32>,
};

@vertex
fn vs_textured(in: Vertex, @location(11) uv: vec2<f32>) -> TexturedFragment {
    var out: TexturedFragment;
    let p = in.position;
    out.position = in.clip_x * p.x + in.clip_y * p.y + in.clip_z * p.z + in.clip_w;
    let n = in.normal;
    out.normal = unit(in.normal_x.xyz * n.x + in.normal_y.xyz * n.y + in.normal_z.xyz * n.z);
    out.color = in.color;
    out.light = in.light;
    out.uv = uv;
    out.uv_centre = uv;
    return out;
}

// Số mẫu rải dọc một bước `texels` texel: mỗi mẫu song tuyến đủ cho 2 texel; nhiều nhất 4 (QĐ-15).
fn taps(texels: f32) -> i32 {
    return i32(clamp(ceil(texels * 0.5), 1.0, 4.0));
}

// Trung bình của ảnh trên vùng pixel phủ quanh `uv`, với `dx` và `dy` là bước uv sang pixel bên phải và bên dưới. Ảnh đã nhân
// alpha, tuyến tính. Dưới 2 texel mỗi pixel thì là đúng một mẫu ở `uv`.
fn picture(uv: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>) -> vec4<f32> {
    let size = vec2<f32>(textureDimensions(image));
    let nx = taps(length(dx * size));
    let ny = taps(length(dy * size));
    var sum = vec4(0.0);
    for (var j = 0; j < ny; j++) {
        for (var i = 0; i < nx; i++) {
            let across = (f32(i) + 0.5) / f32(nx) - 0.5;
            let down = (f32(j) + 0.5) / f32(ny) - 0.5;
            sum += textureSampleLevel(image, image_sampler, uv + dx * across + dy * down, 0.0);
        }
    }
    return sum / f32(nx * ny);
}

@fragment
fn fs_textured(in: TexturedFragment, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let side = select(-1.0, 1.0, front);
    let facing = max(0.0, dot(unit(in.normal) * side, in.light.xyz));
    let k = min(1.0, in.light.w + in.color.w * facing);
    let texel = picture(in.uv, dpdx(in.uv_centre), dpdy(in.uv_centre));
    // Ảnh đặt trên nền trắng rồi nhân màu vật: chỗ trong suốt hiện màu vật, vật luôn đặc (QĐ-14).
    return vec4(in.color.rgb * (texel.rgb + 1.0 - texel.a) * k, 1.0);
}
