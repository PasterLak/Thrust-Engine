#include "sky.slang"

float lobe(float mu, float g) {
    return (1.0 - g * g) / (4.0 * PI * pow(max(1.0 + g * g - 2.0 * g * mu, 1e-3), 1.5));
}

float3 scatteredLight(float depth, float mu) {
    float sum = 0.0;
    float share = 1.0;
    float reach = 1.0;
    float focus = 1.0;
    for (int order = 0; order < 4; order++) {
        float phase = lerp(min(lobe(mu, 0.82 * focus), 1.6), lobe(mu, -0.25 * focus), 0.35);
        sum += share * phase * exp(-depth * reach);
        share *= 0.62;
        reach *= 0.3;
        focus *= 0.5;
    }
    return lerp(float3(1.0), float3(0.97, 0.985, 1.0), saturate(depth * 0.2)) * sum;
}

float3 iridescence(float degrees, float thinness) {
    float order = degrees * 0.5 + thinness * 2.2;
    float3 bands = 0.5 + 0.5 * cos(2.0 * PI * order * float3(0.42, 0.5, 0.6) + float3(0.0, 0.5, 1.1));
    float zone = smoothstep(1.2, 4.0, degrees) * smoothstep(17.0, 7.0, degrees);
    return lerp(float3(1.0), bands * 1.5 + 0.3, zone * thinness * 0.5);
}

float4 marchClouds(Frame* frame, float3 direction, float time, float3 ambientTop, float3 behind) {
    float rise = max(direction.y, 0.0) + 0.02;
    float near = CLOUD_BASE / rise;
    float far = min(CLOUD_TOP / rise, near + 14.0);
    const int STEPS = 44;
    float stride = (far - near) / STEPS;
    float3 light = frame->lightDirection;
    float mu = dot(direction, light);
    float degrees = acos(clamp(mu, -1.0, 1.0)) * 180.0 / PI;
    float2 drift = cloudDrift(frame, time);
    float cover = frame->cloudCover;
    float transmittance = 1.0;
    float3 glow = float3(0.0);
    float travel = near + stride * frac(hash21(direction.xz * 913.0) + float((frame->skyTurn >> 4) % 8) * 0.618);
    float3 ground = ambientTop * 0.22 + frame->lightColor * max(light.y, 0.0) * 0.12;
    for (int i = 0; i < STEPS; i++) {
        float3 p = float3(direction.x * travel, travel * rise, direction.z * travel);
        p.xz += drift;
        float density = cloudDensity(frame, p, cover, true);
        if (density > 0.004) {
            float depth = density * 0.03;
            float reach = 0.05;
            for (int j = 0; j < 5; j++) {
                depth += cloudDensity(frame, p + light * reach, cover, j < 2) * reach * 0.75;
                reach *= 1.95;
            }
            float height = saturate((p.y - CLOUD_BASE) / (CLOUD_TOP - CLOUD_BASE));
            float powder = lerp(1.0 - 0.55 * exp(-density * 7.0 - depth * 9.0), 1.0, saturate(mu));
            float3 lit = frame->lightColor * PI * scatteredLight(depth * 26.0, mu) * powder;
            lit *= iridescence(degrees, exp(-depth * 20.0) * saturate(1.0 - density * 2.0));
            lit += (ambientTop * lerp(0.35, 1.1, sqrt(height)) + ground * (1.0 - height)) * lerp(1.0, 0.6, density);
            float absorbed = exp(-density * stride * 26.0);
            glow += transmittance * (1.0 - absorbed) * lit;
            transmittance *= absorbed;
            if (transmittance < 0.015) break;
        }
        travel += stride;
    }
    float haze = exp(-near * 0.035);
    return float4(lerp(behind * (1.0 - transmittance), glow, haze), transmittance);
}

float4 highClouds(Frame* frame, float3 direction, float time, float3 ambient) {
    float2 p = direction.xz * (8.0 / (direction.y + 0.03)) - frame->windHeading * (time * 0.019);
    float2 along = float2(dot(p, frame->windHeading), p.y * frame->windHeading.x - p.x * frame->windHeading.y);
    float patches = volumeNoise(frame, float3(p * 0.011, 0.6)).a;
    float2 warp = (float2(volumeNoise(frame, float3(p * 0.035, 0.1)).a, volumeNoise(frame, float3(p * 0.035, 0.45)).a) - 0.5) * 3.2;
    along += warp;
    float streaks = volumeNoise(frame, float3(along.x * 0.012, along.y * 0.085, 0.2)).a;
    float fibres = volumeNoise(frame, float3(along.x * 0.045, along.y * 0.42, 0.7)).a;
    float ripples = volumeNoise(frame, float3(along * 0.19, 0.9)).g;
    float shape = streaks * 0.47 + fibres * 0.4 + ripples * 0.13;
    float amount = smoothstep(0.44, 0.92, shape + (patches - 0.45) * 0.9) * 0.75;
    float mu = dot(direction, frame->lightDirection);
    float degrees = acos(clamp(mu, -1.0, 1.0)) * 180.0 / PI;
    float phase = lerp(min(lobe(mu, 0.75), 1.2), 0.08, 0.45);
    float3 radii = degrees - float3(21.7, 22.1, 22.6);
    float3 ring = smoothstep(-0.7, 0.3, radii) * exp(-max(radii, 0.0) * 0.55);
    float3 color = frame->lightColor * PI * (phase + ring * 0.12) + ambient * 0.7;
    return float4(color, amount * smoothstep(0.03, 0.2, direction.y) * (1.0 - frame->rain));
}

