#if defined(SKY) || defined(COPY) || defined(OVERLAY) || defined(BOARD)
in vec2 corner;
uniform vec3 texel;
#else
in vec2 surfaceUv;
in vec3 worldPosition;
in vec3 worldNormal;
flat in vec2 origin;
#endif
#ifndef DEPTH_ONLY
out vec4 picture;
#endif

void main() {
#if defined(SKY)
    picture = shadeSky(corner);
#elif defined(COPY)
    picture = copyPicture(corner * 0.5 + 0.5, texel.xy, texel.z);
#elif defined(OVERLAY)
    picture = overlayTexel(corner * 0.5 + 0.5);
#elif defined(BOARD)
    vec2 right = dFdx(corner) * 0.25;
    vec2 up = dFdy(corner) * 0.25;
    vec4 sum = vec4(0.0);
    for (int i = 0; i < 4; i++) {
        vec2 turn = vec2(i < 2 ? 1.0 : -1.0, (i & 1) == 0 ? 0.5 : -0.5);
        vec2 spot = i < 2 ? turn : turn.yx * vec2(1.0, -1.0);
        vec4 part = overlayTexel(corner + right * spot.x + up * spot.y);
        sum += vec4(part.rgb * part.a, part.a);
    }
    picture = vec4(sum.rgb / max(sum.a, 1e-4), sum.a * 0.25 * texel.x);
#elif defined(VEILS)
    picture = shadeVeil(surfaceUv, worldPosition, worldNormal);
#elif defined(WATER)
    picture = shadeWater(surfaceUv, worldPosition);
#elif defined(DEPTH_ONLY)
    if (CUTOUT) cutHoles(surfaceUv);
#else
    picture = shadeSurface(surfaceUv, worldPosition, worldNormal, origin);
#endif
}
