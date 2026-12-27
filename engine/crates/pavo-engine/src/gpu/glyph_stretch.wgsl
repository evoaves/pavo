// Lấy mẫu ảnh glyph kéo giãn (chữ có mức phóng), ghép trước `text.wgsl` và `text_color.wgsl` (`gpu/text_render.rs`).
// `rect`: vùng uv của quad, là ô của glyph trong atlas nới mỗi phía `max(texels, 1)` texel (`Stretch::pad`); `texels`: số
// texel mỗi pixel khung. Ngoài ô là trong suốt, nên glyph bên cạnh trong atlas không lẫn vào.

fn glyph_texel(p: vec2<i32>, lo: vec2<i32>, hi: vec2<i32>) -> vec4<f32> {
    if any(p < lo) || any(p >= hi) {
        return vec4(0.0);
    }
    return textureLoad(atlas, p, 0);
}

fn glyph_bilinear(at: vec2<f32>, lo: vec2<i32>, hi: vec2<i32>) -> vec4<f32> {
    let corner = floor(at - 0.5);
    let f = at - 0.5 - corner;
    let p = vec2<i32>(corner);
    let top = mix(glyph_texel(p, lo, hi), glyph_texel(p + vec2(1, 0), lo, hi), f.x);
    let bottom = mix(glyph_texel(p + vec2(0, 1), lo, hi), glyph_texel(p + vec2(1, 1), lo, hi), f.x);
    return mix(top, bottom, f.y);
}

// Trung bình các mẫu song tuyến tính rải đều trên một pixel khung: phóng to thì một mẫu, thu nhỏ thì đủ để không sót nét.
fn stretched_glyph(uv: vec2<f32>, rect: vec4<f32>, texels: f32) -> vec4<f32> {
    let size = vec2<f32>(textureDimensions(atlas));
    let pad = max(texels, 1.0);
    let lo = vec2<i32>(round(rect.xy * size + pad));
    let hi = vec2<i32>(round(rect.zw * size - pad));
    let n = i32(clamp(ceil(texels), 1.0, 8.0));
    var sum = vec4(0.0);
    for (var j = 0; j < n; j++) {
        for (var i = 0; i < n; i++) {
            let shift = ((vec2(f32(i), f32(j)) + 0.5) / f32(n) - 0.5) * texels;
            sum += glyph_bilinear(uv * size + shift, lo, hi);
        }
    }
    return sum / f32(n * n);
}

