#ifndef THRUST_GRADE
#define THRUST_GRADE
#include "common.slang"

static const uint FILTER_VIVID = 1;
static const uint FILTER_WARM = 2;
static const uint FILTER_COLD = 3;
static const uint FILTER_CINEMATIC = 4;
static const uint FILTER_FILM = 5;
static const uint FILTER_DREAM = 6;
static const uint FILTER_SEPIA = 7;
static const uint FILTER_NOIR = 8;
static const uint FILTER_PHOTO = 9;

float3 saturation(float3 color, float amount) {
    return lerp(float3(luminance(color)), color, amount);
}

float3 contrast(float3 color, float amount) {
    float3 bent = color * color * (3.0 - 2.0 * color);
    return lerp(color, bent, amount);
}

float3 deepenShadows(float3 color) {
    static const float SHADOWS = 0.055;
    static const float KEPT = 0.3;
    static const float GAIN = 1.07;
    float level = luminance(color);
    return min(color * (GAIN * (level + KEPT * SHADOWS) / (level + SHADOWS)), 1.0);
}

float3 splitTone(float3 color, float3 shadows, float3 lights) {
    float level = luminance(color);
    return color * lerp(shadows, lights, smoothstep(0.1, 0.75, level));
}

float3 photograph(Frame* frame, float3 color) {
    float day = 1.0 - frame->night;
    float overhead = smoothstep(0.06, 0.32, frame->sunDirection.y);
    float bend = lerp(1.0, lerp(frame->neuralSize.x > 0 ? 0.84 : 0.96, 0.95, frame->snow), day);
    float3 balance = lerp(float3(1.0), lerp(float3(0.975, 1.0, 1.05), float3(0.94, 1.0, 1.14), frame->snow), overhead);
    color = contrast(pow(saturate(color * balance), bend), 0.22 * day);
    float strong = max(color.g, 0.02);
    float leaf = smoothstep(-0.12, 0.08, (color.g - color.r) / strong) * smoothstep(0.15, 0.5, (color.g - color.b) / strong);
    color = lerp(color, saturation(color, 0.6) * float3(1.04, 1.0, 1.0), leaf);
    return saturation(color, 0.93);
}

float3 applyFilter(Frame* frame, float3 color, float3 soft, float2 uv, uint2 pixel) {
    uint kind = frame->pictureFilter;
    if (kind == 0) return color;
    float2 centered = uv - 0.5;
    float corner = dot(centered, centered) * 2.0;
    float grain = hash21(float2(pixel) * 0.71 + float(frame->index % 61) * 3.7) - 0.5;
    float3 result = color;
    if (kind == FILTER_PHOTO) {
        result = photograph(frame, color);
    } else if (kind == FILTER_VIVID) {
        result = contrast(saturation(color, 1.35), 0.45);
    } else if (kind == FILTER_WARM) {
        result = splitTone(saturation(color, 1.08), float3(1.04, 0.98, 0.92), float3(1.08, 1.01, 0.86));
    } else if (kind == FILTER_COLD) {
        result = splitTone(saturation(color, 0.86), float3(0.86, 0.98, 1.16), float3(0.93, 1.0, 1.08));
    } else if (kind == FILTER_CINEMATIC) {
        result = contrast(splitTone(saturation(color, 0.94), float3(0.78, 1.02, 1.12), float3(1.1, 1.0, 0.86)), 0.55);
        result *= 1.0 - corner * 0.35;
    } else if (kind == FILTER_FILM) {
        result = splitTone(saturation(color, 0.8), float3(0.98, 1.0, 1.06), float3(1.05, 1.0, 0.9));
        result = result * 0.88 + float3(0.05, 0.045, 0.055);
        result += grain * 0.06 * (1.0 - luminance(result) * 0.6);
        result *= 1.0 - corner * 0.25;
    } else if (kind == FILTER_DREAM) {
        result = 1.0 - (1.0 - color) * (1.0 - soft * 0.5);
        result = saturation(result, 1.12) * float3(1.03, 0.99, 1.02) * 0.94 + 0.02;
    } else if (kind == FILTER_SEPIA) {
        float level = luminance(contrast(color, 0.25));
        result = level * float3(1.12, 0.93, 0.7) + float3(0.035, 0.02, 0.0);
        result *= 1.0 - corner * 0.35;
    } else if (kind == FILTER_NOIR) {
        float level = dot(color, float3(0.36, 0.52, 0.12));
        result = contrast(contrast(float3(level), 0.7), 0.4) + grain * 0.05;
        result *= 1.0 - corner * 0.55;
    }
    return saturate(lerp(color, result, frame->filterStrength));
}

#endif
