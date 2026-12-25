struct Camera {
    view_proj: mat4x4<f32>,
    eye: vec4<f32>,
}

@group(0) @binding(0) var<uniform> camera: Camera;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) material: vec4<f32>,
}

struct SceneOut {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world_position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) material: vec4<f32>,
}

@vertex
fn vs_scene(input: VertexInput) -> SceneOut {
    var output: SceneOut;
    output.clip_position = camera.view_proj * vec4<f32>(input.position, 1.0);
    output.world_position = input.position;
    output.normal = input.normal;
    output.color = input.color;
    output.material = input.material;
    return output;
}

fn tonemap(value: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((value * (a * value + b)) / (value * (c * value + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs_scene(input: SceneOut, @builtin(front_facing) front_facing: bool) -> @location(0) vec4<f32> {
    // Emissive overlay geometry (currently the thermal field) displays the
    // result palette without PBR lighting so values remain comparable to the
    // legend.
    if (input.material.z > 0.5) {
        return vec4<f32>(input.color.rgb, 1.0);
    }
    var normal = normalize(input.normal);
    if (!front_facing) {
        normal = -normal;
    }
    let view = normalize(camera.eye.xyz - input.world_position);
    let base_color = input.color.rgb;
    let metallic = clamp(input.material.x, 0.0, 1.0);
    let roughness = clamp(input.material.y, 0.04, 1.0);

    let key_direction = normalize(vec3<f32>(-0.35, 0.55, 0.78));
    let fill_direction = normalize(vec3<f32>(0.65, 0.10, 0.42));
    let rim_direction = normalize(vec3<f32>(0.10, -0.65, 0.30));
    let key = max(dot(normal, key_direction), 0.0);
    let fill = max(dot(normal, fill_direction), 0.0);
    let rim = max(dot(normal, rim_direction), 0.0);
    let headlight = max(dot(normal, view), 0.0);

    let hemisphere = mix(0.36, 0.88, normal.z * 0.5 + 0.5);
    let underside = max(-normal.z, 0.0) * 0.40;
    let exposure = 1.60;
    let diffuse = base_color
        * (0.28 + 0.58 * key + 0.18 * fill + 0.10 * rim + hemisphere * 0.22 + headlight * 0.34 + underside)
        * (1.0 - metallic * 0.50)
        * exposure;

    let half_key = normalize(key_direction + view);
    let half_fill = normalize(fill_direction + view);
    let shininess = mix(96.0, 10.0, roughness * roughness);
    let specular_key = pow(max(dot(normal, half_key), 0.0), shininess);
    let specular_fill = pow(max(dot(normal, half_fill), 0.0), shininess * 0.45);
    let specular_color = mix(vec3<f32>(0.12, 0.13, 0.15), base_color, metallic);
    let specular = specular_color
        * (specular_key * mix(0.32, 2.2, metallic) + specular_fill * mix(0.08, 0.7, metallic));
    let fresnel = pow(1.0 - max(dot(normal, view), 0.0), 4.0);
    let rim_light = specular_color * fresnel * mix(0.04, 0.35, metallic);

    var color = diffuse + specular + rim_light;
    color = tonemap(color);
    return vec4<f32>(color, 1.0);
}

struct ScreenOut {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_background(@builtin(vertex_index) index: u32) -> ScreenOut {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    var output: ScreenOut;
    output.clip_position = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    output.uv = uv;
    return output;
}

@fragment
fn fs_background(input: ScreenOut) -> @location(0) vec4<f32> {
    let top = vec3<f32>(0.030, 0.047, 0.073);
    let bottom = vec3<f32>(0.080, 0.114, 0.168);
    let centered = (input.uv - vec2<f32>(0.5, 0.44)) * vec2<f32>(1.0, 1.15);
    let glow = exp(-dot(centered, centered) * 4.5) * vec3<f32>(0.070, 0.180, 0.180);
    let vignette = 1.0 - 0.18 * pow(length((input.uv - vec2<f32>(0.5)) * vec2<f32>(1.0, 1.25)), 2.0);
    let color = mix(top, bottom, smoothstep(0.0, 1.0, input.uv.y)) + glow;
    return vec4<f32>(clamp(color * vignette, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}

@group(0) @binding(0) var scene_texture: texture_2d<f32>;
@group(0) @binding(1) var scene_sampler: sampler;

@vertex
fn vs_display(@builtin(vertex_index) index: u32) -> ScreenOut {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    var output: ScreenOut;
    output.clip_position = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    output.uv = uv;
    return output;
}

@fragment
fn fs_display(input: ScreenOut) -> @location(0) vec4<f32> {
    let color = textureSample(scene_texture, scene_sampler, input.uv);
    return vec4<f32>(color.rgb, 1.0);
}