float curtain(Frame* frame, float2 p, float time, out float along) {
    float2 warp = float2(volumeNoise(frame, float3(p * 0.05, 0.13 + time * 0.0016)).a, volumeNoise(frame, float3(p.yx * 0.05 + 0.4, 0.62 - time * 0.0013)).a) - 0.5;
    float2 q = p + warp * 9.0;
    float2 fold = float2(volumeNoise(frame, float3(p * 0.19 + 0.2, 0.3 + time * 0.004)).a, 0.0) - 0.5;
    float curl = volumeNoise(frame, float3(p * 0.47 + 0.6, 0.55 - time * 0.006)).a - 0.5;
    float across = q.x * 0.34 + q.y * 0.94 + fold.x * 2.6 + curl * 0.9;
    across += sin(q.x * 0.21 - q.y * 0.08 + 0.9) * min(length(q) * 0.16, 2.4);
    along = q.x * 0.94 - q.y * 0.34;
    float band = across / 3.4 + 0.5;
    float row = floor(band);
    float strength = 0.35 + 0.65 * hash21(float2(row, 4.7));
    float gap = (band - row - 0.5) * 3.4;
    float softness = clamp(length(p) * 0.035, 0.0625, 0.5);
    float sheet = gap < 0.0 ? exp(gap / softness) * smoothstep(-1.7, -1.0, gap) : exp(-gap * 4.2);
    return sheet * strength * smoothstep(0.25, 0.5, volumeNoise(frame, float3(q * 0.027 + 0.7, 0.8 + time * 0.0011)).a);
}

float3 northernLights(Frame* frame, float3 direction, float time) {
    static const int STEPS = 56;
    float rise = direction.y + 0.035;
    if (rise <= 0.05) return float3(0.0);
    float3 sum = float3(0.0);
    float dither = frac(hash21(direction.xz * 757.0) + float(frame->skyTurn >> 4) * 0.618);
    for (int i = 0; i < STEPS; i++) {
        float t = (float(i) + dither) / STEPS;
        float height = 1.0 + 2.3 * t * t;
        float2 p = direction.xz * (height / rise) * 1.5;
        float along;
        float glow = curtain(frame, p, time, along);
        if (glow < 0.004) continue;
        float rays = volumeNoise(frame, float3(along * 0.41, 0.37, time * 0.009)).a * 0.5 + volumeNoise(frame, float3(along * 1.7, 0.71, time * 0.021)).a * 0.5;
        rays = smoothstep(0.28, 0.72, rays);
        float tall = lerp(0.16, 0.62, rays);
        float above = height - 1.0;
        float body = smoothstep(0.0, 0.05, above) * exp(-above / tall);
        float3 low = float3(0.1, 1.0, 0.42);
        float3 high = float3(0.5, 0.2, 0.85);
        float3 color = lerp(low, high, smoothstep(0.35, 1.25, above));
        color = lerp(float3(0.85, 0.22, 0.5), color, smoothstep(0.0, 0.09, above));
        sum += color * (glow * body * (0.3 + 0.9 * rays) * t);
    }
    float pulse = 0.8 + 0.2 * sin(time * 0.23 + direction.x * 2.0);
    return sum * (pulse / STEPS * smoothstep(0.05, 0.22, direction.y));
}

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (STUDIO) return;
    uint slot = frame->skyTurn & 15;
    uint2 cell = id.xy + uint2(0, frame->skyRow);
    uint2 pixel = frame->reset != 0 ? id.xy : cell * 4 + uint2(slot & 3, slot >> 2);
    float time = frame->skyTime;
    uint2 size;
    images[frame->sky].GetDimensions(size.x, size.y);
    if (frame->air <= 0.0) {
        images[frame->sky][pixel] = float4(0.0, 0.0, 0.0, 1.0);
        return;
    }
    float3 direction = decodeSky((float2(pixel) + 0.5) / float2(size));
    float3 sun = frame->sunDirection;
    float3 sky = atmosphere(direction, sun, 22.0);
    float moonlight = smoothstep(0.02, -0.15, sun.y);
    if (moonlight > 0.0) {
        sky += atmosphere(direction, frame->moonDirection, 0.05) * float3(0.75, 0.9, 1.15) * moonlight;
        sky += float3(0.0006, 0.0009, 0.0016) * moonlight;
    }
    float polar = frame->aurora * moonlight;
    if (polar > 0.0) sky += northernLights(frame, direction, time) * (polar * 3.4);
    float veil = 1.0;
    if (direction.y > 0.004) {
        float3 ambient = atmosphere(normalize(float3(direction.x * 0.2, 1.0, direction.z * 0.2)), sun, 22.0);
        ambient += float3(0.0007, 0.0009, 0.0013) * moonlight;
        ambient = lerp(ambient * 0.75 + sky * 0.2, luminance(ambient) * float3(0.95, 1.0, 1.08) * 1.5, frame->rain);
        float4 high = highClouds(frame, direction, time, ambient);
        sky = lerp(sky, high.rgb, high.a);
        float4 cloud = marchClouds(frame, direction, time, ambient, sky);
        sky = sky * cloud.a + cloud.rgb;
        veil = cloud.a * (1.0 - high.a * 0.7);
    }
    float4 result = float4(max(sky, 0.0), veil);
    if (frame->reset == 0) result = lerp(images[frame->sky][pixel], result, 0.4);
    images[frame->sky][pixel] = result;
}
