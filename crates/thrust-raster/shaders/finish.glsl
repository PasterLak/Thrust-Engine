vec3 graded(vec3 color) {
    float grey = dot(color, vec3(0.2126, 0.7152, 0.0722));
    color = grey + (color - grey) * frame.gain.w;
    return saturate((color - 0.435) * frame.looks.w + 0.435);
}

#ifdef MOTION_BLUR
HELD const float NEAR = 0.1;
HELD const float FAR = 6000.0;
HELD const float LONGEST_BLUR = 0.06;

vec3 blurred(vec2 uv, vec3 color) {
    float code = depthTexel(ivec2(min(uv, 0.99999) * frame.size));
    float depth = 2.0 * NEAR * FAR / (FAR + NEAR - (code * 2.0 - 1.0) * (FAR - NEAR));
    float still = sourceStill(uv);
    vec2 ndc = uv * 2.0 - 1.0;
    vec3 place = frame.eye + (frame.axis + frame.right * (ndc.x * frame.tanX) + frame.up * (ndc.y * frame.tanY)) * depth;
    vec4 was = frame.before * vec4(place - frame.moved.xyz * (1.0 - still), 1.0);
    if (was.w <= NEAR) return color;
    vec2 way = (uv - (was.xy / was.w * 0.5 + 0.5)) * frame.moved.w;
    float far = length(way);
    if (far * frame.size.y < 0.75) return color;
    way *= min(LONGEST_BLUR / far, 1.0);
    float start = fract(52.9829189 * fract(dot(pixel, vec2(0.06711056, 0.00583715)))) - 0.5;
    vec4 sum = vec4(color, 1.0) * 0.01;
    for (int i = 0; i < MOTION_BLUR; i++) {
        vec2 spot = uv + way * ((float(i) + 0.5 + start) / float(MOTION_BLUR) - 0.5);
        if (min(spot.x, spot.y) < 0.0 || max(spot.x, spot.y) > 1.0) continue;
        float same = saturate(1.0 - abs(sourceStill(spot) - still) * 2.0);
        sum += vec4(sourceTexel(spot), 1.0) * same;
    }
    return sum.rgb / sum.a;
}
#endif

vec2 flattened(vec2 uv) {
    float strength = frame.bend.x;
    vec2 place = (uv * 2.0 - 1.0) * vec2(frame.bend.y, frame.bend.z);
    float across = place.x / (1.0 + strength);
    float k = across * across;
    float cosine = (sqrt(max(1.0 + k * (1.0 - strength * strength), 0.0)) - k * strength) / (k + 1.0);
    vec2 flat_place = place * ((strength + cosine) / (cosine * (1.0 + strength)));
    return flat_place / vec2(frame.tanX, frame.tanY) * 0.5 + 0.5;
}

vec4 finishPicture(vec2 uv, vec2 texel, float sharpening) {
    if (frame.bend.x > 0.0) uv = flattened(uv);
    vec3 color = copyPicture(uv, texel, sharpening).rgb;
#ifdef MOTION_BLUR
    if (frame.moved.w > 0.0) color = blurred(uv, color);
#endif
    return vec4(graded(color), 1.0);
}
