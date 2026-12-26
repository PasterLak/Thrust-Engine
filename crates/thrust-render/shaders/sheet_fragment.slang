#include "sheet_draw.slang"

static const float LETTER_STEPS = 8192.0;
static const float MOST_PIECES = 24.0;

struct Curve {
    float2 from;
    float2 pull;
    float2 to;

    float2 at(float share) {
        return lerp(lerp(from, pull, share), lerp(pull, to, share), share);
    }

    uint pieces() {
        return uint(clamp(ceil(sqrt(length(from - pull * 2.0 + to) * 2.0)), 1.0, MOST_PIECES));
    }
};

float2 letterPoint(uint packed, float size, float2 local) {
    int2 steps = int2(int(packed << 16) >> 16, int(packed) >> 16);
    return float2(steps) * (size / LETTER_STEPS) - local;
}

float reachedArea(float x) {
    float inside = clamp(x, -0.5, 0.5) + 0.5;
    return inside * inside * 0.5 + max(x - 0.5, 0.0);
}

float lineCover(float2 from, float2 to) {
    float2 rows = clamp(float2(from.y, to.y), -0.5, 0.5);
    if (rows.x == rows.y) return 0.0;
    float2 ends = from.x + (rows - from.y) * ((to.x - from.x) / (to.y - from.y));
    float wide = ends.y - ends.x;
    float share = abs(wide) < 1e-3 ? saturate(0.5 + (ends.x + ends.y) * 0.5)
                                   : (reachedArea(ends.y) - reachedArea(ends.x)) / wide;
    return (rows.y - rows.x) * share;
}

float lineDistance(float2 from, float2 to) {
    float2 along = to - from;
    return length(from + along * saturate(-dot(from, along) / max(dot(along, along), 1e-9)));
}

float2 letterCover(Mark mark, float2 local) {
    uint* words = *(uint**)sheetMarks() + mark.source.x * 3;
    uint count = mark.source.y & 0xffff;
    float area = 0.0;
    float reach = mark.border + 1.0;
    float nearest = reach;
    for (uint i = 0; i < count; i++) {
        Curve curve;
        curve.from = letterPoint(words[i * 3], mark.radius, local);
        curve.pull = letterPoint(words[i * 3 + 1], mark.radius, local);
        curve.to = letterPoint(words[i * 3 + 2], mark.radius, local);
        float2 low = min(min(curve.from, curve.pull), curve.to);
        float2 high = max(max(curve.from, curve.pull), curve.to);
        bool crossed = low.x < 0.5 && high.x > -0.5 && low.y < 0.5 && high.y > -0.5;
        bool close = mark.border > 0.0 && all(low < nearest) && all(high > -nearest);
        if (!crossed && low.x >= 0.5) area += clamp(curve.to.y, -0.5, 0.5) - clamp(curve.from.y, -0.5, 0.5);
        if (!crossed && !close) continue;
        uint pieces = curve.pieces();
        float2 last = curve.from;
        for (uint piece = 1; piece <= pieces; piece++) {
            float2 next = piece == pieces ? curve.to : curve.at(float(piece) / float(pieces));
            if (crossed) area += lineCover(last, next);
            if (close) nearest = min(nearest, lineDistance(last, next));
            last = next;
        }
    }
    float inside = saturate(abs(area));
    float around = mark.border > 0.0 ? max(inside, saturate(0.5 + mark.border - nearest)) : inside;
    return float2(inside, around);
}

float boxDistance(float2 local, float2 half, float radius) {
    float rounded = min(radius, min(half.x, half.y));
    float2 away = abs(local) - half + rounded;
    return length(max(away, 0.0)) + min(max(away.x, away.y), 0.0) - rounded;
}

float boxCover(float2 half, float outside) {
    float2 thin = min(half * 2.0, 1.0);
    return min(saturate(0.5 - outside), thin.x * thin.y);
}

float4 mixColors(float4 from, float4 to, float share) {
    float alpha = lerp(from.a, to.a, share);
    return float4(lerp(from.rgb * from.a, to.rgb * to.a, share) / max(alpha, 1e-5), alpha);
}

float4 pictureColor(Mark mark, float2 local) {
    float4 source = float4(unpackSides(mark.source)) / 65535.0;
    float2 inner = saturate(local / (mark.half * 2.0) + 0.5);
    float2 uv = lerp(source.xy, source.zw, inner);
    Texture2D<float4> picture = textures[NonUniformResourceIndex(mark.picture)];
    if (mark.kind != CRISP) return picture.Sample(samplers[1], uv);
    float2 size;
    picture.GetDimensions(size.x, size.y);
    float2 texel = uv * size;
    float2 width = max(fwidth(texel), 1e-5);
    float2 edge = floor(texel + 0.5);
    float2 soft = edge + clamp((texel - edge) / width, -0.5, 0.5);
    return picture.SampleLevel(samplers[1], soft / size, 0.0);
}

[shader("fragment")]
float4 main(MarkCorner corner): SV_Target {
    Mark mark = sheetMarks()[corner.item];
    float4 clip = float4(unpackSides(mark.clip));
    if (any(corner.position.xy < clip.xy) || any(corner.position.xy > clip.zw)) discard;
    float4 color = unpackColor(mark.color);
    if (mark.kind == TEXT) {
        float2 cover = letterCover(mark, corner.local);
        if (mark.border > 0.0) color = mixColors(unpackColor(mark.edge), color, cover.x / max(cover.y, 1e-5));
        color.a *= cover.y;
    } else {
        if (mark.kind != SHAPE) color *= pictureColor(mark, corner.local);
        float outside = boxDistance(corner.local, mark.half, mark.radius);
        if (mark.border > 0.0) color = mixColors(color, unpackColor(mark.edge), saturate(0.5 + outside + mark.border));
        color.a *= boxCover(mark.half, outside);
    }
    if (color.a <= 0.0) discard;
    float3 shown = color.rgb;
    if (push.frame->paperWhite > 0.0) shown = encodeWide(push.frame, shown, 1.0);
    return float4(shown * color.a, color.a);
}
